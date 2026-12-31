//! Internal realtime TikTok LIVE tracking service built directly into the standalone app.
//! Replaces LPS Launcher IPC pipe completely: enter `@username`, connect directly via
//! `tiktok-live-connector-rust`, and stream gifts/likes straight into `crate::live::Engine`.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    time::Duration,
};
use tiktok_live_connector_rust::{
    CancellationToken, ConnectionOptions, EulerProvider, Event as TtEvent, TikTokLiveClient,
    WebcastEvent,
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
    pub sign_url: String,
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
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("FestivalGiftStudio")
        .join("tiktok.json")
}

fn load_config() -> (SavedConfig, Option<String>) {
    let path = config_path();
    let cfg: SavedConfig = fs::read(&path)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let api_key = if !cfg.api_key_dpapi_b64.is_empty() {
        STANDARD
            .decode(&cfg.api_key_dpapi_b64)
            .ok()
            .and_then(|cipher| crate::vault::dpapi_unprotect(&cipher).ok())
            .and_then(|plain| String::from_utf8(plain).ok())
            .filter(|s| !s.trim().is_empty())
    } else {
        None
    };
    (cfg, api_key)
}

fn save_config(username: &str, recent: &[String], sign_url: &str, api_key: Option<&str>) {
    let api_key_dpapi_b64 = api_key
        .filter(|s| !s.trim().is_empty())
        .and_then(|s| crate::vault::dpapi_protect(s.trim().as_bytes()).ok())
        .map(|bytes| STANDARD.encode(bytes))
        .unwrap_or_default();
    let cfg = SavedConfig {
        username: username.to_owned(),
        recent_usernames: recent.to_vec(),
        sign_url: sign_url.to_owned(),
        api_key_dpapi_b64,
    };
    let path = config_path();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(&cfg) {
        let _ = fs::write(path, bytes);
    }
}

fn extract_available_gifts(raw: &Value) -> Vec<Value> {
    let list = raw
        .as_array()
        .or_else(|| raw.get("gifts").and_then(Value::as_array))
        .or_else(|| raw.pointer("/data/gifts").and_then(Value::as_array));
    let Some(items) = list else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let id = item
                .get("id")
                .and_then(|v| v.as_u64().map(|n| n.to_string()).or_else(|| v.as_str().map(str::to_owned)))?;
            let name = item["name"].as_str().filter(|s| !s.is_empty())?.to_owned();
            let coins = item["diamond_count"]
                .as_u64()
                .or_else(|| item["diamondCount"].as_u64())
                .unwrap_or(1);
            let src = item
                .pointer("/image/url_list/0")
                .or_else(|| item.pointer("/image/urlList/0"))
                .or_else(|| item.get("giftPictureUrl"))
                .and_then(Value::as_str)
                .filter(|s| s.starts_with("https://"))
                .unwrap_or("");
            if src.is_empty() {
                return None;
            }
            Some(json!({
                "id": id,
                "name": name,
                "vi": name,
                "coins": coins,
                "src": src,
            }))
        })
        .collect()
}

pub struct Service {
    state: Arc<Mutex<Snapshot>>,
    api_key: Arc<Mutex<Option<String>>>,
    events_tx: mpsc::SyncSender<Event>,
    events_rx: mpsc::Receiver<Event>,
    gifts_tx: mpsc::Sender<Vec<Value>>,
    gifts_rx: mpsc::Receiver<Vec<Value>>,
    dropped: Arc<AtomicU64>,
    wake: Arc<Mutex<Wake>>,
    cancel: Arc<Mutex<Option<CancellationToken>>>,
    generation: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
}

impl Service {
    pub fn new(wake: Wake) -> Self {
        let (cfg, saved_key) = load_config();
        let sign_url = if cfg.sign_url.trim().is_empty() {
            DEFAULT_SIGN_URL.to_owned()
        } else {
            cfg.sign_url.trim().to_owned()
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
            sign_url,
            recent_usernames: cfg.recent_usernames,
            counts: BTreeMap::new(),
            recent: VecDeque::new(),
        };
        let (events_tx, events_rx) = mpsc::sync_channel(512);
        let (gifts_tx, gifts_rx) = mpsc::channel();
        Self {
            state: Arc::new(Mutex::new(snapshot)),
            api_key: Arc::new(Mutex::new(saved_key)),
            events_tx,
            events_rx,
            gifts_tx,
            gifts_rx,
            dropped: Arc::new(AtomicU64::new(0)),
            wake: Arc::new(Mutex::new(wake)),
            cancel: Arc::new(Mutex::new(None)),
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

    /// Starts realtime tracking for `@username`. Cancels any previous session cleanly.
    pub fn connect(
        &self,
        raw_username: &str,
        new_api_key: Option<&str>,
        clear_api_key: bool,
        new_sign_url: Option<&str>,
    ) -> Result<String, String> {
        let username = sanitize_username(raw_username)?;
        let resolved_key = {
            let mut guard = self.api_key.lock().unwrap();
            if clear_api_key {
                *guard = None;
            } else if let Some(k) = new_api_key.map(str::trim).filter(|s| !s.is_empty()) {
                *guard = Some(k.to_owned());
            }
            guard.clone()
        };
        let resolved_sign_url = new_sign_url
            .map(str::trim)
            .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let cur = self.state.lock().unwrap().sign_url.clone();
                if cur.is_empty() { DEFAULT_SIGN_URL.into() } else { cur }
            });

        // Cancel existing session
        if let Some(prev) = self.cancel.lock().unwrap().take() {
            prev.cancel();
        }
        let token = CancellationToken::new();
        *self.cancel.lock().unwrap() = Some(token.clone());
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
            st.sign_url = resolved_sign_url.clone();
            st.status = format!("Đang kết nối tới phiên LIVE @{username}…");
            st.recent_usernames.retain(|u| !u.eq_ignore_ascii_case(&username));
            st.recent_usernames.insert(0, username.clone());
            st.recent_usernames.truncate(5);
            st.recent_usernames.clone()
        };
        save_config(&username, &recent_usernames, &resolved_sign_url, resolved_key.as_deref());
        (self.wake.lock().unwrap())();

