//! Console build tool for Festival Gift Studio Standalone:
//! 1. `pack --src-assets <dir> --out <dir> --version <1.0.0>`
//!    Encrypts all 2D PNGs, catalogs, thumbnails, `three.min.js`, and 43 3D models into
//!    `shared-v<ver>.fgspack`, `noel-v<ver>.fgspack`, and `tet-v<ver>.fgspack`.
//! 2. `keygen --out <private.pk8>`
//!    Generates an Ed25519 PKCS#8 release signing keypair and prints its Base64 public key.
//! 3. `sign --key <private.pk8> --version <ver> --file <release.zip>`
//!    Computes SHA-256 + Ed25519 signature for `config/version.json`.
#[allow(dead_code)]
#[path = "../vault.rs"]
mod vault;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use flate2::read::ZlibDecoder;
use ring::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hmac,
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

// Legacy v1 `trees3d.fgs3d` constants (strictly for reading existing v1 source bundles during pack)
const V1_MAGIC: &[u8; 8] = b"FGS3D\x01\x00\x00";
const V1_APP_ID: &str = "40206e77-19b3-47bb-8720-282df1d75621";
const V1_KEY_ID: &str = "9ca0c7df2b51342909df86d89a7b5c52b8d782796b7d52426f99c7d4d39236d1";
const V1_SHARD_A: [u8; 16] = [
    0x9f, 0x3b, 0x71, 0xc4, 0x52, 0xe8, 0x19, 0xa6,
    0x4d, 0x82, 0xf0, 0x63, 0x1e, 0xb7, 0x2c, 0x95,
];
const V1_SHARD_B: [u8; 16] = [
    0x44, 0xda, 0x0f, 0x88, 0x37, 0x6c, 0xe1, 0x55,
    0x9a, 0x23, 0x7f, 0xc0, 0xb2, 0x49, 0x18, 0xef,
];

fn v1_derive_keys() -> ([u8; 32], [u8; 32]) {
    let mut mixed = [0u8; 16];
    for i in 0..16 {
        mixed[i] = V1_SHARD_A[i] ^ V1_SHARD_B[15 - i].rotate_left(3);
    }
    let mut enc_hash = Sha256::new();
    enc_hash.update(b"FGS3D-ENC-v1|");
    enc_hash.update(V1_APP_ID.as_bytes());
    enc_hash.update(b"|");
    enc_hash.update(V1_KEY_ID.as_bytes());
    enc_hash.update(mixed);
    let enc_key: [u8; 32] = enc_hash.finalize().into();

    let mut mac_hash = Sha256::new();
    mac_hash.update(b"FGS3D-MAC-v1|");
    mac_hash.update(enc_key);
    mac_hash.update(V1_SHARD_B);
    let mac_key: [u8; 32] = mac_hash.finalize().into();
    (enc_key, mac_key)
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

fn decrypt_v1_trees3d(fgs3d_path: &Path) -> Result<(Vec<vault::Tree3dMeta>, Vec<(String, Vec<u8>)>), String> {
    let bytes = fs::read(fgs3d_path).map_err(|e| format!("{}: {e}", fgs3d_path.display()))?;
    if bytes.len() < 44 || &bytes[..8] != V1_MAGIC {
        return Err(format!("Invalid v1 fgs3d magic in {}", fgs3d_path.display()));
    }
    let header_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    let mac_start = 12 + header_len;
    let payload_start = mac_start + 32;
    let (enc_key, mac_key) = v1_derive_keys();
    let verifier = hmac::Key::new(hmac::HMAC_SHA256, &mac_key);
    hmac::verify(&verifier, &bytes[..mac_start], &bytes[mac_start..payload_start])
        .map_err(|_| "HMAC mismatch on v1 trees3d.fgs3d")?;

    let header: Value = serde_json::from_slice(&bytes[12..mac_start]).map_err(|e| e.to_string())?;
    let rows = header["entries"].as_array().ok_or("Missing v1 entries")?;
    let unbound = UnboundKey::new(&AES_256_GCM, &enc_key).map_err(|_| "AES key error")?;
    let key = LessSafeKey::new(unbound);

    let mut metas = Vec::with_capacity(rows.len());
    let mut js_entries = Vec::with_capacity(rows.len());
    for row in rows {
        let id = row["id"].as_str().ok_or("missing id")?.to_owned();
        let vi = row["vi"].as_str().unwrap_or(&id).to_owned();
        let group = row["group"].as_str().unwrap_or("classic").to_owned();
        let thumb = row["thumb"].as_str().unwrap_or("").to_owned();
        let width = row["width"].as_u64().unwrap_or(680) as u32;
        let height = row["height"].as_u64().unwrap_or(960) as u32;
        let offset = row["offset"].as_u64().ok_or("missing offset")? as usize;
        let len = row["len"].as_u64().ok_or("missing len")? as usize;
        let nonce = row["nonce"].as_str().and_then(decode_hex_12).ok_or("bad nonce")?;

        let mut buf = bytes[payload_start + offset..payload_start + offset + len].to_vec();
        let aad = format!("FGS3D:v1|{V1_APP_ID}|{id}").into_bytes();
        let compressed = key
            .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(&aad), &mut buf)
            .map_err(|_| format!("AES decrypt failed for v1 3D tree '{id}'"))?;
        let mut dec = ZlibDecoder::new(&*compressed);
        let mut plain = Vec::new();
        dec.read_to_end(&mut plain).map_err(|e| e.to_string())?;

        metas.push(vault::Tree3dMeta {
            id: id.clone(),
            vi,
            group,
            thumb,
            width,
            height,
        });
        js_entries.push((format!("3d/{id}.js"), plain));
    }
    Ok((metas, js_entries))
}

