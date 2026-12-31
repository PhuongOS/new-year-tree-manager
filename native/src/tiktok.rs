//! Internal realtime TikTok LIVE sidecar supervisor wrapping official
//! `zerodytrash/TikTok-Live-Connector` (v2.6.0) packaged as a standalone Node.js SEA
//! executable (`runtime/fgs-tiktok-bridge.exe`).
//! Communicates strictly over private stdin/stdout JSON Lines (zero open ports) and attaches
//! the child process to a Windows Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) so no
//! orphan process can survive app exit.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
};

pub const DEFAULT_SIGN_URL: &str = "https://api.eulerstream.com";

#[derive(Clone, Debug)]
pub struct Event {
    pub kind: String,
    pub payload: Value,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub connected: bool,
    pub connecting: bool,
    pub username: String,
    pub room_id: String,
    pub viewer_count: u64,
    pub status: String,
    pub error: Option<String>,
    pub has_api_key: bool,
    pub has_session: bool,
    pub tt_target_idc: String,
    pub sign_url: String,
    pub connector_version: String,
    pub recent_usernames: Vec<String>,
    pub counts: BTreeMap<String, u64>,
    pub recent: VecDeque<Event>,
}

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SavedConfig {
    #[serde(default)]
    username: String,
    #[serde(default)]
    recent_usernames: Vec<String>,
    #[serde(default)]
    sign_url: String,
    #[serde(default)]
    api_key_dpapi_b64: String,
    #[serde(default)]
    session_id_dpapi_b64: String,
    #[serde(default)]
    tt_target_idc: String,
}

#[derive(Clone, Debug, Default)]
pub struct ConnectParams {
    pub username: String,
    pub api_key: Option<String>,
    pub clear_api_key: bool,
    pub sign_url: Option<String>,
    pub session_id: Option<String>,
    pub clear_session: bool,
    pub tt_target_idc: Option<String>,
}

pub fn sanitize_username(raw: &str) -> Result<String, String> {
    let cleaned = raw
        .trim()
        .trim_start_matches("https://www.tiktok.com/")
        .trim_start_matches("https://tiktok.com/")
        .trim_start_matches('@')
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if cleaned.is_empty() || cleaned.len() > 64 {
        return Err("Hãy nhập TikTok @username hợp lệ (ví dụ: ten_kenh_cua_ban).".into());
    }
    if !cleaned
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return Err("TikTok @username chỉ được gồm chữ cái, số, dấu chấm và gạch dưới.".into());
    }
    Ok(cleaned.to_owned())
}

fn config_path() -> PathBuf {
    crate::vault::app_data_root().join("tiktok.json")
}

fn unseal_dpapi_string(b64: &str) -> Option<String> {
    if b64.is_empty() {
        return None;
    }
    STANDARD
        .decode(b64)
        .ok()
        .and_then(|cipher| crate::vault::dpapi_unprotect(&cipher).ok())
        .and_then(|plain| String::from_utf8(plain).ok())
        .filter(|s| !s.trim().is_empty())
}

fn seal_dpapi_string(plain: Option<&str>) -> String {
    plain
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| crate::vault::dpapi_protect(s.as_bytes()).ok())
        .map(|bytes| STANDARD.encode(bytes))
        .unwrap_or_default()
}

fn load_config() -> (SavedConfig, Option<String>, Option<String>) {
    let path = config_path();
    let cfg: SavedConfig = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let api_key = unseal_dpapi_string(&cfg.api_key_dpapi_b64);
    let session_id = unseal_dpapi_string(&cfg.session_id_dpapi_b64);
    (cfg, api_key, session_id)
}

fn save_config(
    username: &str,
    recent: &[String],
    sign_url: &str,
    api_key: Option<&str>,
    session_id: Option<&str>,
    tt_target_idc: &str,
) {
    let cfg = SavedConfig {
        username: username.to_owned(),
        recent_usernames: recent.to_vec(),
        sign_url: sign_url.to_owned(),
        api_key_dpapi_b64: seal_dpapi_string(api_key),
        session_id_dpapi_b64: seal_dpapi_string(session_id),
        tt_target_idc: tt_target_idc.to_owned(),
    };
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&cfg) {
        let _ = fs::write(path, bytes);
    }
}

