//! Hardware-bound Pro License verification & activation module.
//!
//! Anti-copy architecture (1 Key = 1 Machine):
//! 1. Collects 4 hardware signals on Windows (MachineGuid, SMBIOS UUID, CPU ProcessorId,
//!    System Disk/Motherboard Serial) and hashes each with domain salt `"FGS-HWID-V1:"`.
//! 2. Activation sends ONLY `(SHA-256("FGS-KEY-V1:" + key), hwid[4])` to the Cloudflare Worker
//!    relay backed by `config/keys-registry.json` on GitHub (ZERO GitHub PATs or private keys
//!    exist inside the `.exe`).
//! 3. First activation permanently binds `hwid[4]` on GitHub. Re-activating the same key on the
//!    same machine (`>= 3/4` signals match) succeeds unlimited times; another machine is blocked.
//! 4. The Worker signs a canonical certificate with Ed25519; this module verifies the signature
//!    against the embedded `LICENSE_PUBLIC_KEY_B64` and seals `license.dat` with Windows DPAPI
//!    (`CryptProtectData`). Copying the app folder + `license.dat` to another PC fails both
//!    DPAPI decryption AND HWID verification, keeping AssetVault & OBS locked.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    sync::OnceLock,
    time::Duration,
};

use crate::vault;

/// Dedicated License Ed25519 public key (32 raw bytes, Base64).
/// Private key lives strictly outside the repo & in Cloudflare Worker Secrets.
pub const LICENSE_PUBLIC_KEY_B64: &str = "J/b1AA41HcLiEexWZo4Y/HfYtiStuEAKgrFaxSO5/ik=";
pub const KEY_SALT: &str = "FGS-KEY-V1";
const HWID_SALT: &str = "FGS-HWID-V1";
const MCODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

#[cfg(debug_assertions)]
const DEV_DEFAULT_ACTIVATE_URL: &str = "http://127.0.0.1:8788/activate";