fn collect_pngs(dir: &Path, key_prefix: &str, out: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok())
        .collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.ends_with(".png") || name == "heart_star.png" {
            continue;
        }
        let key = if key_prefix.is_empty() {
            name.to_owned()
        } else {
            format!("{key_prefix}/{name}")
        };
        let data = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        out.push((key, data));
    }
    Ok(())
}

fn assert_no_plaintext_leaks(path: &Path) -> Result<(), String> {
    let raw = fs::read(path).map_err(|e| e.to_string())?;
    let forbidden: &[&[u8]] = &[
        b"\x89PNG\r\n\x1a\n",
        b"STAR_GOLDS",
        b"garlandPoint",
        b"__FGS_TREE_FACTORIES__",
        b"WebGLRenderer",
    ];
    for marker in forbidden {
        if raw.windows(marker.len()).any(|w| w == *marker) {
            return Err(format!(
                "SECURITY LEAK: plaintext marker {:?} found inside {}",
                String::from_utf8_lossy(marker),
                path.display()
            ));
        }
    }
    Ok(())
}

fn cmd_pack(src_assets: &Path, out_dir: &Path, version: &str) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;

    let root_catalog: Value = serde_json::from_slice(
        &fs::read(src_assets.join("catalog.json")).map_err(|e| format!("catalog.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;

    // 1. SHARED PACK
    let gifts = root_catalog
        .get("gifts")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let three_js = fs::read(src_assets.join("seasons/noel/three.min.js"))
        .map_err(|e| format!("three.min.js: {e}"))?;
    let heart_star = fs::read(src_assets.join("heart_star.png"))
        .map_err(|e| format!("heart_star.png: {e}"))?;
    let shared_items = vec![
        ("three.min.js".to_owned(), three_js),
        ("heart_star.png".to_owned(), heart_star),
        ("gifts.json".to_owned(), serde_json::to_vec(&gifts).map_err(|e| e.to_string())?),
    ];
    let shared_name = format!("shared-v{version}.fgspack");
    let shared_out = out_dir.join(&shared_name);
    let (shared_size, shared_sha) =
        vault::pack_entries("shared", version, &shared_items, &shared_out)?;
    assert_no_plaintext_leaks(&shared_out)?;

    // 2. NOEL PACK
    let mut noel_items: Vec<(String, Vec<u8>)> = Vec::new();
    let noel_manifest = fs::read(src_assets.join("seasons/noel/manifest.json"))
        .map_err(|e| format!("noel manifest: {e}"))?;
    let noel_catalog = json!({
        "trees": root_catalog["trees"],
        "stickers": root_catalog["stickers"],
        "banners": root_catalog["banners"],
        "balls": root_catalog["balls"],
    });
    noel_items.push(("manifest.json".into(), noel_manifest));
    noel_items.push((
        "catalog.json".into(),
        serde_json::to_vec(&noel_catalog).map_err(|e| e.to_string())?,
    ));
    collect_pngs(src_assets, "", &mut noel_items)?;
    collect_pngs(&src_assets.join("seasons/noel/thumbs3d"), "seasons/noel/thumbs3d", &mut noel_items)?;
    let (noel_3d_meta, mut noel_3d_js) = decrypt_v1_trees3d(&src_assets.join("seasons/noel/trees3d.fgs3d"))?;
    noel_items.push((
        "trees3d_meta.json".into(),
        serde_json::to_vec(&noel_3d_meta).map_err(|e| e.to_string())?,
    ));
    noel_items.append(&mut noel_3d_js);

    let noel_name = format!("noel-v{version}.fgspack");
    let noel_out = out_dir.join(&noel_name);
    let (noel_size, noel_sha) = vault::pack_entries("noel", version, &noel_items, &noel_out)?;
    assert_no_plaintext_leaks(&noel_out)?;

    // 3. TET PACK
    let mut tet_items: Vec<(String, Vec<u8>)> = Vec::new();
    let tet_manifest = fs::read(src_assets.join("seasons/tet/manifest.json"))
        .map_err(|e| format!("tet manifest: {e}"))?;
    let tet_catalog = fs::read(src_assets.join("seasons/tet/catalog.json"))
        .map_err(|e| format!("tet catalog: {e}"))?;
    tet_items.push(("manifest.json".into(), tet_manifest));
    tet_items.push(("catalog.json".into(), tet_catalog));
    collect_pngs(&src_assets.join("seasons/tet"), "seasons/tet", &mut tet_items)?;
    collect_pngs(&src_assets.join("seasons/tet/thumbs3d"), "seasons/tet/thumbs3d", &mut tet_items)?;
    let (tet_3d_meta, mut tet_3d_js) = decrypt_v1_trees3d(&src_assets.join("seasons/tet/trees3d.fgs3d"))?;
    tet_items.push((
        "trees3d_meta.json".into(),
        serde_json::to_vec(&tet_3d_meta).map_err(|e| e.to_string())?,
    ));
    tet_items.append(&mut tet_3d_js);

    let tet_name = format!("tet-v{version}.fgspack");
    let tet_out = out_dir.join(&tet_name);
    let (tet_size, tet_sha) = vault::pack_entries("tet", version, &tet_items, &tet_out)?;
    assert_no_plaintext_leaks(&tet_out)?;

    // Round-trip verify all 3 packs by opening in AssetVault
    let mut v = vault::AssetVault::default();
    v.load_active(shared_out.clone(), "noel", noel_out.clone())?;
    assert!(!v.three_js()?.is_empty());
    assert!(!v.read_asset("trees-0.png")?.is_empty());
    assert!(!v.decrypt_tree3d(Some("noel"), "truyen-thong")?.is_empty());
    v.load_active(shared_out.clone(), "tet", tet_out.clone())?;
    assert!(!v.read_asset("seasons/tet/trees-0.png")?.is_empty());
    assert!(!v.decrypt_tree3d(Some("tet"), "mai-truc-kim")?.is_empty());

    let manifest = json!({
        "assetVersion": version,
        "shared": {
            "file": shared_name,
            "entries": shared_items.len(),
            "size": shared_size,
            "sha256": shared_sha
        },
        "noel": {
            "file": noel_name,
            "entries": noel_items.len(),
            "trees3d": noel_3d_meta.len(),
            "size": noel_size,
            "sha256": noel_sha
        },
        "tet": {
            "file": tet_name,
            "entries": tet_items.len(),
            "trees3d": tet_3d_meta.len(),
            "size": tet_size,
            "sha256": tet_sha
        }
    });
    fs::write(
        out_dir.join("pack-manifest.json"),
        serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("{}", serde_json::to_string_pretty(&manifest).unwrap());
    Ok(())
}

fn cmd_keygen(out_path: &Path) -> Result<(), String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "Failed to generate Ed25519 keypair")?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "Failed to parse generated PKCS#8")?;
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(out_path, pkcs8.as_ref()).map_err(|e| e.to_string())?;
    let pub_b64 = STANDARD.encode(pair.public_key().as_ref());
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "privateKeyPath": out_path.display().to_string(),
            "publicKeyBase64": pub_b64,
        }))
        .unwrap()
    );
    Ok(())
}

