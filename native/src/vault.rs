//! Encrypted 2D+3D Asset Vault (`.fgspack` v2: Zlib + AES-256-GCM + HMAC-SHA256)
//! plus Windows DPAPI helpers for local secrets.
//! All 2D PNG artwork, 3D thumbnails, `three.min.js`, and 3D tree JS factories stay encrypted on
//! disk and are decrypted strictly in RAM on demand for the single active season.
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub const MAGIC: &[u8; 8] = b"FGSPK\x02\x00\x00";
const APP_DOMAIN: &[u8] = b"FestivalGiftStudio-Standalone-Pro-v2|PhuongOS/new-year-tree-manager";
const SHARD_A: [u8; 16] = [
    0x7c, 0x2e, 0xd4, 0x89, 0x15, 0xa3, 0x60, 0xfb,
    0x48, 0x91, 0x0d, 0xe7, 0x3a, 0xc2, 0x56, 0xb8,
];
const SHARD_B: [u8; 16] = [
    0xe1, 0x5b, 0x94, 0x27, 0xc8, 0x03, 0x6f, 0xda,
    0x12, 0x8e, 0x45, 0xb0, 0x79, 0xf4, 0x31, 0x6c,
];

fn derive_keys() -> ([u8; 32], [u8; 32]) {
    let mut mixed = [0u8; 16];
    for i in 0..16 {
        mixed[i] = SHARD_A[i] ^ SHARD_B[15 - i].rotate_left(3);
    }
    let mut enc_hash = Sha256::new();
    enc_hash.update(b"FGSPK-ENC-v2|");
    enc_hash.update(APP_DOMAIN);
    enc_hash.update(b"|");
    enc_hash.update(mixed);
    let enc_key: [u8; 32] = enc_hash.finalize().into();

    let mut mac_hash = Sha256::new();
    mac_hash.update(b"FGSPK-MAC-v2|");
    mac_hash.update(enc_key);
    mac_hash.update(SHARD_B);
    let mac_key: [u8; 32] = mac_hash.finalize().into();
    (enc_key, mac_key)
}

fn entry_aad(pack_id: &str, entry_path: &str) -> Vec<u8> {
    format!("FGSPK:v2|{pack_id}|{entry_path}").into_bytes()
}

pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

pub fn is_valid_entry_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 160 || path.starts_with('/') || path.contains('\\') {
        return false;
    }
    for seg in path.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return false;
        }
    }
    true
}