/// Locates the bundled standalone Node.js SEA sidecar (`runtime/fgs-tiktok-bridge.exe`).
pub fn resolve_bridge_binary() -> Result<PathBuf, String> {
    if let Some(custom) = std::env::var_os("FGS_TIKTOK_BRIDGE") {
        let p = PathBuf::from(custom);
        if p.is_file() {
            return Ok(p);
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let adjacent = dir.join("runtime").join("fgs-tiktok-bridge.exe");
        if adjacent.is_file() {
            return Ok(adjacent);
        }
        // When running under `target/release/` or `target/debug/` during development:
        let direct = dir.join("fgs-tiktok-bridge.exe");
        if direct.is_file() {
            return Ok(direct);
        }
    }
    let manifest_runtime = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("runtime")
        .join("fgs-tiktok-bridge.exe");
    if manifest_runtime.is_file() {
        return Ok(manifest_runtime);
    }
    Err("Thiếu cầu nối TikTok LIVE (runtime/fgs-tiktok-bridge.exe). Hãy cài đặt lại hoặc kiểm tra thư mục runtime/.".into())
}

#[cfg(windows)]
struct JobGuard(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for JobGuard {}
#[cfg(windows)]
unsafe impl Sync for JobGuard {}

#[cfg(windows)]
impl JobGuard {
    fn attach(child: &Child) -> Option<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject,
        };
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                return None;
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                windows_sys::Win32::Foundation::CloseHandle(job);
                return None;
            }
            let assigned = AssignProcessToJobObject(job, child.as_raw_handle() as _);
            if assigned == 0 {
                windows_sys::Win32::Foundation::CloseHandle(job);
                return None;
            }
            Some(Self(job))
        }
    }
}

#[cfg(windows)]
impl Drop for JobGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

struct BridgeProcess {
    child: Child,
    stdin: ChildStdin,
    #[cfg(windows)]
    _job: Option<JobGuard>,
}

