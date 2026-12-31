//! Encrypted 2D+3D Asset Vault (`.fgspack` v2: Zlib + AES-256-GCM + HMAC-SHA256)
//! plus User-Imported `.fgs3d` Encrypted Module Store and Windows DPAPI helpers.
//! All 2D PNG/WebP artwork, 3D thumbnails, Three.js r187 runtime, Unified 3D Stage engine,
//! Eteru V2 3D Tree & Lion Dance modules, and user-imported 3D modules stay encrypted on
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
    io::{Cursor, Read, Seek, SeekFrom, Write},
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

const MAX_USER_3D_BYTES: u64 = 25 * 1024 * 1024;
const MAX_USER_MODULE_JS_BYTES: usize = 8 * 1024 * 1024;
const MAX_USER_THUMB_BYTES: usize = 4 * 1024 * 1024;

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

pub fn mime_for_asset_key(key: &str) -> &'static str {
    let lower = key.to_ascii_lowercase();
    if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else {
        "image/png"
    }
}

pub fn is_supported_image_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.ends_with(".png") || lower.ends_with(".webp") || lower.ends_with(".jpg") || lower.ends_with(".jpeg")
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

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.chars() {
        let c = ch.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-').to_owned();
    if is_valid_id(&trimmed) {
        trimmed
    } else {
        fallback.to_owned()
    }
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
    #[serde(default = "default_3d_w")]
    pub width: u32,
    #[serde(default = "default_3d_h")]
    pub height: u32,
    #[serde(default, rename = "moduleId")]
    pub module_id: String,
    #[serde(default)]
    pub defaults: Value,
    #[serde(default, rename = "season")]
    pub season: String,
    #[serde(default, rename = "userImported")]
    pub user_imported: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Actor3dMeta {
    pub id: String,
    pub vi: String,
    pub group: String,
    pub thumb: String,
    #[serde(default, rename = "moduleId")]
    pub module_id: String,
    #[serde(default)]
    pub defaults: Value,
    #[serde(default, rename = "season")]
    pub season: String,
    #[serde(default, rename = "userImported")]
    pub user_imported: bool,
}

fn default_3d_w() -> u32 {
    680
}
fn default_3d_h() -> u32 {
    960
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

#[derive(Clone, Debug)]
struct UserModuleRecord {
    id: String,
    kind: String, // "tree3d" | "actor3d"
    season: String, // "tet" | "noel" | "any"
    pack: PackFile,
    tree_meta: Option<Tree3dMeta>,
    actor_meta: Option<Actor3dMeta>,
    thumb_entry: Option<String>,
    has_custom_js: bool,
}

/// Strictly single-season RAM-decryption vault + encrypted user-imported 3D module store.
/// Only `shared` + the 1 active season pack + user-imported `.fgs3d` modules are loaded.
#[derive(Default)]
pub struct AssetVault {
    shared: Option<PackFile>,
    active_season: Option<String>,
    active_pack: Option<PackFile>,
    trees3d_meta: Vec<Tree3dMeta>,
    trees3d_by_id: HashMap<String, usize>,
    actors3d_meta: Vec<Actor3dMeta>,
    actors3d_by_id: HashMap<String, usize>,
    user_modules: Vec<UserModuleRecord>,
    user_by_id: HashMap<String, usize>,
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
            for mut row in rows {
                if is_valid_id(&row.id) {
                    if row.module_id.is_empty() {
                        row.module_id = row.id.clone();
                    }
                    if row.season.is_empty() {
                        row.season = season_id.to_owned();
                    }
                    let idx = trees3d_meta.len();
                    trees3d_by_id.insert(row.id.clone(), idx);
                    trees3d_meta.push(row);
                }
            }
        }

        let mut actors3d_meta = Vec::new();
        let mut actors3d_by_id = HashMap::new();
        if season_pack.has("actors3d_meta.json") {
            let raw = season_pack.read_entry("actors3d_meta.json")?;
            let rows: Vec<Actor3dMeta> = serde_json::from_slice(&raw)
                .map_err(|e| format!("actors3d_meta.json lỗi: {e}"))?;
            for mut row in rows {
                if is_valid_id(&row.id) {
                    if row.module_id.is_empty() {
                        row.module_id = row.id.clone();
                    }
                    if row.season.is_empty() {
                        row.season = season_id.to_owned();
                    }
                    let idx = actors3d_meta.len();
                    actors3d_by_id.insert(row.id.clone(), idx);
                    actors3d_meta.push(row);
                }
            }
        }

        self.shared = Some(shared);
        self.active_season = Some(season_id.to_owned());
        self.active_pack = Some(season_pack);
        self.trees3d_meta = trees3d_meta;
        self.trees3d_by_id = trees3d_by_id;
        self.actors3d_meta = actors3d_meta;
        self.actors3d_by_id = actors3d_by_id;
        self.reload_user_modules();
        Ok(())
    }

    pub fn reload_user_modules(&mut self) {
        self.reload_user_modules_from(&user_3d_dir());
    }

    pub fn reload_user_modules_from(&mut self, dir: &Path) {
        self.user_modules.clear();
        self.user_by_id.clear();
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("fgsu3d"))
            .collect();
        paths.sort();

        for path in paths {
            let Ok(pack) = PackFile::open(path) else {
                continue;
            };
            let Ok(raw_manifest) = pack.read_entry("manifest.json") else {
                continue;
            };
            let Ok(m) = serde_json::from_slice::<Value>(&raw_manifest) else {
                continue;
            };
            let Some(id) = m["id"].as_str().filter(|s| is_valid_id(s)).map(str::to_owned) else {
                continue;
            };
            let kind = m["kind"].as_str().unwrap_or("").to_owned();
            if kind != "tree3d" && kind != "actor3d" {
                continue;
            }
            let season = m["season"].as_str().unwrap_or("any").to_owned();
            let vi = m["name"].as_str().filter(|s| !s.is_empty()).unwrap_or(&id).to_owned();
            let group = m["family"].as_str().filter(|s| !s.is_empty()).unwrap_or("custom").to_owned();
            let has_custom_js = pack.has("module.js");
            let module_id = m["moduleId"]
                .as_str()
                .filter(|s| is_valid_id(s))
                .map(str::to_owned)
                .unwrap_or_else(|| id.clone());
            let thumb_entry = m["thumb"]
                .as_str()
                .filter(|s| is_valid_entry_path(s) && is_supported_image_key(s) && pack.has(s))
                .map(str::to_owned);
            let thumb_key = thumb_entry
                .as_deref()
                .map(|t| format!("user3d/{id}/{t}"))
                .unwrap_or_default();
            let width = m["canvasBox"]["width"].as_u64().unwrap_or(680) as u32;
            let height = m["canvasBox"]["height"].as_u64().unwrap_or(960) as u32;
            let defaults = m.get("defaults").cloned().unwrap_or_else(|| json!({}));

            let (tree_meta, actor_meta) = if kind == "tree3d" {
                (
                    Some(Tree3dMeta {
                        id: id.clone(),
                        vi,
                        group,
                        thumb: thumb_key,
                        width,
                        height,
                        module_id,
                        defaults,
                        season: season.clone(),
                        user_imported: true,
                    }),
                    None,
                )
            } else {
                (
                    None,
                    Some(Actor3dMeta {
                        id: id.clone(),
                        vi,
                        group,
                        thumb: thumb_key,
                        module_id,
                        defaults,
                        season: season.clone(),
                        user_imported: true,
                    }),
                )
            };
            let idx = self.user_modules.len();
            self.user_by_id.insert(id.clone(), idx);
            self.user_modules.push(UserModuleRecord {
                id,
                kind,
                season,
                pack,
                tree_meta,
                actor_meta,
                thumb_entry,
                has_custom_js,
            });
        }
    }

    pub fn clear(&mut self) {
        self.shared = None;
        self.active_season = None;
        self.active_pack = None;
        self.trees3d_meta.clear();
        self.trees3d_by_id.clear();
        self.actors3d_meta.clear();
        self.actors3d_by_id.clear();
    }

    #[allow(dead_code)]
    pub fn is_ready(&self) -> bool {
        self.shared.is_some() && self.active_pack.is_some() && self.active_season.is_some()
    }

    pub fn active_season(&self) -> Option<&str> {
        self.active_season.as_deref()
    }

    pub fn read_asset(&self, key: &str) -> Result<Vec<u8>, String> {
        if let Some(rest) = key.strip_prefix("user3d/")
            && let Some((id, entry)) = rest.split_once('/')
            && let Some(&idx) = self.user_by_id.get(id)
        {
            let rec = &self.user_modules[idx];
            if rec.thumb_entry.as_deref() == Some(entry) {
                return rec.pack.read_entry(entry);
            }
        }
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
        self.read_shared_entry("three-r187.min.js")
            .or_else(|_| self.read_shared_entry("three.min.js"))
    }

    #[allow(dead_code)]
    pub fn stage3d_js(&self) -> Result<Vec<u8>, String> {
        self.read_shared_entry("fgs-3d-stage.js")
    }

    fn user_matches_active(&self, season: &str) -> bool {
        season.is_empty() || season == "any" || self.active_season.as_deref() == Some(season)
    }

    pub fn trees3d_catalog_entries(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self
            .trees3d_meta
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.id,
                    "vi": e.vi,
                    "group": e.group,
                    "src": e.thumb,
                    "moduleId": e.module_id,
                    "defaults": e.defaults,
                    "width": e.width,
                    "height": e.height,
                    "is3d": true,
                    "userImported": false,
                })
            })
            .collect();
        for rec in &self.user_modules {
            if rec.kind == "tree3d"
                && self.user_matches_active(&rec.season)
                && let Some(e) = &rec.tree_meta
            {
                out.push(json!({
                    "id": e.id,
                    "name": e.id,
                    "vi": e.vi,
                    "group": e.group,
                    "src": e.thumb,
                    "moduleId": e.module_id,
                    "defaults": e.defaults,
                    "width": e.width,
                    "height": e.height,
                    "is3d": true,
                    "userImported": true,
                }));
            }
        }
        out
    }

    pub fn actors3d_catalog_entries(&self) -> Vec<Value> {
        let mut out: Vec<Value> = self
            .actors3d_meta
            .iter()
            .map(|e| {
                json!({
                    "id": e.id,
                    "name": e.id,
                    "vi": e.vi,
                    "group": e.group,
                    "src": e.thumb,
                    "moduleId": e.module_id,
                    "defaults": e.defaults,
                    "is3d": true,
                    "userImported": false,
                })
            })
            .collect();
        for rec in &self.user_modules {
            if rec.kind == "actor3d"
                && self.user_matches_active(&rec.season)
                && let Some(e) = &rec.actor_meta
            {
                out.push(json!({
                    "id": e.id,
                    "name": e.id,
                    "vi": e.vi,
                    "group": e.group,
                    "src": e.thumb,
                    "moduleId": e.module_id,
                    "defaults": e.defaults,
                    "is3d": true,
                    "userImported": true,
                }));
            }
        }
        out
    }

    pub fn has_tree3d(&self, id: &str) -> bool {
        if !is_valid_id(id) {
            return false;
        }
        if self.trees3d_by_id.contains_key(id) {
            return true;
        }
        self.user_by_id
            .get(id)
            .and_then(|&i| self.user_modules.get(i))
            .is_some_and(|r| r.kind == "tree3d" && self.user_matches_active(&r.season))
    }

    pub fn first_tree3d_id(&self) -> Option<String> {
        if let Some(first) = self.trees3d_meta.first() {
            return Some(first.id.clone());
        }
        self.user_modules
            .iter()
            .find(|r| r.kind == "tree3d" && self.user_matches_active(&r.season))
            .map(|r| r.id.clone())
    }

    pub fn tree3d_dimensions(&self, id: &str) -> (u32, u32) {
        if let Some(&idx) = self.trees3d_by_id.get(id) {
            let m = &self.trees3d_meta[idx];
            return (m.width, m.height);
        }
        if let Some(&idx) = self.user_by_id.get(id)
            && let Some(m) = &self.user_modules[idx].tree_meta
        {
            return (m.width, m.height);
        }
        (680, 960)
    }

    /// Decrypts a 3D module JS strictly in RAM:
    /// 1) Active season pack (`3d/modules/<module_id>.js` or `3d/<module_id>.js`)
    /// 2) Encrypted user-imported `.fgsu3d` pack (`module.js`)
    pub fn decrypt_module3d(&self, module_id: &str) -> Result<Vec<u8>, String> {
        if !is_valid_id(module_id) {
            return Err("Mã mô-đun 3D không hợp lệ.".into());
        }
        if let Some(pack) = &self.active_pack {
            let mod_key = format!("3d/modules/{module_id}.js");
            if pack.has(&mod_key) {
                return pack.read_entry(&mod_key);
            }
            let legacy_key = format!("3d/{module_id}.js");
            if pack.has(&legacy_key) {
                return pack.read_entry(&legacy_key);
            }
        }
        if let Some(&idx) = self.user_by_id.get(module_id) {
            let rec = &self.user_modules[idx];
            if rec.has_custom_js && self.user_matches_active(&rec.season) {
                return rec.pack.read_entry("module.js");
            }
        }
        Err(format!("Không tìm thấy mô-đun 3D '{module_id}'."))
    }

    /// Backwards-compatible alias for tests & season-isolated lookup.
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
        let module_id = self
            .trees3d_by_id
            .get(id)
            .map(|&idx| self.trees3d_meta[idx].module_id.as_str())
            .or_else(|| {
                self.user_by_id
                    .get(id)
                    .and_then(|&idx| self.user_modules[idx].tree_meta.as_ref())
                    .map(|m| m.module_id.as_str())
            })
            .ok_or("Không tìm thấy mẫu cây 3D trong mùa hiện tại.")?;
        self.decrypt_module3d(module_id)
    }

    /// Imports either a standalone `.fgs3d` ZIP module (`manifest.json` + `module.js` + optional thumb)
    /// OR an Eteru `.vfx.json` draft preset, validates it, encrypts it into `<dest_dir>/<id>.fgsu3d`,
    /// and hot-reloads user modules into RAM.
    pub fn import_user_3d_into(&mut self, source_path: &Path, dest_dir: &Path) -> Result<Value, String> {
        let meta = fs::metadata(source_path)
            .map_err(|e| format!("Không đọc được tệp 3D: {e}"))?;
        if meta.len() == 0 || meta.len() > MAX_USER_3D_BYTES {
            return Err("Tệp 3D trống hoặc vượt quá giới hạn 25 MB.".into());
        }
        let raw = fs::read(source_path).map_err(|e| format!("Lỗi đọc tệp 3D: {e}"))?;
        let lower_name = source_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        // Support Eteru `.vfx.json` preset import seamlessly!
        if lower_name.ends_with(".vfx.json") || lower_name.ends_with(".json") {
            let doc: Value = serde_json::from_slice(&raw)
                .map_err(|e| format!("Tệp JSON Eteru không hợp lệ: {e}"))?;
            if doc["format"].as_str() != Some("eteru-vfx/1") {
                return Err("Tệp JSON không đúng định dạng Eteru (`eteru-vfx/1`). Hãy dùng tệp `.fgs3d` hoặc `.vfx.json`.".into());
            }
            let render_kind = doc["render"]["kind"].as_str().unwrap_or("");
            let params = doc["render"]["params"].clone();
            let raw_name = doc["name"].as_str().unwrap_or("Mẫu Eteru Import").trim();
            let slug = sanitize_slug(raw_name, "eteru-preset");
            let id = format!("user-{slug}");
            let (kind, module_id, family, defaults) = if render_kind == "mai"
                || (render_kind == "lan" && params["LionVisible"].as_i64() == Some(0))
            {
                let tf = params["TreeForm"].as_i64().unwrap_or(5);
                ("tree3d", "mai-eteru-v4", if tf >= 5 { "dao" } else { "mai" }, params)
            } else if render_kind == "lan" {
                (
                    "actor3d",
                    "lan-eteru-v4",
                    "lan",
                    json!({
                        "palette": params["LionPalette"].as_i64().unwrap_or(0),
                        "x3d": params["LionX"].as_f64().unwrap_or(1.29),
                        "y3d": params["LionY"].as_f64().unwrap_or(0.0),
                        "z3d": params["LionZ"].as_f64().unwrap_or(2.38),
                        "scale3d": params["LionScale"].as_f64().unwrap_or(0.282),
                        "yawDeg": params["LionYaw"].as_f64().unwrap_or(-20.0),
                        "activeClip": params["Clip"].as_i64().unwrap_or(25),
                    }),
                )
            } else {
                return Err(format!("Preset Eteru kind='{render_kind}' chưa được hỗ trợ trực tiếp; hãy đóng gói thành tệp `.fgs3d` bằng `tools/build_3d_module.mjs`."));
            };
            let manifest = json!({
                "schema": "fgs-3d-module/2",
                "id": id,
                "kind": kind,
                "season": self.active_season.as_deref().unwrap_or("tet"),
                "family": family,
                "name": raw_name,
                "moduleId": module_id,
                "defaults": defaults,
                "canvasBox": { "width": 680, "height": 960 }
            });
            let pack_id = format!("u3d-{id}");
            let out_path = dest_dir.join(format!("{id}.fgsu3d"));
            let entries = vec![(
                "manifest.json".to_owned(),
                serde_json::to_vec(&manifest).map_err(|e| e.to_string())?,
            )];
            pack_entries(&pack_id, "2.0.0", &entries, &out_path)?;
            self.reload_user_modules_from(dest_dir);
            return Ok(manifest);
        }

        // Standard `.fgs3d` ZIP package (`manifest.json` + `module.js` + optional thumb)
        let reader = Cursor::new(raw);
        let mut archive = zip::ZipArchive::new(reader)
            .map_err(|_| "Tệp `.fgs3d` không phải gói ZIP hợp lệ (hoặc dùng `.vfx.json` của Eteru).".to_owned())?;

        let manifest_bytes = read_zip_entry(&mut archive, "manifest.json", 512 * 1024)?;
        let mut manifest: Value = serde_json::from_slice(&manifest_bytes)
            .map_err(|e| format!("manifest.json trong `.fgs3d` lỗi: {e}"))?;
        if manifest["schema"].as_str() != Some("fgs-3d-module/2") {
            return Err("manifest.schema phải là `fgs-3d-module/2`.".into());
        }
        let raw_id = manifest["id"]
            .as_str()
            .filter(|s| is_valid_id(s))
            .ok_or("manifest.id trong `.fgs3d` không hợp lệ (chỉ gồm a-z, 0-9, '-', '_').")?
            .to_owned();
        let kind = manifest["kind"]
            .as_str()
            .filter(|&k| k == "tree3d" || k == "actor3d")
            .ok_or("manifest.kind phải là `tree3d` hoặc `actor3d`.")?
            .to_owned();
        if manifest["name"].as_str().is_none_or(|s| s.trim().is_empty()) {
            return Err("manifest.name không được để trống.".into());
        }

        let module_js = read_zip_entry(&mut archive, "module.js", MAX_USER_MODULE_JS_BYTES)?;
        if module_js.is_empty() {
            return Err("module.js trong `.fgs3d` bị rỗng.".into());
        }

        let mut items: Vec<(String, Vec<u8>)> = Vec::new();
        if let Some(thumb_name) = manifest["thumb"]
            .as_str()
            .filter(|s| is_valid_entry_path(s) && is_supported_image_key(s))
            .map(str::to_owned)
            && let Ok(thumb_bytes) = read_zip_entry(&mut archive, &thumb_name, MAX_USER_THUMB_BYTES)
        {
            items.push((thumb_name, thumb_bytes));
        } else {
            manifest["thumb"] = Value::Null;
        }
        if manifest["season"].as_str().is_none_or(|s| s.is_empty()) {
            manifest["season"] = json!("any");
        }
        items.push((
            "manifest.json".to_owned(),
            serde_json::to_vec(&manifest).map_err(|e| e.to_string())?,
        ));
        items.push(("module.js".to_owned(), module_js));

        // Prefix packId safely (max 64 chars)
        let pack_id = sanitize_slug(&format!("u3d-{raw_id}"), "u3d-custom");
        let out_path = dest_dir.join(format!("{raw_id}.fgsu3d"));
        pack_entries(&pack_id, "2.0.0", &items, &out_path)?;
        self.reload_user_modules_from(dest_dir);

        Ok(json!({
            "id": raw_id,
            "kind": kind,
            "name": manifest["name"],
            "family": manifest["family"].as_str().unwrap_or("custom"),
            "season": manifest["season"],
        }))
    }

    pub fn import_user_3d(&mut self, source_path: &Path) -> Result<Value, String> {
        let dir = user_3d_dir();
        self.import_user_3d_into(source_path, &dir)
    }

    pub fn delete_user_3d_from(&mut self, id: &str, dest_dir: &Path) -> Result<bool, String> {
        if !is_valid_id(id) {
            return Err("Mã mô-đun 3D không hợp lệ.".into());
        }
        let path = dest_dir.join(format!("{id}.fgsu3d"));
        let existed = path.is_file();
        if existed {
            fs::remove_file(&path).map_err(|e| format!("Không xóa được mô-đun 3D: {e}"))?;
        }
        self.reload_user_modules_from(dest_dir);
        Ok(existed)
    }

    pub fn delete_user_3d(&mut self, id: &str) -> Result<bool, String> {
        let dir = user_3d_dir();
        self.delete_user_3d_from(id, &dir)
    }
}

