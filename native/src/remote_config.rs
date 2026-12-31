//! GitHub Raw single-season feature flag controller & encrypted `.fgspack` vault synchronizer.
//! Strictly enforces 1 active season at a time (Noel OR Tet — NEVER parallel).
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use crate::vault;

pub const DEFAULT_FLAGS_URL: &str =
    "https://raw.githubusercontent.com/PhuongOS/new-year-tree-manager/refs/heads/main/config/flags.json";
const REFRESH_INTERVAL_SECS: u64 = 15 * 60;

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SeasonFlags {
    #[serde(default)]
    pub noel: bool,
    #[serde(default)]
    pub tet: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaintenanceConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssetDescriptor {
    pub url: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub sha256: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AssetsManifest {
    #[serde(default = "default_asset_version")]
    pub version: String,
    #[serde(default)]
    pub shared: AssetDescriptor,
    #[serde(default)]
    pub noel: AssetDescriptor,
    #[serde(default)]
    pub tet: AssetDescriptor,
}

fn default_asset_version() -> String {
    "1.0.0".into()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LicenseRemoteConfig {
    #[serde(default)]
    pub activate_url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteFlags {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub seasons: SeasonFlags,
    #[serde(default)]
    pub active_season: Option<String>,
    #[serde(default)]
    pub maintenance: MaintenanceConfig,
    #[serde(default)]
    pub assets: AssetsManifest,
    #[serde(default)]
    pub license: LicenseRemoteConfig,
}

fn default_schema_version() -> u32 {
    1
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeasonDecision {
    Active(&'static str),
    Maintenance(String),
    Disabled(String),
}

/// Strictly resolves ONE active season. Never allows Noel and Tet in parallel.
pub fn resolve_exclusive_season(flags: &RemoteFlags) -> SeasonDecision {
    if flags.maintenance.enabled {
        let msg = if flags.maintenance.message.trim().is_empty() {
            "Hệ thống đang bảo trì. Vui lòng thử lại sau.".to_owned()
        } else {
            flags.maintenance.message.trim().to_owned()
        };
        return SeasonDecision::Maintenance(msg);
    }
    match (flags.seasons.noel, flags.seasons.tet) {
        (true, false) => SeasonDecision::Active("noel"),
        (false, true) => SeasonDecision::Active("tet"),
        (true, true) => {
            // Exclusive fallback: honor `activeSeason` if valid, otherwise default to `tet`.
            match flags.active_season.as_deref() {
                Some("noel") => SeasonDecision::Active("noel"),
                _ => SeasonDecision::Active("tet"),
            }
        }
        (false, false) => SeasonDecision::Disabled(
            "Hiện chưa có chủ đề lễ hội nào được bật trên máy chủ cấu hình.".into(),
        ),
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncSnapshot {
    pub phase: String, // checking | downloading | verifying | ready | maintenance | error
    pub active_season: Option<String>,
    pub asset_version: String,
    pub percent: u8,
    pub downloaded: u64,
    pub total: u64,
    pub message: String,
    pub source: String, // github | cache | local
    pub license_activate_url: String,
}

impl Default for SyncSnapshot {
    fn default() -> Self {
        Self {
            phase: "checking".into(),
            active_season: None,
            asset_version: String::new(),
            percent: 0,
            downloaded: 0,
            total: 0,
            message: "Đang kiểm tra chủ đề…".into(),
            source: "github".into(),
            license_activate_url: String::new(),
        }
    }
}

pub enum SyncEvent {
    Ready {
        season_id: String,
        shared_path: PathBuf,
        season_path: PathBuf,
        asset_version: String,
    },
    Blocked {
        #[allow(dead_code)]
        phase: String,
        message: String,
    },
}

enum Command {
    Refresh,
}

pub struct Service {
    snapshot: Arc<Mutex<SyncSnapshot>>,
    events: mpsc::Receiver<SyncEvent>,
    commands: mpsc::Sender<Command>,
    stop: Arc<AtomicBool>,
}

fn cache_dir() -> PathBuf {
    vault::app_data_root().join("cache")
}

fn flags_url() -> String {
    std::env::var("FGS_FLAGS_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_FLAGS_URL.into())
}

fn local_vault_seed_dir() -> Option<PathBuf> {
    std::env::var_os("FGS_LOCAL_VAULT_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

impl Service {
    pub fn start(wake: Wake) -> Self {
        let snapshot = Arc::new(Mutex::new(SyncSnapshot::default()));
        let (tx, rx) = mpsc::channel();
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));

        let snap_bg = snapshot.clone();
        let stop_bg = stop.clone();
        std::thread::spawn(move || {
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(60))
                .connect_timeout(Duration::from_secs(12))
                .user_agent(format!("FestivalGiftStudio/{}", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_else(|_| reqwest::blocking::Client::new());

            let mut last_loaded_sig = String::new();
            loop {
                if stop_bg.load(Ordering::Relaxed) {
                    break;
                }
                sync_once(&client, &snap_bg, &tx, &wake, &mut last_loaded_sig);
                match cmd_rx.recv_timeout(Duration::from_secs(REFRESH_INTERVAL_SECS)) {
                    Ok(Command::Refresh) => continue,
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self {
            snapshot,
            events: rx,
            commands: cmd_tx,
            stop,
        }
    }

    pub fn snapshot(&self) -> SyncSnapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn snapshot_json(&self) -> Value {
        serde_json::to_value(self.snapshot()).unwrap_or_else(|_| json!({}))
    }

    pub fn refresh(&self) {
        let _ = self.commands.send(Command::Refresh);
    }

    pub fn drain_events(&self) -> Vec<SyncEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events.try_recv() {
            out.push(ev);
        }
        out
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.commands.send(Command::Refresh);
    }
}

fn update_snap(snap: &Mutex<SyncSnapshot>, wake: &Wake, f: impl FnOnce(&mut SyncSnapshot)) {
    {
        let mut g = snap.lock().unwrap();
        f(&mut g);
    }
    wake();
}

fn fetch_flags(client: &reqwest::blocking::Client) -> Result<(RemoteFlags, String), String> {
    let url = flags_url();
    let cache = cache_dir();
    let cache_path = cache.join("flags.json");
    let etag_path = cache.join("flags.etag");

    // Local file support for offline tests (`FGS_FLAGS_URL=file:///...` or plain path)
    if let Some(local_path) = url
        .strip_prefix("file:///")
        .or_else(|| url.strip_prefix("file://"))
        .map(PathBuf::from)
        .or_else(|| {
            let p = PathBuf::from(&url);
            p.is_file().then_some(p)
        })
    {
        let bytes = fs::read(&local_path)
            .map_err(|e| format!("Không đọc được tệp cấu hình cục bộ {}: {e}", local_path.display()))?;
        let parsed: RemoteFlags = serde_json::from_slice(&bytes)
            .map_err(|e| format!("JSON flags cục bộ lỗi: {e}"))?;
        return Ok((parsed, "local".into()));
    }

    let mut req = client.get(&url);
    if let Ok(etag) = fs::read_to_string(&etag_path) {
        let trimmed = etag.trim();
        if !trimmed.is_empty() && cache_path.is_file() {
            req = req.header("If-None-Match", trimmed);
        }
    }

    match req.send() {
        Ok(resp) => {
            if resp.status().as_u16() == 304 && cache_path.is_file() {
                let bytes = fs::read(&cache_path).map_err(|e| e.to_string())?;
                let parsed: RemoteFlags =
                    serde_json::from_slice(&bytes).map_err(|e| format!("Cache flags lỗi: {e}"))?;
                return Ok((parsed, "github".into()));
            }
            if !resp.status().is_success() {
                let code = resp.status();
                return fallback_cache(&cache_path, &format!("Máy chủ trả về HTTP {code}"));
            }
            let etag = resp
                .headers()
                .get("etag")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let bytes = resp.bytes().map_err(|e| e.to_string())?;
            let parsed: RemoteFlags = serde_json::from_slice(&bytes)
                .map_err(|e| format!("JSON flags.json không hợp lệ: {e}"))?;
            let _ = fs::create_dir_all(&cache);
            let _ = fs::write(&cache_path, &bytes);
            if let Some(tag) = etag {
                let _ = fs::write(&etag_path, tag);
            }
            Ok((parsed, "github".into()))
        }
        Err(err) => fallback_cache(&cache_path, &format!("Không kết nối được máy chủ: {err}")),
    }
}

fn fallback_cache(cache_path: &Path, reason: &str) -> Result<(RemoteFlags, String), String> {
    if let Ok(bytes) = fs::read(cache_path)
        && let Ok(parsed) = serde_json::from_slice::<RemoteFlags>(&bytes)
    {
        return Ok((parsed, "cache".into()));
    }
    Err(reason.to_owned())
}

fn atomic_replace(from: &Path, to: &Path) -> Result<(), String> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let src: Vec<u16> = from.as_os_str().encode_wide().chain(Some(0)).collect();
        let dst: Vec<u16> = to.as_os_str().encode_wide().chain(Some(0)).collect();
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileExW(
                src.as_ptr(),
                dst.as_ptr(),
                windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING
                    | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            return Err(format!("Không thay thế được {}: {}", to.display(), std::io::Error::last_os_error()));
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to).map_err(|e| e.to_string())
    }
}

fn ensure_pack(
    client: &reqwest::blocking::Client,
    pack_id: &str,
    version: &str,
    desc: &AssetDescriptor,
    vault_root: &Path,
    snap: &Mutex<SyncSnapshot>,
    wake: &Wake,
    label: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(vault_root).map_err(|e| e.to_string())?;
    let dest = vault_root.join(format!("{pack_id}.fgspack"));

    // 1. Reuse existing valid local encrypted pack if SHA-256 already matches!
    if dest.is_file() {
        if desc.sha256.is_empty() {
            if vault::PackFile::open(dest.clone()).is_ok() {
                return Ok(dest);
            }
        } else if let Ok(actual) = vault::sha256_file(&dest)
            && actual.eq_ignore_ascii_case(&desc.sha256)
            && vault::PackFile::open(dest.clone()).is_ok()
        {
            return Ok(dest);
        }
    }

    // 2. Check optional local seed directory (`FGS_LOCAL_VAULT_DIR`) for fast offline testing
    if let Some(seed_dir) = local_vault_seed_dir() {
        let candidates = [
            seed_dir.join(format!("{pack_id}-v{version}.fgspack")),
            seed_dir.join(format!("{pack_id}.fgspack")),
        ];
        if let Some(src) = candidates.into_iter().find(|p| p.is_file()) {
            let part = vault_root.join(format!("{pack_id}.fgspack.part"));
            fs::copy(&src, &part).map_err(|e| e.to_string())?;
            if !desc.sha256.is_empty() {
                let actual = vault::sha256_file(&part)?;
                if !actual.eq_ignore_ascii_case(&desc.sha256) {
                    let _ = fs::remove_file(&part);
                    return Err(format!("Checksum gói cục bộ {pack_id} không khớp."));
                }
            }
            vault::PackFile::open(part.clone())?;
            atomic_replace(&part, &dest)?;
            return Ok(dest);
        }
    }

    if desc.url.trim().is_empty() {
        return Err(format!("Thiếu đường dẫn tải gói tài nguyên '{pack_id}'."));
    }

    // 3. Support `file://` URL directly
    if let Some(local_src) = desc
        .url
        .strip_prefix("file:///")
        .or_else(|| desc.url.strip_prefix("file://"))
    {
        let part = vault_root.join(format!("{pack_id}.fgspack.part"));
        fs::copy(local_src, &part)
            .map_err(|e| format!("Không sao chép được {local_src}: {e}"))?;
        if !desc.sha256.is_empty() {
            let actual = vault::sha256_file(&part)?;
            if !actual.eq_ignore_ascii_case(&desc.sha256) {
                let _ = fs::remove_file(&part);
                return Err(format!("SHA-256 gói {pack_id} không khớp."));
            }
        }
        vault::PackFile::open(part.clone())?;
        atomic_replace(&part, &dest)?;
        return Ok(dest);
    }

    // 4. Stream download from GitHub Releases to `.part` with live % progress
    update_snap(snap, wake, |s| {
        s.phase = "downloading".into();
        s.percent = 0;
        s.downloaded = 0;
        s.total = desc.size;
        s.message = format!("Đang tải tài nguyên {label}…");
    });

    let mut resp = client
        .get(&desc.url)
        .send()
        .map_err(|e| format!("Lỗi tải {label}: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Không tải được {label} (HTTP {}).", resp.status()));
    }
    let total = resp.content_length().unwrap_or(desc.size);
    let part = vault_root.join(format!("{pack_id}.fgspack.part"));
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 64 * 1024];
    let mut downloaded = 0u64;
    let mut last_pct = 0u8;
    loop {
        let n = resp.read(&mut buf).map_err(|e| format!("Đứt kết nối khi tải {label}: {e}"))?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        let pct = if total > 0 {
            ((downloaded.saturating_mul(100)) / total).min(100) as u8
        } else {
            0
        };
        if pct != last_pct {
            last_pct = pct;
            update_snap(snap, wake, |s| {
                s.phase = "downloading".into();
                s.percent = pct;
                s.downloaded = downloaded;
                s.total = total;
                s.message = format!(
                    "Đang tải tài nguyên {label} ({pct}% · {:.1}/{:.1} MB)…",
                    downloaded as f64 / 1_048_576.0,
                    total.max(1) as f64 / 1_048_576.0
                );
            });
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    update_snap(snap, wake, |s| {
        s.phase = "verifying".into();
        s.percent = 100;
        s.message = format!("Đang kiểm tra tài nguyên {label}…");
    });

    if !desc.sha256.is_empty() {
        let actual = vault::sha256_file(&part)?;
        if !actual.eq_ignore_ascii_case(&desc.sha256) {
            let _ = fs::remove_file(&part);
            return Err(format!("Checksum SHA-256 của {label} không khớp!"));
        }
    }
    if let Err(err) = vault::PackFile::open(part.clone()) {
        let _ = fs::remove_file(&part);
        return Err(format!("Gói {label} không hợp lệ: {err}"));
    }
    atomic_replace(&part, &dest)?;
    Ok(dest)
}

fn sync_once(
    client: &reqwest::blocking::Client,
    snap: &Mutex<SyncSnapshot>,
    tx: &mpsc::Sender<SyncEvent>,
    wake: &Wake,
    last_loaded_sig: &mut String,
) {
    update_snap(snap, wake, |s| {
        if s.phase != "ready" {
            s.phase = "checking".into();
            s.message = "Đang kiểm tra chủ đề…".into();
        }
    });

    let (flags, source) = match fetch_flags(client) {
        Ok(res) => res,
        Err(err) => {
            // If a season was already loaded, keep running smoothly offline!
            if !last_loaded_sig.is_empty() {
                return;
            }
            let msg = format!("Không thể tải cấu hình mùa: {err}");
            update_snap(snap, wake, |s| {
                s.phase = "error".into();
                s.message = msg.clone();
            });
            let _ = tx.send(SyncEvent::Blocked {
                phase: "error".into(),
                message: msg,
            });
            wake();
            return;
        }
    };

    if !flags.license.activate_url.trim().is_empty() {
        let lic_url = flags.license.activate_url.trim().to_owned();
        update_snap(snap, wake, |s| {
            s.license_activate_url = lic_url;
        });
    }

    let active_season = match resolve_exclusive_season(&flags) {
        SeasonDecision::Active(sid) => sid,
        SeasonDecision::Maintenance(msg) => {
            last_loaded_sig.clear();
            update_snap(snap, wake, |s| {
                s.phase = "maintenance".into();
                s.active_season = None;
                s.source = source.clone();
                s.message = msg.clone();
            });
            let _ = tx.send(SyncEvent::Blocked {
                phase: "maintenance".into(),
                message: msg,
            });
            wake();
            return;
        }
        SeasonDecision::Disabled(msg) => {
            last_loaded_sig.clear();
            update_snap(snap, wake, |s| {
                s.phase = "maintenance".into();
                s.active_season = None;
                s.source = source.clone();
                s.message = msg.clone();
            });
            let _ = tx.send(SyncEvent::Blocked {
                phase: "maintenance".into(),
                message: msg,
            });
            wake();
            return;
        }
    };

    let season_desc = match active_season {
        "tet" => &flags.assets.tet,
        _ => &flags.assets.noel,
    };
    let sig = format!(
        "{active_season}|{}|{}|{}",
        flags.assets.version, flags.assets.shared.sha256, season_desc.sha256
    );
    let vault_root = vault::vault_dir();
    if sig == *last_loaded_sig
        && vault_root.join("shared.fgspack").is_file()
        && vault_root.join(format!("{active_season}.fgspack")).is_file()
    {
        return;
    }

    let shared_path = match ensure_pack(
        client,
        "shared",
        &flags.assets.version,
        &flags.assets.shared,
        &vault_root,
        snap,
        wake,
        "Tài nguyên dùng chung",
    ) {
        Ok(p) => p,
        Err(err) => {
            update_snap(snap, wake, |s| {
                s.phase = "error".into();
                s.active_season = Some(active_season.into());
                s.source = source.clone();
                s.message = err.clone();
            });
            let _ = tx.send(SyncEvent::Blocked {
                phase: "error".into(),
                message: err,
            });
            wake();
            return;
        }
    };

    let season_label = if active_season == "tet" { "Tết" } else { "Noel" };
    let season_path = match ensure_pack(
        client,
        active_season,
        &flags.assets.version,
        season_desc,
        &vault_root,
        snap,
        wake,
        &format!("Chủ đề {season_label}"),
    ) {
        Ok(p) => p,
        Err(err) => {
            update_snap(snap, wake, |s| {
                s.phase = "error".into();
                s.active_season = Some(active_season.into());
                s.source = source.clone();
                s.message = err.clone();
            });
            let _ = tx.send(SyncEvent::Blocked {
                phase: "error".into(),
                message: err,
            });
            wake();
            return;
        }
    };

    // Enforce strict single-season disk hygiene: remove inactive season pack if present.
    let inactive = if active_season == "tet" { "noel" } else { "tet" };
    let _ = fs::remove_file(vault_root.join(format!("{inactive}.fgspack")));

    *last_loaded_sig = sig;
    update_snap(snap, wake, |s| {
        s.phase = "ready".into();
        s.active_season = Some(active_season.into());
        s.asset_version = flags.assets.version.clone();
        s.percent = 100;
        s.source = source;
        s.message = format!("Sẵn sàng · Chủ đề {season_label} (v{})", flags.assets.version);
    });
    let _ = tx.send(SyncEvent::Ready {
        season_id: active_season.into(),
        shared_path,
        season_path,
        asset_version: flags.assets.version,
    });
    wake();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_strictly_one_exclusive_season_for_all_flag_combinations() {
        let mut f = RemoteFlags::default();

        // 1. Noel only
        f.seasons = SeasonFlags { noel: true, tet: false };
        assert_eq!(resolve_exclusive_season(&f), SeasonDecision::Active("noel"));

        // 2. Tet only
        f.seasons = SeasonFlags { noel: false, tet: true };
        assert_eq!(resolve_exclusive_season(&f), SeasonDecision::Active("tet"));

        // 3. Both true -> NEVER parallel, obeys activeSeason (default tet)
        f.seasons = SeasonFlags { noel: true, tet: true };
        f.active_season = None;
        assert_eq!(resolve_exclusive_season(&f), SeasonDecision::Active("tet"));
        f.active_season = Some("noel".into());
        assert_eq!(resolve_exclusive_season(&f), SeasonDecision::Active("noel"));

        // 4. Both false -> Disabled
        f.seasons = SeasonFlags { noel: false, tet: false };
        assert!(matches!(resolve_exclusive_season(&f), SeasonDecision::Disabled(_)));

        // 5. Maintenance overrides active seasons
        f.seasons = SeasonFlags { noel: false, tet: true };
        f.maintenance = MaintenanceConfig {
            enabled: true,
            message: "Đang nâng cấp".into(),
        };
        assert_eq!(
            resolve_exclusive_season(&f),
            SeasonDecision::Maintenance("Đang nâng cấp".into())
        );
    }
}