impl BridgeProcess {
    fn send_json(&mut self, value: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(value).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|_| self.stdin.flush())
            .map_err(|e| format!("Không gửi được lệnh tới cầu nối TikTok: {e}"))
    }

    fn shutdown(&mut self) {
        let _ = self.send_json(&json!({"cmd": "shutdown"}));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub struct Service {
    state: Arc<Mutex<Snapshot>>,
    api_key: Arc<Mutex<Option<String>>>,
    session_id: Arc<Mutex<Option<String>>>,
    bridge: Arc<Mutex<Option<BridgeProcess>>>,
    events_tx: mpsc::SyncSender<Event>,
    events_rx: mpsc::Receiver<Event>,
    gifts_tx: mpsc::Sender<Vec<Value>>,
    gifts_rx: mpsc::Receiver<Vec<Value>>,
    dropped: Arc<AtomicU64>,
    wake: Arc<Mutex<Wake>>,
    generation: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
}

impl Service {
    pub fn new(wake: Wake) -> Self {
        let (cfg, saved_key, saved_session) = load_config();
        let sign_url = if cfg.sign_url.trim().is_empty() {
            DEFAULT_SIGN_URL.to_owned()
        } else {
            cfg.sign_url.trim().to_owned()
        };
        let tt_target_idc = if cfg.tt_target_idc.trim().is_empty() {
            "useast5".to_owned()
        } else {
            cfg.tt_target_idc.trim().to_owned()
        };
        let status = if cfg.username.is_empty() {
            "Chưa kết nối · Nhập @username TikTok để bắt đầu".into()
        } else {
            format!("Sẵn sàng · Nhấn Kết nối để theo dõi @{}", cfg.username)
        };
        let snapshot = Snapshot {
            connected: false,
            connecting: false,
            username: cfg.username,
            room_id: String::new(),
            viewer_count: 0,
            status,
            error: None,
            has_api_key: saved_key.is_some(),
            has_session: saved_session.is_some(),
            tt_target_idc,
            sign_url,
            connector_version: "2.6.0".into(),
            recent_usernames: cfg.recent_usernames,
            counts: BTreeMap::new(),
            recent: VecDeque::new(),
        };
        let (events_tx, events_rx) = mpsc::sync_channel(512);
        let (gifts_tx, gifts_rx) = mpsc::channel();
        Self {
            state: Arc::new(Mutex::new(snapshot)),
            api_key: Arc::new(Mutex::new(saved_key)),
            session_id: Arc::new(Mutex::new(saved_session)),
            bridge: Arc::new(Mutex::new(None)),
            events_tx,
            events_rx,
            gifts_tx,
            gifts_rx,
            dropped: Arc::new(AtomicU64::new(0)),
            wake: Arc::new(Mutex::new(wake)),
            generation: Arc::new(AtomicU64::new(0)),
            shutdown: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().clone()
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    pub fn pump(&self) -> Vec<Event> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events_rx.try_recv() {
            let mut st = self.state.lock().unwrap();
            *st.counts.entry(ev.kind.clone()).or_default() += 1;
            st.recent.push_back(ev.clone());
            while st.recent.len() > 24 {
                st.recent.pop_front();
            }
            drop(st);
            out.push(ev);
        }
        out
    }

    pub fn drain_gifts(&self) -> Vec<Value> {
        let mut merged = Vec::new();
        while let Ok(mut batch) = self.gifts_rx.try_recv() {
            merged.append(&mut batch);
        }
        merged
    }

    pub fn request_gifts_refresh(&self) -> Result<(), String> {
        let my_gen = self.generation.load(Ordering::Relaxed);
        let room_id = self.state.lock().unwrap().room_id.clone();
        self.ensure_bridge_running(my_gen)?;
        let cmd = json!({
            "cmd": "fetch_gifts",
            "roomId": room_id,
        });
        let mut slot = self.bridge.lock().unwrap();
        match slot.as_mut() {
            Some(proc) => proc.send_json(&cmd),
            None => Err("Cầu nối TikTok chưa sẵn sàng.".into()),
        }
    }

    fn ensure_bridge_running(&self, my_gen: u64) -> Result<(), String> {
        let mut slot = self.bridge.lock().unwrap();
        let needs_spawn = match slot.as_mut() {
            Some(proc) => !matches!(proc.child.try_wait(), Ok(None)),
            None => true,
        };
        if !needs_spawn {
            return Ok(());
        }
        if let Some(mut old) = slot.take() {
            old.shutdown();
        }

        let bin = resolve_bridge_binary()?;
        let mut cmd = Command::new(&bin);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Không khởi chạy được cầu nối TikTok ({}): {e}", bin.display()))?;
        #[cfg(windows)]
        let job = JobGuard::attach(&child);
        let stdin = child
            .stdin
            .take()
            .ok_or("Không mở được kênh stdin cầu nối TikTok.")?;
        let stdout = child
            .stdout
            .take()
            .ok_or("Không mở được kênh stdout cầu nối TikTok.")?;

        *slot = Some(BridgeProcess {
            child,
            stdin,
            #[cfg(windows)]
            _job: job,
        });
        drop(slot);

        let state = self.state.clone();
        let events_tx = self.events_tx.clone();
        let gifts_tx = self.gifts_tx.clone();
        let dropped = self.dropped.clone();
        let wake = self.wake.clone();
        let generation = self.generation.clone();
        let shutdown = self.shutdown.clone();

        std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines() {
                if shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(raw) = line else {
                    break;
                };
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(msg) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                handle_bridge_message(
                    &msg,
                    &state,
                    &events_tx,
                    &gifts_tx,
                    &dropped,
                    &wake,
                    &generation,
                    my_gen,
                );
            }
            if !shutdown.load(Ordering::Relaxed) {
                let mut st = state.lock().unwrap();
                if st.connected || st.connecting {
                    st.connected = false;
                    st.connecting = false;
                    st.status = "Cầu nối TikTok LIVE đã dừng — nhấn Kết nối lại để tiếp tục.".into();
                    drop(st);
                    (wake.lock().unwrap())();
                }
            }
        });

        Ok(())
    }

    pub fn connect(&self, params: ConnectParams) -> Result<String, String> {
        let username = sanitize_username(&params.username)?;
        let resolved_key = {
            let mut guard = self.api_key.lock().unwrap();
            if params.clear_api_key {
                *guard = None;
            } else if let Some(k) = params.api_key.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                *guard = Some(k.to_owned());
            }
            guard.clone()
        };
        let resolved_session = {
            let mut guard = self.session_id.lock().unwrap();
            if params.clear_session {
                *guard = None;
            } else if let Some(s) = params
                .session_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                *guard = Some(s.to_owned());
            }
            guard.clone()
        };
        let resolved_sign_url = params
            .sign_url
            .as_deref()
            .map(str::trim)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let cur = self.state.lock().unwrap().sign_url.clone();
                if cur.is_empty() { DEFAULT_SIGN_URL.into() } else { cur }
            });
        let resolved_idc = params
            .tt_target_idc
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let cur = self.state.lock().unwrap().tt_target_idc.clone();
                if cur.is_empty() { "useast5".into() } else { cur }
            });

        let my_gen = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let recent_usernames = {
            let mut st = self.state.lock().unwrap();
            st.username = username.clone();
            st.connected = false;
            st.connecting = true;
            st.room_id.clear();
            st.viewer_count = 0;
            st.error = None;
            st.has_api_key = resolved_key.is_some();
            st.has_session = resolved_session.is_some();
            st.tt_target_idc = resolved_idc.clone();
            st.sign_url = resolved_sign_url.clone();
            st.status = format!("Đang kết nối tới phiên LIVE @{username}…");
            st.recent_usernames.retain(|u| !u.eq_ignore_ascii_case(&username));
            st.recent_usernames.insert(0, username.clone());
            st.recent_usernames.truncate(5);
            st.recent_usernames.clone()
        };
        save_config(
            &username,
            &recent_usernames,
            &resolved_sign_url,
            resolved_key.as_deref(),
            resolved_session.as_deref(),
            &resolved_idc,
        );
        (self.wake.lock().unwrap())();

        if let Err(err) = self.ensure_bridge_running(my_gen) {
            let mut st = self.state.lock().unwrap();
            st.connecting = false;
            st.error = Some(err.clone());
            st.status = err.clone();
            drop(st);
            (self.wake.lock().unwrap())();
            return Err(err);
        }

        let cmd = json!({
            "cmd": "connect",
            "username": username,
            "apiKey": resolved_key,
            "signUrl": resolved_sign_url,
            "sessionId": resolved_session,
            "ttTargetIdc": resolved_idc,
        });
        let send_res = {
            let mut slot = self.bridge.lock().unwrap();
            match slot.as_mut() {
                Some(proc) => proc.send_json(&cmd),
                None => Err("Cầu nối TikTok chưa sẵn sàng.".into()),
            }
        };
        if let Err(err) = send_res {
            let mut st = self.state.lock().unwrap();
            st.connecting = false;
            st.error = Some(err.clone());
            st.status = err.clone();
            drop(st);
            (self.wake.lock().unwrap())();
            return Err(err);
        }

        Ok(format!("Đang kết nối tới phiên LIVE @{username}…"))
    }

    pub fn disconnect(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(proc) = self.bridge.lock().unwrap().as_mut() {
            let _ = proc.send_json(&json!({"cmd": "disconnect"}));
        }
        {
            let mut st = self.state.lock().unwrap();
            st.connected = false;
            st.connecting = false;
            st.room_id.clear();
            st.viewer_count = 0;
            st.error = None;
            st.status = "Đã ngắt kết nối TikTok LIVE.".into();
        }
        (self.wake.lock().unwrap())();
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(mut proc) = self.bridge.lock().unwrap().take() {
            proc.shutdown();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_bridge_message(
    msg: &Value,
    state: &Mutex<Snapshot>,
    events_tx: &mpsc::SyncSender<Event>,
    gifts_tx: &mpsc::Sender<Vec<Value>>,
    dropped: &AtomicU64,
    wake: &Mutex<Wake>,
    generation: &AtomicU64,
    _spawn_gen: u64,
) {
    let _ = generation.load(Ordering::Relaxed);
    match msg["type"].as_str().unwrap_or("") {
        "ready" | "pong" => {
            if let Some(ver) = msg["connectorVersion"].as_str().filter(|s| !s.is_empty()) {
                state.lock().unwrap().connector_version = ver.to_owned();
                (wake.lock().unwrap())();
            }
        }
        "status" => {
            let st_kind = msg["state"].as_str().unwrap_or("");
            let message = msg["message"].as_str().unwrap_or("").to_owned();
            let room_id = msg["roomId"].as_str().unwrap_or("").to_owned();
            let err_opt = msg["error"].as_str().map(str::to_owned);
            {
                let mut st = state.lock().unwrap();
                match st_kind {
                    "connected" => {
                        st.connected = true;
                        st.connecting = false;
                        if !room_id.is_empty() {
                            st.room_id = room_id;
                        }
                        st.error = None;
                        if !message.is_empty() {
                            st.status = message;
                        }
                    }
                    "connecting" => {
                        st.connected = false;
                        st.connecting = true;
                        if !message.is_empty() {
                            st.status = message;
                        }
                    }
                    "disconnected" | "stream_end" => {
                        st.connected = false;
                        st.connecting = false;
                        st.room_id.clear();
                        st.viewer_count = 0;
                        st.error = None;
                        if !message.is_empty() {
                            st.status = message;
                        }
                    }
                    "error" => {
                        st.connected = false;
                        st.connecting = false;
                        st.error = err_opt.or_else(|| (!message.is_empty()).then(|| message.clone()));
                        if !message.is_empty() {
                            st.status = message;
                        }
                    }
                    _ => {}
                }
            }
            (wake.lock().unwrap())();
        }
        "viewers" => {
            if let Some(count) = msg["count"].as_u64() {
                state.lock().unwrap().viewer_count = count;
                (wake.lock().unwrap())();
            }
        }
        "gift" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.gift", msg["data"].clone());
            }
        }
        "like" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.like", msg["data"].clone());
            }
        }
        "chat" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.chat", msg["data"].clone());
            }
        }
        "follow" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.follow", msg["data"].clone());
            }
        }
        "share" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.share", msg["data"].clone());
            }
        }
        "member" => {
            if msg["data"].is_object() {
                push_event(events_tx, dropped, wake, "tiktok.member", msg["data"].clone());
            }
        }
        "gifts_catalog" => {
            if let Some(items) = msg["items"].as_array()
                && !items.is_empty()
            {
                let _ = gifts_tx.send(items.clone());
                (wake.lock().unwrap())();
            }
        }
        _ => {}
    }
}

