//! Console build tool for Festival Gift Studio Standalone v2.2+:
//! 1. `pack --src-assets <2d-assets-dir> --eteru-v2 <raw-assets/eteru-v2> --stage3d <native/src/stage3d/fgs-3d-stage.js> --out <dir> --version <2.0.0>`
//!    Encrypts all 2D PNGs, Three.js r187 runtime, Unified 3D Stage engine,
//!    10 Eteru V2 Mai/Đào 3D Trees, and 8 independent Lion Dance 3D presets into
//!    `shared-v<ver>.fgspack`, `noel-v<ver>.fgspack` (2D only — zero legacy 3D!), and `tet-v<ver>.fgspack`.
//! 2. `keygen --out <private.pk8>`
//! 3. `sign --key <private.pk8> --version <ver> --file <release.zip>`
#[allow(dead_code)]
#[path = "../vault.rs"]
mod vault;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ring::{
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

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
        b"WEBP",
        b"__FGS_3D_V2__",
        b"WebGLRenderer",
        b"LionRoot",
        b"MaiV3",
        b"CatmullRomCurve3",
        b"Mouth_Banner_Socket",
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

fn tet_trees3d_catalog() -> Vec<vault::Tree3dMeta> {
    let rows: &[(u8, &str, &str, &str)] = &[
        // 5 Đào cổ thụ (shown first as hero Tet V2 collection)
        (5, "dao-long-thang", "Đào · Long thăng", "dao"),
        (6, "dao-huyen-chi", "Đào · Huyền chi", "dao"),
        (7, "dao-ngu-phuc", "Đào · Ngũ phúc", "dao"),
        (8, "dao-hoanh-long", "Đào · Hoành long", "dao"),
        (9, "dao-vom-xuan", "Đào · Vòm xuân", "dao"),
        // 5 Mai vàng
        (0, "mai-co-thu", "Mai · Cổ thụ", "mai"),
        (1, "mai-truc-ba-tang", "Mai · Trực ba tầng", "mai"),
        (2, "mai-don-gio", "Mai · Đón gió", "mai"),
        (3, "mai-song-than", "Mai · Song thân", "mai"),
        (4, "mai-thac-hoa", "Mai · Thác hoa", "mai"),
    ];
    rows.iter()
        .map(|&(form, id, vi, group)| vault::Tree3dMeta {
            id: id.into(),
            vi: vi.into(),
            group: group.into(),
            thumb: format!("seasons/tet/thumbs3d/tree-{form}.webp"),
            width: 680,
            height: 960,
            module_id: "mai-eteru-v4".into(),
            defaults: json!({
                "TreeForm": form,
                "BranchGrowth": 5,
                "FlowerCount": 8000,
                "WindEnabled": 1,
                "WindStrength": 1,
                "WindDirection": 15,
                "GustFrequency": 3,
                "PetalFallEnabled": 1,
                "PetalDensity": 18,
                "AnimationSpeed": 1,
                "Bloom": 1
            }),
            season: "tet".into(),
            user_imported: false,
        })
        .collect()
}

fn tet_actors3d_catalog() -> Vec<vault::Actor3dMeta> {
    let palettes: &[(u8, &str, &str)] = &[
        (0, "lan-do-son", "Lân · Đỏ son"),
        (1, "lan-hoang-kim", "Lân · Hoàng kim"),
        (2, "lan-ngoc-bich", "Lân · Ngọc bích"),
        (3, "lan-bach-ngoc", "Lân · Bạch ngọc"),
        (4, "lan-hong-dao", "Lân · Hồng đào"),
        (5, "lan-lam-bao", "Lân · Lam bảo"),
        (6, "lan-tim-lan", "Lân · Tím lan"),
        (7, "lan-huyen-kim", "Lân · Huyền kim"),
    ];
    palettes
        .iter()
        .map(|&(idx, id, vi)| vault::Actor3dMeta {
            id: id.into(),
            vi: vi.into(),
            group: "lan".into(),
            thumb: format!("seasons/tet/thumbs3d/{id}.png"),
            module_id: "lan-eteru-v4".into(),
            defaults: json!({
                "palette": idx,
                "x3d": 1.29,
                "y3d": 0.0,
                "z3d": 2.38,
                "scale3d": 0.282,
                "yawDeg": -20,
                "activeClip": 25,
                "idleClip": 1,
                "loop": true
            }),
            season: "tet".into(),
            user_imported: false,
        })
        .collect()
}

fn cmd_pack(
    src_assets: &Path,
    eteru_v2: &Path,
    stage3d_path: &Path,
    out_dir: &Path,
    version: &str,
) -> Result<(), String> {
    fs::create_dir_all(out_dir).map_err(|e| e.to_string())?;

    let root_catalog: Value = serde_json::from_slice(
        &fs::read(src_assets.join("catalog.json")).map_err(|e| format!("catalog.json: {e}"))?,
    )
    .map_err(|e| e.to_string())?;

    // 1. SHARED PACK (Three.js 0.187.0 + Unified 3D Stage Engine + Heart Star + Shared Gifts)
    let gifts = root_catalog.get("gifts").cloned().unwrap_or_else(|| json!([]));
    let three_r187 = fs::read(eteru_v2.join("built/three-r187.min.js"))
        .map_err(|e| format!("built/three-r187.min.js: {e}"))?;
    let stage3d_js = fs::read(stage3d_path)
        .map_err(|e| format!("{}: {e}", stage3d_path.display()))?;
    let heart_star = fs::read(src_assets.join("heart_star.png"))
        .map_err(|e| format!("heart_star.png: {e}"))?;

    let shared_items = vec![
        ("three-r187.min.js".to_owned(), three_r187),
        ("fgs-3d-stage.js".to_owned(), stage3d_js),
        ("heart_star.png".to_owned(), heart_star),
        ("gifts.json".to_owned(), serde_json::to_vec(&gifts).map_err(|e| e.to_string())?),
    ];
    let shared_name = format!("shared-v{version}.fgspack");
    let shared_out = out_dir.join(&shared_name);
    let (shared_size, shared_sha) =
        vault::pack_entries("shared", version, &shared_items, &shared_out)?;
    assert_no_plaintext_leaks(&shared_out)?;

    // 2. NOEL PACK (Clean 2D only — ZERO legacy 3D models!)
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
    noel_items.push(("trees3d_meta.json".into(), b"[]".to_vec()));
    noel_items.push(("actors3d_meta.json".into(), b"[]".to_vec()));
    collect_pngs(src_assets, "", &mut noel_items)?;

    let noel_name = format!("noel-v{version}.fgspack");
    let noel_out = out_dir.join(&noel_name);
    let (noel_size, noel_sha) = vault::pack_entries("noel", version, &noel_items, &noel_out)?;
    assert_no_plaintext_leaks(&noel_out)?;

    // 3. TET PACK (2D Tet + brand-new Eteru V2 10 Trees 3D + independent Lion Dance 3D!)
    let mut tet_items: Vec<(String, Vec<u8>)> = Vec::new();
    let tet_manifest = fs::read(src_assets.join("seasons/tet/manifest.json"))
        .map_err(|e| format!("tet manifest: {e}"))?;
    let tet_catalog = fs::read(src_assets.join("seasons/tet/catalog.json"))
        .map_err(|e| format!("tet catalog: {e}"))?;
    tet_items.push(("manifest.json".into(), tet_manifest));
    tet_items.push(("catalog.json".into(), tet_catalog));
    collect_pngs(&src_assets.join("seasons/tet"), "seasons/tet", &mut tet_items)?;

    // Pack Eteru V2 tree & lion modules (completely separated)
    let mai_js = fs::read(eteru_v2.join("built/mai-eteru-v4.js"))
        .map_err(|e| format!("built/mai-eteru-v4.js: {e}"))?;
    let lan_js = fs::read(eteru_v2.join("built/lan-eteru-v4.js"))
        .map_err(|e| format!("built/lan-eteru-v4.js: {e}"))?;
    tet_items.push(("3d/modules/mai-eteru-v4.js".into(), mai_js));
    tet_items.push(("3d/modules/lan-eteru-v4.js".into(), lan_js));

    let tet_trees = tet_trees3d_catalog();
    let tet_actors = tet_actors3d_catalog();
    tet_items.push((
        "trees3d_meta.json".into(),
        serde_json::to_vec(&tet_trees).map_err(|e| e.to_string())?,
    ));
    tet_items.push((
        "actors3d_meta.json".into(),
        serde_json::to_vec(&tet_actors).map_err(|e| e.to_string())?,
    ));

    // Pack 10 tree thumbnails (.webp) + 8 lion palette thumbnails (.png)
    for i in 0..10 {
        let name = format!("tree-{i}.webp");
        let bytes = fs::read(eteru_v2.join("thumbs").join(&name))
            .map_err(|e| format!("thumbs/{name}: {e}"))?;
        tet_items.push((format!("seasons/tet/thumbs3d/{name}"), bytes));
    }
    for actor in &tet_actors {
        let file_name = format!("{}.png", actor.id);
        let bytes = fs::read(eteru_v2.join("thumbs").join(&file_name))
            .map_err(|e| format!("thumbs/{file_name}: {e}"))?;
        tet_items.push((actor.thumb.clone(), bytes));
    }

    let tet_name = format!("tet-v{version}.fgspack");
    let tet_out = out_dir.join(&tet_name);
    let (tet_size, tet_sha) = vault::pack_entries("tet", version, &tet_items, &tet_out)?;
    assert_no_plaintext_leaks(&tet_out)?;

    // Round-trip verify all 3 packs in AssetVault
    let mut v = vault::AssetVault::default();
    v.load_active(shared_out.clone(), "noel", noel_out.clone())?;
    assert!(!v.three_js()?.is_empty());
    assert!(!v.stage3d_js()?.is_empty());
    assert_eq!(v.trees3d_catalog_entries().len(), 0);
    assert!(v.decrypt_module3d("mai-eteru-v4").is_err());

    v.load_active(shared_out.clone(), "tet", tet_out.clone())?;
    assert_eq!(v.trees3d_catalog_entries().len(), 10);
    assert_eq!(v.actors3d_catalog_entries().len(), 8);
    assert!(!v.decrypt_tree3d(Some("tet"), "dao-long-thang")?.is_empty());
    assert!(!v.decrypt_tree3d(Some("tet"), "mai-co-thu")?.is_empty());
    assert!(!v.decrypt_module3d("lan-eteru-v4")?.is_empty());
    assert!(!v.read_asset("seasons/tet/thumbs3d/tree-5.webp")?.is_empty());
    assert!(!v.read_asset("seasons/tet/thumbs3d/lan-do-son.png")?.is_empty());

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
            "trees3d": 0,
            "actors3d": 0,
            "size": noel_size,
            "sha256": noel_sha
        },
        "tet": {
            "file": tet_name,
            "entries": tet_items.len(),
            "trees3d": tet_trees.len(),
            "actors3d": tet_actors.len(),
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
            let eteru = PathBuf::from(flag_value(&args, "--eteru-v2")?);
            let stage = PathBuf::from(flag_value(&args, "--stage3d")?);
            let out = PathBuf::from(flag_value(&args, "--out")?);
            let ver = flag_value(&args, "--version").unwrap_or_else(|_| "2.0.0".into());
            cmd_pack(&src, &eteru, &stage, &out, &ver)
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
            "Usage:\n  pack-vault pack --src-assets <dir> --eteru-v2 <dir> --stage3d <fgs-3d-stage.js> --out <dir> --version <2.0.0>\n  pack-vault keygen --out <private.pk8>\n  pack-vault sign --key <private.pk8> --version <ver> --file <release.zip>".into(),
        ),
    };
    if let Err(err) = res {
        eprintln!("pack-vault error: {err}");
        std::process::exit(1);
    }
}
