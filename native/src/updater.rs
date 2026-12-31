//! Automatic remote updater backed by GitHub Raw (`config/version.json`) + GitHub Releases,
//! secured by SHA-256 + Ed25519 signature verification (`ring`) and atomic rollback swap.
use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use zip::ZipArchive;

use crate::vault;

pub const DEFAULT_VERSION_URL: &str =
    "https://raw.githubusercontent.com/PhuongOS/new-year-tree-manager/refs/heads/main/config/version.json";

/// Ed25519 release signing public key (32 bytes, Base64).
/// Replaced with our real generated keypair's public key before release build.
pub const RELEASE_PUBLIC_KEY_B64: &str = "RKjClj4OnGDasrNf7dDp/SZt4+XlXFbJl+Izve5CD/M=";

pub type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseManifest {
    pub version: String,
    #[serde(default)]
    pub released_at: String,
    #[serde(default)]
    pub min_required: String,
    #[serde(default)]
    pub changelog: Vec<String>,
    pub download_url: String,
    #[serde(default)]
    pub size: u64,
    pub sha256: String,
    pub signature: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub state: String, // idle | checking | upToDate | available | downloading | verifying | readyToRestart | error
    pub current_version: String,
    pub latest_version: Option<String>,
    pub mandatory: bool,
    pub changelog: Vec<String>,
    pub percent: u8,
    pub downloaded: u64,
    pub total: u64,
    pub message: String,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            state: "idle".into(),
            current_version: env!("CARGO_PKG_VERSION").into(),
            latest_version: None,
            mandatory: false,
            changelog: Vec::new(),
            percent: 0,
            downloaded: 0,
            total: 0,
            message: String::new(),
        }
    }
}

enum Command {
    Check,
    DownloadAndApply,
}

pub struct Service {
    snapshot: Arc<Mutex<Snapshot>>,
    commands: mpsc::Sender<Command>,
    restart_requested: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

fn version_url() -> String {
    std::env::var("FGS_VERSION_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_VERSION_URL.into())
}

fn updates_dir() -> PathBuf {
    let default_dir = vault::app_data_root().join("updates");
    const MIN_UPDATE_FREE: u64 = 350 * 1024 * 1024;
    let default_free = vault::available_bytes(&default_dir);
    if default_free < MIN_UPDATE_FREE
        && let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let exe_free = vault::available_bytes(exe_dir);
        if exe_free > default_free {
            let local_upd = exe_dir.join(".fgs-updates");
            if fs::create_dir_all(&local_upd).is_ok() {
                return local_upd;
            }
        }
    }
    default_dir
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let cleaned = raw.trim().trim_start_matches('v').split(['-', '+']).next()?;
    let mut parts = cleaned.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(c), Some(n)) => n > c,
        _ => false,
    }
}

pub fn verify_release_signature(
    public_key_b64: &str,
    version: &str,
    sha256_hex: &str,
    size: u64,
    signature_b64: &str,
) -> Result<(), String> {
    let pub_bytes = STANDARD
        .decode(public_key_b64.trim())
        .map_err(|_| "Khóa công khai Ed25519 không hợp lệ.")?;
    let sig_bytes = STANDARD
        .decode(signature_b64.trim())
        .map_err(|_| "Chữ ký Ed25519 của bản cập nhật không hợp lệ.")?;
    let message = format!("FGS-RELEASE-v1|{version}|{sha256_hex}|{size}");
    let key = UnparsedPublicKey::new(&ED25519, &pub_bytes);
    key.verify(message.as_bytes(), &sig_bytes)
        .map_err(|_| "Xác thực chữ ký Ed25519 thất bại — hủy cập nhật để bảo vệ máy tính!".into())
}