static CACHED_HWID: OnceLock<[String; 4]> = OnceLock::new();

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LicenseCert {
    pub version: u32,
    pub key_hash: String,
    pub tier: String,
    pub hwid: [String; 4],
    pub bound_at: String,
    #[serde(default)]
    pub issued_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredLicense {
    cert: LicenseCert,
    signature: String,
    key_mask: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseSnapshot {
    pub active: bool,
    pub tier: String,
    pub machine_code: String,
    pub key_mask: String,
    pub bound_at: String,
    pub api_configured: bool,
    pub error: Option<String>,
}

pub struct Service {
    hwid: [String; 4],
    remote_activate_url: String,
    snapshot: LicenseSnapshot,
}

pub fn normalize_key(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_uppercase()
}

pub fn hash_key(raw: &str) -> String {
    let norm = normalize_key(raw);
    sha256_hex(format!("{KEY_SALT}:{norm}").as_bytes())
}

pub fn mask_key(raw: &str) -> String {
    let norm = normalize_key(raw);
    let parts: Vec<&str> = norm.split('-').collect();
    if parts.len() >= 5 {
        format!("{}-{}-{}-****-****-{}", parts[0], parts[1], parts[2], parts[parts.len() - 1])
    } else if norm.len() > 8 {
        format!("{}****{}", &norm[..4], &norm[norm.len() - 4..])
    } else {
        "FGS-PRO-****".into()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

fn hash_hwid_slot(slot: &str, raw: &str) -> String {
    let cleaned = raw.trim().to_ascii_uppercase();
    let usable = if cleaned.is_empty()
        || cleaned.contains("TO BE FILLED")
        || cleaned == "DEFAULT STRING"
        || cleaned == "NONE"
        || cleaned == "00000000-0000-0000-0000-000000000000"
        || cleaned == "FFFFFFFF-FFFF-FFFF-FFFF-FFFFFFFFFFFF"
    {
        let host = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "UNKNOWN-HOST".into());
        let cpu_env = std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_default();
        format!("FALLBACK:{slot}:{host}:{cpu_env}")
    } else {
        cleaned
    };
    sha256_hex(format!("{HWID_SALT}:{slot}:{usable}").as_bytes())
}

#[cfg(windows)]
fn query_windows_hwid_raw() -> [String; 4] {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let ps_script = concat!(
        "$mg = (Get-ItemProperty -Path 'HKLM:\\SOFTWARE\\Microsoft\\Cryptography' -Name MachineGuid -ErrorAction SilentlyContinue).MachineGuid;",
        "$uuid = (Get-CimInstance Win32_ComputerSystemProduct -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty UUID);",
        "$cpu = (Get-CimInstance Win32_Processor -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty ProcessorId);",
        "$disk = (Get-CimInstance Win32_DiskDrive -ErrorAction SilentlyContinue | Where-Object { $_.SerialNumber } | Sort-Object Index | Select-Object -First 1 -ExpandProperty SerialNumber);",
        "if (-not $disk) { $disk = (Get-CimInstance Win32_BaseBoard -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty SerialNumber) };",
        "Write-Output (\"$mg|$uuid|$cpu|$disk\")"
    );

    if let Ok(output) = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", ps_script])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        let line = text.lines().rev().find(|l| l.contains('|')).unwrap_or("");
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() >= 4 {
            return [
                parts[0].trim().to_owned(),
                parts[1].trim().to_owned(),
                parts[2].trim().to_owned(),
                parts[3].trim().to_owned(),
            ];
        }
    }

    // Fallback: fast `reg query` for MachineGuid + environment identity
    let mut mg = String::new();
    if let Ok(out) = Command::new("reg")
        .args(["query", r"HKLM\SOFTWARE\Microsoft\Cryptography", "/v", "MachineGuid"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout);
        if let Some(tok) = s.split_whitespace().last() {
            mg = tok.trim().to_owned();
        }
    }
    [mg, String::new(), String::new(), String::new()]
}

#[cfg(not(windows))]
fn query_windows_hwid_raw() -> [String; 4] {
    [String::new(), String::new(), String::new(), String::new()]
}

pub fn collect_hwid() -> [String; 4] {
    CACHED_HWID
        .get_or_init(|| {
            let raw = query_windows_hwid_raw();
            [
                hash_hwid_slot("MGUID", &raw[0]),
                hash_hwid_slot("SMBIOS", &raw[1]),
                hash_hwid_slot("CPUID", &raw[2]),
                hash_hwid_slot("DISK", &raw[3]),
            ]
        })
        .clone()
}

pub fn machine_code_from_hwid(hwid: &[String; 4]) -> String {
    let joined = format!("FGS-MCODE-V1:{}|{}|{}|{}", hwid[0], hwid[1], hwid[2], hwid[3]);
    let digest = Sha256::digest(joined.as_bytes());
    let mut chars = Vec::with_capacity(16);
    for &b in digest.iter().take(16) {
        chars.push(MCODE_ALPHABET[(b as usize) % MCODE_ALPHABET.len()] as char);
    }
    format!(
        "FGS1-{}-{}-{}-{}",
        chars[0..4].iter().collect::<String>(),
        chars[4..8].iter().collect::<String>(),
        chars[8..12].iter().collect::<String>(),
        chars[12..16].iter().collect::<String>(),
    )
}

/// Requires at least 3 of 4 hardware signals to match so upgrading a single component
/// (e.g. swapping an SSD or reinstalling Windows) never locks out a legitimate owner,
/// while copying the app/license to any other PC immediately fails (< 3/4).
pub fn hwid_matches(stored: &[String; 4], current: &[String; 4]) -> bool {
    stored
        .iter()
        .zip(current.iter())
        .filter(|(a, b)| !a.is_empty() && a.eq_ignore_ascii_case(b))
        .count()
        >= 3
}

pub fn canonical_cert_message(cert: &LicenseCert) -> String {
    format!(
        "FGS-LIC-v1|{}|{}|{}|{}|{}|{}|{}",
        cert.key_hash,
        cert.tier,
        cert.hwid[0],
        cert.hwid[1],
        cert.hwid[2],
        cert.hwid[3],
        cert.bound_at
    )
}

pub fn verify_cert(
    cert: &LicenseCert,
    signature_b64: &str,
    current_hwid: &[String; 4],
    public_key_b64: &str,
) -> Result<(), String> {
    if cert.version != 1 {
        return Err("Phiên bản chứng chỉ bản quyền không hỗ trợ.".into());
    }
    let pub_bytes = STANDARD
        .decode(public_key_b64.trim())
        .map_err(|_| "Khóa công khai bản quyền không hợp lệ.")?;
    let sig_bytes = STANDARD
        .decode(signature_b64.trim())
        .map_err(|_| "Chữ ký bản quyền không hợp lệ.")?;
    let message = canonical_cert_message(cert);
    let verifier = UnparsedPublicKey::new(&ED25519, &pub_bytes);
    verifier
        .verify(message.as_bytes(), &sig_bytes)
        .map_err(|_| "Chữ ký bản quyền không hợp lệ hoặc đã bị chỉnh sửa.")?;
    if !hwid_matches(&cert.hwid, current_hwid) {
        return Err("Bản quyền này không thuộc thiết bị hiện tại. Hãy nhập key hợp lệ cho máy này.".into());
    }
    Ok(())
}

fn license_path() -> PathBuf {
    vault::app_data_root().join("license.dat")
}

fn save_stored_license(stored: &StoredLicense) -> Result<(), String> {
    let json_bytes = serde_json::to_vec(stored).map_err(|e| e.to_string())?;
    let sealed = vault::dpapi_protect(&json_bytes)?;
    let path = license_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("dat.tmp");
    fs::write(&tmp, &sealed).map_err(|e| format!("Không ghi được tệp bản quyền: {e}"))?;
    fs::rename(&tmp, &path).or_else(|_| {
        let _ = fs::remove_file(&path);
        fs::rename(&tmp, &path)
    }).map_err(|e| format!("Không lưu được tệp bản quyền: {e}"))?;
    Ok(())
}

fn load_stored_license(current_hwid: &[String; 4]) -> Result<Option<StoredLicense>, String> {
    let path = license_path();
    if !path.is_file() {
        return Ok(None);
    }
    let sealed = fs::read(&path).map_err(|e| format!("Không đọc được tệp bản quyền: {e}"))?;
    let plain = vault::dpapi_unprotect(&sealed).map_err(|_| {
        "Tệp bản quyền được tạo trên một máy tính hoặc tài khoản Windows khác. Hãy kích hoạt lại bằng key của máy này.".to_owned()
    })?;
    let stored: StoredLicense = serde_json::from_slice(&plain)
        .map_err(|_| "Dữ liệu bản quyền bị hỏng. Hãy nhập lại key để kích hoạt.".to_owned())?;
    verify_cert(&stored.cert, &stored.signature, current_hwid, LICENSE_PUBLIC_KEY_B64)?;
    Ok(Some(stored))
}

impl Service {
    pub fn new() -> Self {
        let hwid = collect_hwid();
        let machine_code = machine_code_from_hwid(&hwid);
        let mut svc = Self {
            hwid: hwid.clone(),
            remote_activate_url: String::new(),
            snapshot: LicenseSnapshot {
                active: false,
                tier: "pro".into(),
                machine_code,
                key_mask: String::new(),
                bound_at: String::new(),
                api_configured: false,
                error: None,
            },
        };
        svc.reload_local();
        svc
    }

    pub fn set_remote_activate_url(&mut self, url: &str) {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            self.remote_activate_url = trimmed.to_owned();
        }
        self.snapshot.api_configured = self.resolve_activate_url().is_some();
    }

    pub fn resolve_activate_url(&self) -> Option<String> {
        if let Ok(env_url) = std::env::var("FGS_LICENSE_API_URL") {
            let trimmed = env_url.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
        if !self.remote_activate_url.trim().is_empty() {
            return Some(self.remote_activate_url.trim().to_owned());
        }
        #[cfg(debug_assertions)]
        {
            return Some(DEV_DEFAULT_ACTIVATE_URL.to_owned());
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    }

    pub fn reload_local(&mut self) {
        self.snapshot.api_configured = self.resolve_activate_url().is_some();
        match load_stored_license(&self.hwid) {
            Ok(Some(stored)) => {
                self.snapshot.active = true;
                self.snapshot.tier = stored.cert.tier;
                self.snapshot.key_mask = stored.key_mask;
                self.snapshot.bound_at = stored.cert.bound_at;
                self.snapshot.error = None;
            }
            Ok(None) => {
                self.snapshot.active = false;
                self.snapshot.key_mask.clear();
                self.snapshot.bound_at.clear();
                self.snapshot.error = None;
            }
            Err(err) => {
                self.snapshot.active = false;
                self.snapshot.key_mask.clear();
                self.snapshot.bound_at.clear();
                self.snapshot.error = Some(err);
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.snapshot.active
    }

    pub fn snapshot_json(&self) -> Value {
        serde_json::to_value(&self.snapshot).unwrap_or_else(|_| json!({}))
    }

    pub fn activate(&mut self, raw_key: &str) -> Result<LicenseSnapshot, String> {
        let norm = normalize_key(raw_key);
        if norm.len() < 10 {
            return Err("Hãy nhập mã Key bản quyền hợp lệ (ví dụ: FGS-PRO-XXXX-XXXX-XXXX-XXXX).".into());
        }
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(18))
            .connect_timeout(Duration::from_secs(10))
            .user_agent(format!("FestivalGiftStudio/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| format!("Không khởi tạo được kết nối kích hoạt: {e}"))?;

        let api_url = match self.resolve_activate_url() {
            Some(url) => url,
            None => {
                // On-demand fallback fetch of remote flags.json in case activation is clicked
                // before the background remote_config sync completes.
                let flags_url = std::env::var("FGS_FLAGS_URL")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| crate::remote_config::DEFAULT_FLAGS_URL.to_owned());
                if let Ok(resp) = client.get(&flags_url).send()
                    && resp.status().is_success()
                    && let Ok(bytes) = resp.bytes()
                    && let Ok(flags) = serde_json::from_slice::<crate::remote_config::RemoteFlags>(&bytes)
                {
                    self.set_remote_activate_url(&flags.license.activate_url);
                }
                self.resolve_activate_url().ok_or_else(|| {
                    "Chưa cấu hình máy chủ kích hoạt bản quyền (license.activateUrl trong config/flags.json).".to_owned()
                })?
            }
        };

        let key_hash = hash_key(&norm);

        let payload_bytes = serde_json::to_vec(&json!({
            "keyHash": key_hash,
            "hwid": self.hwid,
        }))
        .map_err(|e| e.to_string())?;

        let resp = client
            .post(&api_url)
            .header("content-type", "application/json")
            .body(payload_bytes)
            .send()
            .map_err(|_| {
                "Không kết nối được tới máy chủ xác thực bản quyền. Hãy kiểm tra mạng Internet và thử lại.".to_owned()
            })?;

        let status = resp.status();
        let raw_body = resp.bytes().map_err(|_| {
            format!("Máy chủ kích hoạt phản hồi không hợp lệ (HTTP {status}).")
        })?;
        let body: Value = serde_json::from_slice(&raw_body).map_err(|_| {
            format!("Máy chủ kích hoạt phản hồi không hợp lệ (HTTP {status}).")
        })?;

        if !status.is_success() || body["ok"] != true {
            let server_msg = body["message"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Kích hoạt thất bại. Vui lòng kiểm tra lại Key.");
            self.snapshot.error = Some(server_msg.to_owned());
            return Err(server_msg.to_owned());
        }

        let cert: LicenseCert = serde_json::from_value(body["cert"].clone())
            .map_err(|_| "Chứng chỉ bản quyền từ máy chủ không hợp lệ.")?;
        let signature = body["signature"]
            .as_str()
            .ok_or("Thiếu chữ ký xác thực từ máy chủ.")?
            .to_owned();

        if !cert.key_hash.eq_ignore_ascii_case(&key_hash) {
            return Err("Chứng chỉ trả về không khớp với Key bạn đã nhập.".into());
        }
        verify_cert(&cert, &signature, &self.hwid, LICENSE_PUBLIC_KEY_B64)?;

        let stored = StoredLicense {
            cert: cert.clone(),
            signature,
            key_mask: mask_key(&norm),
        };
        save_stored_license(&stored)?;

        self.snapshot.active = true;
        self.snapshot.tier = cert.tier;
        self.snapshot.key_mask = stored.key_mask;
        self.snapshot.bound_at = cert.bound_at;
        self.snapshot.api_configured = true;
        self.snapshot.error = None;
        Ok(self.snapshot.clone())
    }

    pub fn deactivate_local(&mut self) -> Result<(), String> {
        let path = license_path();
        if path.is_file() {
            fs::remove_file(&path).map_err(|e| format!("Không xóa được chứng chỉ cục bộ: {e}"))?;
        }
        self.snapshot.active = false;
        self.snapshot.key_mask.clear();
        self.snapshot.bound_at.clear();
        self.snapshot.error = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::{
        rand::SystemRandom,
        signature::{Ed25519KeyPair, KeyPair},
    };

    #[test]
    fn normalizes_masks_and_hashes_key_consistently() {
        assert_eq!(normalize_key("  fgs-pro-bt4x-pwfy-bw4r-j6cd \n"), "FGS-PRO-BT4X-PWFY-BW4R-J6CD");
        assert_eq!(mask_key("fgs-pro-bt4x-pwfy-bw4r-j6cd"), "FGS-PRO-BT4X-****-****-J6CD");
        let h1 = hash_key("FGS-PRO-BT4X-PWFY-BW4R-J6CD");
        let h2 = hash_key("  fgs-pro-bt4x-pwfy-bw4r-j6cd ");
        assert_eq!(h1, h2);
        assert_eq!(h1.len(), 64);
    }

    #[test]
    fn hwid_fuzzy_match_requires_at_least_three_of_four_signals() {
        let base = ["aaaa".into(), "bbbb".into(), "cccc".into(), "dddd".into()];
        assert!(hwid_matches(&base, &base));

        // Swapping 1 hardware component (e.g. disk) still passes (3/4)
        let swapped_disk = ["aaaa".into(), "bbbb".into(), "cccc".into(), "xxxx".into()];
        assert!(hwid_matches(&base, &swapped_disk));

        // Different machine (only 2/4 or 0/4) is strictly rejected!
        let two_match = ["aaaa".into(), "bbbb".into(), "xxxx".into(), "yyyy".into()];
        assert!(!hwid_matches(&base, &two_match));
        let other_pc = ["1111".into(), "2222".into(), "3333".into(), "4444".into()];
        assert!(!hwid_matches(&base, &other_pc));
    }

    #[test]
    fn verifies_ed25519_cert_and_rejects_tampering_or_other_machine() {
        let rng = SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let kp = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let pub_b64 = STANDARD.encode(kp.public_key().as_ref());

        let hwid = [
            "a1".repeat(32),
            "b2".repeat(32),
            "c3".repeat(32),
            "d4".repeat(32),
        ];
        let cert = LicenseCert {
            version: 1,
            key_hash: hash_key("FGS-PRO-AAAA-BBBB-CCCC-DDDD"),
            tier: "pro".into(),
            hwid: hwid.clone(),
            bound_at: "2026-12-31T08:00:00Z".into(),
            issued_at: "2026-12-31T08:00:00Z".into(),
        };
        let sig_b64 = STANDARD.encode(kp.sign(canonical_cert_message(&cert).as_bytes()).as_ref());

        // 1. Valid cert on exact machine passes
        assert!(verify_cert(&cert, &sig_b64, &hwid, &pub_b64).is_ok());

        // 2. Valid cert on same machine with 1 swapped drive (3/4) passes
        let mut hwid_swapped = hwid.clone();
        hwid_swapped[3] = "ff".repeat(32);
        assert!(verify_cert(&cert, &sig_b64, &hwid_swapped, &pub_b64).is_ok());

        // 3. Valid cert copied to another PC (0/4 match) fails
        let other_pc = ["11".repeat(32), "22".repeat(32), "33".repeat(32), "44".repeat(32)];
        assert!(verify_cert(&cert, &sig_b64, &other_pc, &pub_b64).is_err());

        // 4. Tampered tier fails Ed25519 verification
        let mut tampered = cert.clone();
        tampered.tier = "standard".into();
        assert!(verify_cert(&tampered, &sig_b64, &hwid, &pub_b64).is_err());
    }

    #[test]
    fn collects_stable_machine_code_and_dpapi_seals_round_trip() {
        let h1 = collect_hwid();
        let h2 = collect_hwid();
        assert_eq!(h1, h2);
        assert!(h1.iter().all(|s| s.len() == 64));
        let mcode = machine_code_from_hwid(&h1);
        assert!(mcode.starts_with("FGS1-"));
        assert_eq!(mcode.len(), 24);

        let payload = br#"{"cert":"secret-license-check"}"#;
        let sealed = vault::dpapi_protect(payload).unwrap();
        assert_ne!(sealed.as_slice(), payload);
        let unsealed = vault::dpapi_unprotect(&sealed).unwrap();
        assert_eq!(unsealed.as_slice(), payload);
    }
}