fn decode_hex_12(hex: &str) -> Option<[u8; 12]> {
    if hex.len() != 24 {
        return None;
    }
    let mut out = [0u8; 12];
    for i in 0..12 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| format!("Không đọc được {}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

#[derive(Clone, Debug)]
struct EntryMeta {
    path: String,
    offset: u64,
    len: usize,
    nonce: [u8; 12],
    plain_sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tree3dMeta {
    pub id: String,
    pub vi: String,
    pub group: String,
    pub thumb: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug)]
pub struct PackFile {
    pub pack_id: String,
    #[allow(dead_code)]
    pub pack_version: String,
    path: PathBuf,
    payload_start: u64,
    entries: Vec<EntryMeta>,
    by_path: HashMap<String, usize>,
}

impl PackFile {
    pub fn open(path: PathBuf) -> Result<Self, String> {
        let mut file = File::open(&path)
            .map_err(|e| format!("Không mở được gói tài nguyên {}: {e}", path.display()))?;
        let file_len = file.metadata().map_err(|e| e.to_string())?.len();
        if file_len < 8 + 4 + 32 {
            return Err("Gói .fgspack quá nhỏ hoặc bị hỏng.".into());
        }
        let mut prefix = [0u8; 12];
        file.read_exact(&mut prefix).map_err(|e| e.to_string())?;
        if &prefix[..8] != MAGIC {
            return Err("Sai định dạng gói .fgspack.".into());
        }
        let header_len = u32::from_le_bytes(prefix[8..12].try_into().unwrap()) as usize;
        if header_len == 0 || header_len > 16 * 1024 * 1024 {
            return Err("Kích thước mục lục .fgspack không hợp lệ.".into());
        }
        let mac_start = 12u64
            .checked_add(header_len as u64)
            .ok_or("Header .fgspack tràn kích thước.")?;
        let payload_start = mac_start
            .checked_add(32)
            .ok_or("Header .fgspack không hợp lệ.")?;
        if payload_start > file_len {
            return Err("Gói .fgspack bị cắt cụt.".into());
        }

        let mut header_bytes = vec![0u8; header_len];
        file.read_exact(&mut header_bytes).map_err(|e| e.to_string())?;
        let mut mac_bytes = [0u8; 32];
        file.read_exact(&mut mac_bytes).map_err(|e| e.to_string())?;

        let (_, mac_key) = derive_keys();
        let verifier = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
        let mut signed_region = Vec::with_capacity(12 + header_len);
        signed_region.extend_from_slice(&prefix);
        signed_region.extend_from_slice(&header_bytes);
        hmac::verify(&verifier, &signed_region, &mac_bytes)
            .map_err(|_| "Chữ ký toàn vẹn gói .fgspack không hợp lệ.")?;

        let header: Value = serde_json::from_slice(&header_bytes)
            .map_err(|e| format!("Mục lục JSON .fgspack lỗi: {e}"))?;
        let pack_id = header["packId"]
            .as_str()
            .filter(|s| is_valid_id(s))
            .ok_or("packId không hợp lệ.")?
            .to_owned();
        let pack_version = header["packVersion"]
            .as_str()
            .unwrap_or("1.0.0")
            .to_owned();
        let rows = header["entries"]
            .as_array()
            .ok_or("Mục lục .fgspack thiếu entries.")?;

        let payload_len = file_len - payload_start;
        let mut entries = Vec::with_capacity(rows.len());
        let mut by_path = HashMap::with_capacity(rows.len());
        for row in rows {
            let entry_path = row["path"]
                .as_str()
                .filter(|s| is_valid_entry_path(s))
                .ok_or("Đường dẫn mục trong .fgspack không hợp lệ.")?
                .to_owned();
            let offset = row["offset"].as_u64().ok_or("Thiếu offset mục .fgspack.")?;
            let len = row["len"].as_u64().ok_or("Thiếu len mục .fgspack.")? as usize;
            let nonce = row["nonce"]
                .as_str()
                .and_then(decode_hex_12)
                .ok_or("Nonce mục .fgspack không hợp lệ.")?;
            let plain_sha256 = row["plainSha256"].as_str().unwrap_or("").to_owned();
            if offset
                .checked_add(len as u64)
                .is_none_or(|end| end > payload_len)
            {
                return Err(format!("Phạm vi dữ liệu '{entry_path}' vượt kích thước tệp."));
            }
            let idx = entries.len();
            by_path.insert(entry_path.clone(), idx);
            entries.push(EntryMeta {
                path: entry_path,
                offset,
                len,
                nonce,
                plain_sha256,
            });
        }
        Ok(Self {
            pack_id,
            pack_version,
            path,
            payload_start,
            entries,
            by_path,
        })
    }

    pub fn has(&self, entry_path: &str) -> bool {
        is_valid_entry_path(entry_path) && self.by_path.contains_key(entry_path)
    }

    /// Decrypts and decompresses a single entry strictly in RAM using a direct file seek.
    pub fn read_entry(&self, entry_path: &str) -> Result<Vec<u8>, String> {
        if !is_valid_entry_path(entry_path) {
            return Err("Đường dẫn tài nguyên không hợp lệ.".into());
        }
        let &idx = self
            .by_path
            .get(entry_path)
            .ok_or_else(|| format!("Không tìm thấy tài nguyên '{entry_path}'."))?;
        let meta = &self.entries[idx];

        let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
        file.seek(SeekFrom::Start(self.payload_start + meta.offset))
            .map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; meta.len];
        file.read_exact(&mut buf).map_err(|e| e.to_string())?;

        let (enc_key, _) = derive_keys();
        let unbound = UnboundKey::new(&AES_256_GCM, &enc_key)
            .map_err(|_| "Lỗi khởi tạo khóa AES-256-GCM.")?;
        let key = LessSafeKey::new(unbound);
        let aad = entry_aad(&self.pack_id, &meta.path);
        let compressed = key
            .open_in_place(Nonce::assume_unique_for_key(meta.nonce), Aad::from(&aad), &mut buf)
            .map_err(|_| "Xác thực mã hóa tài nguyên thất bại.")?;

        let mut decoder = ZlibDecoder::new(&*compressed);
        let mut plain = Vec::new();
        decoder
            .read_to_end(&mut plain)
            .map_err(|_| "Giải nén tài nguyên thất bại.")?;

        if !meta.plain_sha256.is_empty() {
            let digest = format!("{:x}", Sha256::digest(&plain));
            if digest != meta.plain_sha256 {
                return Err("Checksum tài nguyên sau giải mã không khớp.".into());
            }
        }
        Ok(plain)
    }
}

/// Packs `(entry_path, plain_bytes)` pairs into an encrypted `.fgspack` v2 container.
#[allow(dead_code)]
pub fn pack_entries(
    pack_id: &str,
    pack_version: &str,
    items: &[(String, Vec<u8>)],
    out_file: &Path,
) -> Result<(u64, String), String> {
    if !is_valid_id(pack_id) {
        return Err(format!("packId không hợp lệ: {pack_id}"));
    }
    let (enc_key, mac_key) = derive_keys();
    let unbound = UnboundKey::new(&AES_256_GCM, &enc_key)
        .map_err(|_| "Lỗi khóa AES-256-GCM.")?;
    let key = LessSafeKey::new(unbound);
    let rng = SystemRandom::new();

    let mut payload = Vec::new();
    let mut meta_rows = Vec::with_capacity(items.len());
    for (entry_path, plain) in items {
        if !is_valid_entry_path(entry_path) {
            return Err(format!("Đường dẫn entry không hợp lệ: {entry_path}"));
        }
        let plain_sha256 = format!("{:x}", Sha256::digest(plain));
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(plain).map_err(|e| e.to_string())?;
        let mut buf = encoder.finish().map_err(|e| e.to_string())?;

        let mut nonce_bytes = [0u8; 12];
        rng.fill(&mut nonce_bytes)
            .map_err(|_| "Không tạo được nonce ngẫu nhiên.")?;
        let aad = entry_aad(pack_id, entry_path);
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::from(&aad),
            &mut buf,
        )
        .map_err(|_| "Mã hóa AES-256-GCM thất bại.")?;

        let offset = payload.len() as u64;
        let len = buf.len();
        payload.extend_from_slice(&buf);
        let nonce_hex: String = nonce_bytes.iter().map(|b| format!("{b:02x}")).collect();
        meta_rows.push(json!({
            "path": entry_path,
            "offset": offset,
            "len": len,
            "nonce": nonce_hex,
            "plainSha256": plain_sha256,
        }));
    }

    let header_bytes = serde_json::to_vec(&json!({
        "version": 2,
        "packId": pack_id,
        "packVersion": pack_version,
        "entries": meta_rows,
    }))
    .map_err(|e| e.to_string())?;

    let mut out = Vec::with_capacity(12 + header_bytes.len() + 32 + payload.len());
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(header_bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&header_bytes);
    let mac_signer = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
    let tag = hmac::sign(&mac_signer, &out);
    out.extend_from_slice(tag.as_ref());
    out.extend_from_slice(&payload);

    if let Some(parent) = out_file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(out_file, &out).map_err(|e| e.to_string())?;
    let digest = format!("{:x}", Sha256::digest(&out));
    Ok((out.len() as u64, digest))
}