pub fn safe_extract_zip(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    if dest_dir.exists() {
        let _ = fs::remove_dir_all(dest_dir);
    }
    fs::create_dir_all(dest_dir).map_err(|e| e.to_string())?;
    let file = File::open(zip_path).map_err(|e| format!("Không mở được gói ZIP: {e}"))?;
    let mut archive = ZipArchive::new(file).map_err(|e| format!("ZIP lỗi: {e}"))?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let name = entry.name().replace('\\', "/");
        let rel = Path::new(&name);
        if rel.is_absolute()
            || rel.components().any(|c| matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
        {
            return Err(format!("Phát hiện đường dẫn nguy hiểm trong ZIP: {name}"));
        }
        let target = dest_dir.join(rel);
        if entry.is_dir() || name.ends_with('/') {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = File::create(&target).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

impl Service {
    pub fn start(wake: Wake) -> Self {
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let (tx, rx) = mpsc::channel();
        let restart_requested = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));

        let snap_bg = snapshot.clone();
        let restart_bg = restart_requested.clone();
        let stop_bg = stop.clone();
        std::thread::spawn(move || {
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(120))
                .connect_timeout(Duration::from_secs(12))
                .user_agent(format!("FestivalGiftStudio/{}", env!("CARGO_PKG_VERSION")))
                .build()
                .unwrap_or_else(|_| reqwest::blocking::Client::new());

            let mut latest_manifest: Option<ReleaseManifest> = None;

            // Gentle delayed startup check (4 seconds after launch) so startup feels instant.
            for _ in 0..20 {
                if stop_bg.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(cmd) = rx.recv_timeout(Duration::from_millis(200)) {
                    handle_command(
                        cmd,
                        &client,
                        &snap_bg,
                        &mut latest_manifest,
                        &restart_bg,
                        &wake,
                    );
                    break;
                }
            }
            if !stop_bg.load(Ordering::Relaxed) && latest_manifest.is_none() {
                handle_command(
                    Command::Check,
                    &client,
                    &snap_bg,
                    &mut latest_manifest,
                    &restart_bg,
                    &wake,
                );
            }

            while !stop_bg.load(Ordering::Relaxed) {
                match rx.recv_timeout(Duration::from_secs(6 * 3600)) {
                    Ok(cmd) => handle_command(
                        cmd,
                        &client,
                        &snap_bg,
                        &mut latest_manifest,
                        &restart_bg,
                        &wake,
                    ),
                    Err(mpsc::RecvTimeoutError::Timeout) => handle_command(
                        Command::Check,
                        &client,
                        &snap_bg,
                        &mut latest_manifest,
                        &restart_bg,
                        &wake,
                    ),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Self {
            snapshot,
            commands: tx,
            restart_requested,
            stop,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap().clone()
    }

    pub fn snapshot_json(&self) -> Value {
        serde_json::to_value(self.snapshot()).unwrap_or_else(|_| json!({}))
    }

    pub fn check_now(&self) {
        let _ = self.commands.send(Command::Check);
    }

    pub fn install_update(&self) {
        let _ = self.commands.send(Command::DownloadAndApply);
    }

    pub fn should_exit_for_update(&self) -> bool {
        self.restart_requested.load(Ordering::Relaxed)
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn update_snap(snap: &Mutex<Snapshot>, wake: &Wake, f: impl FnOnce(&mut Snapshot)) {
    {
        let mut g = snap.lock().unwrap();
        f(&mut g);
    }
    wake();
}

fn fetch_manifest(client: &reqwest::blocking::Client) -> Result<ReleaseManifest, String> {
    let url = version_url();
    if let Some(local) = url
        .strip_prefix("file:///")
        .or_else(|| url.strip_prefix("file://"))
    {
        let bytes = fs::read(local).map_err(|e| format!("Không đọc được {local}: {e}"))?;
        return serde_json::from_slice(&bytes).map_err(|e| format!("version.json lỗi: {e}"));
    }
    let cache_bust = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let sep = if url.contains('?') { '&' } else { '?' };
    let req_url = format!("{url}{sep}t={cache_bust}");
    let resp = client
        .get(&req_url)
        .header("cache-control", "no-cache")
        .send()
        .map_err(|e| format!("Không kiểm tra được bản cập nhật: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Máy chủ cập nhật trả về HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().map_err(|e| e.to_string())?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Dữ liệu version.json lỗi: {e}"))
}

fn handle_command(
    cmd: Command,
    client: &reqwest::blocking::Client,
    snap: &Mutex<Snapshot>,
    latest_manifest: &mut Option<ReleaseManifest>,
    restart_requested: &AtomicBool,
    wake: &Wake,
) {
    match cmd {
        Command::Check => {
            update_snap(snap, wake, |s| {
                s.state = "checking".into();
                s.message = "Đang kiểm tra bản mới…".into();
            });
            match fetch_manifest(client) {
                Ok(manifest) => {
                    let current = env!("CARGO_PKG_VERSION");
                    if is_newer(current, &manifest.version) {
                        let mandatory = !manifest.min_required.is_empty()
                            && is_newer(current, &manifest.min_required);
                        update_snap(snap, wake, |s| {
                            s.state = "available".into();
                            s.latest_version = Some(manifest.version.clone());
                            s.mandatory = mandatory;
                            s.changelog = manifest.changelog.clone();
                            s.total = manifest.size;
                            s.message = format!("Đã có phiên bản mới v{}", manifest.version);
                        });
                        *latest_manifest = Some(manifest);
                    } else {
                        update_snap(snap, wake, |s| {
                            s.state = "upToDate".into();
                            s.latest_version = Some(manifest.version.clone());
                            s.mandatory = false;
                            s.message = format!("Bạn đang dùng phiên bản mới nhất (v{current}).");
                        });
                        *latest_manifest = None;
                    }
                }
                Err(err) => {
                    update_snap(snap, wake, |s| {
                        s.state = "idle".into();
                        s.message = err;
                    });
                }
            }
        }
        Command::DownloadAndApply => {
            let Some(manifest) = latest_manifest.clone() else {
                update_snap(snap, wake, |s| {
                    s.state = "error".into();
                    s.message = "Chưa có bản cập nhật mới để tải.".into();
                });
                return;
            };
            if let Err(err) = download_verify_and_stage(client, &manifest, snap, wake, restart_requested) {
                update_snap(snap, wake, |s| {
                    s.state = "error".into();
                    s.message = err;
                });
            }
        }
    }
}

fn download_verify_and_stage(
    client: &reqwest::blocking::Client,
    manifest: &ReleaseManifest,
    snap: &Mutex<Snapshot>,
    wake: &Wake,
    restart_requested: &AtomicBool,
) -> Result<(), String> {
    let dir = updates_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let part = dir.join(format!("update-{}.zip.part", manifest.version));
    let zip_path = dir.join(format!("update-{}.zip", manifest.version));

    update_snap(snap, wake, |s| {
        s.state = "downloading".into();
        s.percent = 0;
        s.downloaded = 0;
        s.total = manifest.size;
        s.message = format!("Đang tải phiên bản v{}…", manifest.version);
    });

    if let Some(local) = manifest
        .download_url
        .strip_prefix("file:///")
        .or_else(|| manifest.download_url.strip_prefix("file://"))
    {
        fs::copy(local, &part).map_err(|e| format!("Không đọc được gói ZIP cục bộ: {e}"))?;
    } else {
        let mut resp = client
            .get(&manifest.download_url)
            .send()
            .map_err(|e| format!("Lỗi tải bản cập nhật: {e}"))?;
        if !resp.status().is_success() {
            return Err(format!("Không tải được gói cập nhật (HTTP {}).", resp.status()));
        }
        let total = resp.content_length().unwrap_or(manifest.size);
        let mut out = File::create(&part).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 64 * 1024];
        let mut downloaded = 0u64;
        let mut last_pct = 0u8;
        loop {
            let n = resp.read(&mut buf).map_err(|e| format!("Đứt kết nối khi tải: {e}"))?;
            if n == 0 {
                break;
            }
            out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
            downloaded += n as u64;
            let pct = if total > 0 {
                ((downloaded.saturating_mul(100)) / total).min(100) as u8
            } else {
                0
            };
            if pct != last_pct {
                last_pct = pct;
                update_snap(snap, wake, |s| {
                    s.state = "downloading".into();
                    s.percent = pct;
                    s.downloaded = downloaded;
                    s.total = total;
                    s.message = format!("Đang tải v{} ({pct}%)…", manifest.version);
                });
            }
        }
        out.flush().map_err(|e| e.to_string())?;
    }

    update_snap(snap, wake, |s| {
        s.state = "verifying".into();
        s.percent = 100;
        s.message = "Đang kiểm tra bản cập nhật…".into();
    });

    let actual_size = fs::metadata(&part).map_err(|e| e.to_string())?.len();
    if manifest.size > 0 && actual_size != manifest.size {
        let _ = fs::remove_file(&part);
        return Err("Kích thước tệp cập nhật không khớp.".into());
    }
    let actual_sha = vault::sha256_file(&part)?;
    if !actual_sha.eq_ignore_ascii_case(&manifest.sha256) {
        let _ = fs::remove_file(&part);
        return Err("Checksum SHA-256 bản cập nhật không khớp!".into());
    }

    let pub_key = std::env::var("FGS_UPDATE_PUBKEY")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| RELEASE_PUBLIC_KEY_B64.to_owned());
    verify_release_signature(
        &pub_key,
        &manifest.version,
        &actual_sha,
        actual_size,
        &manifest.signature,
    )?;

    if zip_path.exists() {
        let _ = fs::remove_file(&zip_path);
    }
    fs::rename(&part, &zip_path).map_err(|e| e.to_string())?;

    let staged = dir.join(format!("staged-{}", manifest.version));
    safe_extract_zip(&zip_path, &staged)?;

    let current_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe_name = current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("festival-gift-studio.exe");
    let app_dir = current_exe
        .parent()
        .ok_or("Không xác định được thư mục ứng dụng.")?;

    // Locate staged exe (either root of zip or one directory deep)
    let staged_root = if staged.join(exe_name).is_file() {
        staged.clone()
    } else {
        fs::read_dir(&staged)
            .ok()
            .and_then(|mut it| {
                it.find_map(|e| {
                    let p = e.ok()?.path();
                    (p.is_dir() && p.join(exe_name).is_file()).then_some(p)
                })
            })
            .ok_or_else(|| format!("Gói cập nhật không chứa {exe_name}."))?
    };

    let script_path = dir.join("apply-update.cmd");
    let pid = std::process::id();
    let script = format!(
        "@echo off\r\n\
setlocal enabledelayedexpansion\r\n\
set \"PID={pid}\"\r\n\
set \"SRC={}\"\r\n\
set \"DST={}\"\r\n\
set \"ZIP={}\"\r\n\
set \"EXE={exe_name}\"\r\n\
for /L %%i in (1,1,40) do (\r\n\
  tasklist /FI \"PID eq %PID%\" 2>NUL | find \"%PID%\" >NUL\r\n\
  if errorlevel 1 goto apply\r\n\
  ping -n 2 127.0.0.1 >NUL\r\n\
)\r\n\
:apply\r\n\
if exist \"%DST%\\%EXE%.bak\" del /F /Q \"%DST%\\%EXE%.bak\" >NUL 2>&1\r\n\
move /Y \"%DST%\\%EXE%\" \"%DST%\\%EXE%.bak\" >NUL 2>&1\r\n\
xcopy /E /Y /I \"%SRC%\\*\" \"%DST%\\\" >NUL 2>&1\r\n\
if errorlevel 1 goto rollback\r\n\
if not exist \"%DST%\\%EXE%\" goto rollback\r\n\
del /F /Q \"%DST%\\%EXE%.bak\" >NUL 2>&1\r\n\
del /F /Q \"%ZIP%\" >NUL 2>&1\r\n\
start \"\" \"%DST%\\%EXE%\"\r\n\
rmdir /S /Q \"%SRC%\" >NUL 2>&1\r\n\
exit /b 0\r\n\
:rollback\r\n\
if exist \"%DST%\\%EXE%.bak\" move /Y \"%DST%\\%EXE%.bak\" \"%DST%\\%EXE%\" >NUL 2>&1\r\n\
start \"\" \"%DST%\\%EXE%\"\r\n\
exit /b 1\r\n",
        staged_root.display(),
        app_dir.display(),
        zip_path.display(),
    );
    fs::write(&script_path, script).map_err(|e| e.to_string())?;

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("cmd.exe")
            .args(["/C", &script_path.display().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Không khởi chạy được trình cài đặt cập nhật: {e}"))?;
    }

    update_snap(snap, wake, |s| {
        s.state = "readyToRestart".into();
        s.message = format!("Đang khởi động lại để hoàn tất cập nhật v{}…", manifest.version);
    });
    restart_requested.store(true, Ordering::Relaxed);
    wake();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };

    #[test]
    fn compares_semver_accurately() {
        assert!(is_newer("2.0.0", "2.0.1"));
        assert!(is_newer("2.0.0", "v2.1.0"));
        assert!(is_newer("2.9.9", "3.0.0"));
        assert!(!is_newer("2.0.0", "2.0.0"));
        assert!(!is_newer("2.1.0", "2.0.9"));
        assert!(!is_newer("2.0.0", "invalid"));
    }

    #[test]
    fn verifies_ed25519_release_signature_and_rejects_tampering() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pub_b64 = STANDARD.encode(pair.public_key().as_ref());

        let sha = "abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        let msg = format!("FGS-RELEASE-v1|2.1.0|{sha}|1024");
        let sig_b64 = STANDARD.encode(pair.sign(msg.as_bytes()).as_ref());

        assert!(verify_release_signature(&pub_b64, "2.1.0", sha, 1024, &sig_b64).is_ok());
        // Tampered version, size, or hash MUST fail
        assert!(verify_release_signature(&pub_b64, "2.1.1", sha, 1024, &sig_b64).is_err());
        assert!(verify_release_signature(&pub_b64, "2.1.0", sha, 1025, &sig_b64).is_err());
        assert!(verify_release_signature(&pub_b64, "2.1.0", "deadbeef", 1024, &sig_b64).is_err());
    }

    #[test]
    fn rejects_zip_slip_paths_during_extraction() {
        let dir = std::env::temp_dir().join(format!("fgs-zipslip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let zip_path = dir.join("evil.zip");
        {
            let file = File::create(&zip_path).unwrap();
            let mut w = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            w.start_file("../escape.txt", opts).unwrap();
            w.write_all(b"evil").unwrap();
            w.finish().unwrap();
        }
        assert!(safe_extract_zip(&zip_path, &dir.join("out")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