fn push_event(
    tx: &mpsc::SyncSender<Event>,
    dropped: &AtomicU64,
    wake: &Mutex<Wake>,
    kind: &str,
    data: Value,
) {
    let ev = Event {
        kind: kind.to_owned(),
        payload: json!({
            "event": kind,
            "data": data,
        }),
    };
    if tx.try_send(ev).is_err() {
        dropped.fetch_add(1, Ordering::Relaxed);
    }
    (wake.lock().unwrap())();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_tiktok_usernames_and_urls() {
        assert_eq!(sanitize_username("@phuong_live").unwrap(), "phuong_live");
        assert_eq!(sanitize_username("  @user.name_12  ").unwrap(), "user.name_12");
        assert_eq!(
            sanitize_username("https://www.tiktok.com/@streamer99/live?lang=vi").unwrap(),
            "streamer99"
        );
        assert!(sanitize_username("").is_err());
        assert!(sanitize_username("   @@@  ").is_err());
        assert!(sanitize_username("bad name!").is_err());
    }

    #[test]
    fn parses_sidecar_jsonl_gift_like_viewers_and_status_messages() {
        let state = Mutex::new(Snapshot::default());
        let (tx, rx) = mpsc::sync_channel(16);
        let (gtx, grx) = mpsc::channel();
        let dropped = AtomicU64::new(0);
        let wake: Mutex<Wake> = Mutex::new(Arc::new(|| {}));
        let generation = AtomicU64::new(1);

        handle_bridge_message(
            &json!({"type": "ready", "connectorVersion": "2.6.0"}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );
        handle_bridge_message(
            &json!({"type": "status", "state": "connected", "roomId": "7725268354", "message": "Đang theo dõi LIVE @demo"}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );
        handle_bridge_message(
            &json!({"type": "viewers", "count": 420}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );
        handle_bridge_message(
            &json!({"type": "gift", "data": {"userId": "u1", "giftId": "5655", "repeatCount": 3, "diamondCount": 1}}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );
        handle_bridge_message(
            &json!({"type": "like", "data": {"likeCount": 15, "totalLikeCount": 900}}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );
        handle_bridge_message(
            &json!({"type": "gifts_catalog", "items": [{"id": "5655", "name": "Rose", "coins": 1, "src": "https://cdn/r.png"}]}),
            &state, &tx, &gtx, &dropped, &wake, &generation, 1,
        );

        let snap = state.lock().unwrap().clone();
        assert_eq!(snap.connector_version, "2.6.0");
        assert!(snap.connected);
        assert_eq!(snap.room_id, "7725268354");
        assert_eq!(snap.viewer_count, 420);

        let ev1 = rx.try_recv().unwrap();
        assert_eq!(ev1.kind, "tiktok.gift");
        assert_eq!(ev1.payload["data"]["giftId"], "5655");
        let ev2 = rx.try_recv().unwrap();
        assert_eq!(ev2.kind, "tiktok.like");
        assert_eq!(ev2.payload["data"]["likeCount"], 15);
        assert_eq!(grx.try_recv().unwrap().len(), 1);
    }

    #[test]
    #[ignore = "live network check against an active TikTok LIVE stream via zerodytrash SEA sidecar"]
    fn live_connect_via_zerodytrash_sea_sidecar() {
        let user = std::env::var("FGS_TEST_TIKTOK_USER").unwrap_or_else(|_| "charming.fox13".into());
        let svc = Service::new(Arc::new(|| {}));
        svc.connect(ConnectParams {
            username: user,
            ..Default::default()
        })
        .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(18);
        let mut connected = false;
        let mut received = 0usize;
        while std::time::Instant::now() < deadline {
            received += svc.pump().len();
            let snap = svc.snapshot();
            if snap.connected {
                connected = true;
                if received > 0 || snap.viewer_count > 0 {
                    println!(
                        "ZERODYTRASH SEA CONNECTED LIVE! user=@{} room_id={} viewers={} events={} engine=v{}",
                        snap.username, snap.room_id, snap.viewer_count, received, snap.connector_version
                    );
                    break;
                }
            } else if let Some(err) = &snap.error {
                panic!("Bridge connect error: {err}");
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        let snap = svc.snapshot();
        svc.disconnect();
        assert!(connected, "Did not connect in 18s; status={}, err={:?}", snap.status, snap.error);
        println!(
            "FINAL ZERODYTRASH SEA OK: room_id={} viewers={} events={}",
            snap.room_id, snap.viewer_count, received
        );
    }
}