/// Strictly single-season RAM-decryption vault.
/// Only `shared` + the 1 active season pack are loaded at any moment.
#[derive(Default)]
pub struct AssetVault {
    shared: Option<PackFile>,
    active_season: Option<String>,
    active_pack: Option<PackFile>,
    trees3d_meta: Vec<Tree3dMeta>,
    trees3d_by_id: HashMap<String, usize>,
}

impl AssetVault {
    pub fn load_active(
        &mut self,
        shared_path: PathBuf,
        season_id: &str,
        season_path: PathBuf,
    ) -> Result<(), String> {
        if !is_valid_id(season_id) {
            return Err("Mã mùa không hợp lệ.".into());
        }
        let shared = PackFile::open(shared_path)?;
        if shared.pack_id != "shared" {
            return Err("Gói shared.fgspack không đúng packId.".into());
        }
        let season_pack = PackFile::open(season_path)?;
        if season_pack.pack_id != season_id {
            return Err(format!(
                "Gói tài nguyên có packId='{}' không khớp mùa '{season_id}'.",
                season_pack.pack_id
            ));
        }

        let mut trees3d_meta = Vec::new();
        let mut trees3d_by_id = HashMap::new();
        if season_pack.has("trees3d_meta.json") {
            let raw = season_pack.read_entry("trees3d_meta.json")?;
            let rows: Vec<Tree3dMeta> = serde_json::from_slice(&raw)
                .map_err(|e| format!("trees3d_meta.json lỗi: {e}"))?;
            for row in rows {
                if is_valid_id(&row.id) {
                    let idx = trees3d_meta.len();
                    trees3d_by_id.insert(row.id.clone(), idx);
                    trees3d_meta.push(row);
                }
            }
        }

        self.shared = Some(shared);
        self.active_season = Some(season_id.to_owned());
        self.active_pack = Some(season_pack);
        self.trees3d_meta = trees3d_meta;
        self.trees3d_by_id = trees3d_by_id;
        Ok(())
    }

