//! Vault-backed single-season catalog, image dimension probing, and cached alpha masks.
//! All 2D/3D assets are decrypted strictly in RAM from `AssetVault`.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, RwLock},
};

use crate::{
    anchoring::AlphaMask,
    geom::{Pos2, Vec2, pos2, vec2},
    project::number,
    season::{SeasonSpec, is_safe_asset_key},
    vault::AssetVault,
};

const SEASON_GROUPS: [&str; 4] = ["trees", "stickers", "banners", "balls"];

fn normalize_season_catalog(raw: &Value, spec: &SeasonSpec) -> Value {
    let mut normalized = serde_json::Map::new();
    for group in SEASON_GROUPS {
        let items = raw[group]
            .as_array()
            .map(|rows| {
                rows.iter()
                    .filter_map(|item| {
                        let mut copy = item.as_object()?.clone();
                        if let Some(src) = copy.get("src").and_then(Value::as_str) {
                            if let Some(key) = spec.asset_key(src) {
                                copy.insert("src".into(), json!(key));
                            } else {
                                return None;
                            }
                        }
                        Some(Value::Object(copy))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        normalized.insert(group.into(), Value::Array(items));
    }
    Value::Object(normalized)
}

fn combine_catalog(
    season_catalog: &Value,
    shared_gifts: &Value,
    trees3d: &[Value],
    actors3d: &[Value],
) -> Value {
    let mut merged = season_catalog.as_object().cloned().unwrap_or_default();
    merged.insert("gifts".into(), shared_gifts.clone());
    merged.insert("trees3d".into(), json!(trees3d));
    merged.insert("actors3d".into(), json!(actors3d));
    Value::Object(merged)
}

pub struct Artwork {
    pub vault: Arc<RwLock<AssetVault>>,
    pub active_season: String,
    pub spec: SeasonSpec,
    pub catalog: Value,
    shared_gifts: Value,
    dimensions: HashMap<String, Option<(u32, u32)>>,
    tree_masks: HashMap<String, Option<Arc<AlphaMask>>>,
}

impl Artwork {
    /// Creates an empty artwork controller before the encrypted vault finishes syncing.
    pub fn empty(vault: Arc<RwLock<AssetVault>>, initial_season: &str) -> Self {
        let spec = SeasonSpec::builtin_for(initial_season);
        let empty_season = json!({"trees": [], "stickers": [], "banners": [], "balls": []});
        let catalog = combine_catalog(&empty_season, &json!([]), &[], &[]);
        Self {
            vault,
            active_season: spec.id.clone(),
            spec,
            catalog,
            shared_gifts: json!([]),
            dimensions: HashMap::new(),
            tree_masks: HashMap::new(),
        }
    }

    /// Reloads the active season's manifest, 2D catalog, 3D trees/actors, and shared gifts from `AssetVault`.
    pub fn reload_from_vault(&mut self) -> Result<(), String> {
        let (season_id, spec, raw_catalog, shared_gifts, trees3d, actors3d) = {
            let guard = self.vault.read().map_err(|_| "Lỗi khóa AssetVault.")?;
            let Some(sid) = guard.active_season().map(str::to_owned) else {
                return Err("AssetVault chưa nạp mùa hoạt động.".into());
            };
            let spec = guard
                .read_active_entry("manifest.json")
                .ok()
                .and_then(|bytes| SeasonSpec::from_manifest_bytes(&bytes).ok())
                .unwrap_or_else(|| SeasonSpec::builtin_for(&sid));
            let raw_catalog: Value = guard
                .read_active_entry("catalog.json")
                .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))?;
            let shared_gifts: Value = guard
                .read_shared_entry("gifts.json")
                .ok()
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .filter(|v: &Value| v.is_array())
                .unwrap_or_else(|| json!([]));
            let trees3d = guard.trees3d_catalog_entries();
            let actors3d = guard.actors3d_catalog_entries();
            (sid, spec, raw_catalog, shared_gifts, trees3d, actors3d)
        };

        let normalized = normalize_season_catalog(&raw_catalog, &spec);
        // Preserve live-merged TikTok room gifts if we already have more gifts than the default pack.
        let gifts = if self.shared_gifts.as_array().is_some_and(|a| !a.is_empty())
            && shared_gifts.as_array().is_none_or(|a| a.is_empty())
        {
            self.shared_gifts.clone()
        } else {
            shared_gifts
        };

        self.active_season = season_id;
        self.spec = spec;
        self.shared_gifts = gifts.clone();
        self.catalog = combine_catalog(&normalized, &gifts, &trees3d, &actors3d);
        self.load_cached_gifts();
        self.clear_cache();
        Ok(())
    }

    fn gifts_cache_path() -> std::path::PathBuf {
        crate::vault::app_data_root().join("tiktok-gifts-cache.json")
    }

    fn load_cached_gifts(&mut self) {
        let path = Self::gifts_cache_path();
        if let Ok(bytes) = fs::read(&path)
            && let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(&bytes)
            && !items.is_empty()
        {
            let _ = self.merge_live_gifts_inner(&items, false);
        }
    }

    fn save_cached_gifts(&self) {
        let path = Self::gifts_cache_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&self.shared_gifts) {
            let _ = fs::write(path, bytes);
        }
    }

    pub fn season_spec(&self) -> &SeasonSpec {
        &self.spec
    }

    pub fn set_shared_gifts(&mut self, gifts: Value) {
        if gifts.is_array() {
            self.shared_gifts = gifts.clone();
            self.catalog["gifts"] = gifts;
        }
    }

    /// Merges extra TikTok room gifts fetched during live connection into the gift catalog & persists cache.
    pub fn merge_live_gifts(&mut self, extra: &[Value]) -> usize {
        self.merge_live_gifts_inner(extra, true)
    }

    fn merge_live_gifts_inner(&mut self, extra: &[Value], persist: bool) -> usize {
        if extra.is_empty() {
            return 0;
        }
        let mut current = self
            .shared_gifts
            .as_array()
            .cloned()
            .unwrap_or_default();
        let mut by_id: HashMap<String, usize> = current
            .iter()
            .enumerate()
            .filter_map(|(i, g)| Some((g["id"].as_str()?.to_owned(), i)))
            .collect();
        let mut added = 0usize;
        let mut updated = false;
        for item in extra {
            let Some(id) = item["id"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            if let Some(&idx) = by_id.get(id) {
                let prev = &mut current[idx];
                if let Some(vi) = item["vi"].as_str().filter(|s| !s.is_empty())
                    && prev["vi"].as_str().unwrap_or("") != vi
                {
                    prev["vi"] = json!(vi);
                    updated = true;
                }
                if let Some(src) = item["src"].as_str().filter(|s| s.starts_with("https://"))
                    && prev["src"].as_str().unwrap_or("") != src
                {
                    prev["src"] = json!(src);
                    updated = true;
                }
                if let Some(c) = item["coins"].as_u64().filter(|&c| c > 0)
                    && prev["coins"].as_u64().unwrap_or(0) != c
                {
                    prev["coins"] = json!(c);
                    updated = true;
                }
            } else {
                by_id.insert(id.to_owned(), current.len());
                current.push(item.clone());
                added += 1;
            }
        }
        let merged = Value::Array(current);
        self.set_shared_gifts(merged);
        if persist && (added > 0 || updated) {
            self.save_cached_gifts();
        }
        added
    }

    /// Auto-learns any unseen TikTok gift arriving live in a stream and caches it permanently.
    pub fn learn_gift_from_event(&mut self, event: &crate::tiktok::Event) -> bool {
        if event.kind.trim_start_matches("tiktok.") != "gift" {
            return false;
        }
        let d = event.payload.get("data").filter(|v| v.is_object()).unwrap_or(&event.payload);
        let id = d["giftId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| d["giftId"].as_u64().map(|n| n.to_string()))
            .unwrap_or_default();
        let name = d["giftName"].as_str().unwrap_or("").trim();
        let src = d["giftPictureUrl"].as_str().unwrap_or("").trim();
        if id.is_empty() || name.is_empty() || !src.starts_with("https://") {
            return false;
        }
        let coins = d["diamondCount"].as_u64().unwrap_or(1).max(1);
        let exists = self.items("gifts").iter().any(|g| g["id"].as_str() == Some(id.as_str()));
        if exists {
            return false;
        }
        let item = json!({
            "id": id,
            "name": name,
            "vi": name,
            "coins": coins,
            "src": src,
        });
        self.merge_live_gifts(&[item]) > 0
    }

    pub fn tree_count(&self, season_id: &str) -> Option<usize> {
        if season_id == self.active_season {
            Some(self.items("trees").len())
        } else {
            None
        }
    }

    pub fn items(&self, group: &str) -> &[Value] {
        self.catalog[group].as_array().map_or(&[], Vec::as_slice)
    }

    pub fn source(&self, group: &str, index: usize) -> Option<&str> {
        self.items(group).get(index)?["src"].as_str()
    }

    pub fn has_tree3d(&self, id: &str) -> bool {
        self.vault.read().is_ok_and(|v| v.has_tree3d(id))
    }

    pub fn first_tree3d_id(&self) -> Option<String> {
        self.vault.read().ok().and_then(|v| v.first_tree3d_id())
    }

    pub fn tree3d_dimensions(&self, id: &str) -> (u32, u32) {
        self.vault
            .read()
            .map(|v| v.tree3d_dimensions(id))
            .unwrap_or((680, 960))
    }

    fn read_source_bytes(&self, source: &str) -> Option<Vec<u8>> {
        if let Some((header, data)) = source.split_once(',') {
            if !header.starts_with("data:image/") || !header.ends_with(";base64") {
                return None;
            }
            STANDARD.decode(data).ok()
        } else if let Some(name) = source.strip_prefix("media:") {
            if !crate::media::valid_name(name) {
                return None;
            }
            fs::read(crate::media::directory().join(name)).ok()
        } else {
            if !is_safe_asset_key(source) {
                return None;
            }
            self.vault.read().ok()?.read_asset(source).ok()
        }
    }

    fn decode_dimensions_and_mask(&mut self, source: &str) -> Option<((u32, u32), Option<Arc<AlphaMask>>)> {
        if let (Some(&Some(dims)), Some(mask)) = (self.dimensions.get(source), self.tree_masks.get(source)) {
            return Some((dims, mask.clone()));
        }
        let bytes = self.read_source_bytes(source)?;
        let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?;
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(96 * 1024 * 1024);
        reader.limits(limits);
        let rgba = reader.decode().ok()?.into_rgba8();
        let dims = (rgba.width(), rgba.height());
        let mask = Arc::new(AlphaMask::from_image(&rgba));
        self.dimensions.insert(source.to_owned(), Some(dims));
        self.tree_masks.insert(source.to_owned(), Some(mask.clone()));
        Some((dims, Some(mask)))
    }

    pub fn live_region(&mut self, project: &mut Value) -> Option<crate::live::Region> {
        if project["treeMode"] == "3d" {
            let req_id = project["tree3dId"].as_str().unwrap_or("");
            let resolved_id = if !req_id.is_empty() && self.has_tree3d(req_id) {
                Some(req_id.to_owned())
            } else {
                self.first_tree3d_id()
            };
            if let Some(id) = resolved_id {
                if project["tree3dId"].as_str() != Some(id.as_str()) {
                    project["tree3dId"] = json!(id);
                }
                let (w, h) = self.tree3d_dimensions(&id);
                let dims = vec2(w as f32, h as f32);
                project["treeImage"] = json!({"src": format!("3d:{id}"), "width": w, "height": h});
                let geometry = crate::interaction::tree_transform(project, dims).0;
                return Some(crate::live::Region { tree: geometry, mask: None });
            } else {
                // Active season has no 3D trees (e.g. Noel after legacy 3D removal): fall back cleanly to 2D.
                project["treeMode"] = json!("2d");
                project["tree3dId"] = Value::Null;
            }
        }
        let source = project["customTree"]["src"]
            .as_str()
            .or_else(|| self.source("trees", project["tree"].as_u64().unwrap_or(0) as usize))?
            .to_owned();
        let ((w, h), mask) = self.decode_dimensions_and_mask(&source)?;
        let dims = vec2(w as f32, h as f32);
        project["treeImage"] = json!({"src": source, "width": w, "height": h});
        if project["safePoly"].is_array() && project["safePolyTree"].is_null() {
            project["safePolyTree"] = json!(source);
        }
        let geometry = crate::interaction::tree_transform(project, dims).0;
        Some(crate::live::Region { tree: geometry, mask })
    }

    pub fn clear_cache(&mut self) {
        self.dimensions.clear();
        self.tree_masks.clear();
    }
}

#[allow(dead_code)]
pub fn object_size(object: &Value) -> Vec2 {
    let size = number(object, "size", 94.0).clamp(12.0, 1200.0);
    match object["type"].as_str() {
        Some("media") => {
            let aspect = number(object, "aspect", 1.0).clamp(0.01, 100.0);
            if aspect >= 1.0 {
                vec2(size, size / aspect)
            } else {
                vec2(size * aspect, size)
            }
        }
        Some("banner") => vec2(size, size * 0.25),
        Some("treeobj") => vec2(size * 0.7, size),
        _ => Vec2::splat(size),
    }
}

#[allow(dead_code)]
pub fn object_center(object: &Value) -> Pos2 {
    pos2(number(object, "x", 360.0), number(object, "y", 680.0))
}