        let state = self.state.clone();
        let events_tx = self.events_tx.clone();
        let gifts_tx = self.gifts_tx.clone();
        let dropped = self.dropped.clone();
        let wake = self.wake.clone();
        let generation = self.generation.clone();
        let shutdown = self.shutdown.clone();
        let user_bg = username.clone();

        std::thread::spawn(move || {
            let mut backoff_secs = 5u64;
            while !token.is_cancelled()
                && !shutdown.load(Ordering::Relaxed)
                && generation.load(Ordering::SeqCst) == my_gen
            {
                let mut euler = EulerProvider::new(resolved_key.clone());
                euler.base_url = resolved_sign_url.clone();
                let mut options = ConnectionOptions::default();
                options.legacy = true;
                options.enable_extended_gift_info = true;
                options.fetch_room_info_on_connect = true;
                options.process_initial_data = false;
                options.provider = Some(Arc::new(euler));

                let mut client = match TikTokLiveClient::with_options(&user_bg, options) {
                    Ok(c) => c,
                    Err(err) => {
                        set_error(&state, &wake, my_gen, &generation, format!("Cấu hình TikTok lỗi: {err}"));
                        break;
                    }
                };
                let mut receiver = client.subscribe();

                {
                    let mut st = state.lock().unwrap();
                    if generation.load(Ordering::SeqCst) == my_gen {
                        st.connecting = true;
                        st.connected = false;
                        st.status = format!("Đang kết nối phiên LIVE @{user_bg}…");
                    }
                }
                (wake.lock().unwrap())();

                match client.connect_with_cancellation(None, &token) {
                    Ok(conn_state) => {
                        backoff_secs = 5;
                        if let Some(raw_gifts) = &conn_state.available_gifts {
                            let parsed = extract_available_gifts(raw_gifts);
                            if !parsed.is_empty() {
                                let _ = gifts_tx.send(parsed);
                            }
                        }
                        {
                            let mut st = state.lock().unwrap();
                            if generation.load(Ordering::SeqCst) == my_gen {
                                st.connected = true;
                                st.connecting = false;
                                st.room_id = conn_state.room_id.clone();
                                st.error = None;
                                st.status = format!("Đang theo dõi LIVE @{user_bg}");
                            }
                        }
                        (wake.lock().unwrap())();

                        let mut stream_ended = false;
                        while !token.is_cancelled()
                            && !shutdown.load(Ordering::Relaxed)
                            && generation.load(Ordering::SeqCst) == my_gen
                        {
                            match receiver.recv_timeout(Duration::from_millis(400)) {
                                Ok(Some(ev)) => match ev {
                                    TtEvent::Webcast { event, data } => match event {
                                        WebcastEvent::Gift => {
                                            push_event(
                                                &events_tx,
                                                &dropped,
                                                &wake,
                                                "tiktok.gift",
                                                data,
                                            );
                                        }
                                        WebcastEvent::Like => {
                                            push_event(
                                                &events_tx,
                                                &dropped,
                                                &wake,
                                                "tiktok.like",
                                                data,
                                            );
                                        }
                                        WebcastEvent::RoomUser => {
                                            let viewers = data["viewerCount"]
                                                .as_u64()
                                                .or_else(|| data["viewer_count"].as_u64())
                                                .or_else(|| data["total"].as_u64());
                                            if let Some(v) = viewers {
                                                let mut st = state.lock().unwrap();
                                                if generation.load(Ordering::SeqCst) == my_gen {
                                                    st.viewer_count = v;
                                                }
                                                drop(st);
                                                (wake.lock().unwrap())();
                                            }
                                        }
                                        WebcastEvent::StreamEnd => {
                                            stream_ended = true;
                                            let mut st = state.lock().unwrap();
                                            if generation.load(Ordering::SeqCst) == my_gen {
                                                st.connected = false;
                                                st.connecting = false;
                                                st.status = format!("Phiên LIVE @{user_bg} đã kết thúc.");
                                            }
                                            drop(st);
                                            (wake.lock().unwrap())();
                                            break;
                                        }
                                        _ => {}
                                    },
                                    TtEvent::Disconnected { reason, .. } => {
                                        let mut st = state.lock().unwrap();
                                        if generation.load(Ordering::SeqCst) == my_gen {
                                            st.connected = false;
                                            st.connecting = false;
                                            st.status = if reason.is_empty() {
                                                "Đã mất kết nối WebSocket TikTok.".into()
                                            } else {
                                                format!("Ngắt kết nối: {reason}")
                                            };
                                        }
                                        drop(st);
                                        (wake.lock().unwrap())();
                                        break;
                                    }
                                    TtEvent::Error { info, error } => {
                                        let mut st = state.lock().unwrap();
                                        if generation.load(Ordering::SeqCst) == my_gen {
                                            st.error = Some(format!("{info}: {error}"));
                                        }
                                    }
                                    _ => {}
                                },
                                Ok(None) => break,
                                Err(tiktok_live_connector_rust::Error::EventReceiveTimeout) => continue,
                                Err(tiktok_live_connector_rust::Error::EventLagged { missed }) => {
                                    dropped.fetch_add(missed, Ordering::Relaxed);
                                    continue;
                                }
                                Err(_) => break,
                            }
                        }

                        let _ = client.disconnect();
                        if stream_ended || token.is_cancelled() || shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                    }
                    Err(err) => {
                        if token.is_cancelled() || shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                        let msg = friendly_tiktok_error(&err.to_string(), &user_bg);
                        let is_offline_or_auth = msg.contains("chưa phát LIVE")
                            || msg.contains("API Key")
                            || msg.contains("giới hạn");
                        set_error(&state, &wake, my_gen, &generation, msg);
                        if is_offline_or_auth && backoff_secs >= 20 {
                            // Keep retrying slowly so when streamer starts LIVE it connects automatically
                            backoff_secs = 20;
                        }
                    }
                }

                // Interruptible exponential backoff before auto-reconnect
                if token.is_cancelled()
                    || shutdown.load(Ordering::Relaxed)
                    || generation.load(Ordering::SeqCst) != my_gen
                {
                    break;
                }
                {
                    let mut st = state.lock().unwrap();
                    if generation.load(Ordering::SeqCst) == my_gen {
                        st.connected = false;
                        st.connecting = true;
                        st.status = format!("Tự kết nối lại @{user_bg} sau {backoff_secs}s…");
                    }
                }
                (wake.lock().unwrap())();

                for _ in 0..(backoff_secs * 5) {
                    if token.is_cancelled()
                        || shutdown.load(Ordering::Relaxed)
                        || generation.load(Ordering::SeqCst) != my_gen
                    {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
                backoff_secs = (backoff_secs * 2).min(30);
            }
        });

        Ok(format!("Đang kết nối tới phiên LIVE @{username}…"))
    }

    pub fn disconnect(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(prev) = self.cancel.lock().unwrap().take() {
            prev.cancel();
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
        if let Some(prev) = self.cancel.lock().unwrap().take() {
            prev.cancel();
        }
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

fn set_error(
    state: &Mutex<Snapshot>,
    wake: &Mutex<Wake>,
    my_gen: u64,
    generation: &AtomicU64,
    msg: String,
) {
    {
        let mut st = state.lock().unwrap();
        if generation.load(Ordering::SeqCst) == my_gen {
            st.connected = false;
            st.connecting = false;
            st.error = Some(msg.clone());
            st.status = msg;
        }
    }
    (wake.lock().unwrap())();
}

fn friendly_tiktok_error(raw: &str, username: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("offline") || lower.contains("not live") || lower.contains("room_id") {
        format!("Kênh @{username} hiện chưa phát LIVE hoặc không tìm thấy phòng.")
    } else if lower.contains("429") || lower.contains("rate") {
        "Máy chủ ký TikTok đang bị giới hạn tần suất (429). Hãy nhập EulerStream API Key miễn phí ở mục Cài đặt nâng cao.".into()
    } else if lower.contains("401") || lower.contains("403") || lower.contains("api key") {
        "API Key EulerStream không hợp lệ hoặc hết hạn. Hãy kiểm tra lại.".into()
    } else {
        format!("Không kết nối được TikTok LIVE (@{username}): {raw}")
    }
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
    fn extracts_normalized_available_gifts() {
        let raw = json!({
            "gifts": [
                {
                    "id": 5655,
                    "name": "Rose",
                    "diamond_count": 1,
                    "image": { "url_list": ["https://p16.tiktokcdn.com/rose.png"] }
                },
                {
                    "id": 9999,
                    "name": "InvalidNoHttps",
                    "diamond_count": 5,
                    "image": { "url_list": ["http://insecure/x.png"] }
                }
            ]
        });
        let gifts = extract_available_gifts(&raw);
        assert_eq!(gifts.len(), 1);
        assert_eq!(gifts[0]["id"], "5655");
        assert_eq!(gifts[0]["name"], "Rose");
        assert_eq!(gifts[0]["coins"], 1);
    }
}