    pub fn clear(&mut self) {
        self.shared = None;
        self.active_season = None;
        self.active_pack = None;
        self.trees3d_meta.clear();
        self.trees3d_by_id.clear();
    }

    #[allow(dead_code)]
    pub fn is_ready(&self) -> bool {
        self.shared.is_some() && self.active_pack.is_some() && self.active_season.is_some()
    }

    pub fn active_season(&self) -> Option<&str> {
        self.active_season.as_deref()
    }

    pub fn read_asset(&self, key: &str) -> Result<Vec<u8>, String> {
        if let Some(pack) = &self.active_pack
            && pack.has(key)
        {
            return pack.read_entry(key);
        }
        if let Some(shared) = &self.shared
            && shared.has(key)
        {
            return shared.read_entry(key);
        }
        Err(format!("Không có tài nguyên '{key}' trong kho mùa hiện tại."))
    }

    pub fn read_active_entry(&self, key: &str) -> Result<Vec<u8>, String> {
        let pack = self
            .active_pack
            .as_ref()
            .ok_or("Chưa nạp gói tài nguyên mùa.")?;
        pack.read_entry(key)
    }

    pub fn read_shared_entry(&self, key: &str) -> Result<Vec<u8>, String> {
        let shared = self
            .shared
            .as_ref()
            .ok_or("Chưa nạp gói tài nguyên dùng chung.")?;
        shared.read_entry(key)
    }

    pub fn three_js(&self) -> Result<Vec<u8>, String> {
        self.read_shared_entry("three.min.js")
    }

    pub fn trees3d_catalog_entries(&self) -> Vec<Value> {
        self.trees3d_meta
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.id,
                    "vi": e.vi,
                    "group": e.group,
                    "src": e.thumb,
                    "is3d": true,
                })
            })
            .collect()
    }

    pub fn has_tree3d(&self, id: &str) -> bool {
        is_valid_id(id) && self.trees3d_by_id.contains_key(id)
    }

    pub fn tree3d_dimensions(&self, id: &str) -> (u32, u32) {
        self.trees3d_by_id
            .get(id)
            .map(|&idx| {
                let m = &self.trees3d_meta[idx];
                (m.width, m.height)
            })
            .unwrap_or((680, 960))
    }

    pub fn decrypt_tree3d(&self, requested_season: Option<&str>, id: &str) -> Result<Vec<u8>, String> {
        if !is_valid_id(id) {
            return Err("Mã cây 3D không hợp lệ.".into());
        }
        let active = self
            .active_season
            .as_deref()
            .ok_or("Chưa có mùa đang hoạt động.")?;
        if let Some(req) = requested_season
            && req != active
        {
            return Err("Mẫu cây 3D không thuộc mùa đang hoạt động.".into());
        }
        if !self.trees3d_by_id.contains_key(id) {
            return Err("Không tìm thấy mẫu cây 3D trong mùa hiện tại.".into());
        }
        self.read_active_entry(&format!("3d/{id}.js"))
    }
}