fn cmd_sign(key_path: &Path, version: &str, file_path: &Path) -> Result<(), String> {
    let pkcs8 = fs::read(key_path).map_err(|e| format!("{}: {e}", key_path.display()))?;
    let pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| "Invalid Ed25519 PKCS#8 private key")?;
    let size = fs::metadata(file_path)
        .map_err(|e| format!("{}: {e}", file_path.display()))?
        .len();
    let sha256 = vault::sha256_file(file_path)?;
    let message = format!("FGS-RELEASE-v1|{version}|{sha256}|{size}");
    let sig = pair.sign(message.as_bytes());
    let sig_b64 = STANDARD.encode(sig.as_ref());
    let pub_b64 = STANDARD.encode(pair.public_key().as_ref());
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "version": version,
            "file": file_path.file_name().and_then(|n| n.to_str()).unwrap_or(""),
            "size": size,
            "sha256": sha256,
            "signature": sig_b64,
            "publicKeyBase64": pub_b64,
        }))
        .unwrap()
    );
    Ok(())
}

fn flag_value(args: &[String], flag: &str) -> Result<String, String> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].clone())
        .ok_or_else(|| format!("Missing required flag {flag}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("pack") => (|| {
            let src = PathBuf::from(flag_value(&args, "--src-assets")?);
            let out = PathBuf::from(flag_value(&args, "--out")?);
            let ver = flag_value(&args, "--version").unwrap_or_else(|_| "1.0.0".into());
            cmd_pack(&src, &out, &ver)
        })(),
        Some("keygen") => (|| {
            let out = PathBuf::from(flag_value(&args, "--out")?);
            cmd_keygen(&out)
        })(),
        Some("sign") => (|| {
            let key = PathBuf::from(flag_value(&args, "--key")?);
            let ver = flag_value(&args, "--version")?;
            let file = PathBuf::from(flag_value(&args, "--file")?);
            cmd_sign(&key, &ver, &file)
        })(),
        _ => Err(
            "Usage:\n  pack-vault pack --src-assets <dir> --out <dir> --version <1.0.0>\n  pack-vault keygen --out <private.pk8>\n  pack-vault sign --key <private.pk8> --version <ver> --file <release.zip>".into(),
        ),
    };
    if let Err(err) = res {
        eprintln!("pack-vault error: {err}");
        std::process::exit(1);
    }
}