fn read_zip_entry<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    name: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, String> {
    let entry = archive
        .by_name(name)
        .map_err(|_| format!("Thiếu tệp `{name}` bên trong gói `.fgs3d`."))?;
    if entry.size() > max_bytes as u64 {
        return Err(format!("Tệp `{name}` vượt quá giới hạn dung lượng cho phép."));
    }
    let mut buf = Vec::with_capacity(entry.size().min(max_bytes as u64) as usize);
    entry
        .take((max_bytes + 1) as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Lỗi giải nén `{name}`: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!("Tệp `{name}` vượt quá giới hạn dung lượng."));
    }
    Ok(buf)
}

/// Checks available free disk space in bytes for the volume containing `path`.
#[cfg(windows)]
pub fn available_bytes(path: &Path) -> u64 {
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
pub fn available_bytes(_path: &Path) -> u64 {
    u64::MAX
}

/// Resolves the app's persistent data root (`vault`, `user-3d`, `cache`, `updates`, `webview2`).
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

/// Encrypted user-imported 3D modules directory (`<app_data_root>\user-3d`).
pub fn user_3d_dir() -> PathBuf {
    app_data_root().join("user-3d")
}

/// Windows DPAPI encryption bound to the current Windows user profile.
#[cfg(windows)]
pub fn dpapi_protect(plain: &[u8]) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData},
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
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData},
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

    fn make_fgs3d_zip(path: &Path, manifest: &Value, js: &[u8], thumb: Option<(&str, &[u8])>) {
        let file = File::create(path).unwrap();
        let mut z = zip::ZipWriter::new(file);
        let opts = zip::write::SimpleFileOptions::default();
        z.start_file("manifest.json", opts).unwrap();
        z.write_all(&serde_json::to_vec(manifest).unwrap()).unwrap();
        z.start_file("module.js", opts).unwrap();
        z.write_all(js).unwrap();
        if let Some((tname, tbytes)) = thumb {
            z.start_file(tname, opts).unwrap();
            z.write_all(tbytes).unwrap();
        }
        z.finish().unwrap();
    }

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
            "2.0.0",
            &[
                ("three-r187.min.js".into(), b"/*THREE_R187_SECRET*/".to_vec()),
                ("fgs-3d-stage.js".into(), b"/*FGS_STAGE3D*/".to_vec()),
                ("heart_star.png".into(), b"\x89PNG\r\n\x1a\nHEART".to_vec()),
                ("gifts.json".into(), br#"[{"id":"1","name":"Rose","coins":1}]"#.to_vec()),
            ],
            &shared_path,
        )
        .unwrap();

        pack_entries(
            "noel",
            "2.0.0",
            &[
                ("trees-0.png".into(), b"\x89PNG\r\n\x1a\nNOEL_TREE_0".to_vec()),
                ("trees3d_meta.json".into(), b"[]".to_vec()),
                ("actors3d_meta.json".into(), b"[]".to_vec()),
            ],
            &noel_path,
        )
        .unwrap();

        let sample_mai = b"/*MAI_ETERU_V4_SECRET*/";
        let sample_lan = b"/*LAN_ETERU_V4_SECRET*/";
        pack_entries(
            "tet",
            "2.0.0",
            &[
                ("seasons/tet/trees-0.png".into(), b"\x89PNG\r\n\x1a\nTET_TREE_0".to_vec()),
                (
                    "trees3d_meta.json".into(),
                    serde_json::to_vec(&json!([{
                        "id": "dao-long-thang", "vi": "Đào · Long thăng", "group": "dao",
                        "thumb": "seasons/tet/thumbs3d/tree-5.webp", "width": 680, "height": 960,
                        "moduleId": "mai-eteru-v4", "defaults": {"TreeForm": 5}
                    }]))
                    .unwrap(),
                ),
                (
                    "actors3d_meta.json".into(),
                    serde_json::to_vec(&json!([{
                        "id": "lan-do-son", "vi": "Lân · Đỏ son", "group": "lan",
                        "thumb": "seasons/tet/thumbs3d/lan-do-son.png",
                        "moduleId": "lan-eteru-v4", "defaults": {"palette": 0}
                    }]))
                    .unwrap(),
                ),
                ("3d/modules/mai-eteru-v4.js".into(), sample_mai.to_vec()),
                ("3d/modules/lan-eteru-v4.js".into(), sample_lan.to_vec()),
            ],
            &tet_path,
        )
        .unwrap();

        // Plaintext markers MUST NOT appear inside encrypted .fgspack
        let raw_tet = fs::read(&tet_path).unwrap();
        assert!(!raw_tet.windows(16).any(|w| w == b"MAI_ETERU_V4_SEC"));
        assert!(!raw_tet.windows(16).any(|w| w == b"LAN_ETERU_V4_SEC"));

        let mut vault = AssetVault::default();
        vault.load_active(shared_path.clone(), "tet", tet_path.clone()).unwrap();
        assert_eq!(vault.three_js().unwrap(), b"/*THREE_R187_SECRET*/");
        assert_eq!(vault.stage3d_js().unwrap(), b"/*FGS_STAGE3D*/");
        assert_eq!(vault.decrypt_tree3d(Some("tet"), "dao-long-thang").unwrap(), sample_mai);
        assert_eq!(vault.decrypt_module3d("lan-eteru-v4").unwrap(), sample_lan);
        assert_eq!(vault.actors3d_catalog_entries().len(), 1);

        // Switch to Noel -> clean 2D-only, Tet 3D completely unloaded
        vault.load_active(shared_path.clone(), "noel", noel_path.clone()).unwrap();
        assert_eq!(vault.trees3d_catalog_entries().len(), 0);
        assert!(vault.decrypt_module3d("mai-eteru-v4").is_err());
        assert!(vault.decrypt_module3d("lan-eteru-v4").is_err());

        // User-imported standalone .fgs3d module (encrypted on disk, decrypted in RAM)
        let user_dir = dir.join("user-3d");
        let import_zip = dir.join("custom-pine.fgs3d");
        make_fgs3d_zip(
            &import_zip,
            &json!({
                "schema": "fgs-3d-module/2",
                "id": "custom-pine",
                "kind": "tree3d",
                "season": "any",
                "family": "custom",
                "name": "Cây Tùng Tự Tạo",
                "thumb": "thumb.webp"
            }),
            b"/*USER_CUSTOM_3D_JS*/",
            Some(("thumb.webp", b"RIFF\x00\x00\x00\x00WEBP")),
        );
        vault.import_user_3d_into(&import_zip, &user_dir).unwrap();
        assert!(vault.has_tree3d("custom-pine"));
        assert_eq!(vault.decrypt_module3d("custom-pine").unwrap(), b"/*USER_CUSTOM_3D_JS*/");
        assert_eq!(vault.read_asset("user3d/custom-pine/thumb.webp").unwrap(), b"RIFF\x00\x00\x00\x00WEBP");

        // Ensure encrypted user file has zero plaintext leak
        let enc_user = fs::read(user_dir.join("custom-pine.fgsu3d")).unwrap();
        assert!(!enc_user.windows(16).any(|w| w == b"USER_CUSTOM_3D_J"));

        // Delete user module cleanly
        assert!(vault.delete_user_3d_from("custom-pine", &user_dir).unwrap());
        assert!(!vault.has_tree3d("custom-pine"));

        // Import Eteru .vfx.json preset directly
        let vfx_path = dir.join("Dao-01-Long-Thang.vfx.json");
        fs::write(
            &vfx_path,
            serde_json::to_vec(&json!({
                "format": "eteru-vfx/1",
                "name": "Dao 01 Preset",
                "render": { "kind": "lan", "params": { "TreeForm": 5, "LionVisible": 0, "FlowerCount": 9000 } }
            }))
            .unwrap(),
        )
        .unwrap();
        vault.load_active(shared_path.clone(), "tet", tet_path.clone()).unwrap();
        let imported_vfx = vault.import_user_3d_into(&vfx_path, &user_dir).unwrap();
        assert_eq!(imported_vfx["kind"], "tree3d");
        assert!(vault.has_tree3d(imported_vfx["id"].as_str().unwrap()));

        // Tamper 1 byte of the last entry (`3d/modules/lan-eteru-v4.js`) -> AES-GCM MUST fail
        let mut tampered = raw_tet.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        fs::write(&tet_path, &tampered).unwrap();
        let opened = PackFile::open(tet_path.clone()).unwrap();
        assert!(opened.read_entry("3d/modules/lan-eteru-v4.js").is_err());

        let _ = fs::remove_dir_all(&dir);
    }
}