/// Checks available free disk space in bytes for the volume containing `path`.
#[cfg(windows)]
fn available_bytes(path: &Path) -> u64 {
    use std::os::windows::ffi::OsStrExt;
    let probe = if path.exists() {
        path.to_path_buf()
    } else {
        path.ancestors().find(|a| a.exists()).unwrap_or(path).to_path_buf()
    };
    let wide: Vec<u16> = probe.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free_avail: u64 = 0;
    let ok = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 { free_avail } else { 0 }
}

#[cfg(not(windows))]
fn available_bytes(_path: &Path) -> u64 {
    u64::MAX
}

/// Resolves the app's persistent data root (`vault`, `cache`, `updates`, `webview2`).
/// Uses `%LOCALAPPDATA%\FestivalGiftStudio` normally, or falls back to `<exe_dir>\.fgs-data`
/// when `%LOCALAPPDATA%` has < 128 MB free and the executable's volume has more space.
pub fn app_data_root() -> PathBuf {
    if let Some(custom) = std::env::var_os("FGS_DATA_DIR") {
        let p = PathBuf::from(custom);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    let local_base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let default_root = local_base.join("FestivalGiftStudio");
    const MIN_FREE_BYTES: u64 = 128 * 1024 * 1024;
    let local_free = available_bytes(&local_base);
    if local_free < MIN_FREE_BYTES
        && let Ok(exe) = std::env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        let exe_free = available_bytes(exe_dir);
        if exe_free > local_free && exe_free >= MIN_FREE_BYTES {
            let portable = exe_dir.join(".fgs-data");
            if fs::create_dir_all(&portable).is_ok() {
                return portable;
            }
        }
    }
    default_root
}

/// Vault storage directory (`<app_data_root>\vault`).
pub fn vault_dir() -> PathBuf {
    app_data_root().join("vault")
}

/// Windows DPAPI encryption bound to the current Windows user profile (used for API keys / secrets).
#[cfg(windows)]
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData},
        Foundation::LocalFree,
    };
    if plain.is_empty() {
        return Ok(Vec::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: plain.len() as u32,
        pbData: plain.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptProtectData(
            &input,
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err("DPAPI CryptProtectData thất bại.".into());
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as _);
    }
    Ok(result)
}

#[cfg(windows)]
pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData},
        Foundation::LocalFree,
    };
    if cipher.is_empty() {
        return Ok(Vec::new());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    let ok = unsafe {
        CryptUnprotectData(
            &input,
            std::ptr::null_mut(),
            std::ptr::null(),
            std::ptr::null_mut(),
            std::ptr::null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if ok == 0 || output.pbData.is_null() {
        return Err("DPAPI CryptUnprotectData thất bại.".into());
    }
    let result = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec() };
    unsafe {
        LocalFree(output.pbData as _);
    }
    Ok(result)
}

#[cfg(not(windows))]
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    Ok(plain.to_vec())
}

#[cfg(not(windows))]
pub fn dpapi_unprotect(cipher: &[u8]) -> Result<Vec<u8>, String> {
    Ok(cipher.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fgspack_v2_encrypts_decrypts_isolates_seasons_and_rejects_tampering() {
        let dir = std::env::temp_dir().join(format!("fgs-vault-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let shared_path = dir.join("shared.fgspack");
        let noel_path = dir.join("noel.fgspack");
        let tet_path = dir.join("tet.fgspack");

        pack_entries(
            "shared",
            "1.0.0",
            &[
                ("three.min.js".into(), b"/*THREE_LIB_SECRET*/".to_vec()),
                ("heart_star.png".into(), b"\x89PNG\r\n\x1a\nHEART".to_vec()),
                ("gifts.json".into(), br#"[{"id":"1","name":"Rose","coins":1}]"#.to_vec()),
            ],
            &shared_path,
        )
        .unwrap();

        let sample_js = b"window.__FGS_TREE_FACTORIES__['demo']=function(THREE){const SECRET_MARKER=1;};";
        pack_entries(
            "noel",
            "1.0.0",
            &[
                ("trees-0.png".into(), b"\x89PNG\r\n\x1a\nNOEL_TREE_0".to_vec()),
                (
                    "trees3d_meta.json".into(),
                    serde_json::to_vec(&json!([{
                        "id": "demo", "vi": "Cây mẫu 3D", "group": "classic",
                        "thumb": "seasons/noel/thumbs3d/demo.png", "width": 680, "height": 960
                    }]))
                    .unwrap(),
                ),
                ("3d/demo.js".into(), sample_js.to_vec()),
            ],
            &noel_path,
        )
        .unwrap();

        pack_entries(
            "tet",
            "1.0.0",
            &[
                ("seasons/tet/trees-0.png".into(), b"\x89PNG\r\n\x1a\nTET_TREE_0".to_vec()),
                (
                    "trees3d_meta.json".into(),
                    serde_json::to_vec(&json!([{
                        "id": "mai-vang", "vi": "Mai Vàng 3D", "group": "mai",
                        "thumb": "seasons/tet/thumbs3d/mai-vang.png", "width": 680, "height": 960
                    }]))
                    .unwrap(),
                ),
                ("3d/mai-vang.js".into(), b"/*TET_MAI_3D*/".to_vec()),
            ],
            &tet_path,
        )
        .unwrap();

        // Plaintext markers MUST NOT appear anywhere inside encrypted .fgspack files
        let raw_noel = fs::read(&noel_path).unwrap();
        assert!(!raw_noel.windows(13).any(|w| w == b"SECRET_MARKER"));
        assert!(!raw_noel.windows(11).any(|w| w == b"NOEL_TREE_0"));

        // Load Noel only -> Noel 2D+3D works, Tet does NOT exist
        let mut vault = AssetVault::default();
        vault.load_active(shared_path.clone(), "noel", noel_path.clone()).unwrap();
        assert_eq!(vault.active_season(), Some("noel"));
        assert_eq!(vault.read_asset("trees-0.png").unwrap(), b"\x89PNG\r\n\x1a\nNOEL_TREE_0");
        assert_eq!(vault.read_asset("heart_star.png").unwrap(), b"\x89PNG\r\n\x1a\nHEART");
        assert_eq!(vault.three_js().unwrap(), b"/*THREE_LIB_SECRET*/");
        assert_eq!(vault.decrypt_tree3d(Some("noel"), "demo").unwrap(), sample_js);
        assert!(vault.decrypt_tree3d(Some("tet"), "mai-vang").is_err());
        assert!(vault.read_asset("seasons/tet/trees-0.png").is_err());

        // Switch exclusively to Tet -> Tet works, Noel is completely unloaded
        vault.load_active(shared_path.clone(), "tet", tet_path.clone()).unwrap();
        assert_eq!(vault.active_season(), Some("tet"));
        assert!(vault.read_asset("trees-0.png").is_err());
        assert!(vault.decrypt_tree3d(Some("noel"), "demo").is_err());
        assert_eq!(vault.decrypt_tree3d(Some("tet"), "mai-vang").unwrap(), b"/*TET_MAI_3D*/");

        // Tamper 1 byte of payload -> AES-GCM authentication MUST fail
        let mut tampered = raw_noel.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        fs::write(&noel_path, &tampered).unwrap();
        let opened = PackFile::open(noel_path.clone()).unwrap();
        assert!(opened.read_entry("3d/demo.js").is_err());

        // Tamper 1 byte of header -> HMAC MUST reject on open
        let mut bad_hdr = raw_noel;
        bad_hdr[16] ^= 0x01;
        fs::write(&noel_path, &bad_hdr).unwrap();
        assert!(PackFile::open(noel_path).is_err());

        // DPAPI round-trip test
        let secret = b"euler_api_key_test_12345";
        let sealed = dpapi_protect(secret).unwrap();
        assert_ne!(sealed.as_slice(), secret);
        assert_eq!(dpapi_unprotect(&sealed).unwrap(), secret);

        let _ = fs::remove_dir_all(&dir);
    }
}
