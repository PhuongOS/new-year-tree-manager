//! Data-driven season registry and contract for multi-theme libraries (Noel, Tet, ...).
use serde_json::Value;
use std::{
    fs,
    path::{Component, Path, PathBuf},
};

pub const DEFAULT_SEASON_ID: &str = "noel";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeasonLabels {
    pub display_name: String,
    pub panel_title: String,
    pub tree_label: String,
    pub ornament_tab: String,
    pub replace_gift: String,
    pub attach_tree: String,
    pub live_subtitle: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeasonSpec {
    pub id: String,
    pub schema_version: u32,
    pub flag_key: String,
    pub order: u32,
    pub assets_subdir: Option<String>,
    pub catalog_file: String,
    pub labels: SeasonLabels,
}

impl SeasonSpec {
    pub fn builtin_noel() -> Self {
        Self {
            id: DEFAULT_SEASON_ID.into(),
            schema_version: 1,
            flag_key: "fgs_season_noel".into(),
            order: 0,
            assets_subdir: None,
            catalog_file: "catalog.json".into(),
            labels: SeasonLabels {
                display_name: "Noel".into(),
                panel_title: "Trang trí Noel".into(),
                tree_label: "Cây Noel".into(),
                ornament_tab: "Châu".into(),
                replace_gift: "Thay quà trong châu đã chọn".into(),
                attach_tree: "Bám theo cây Noel".into(),
                live_subtitle: "Quản lý quà tặng, tương tác và hiệu ứng trên cây Noel.".into(),
            },
        }
    }

    pub fn builtin_tet() -> Self {
        Self {
            id: "tet".into(),
            schema_version: 1,
            flag_key: "fgs_season_tet".into(),
            order: 1,
            assets_subdir: Some("seasons/tet".into()),
            catalog_file: "catalog.json".into(),
            labels: SeasonLabels {
                display_name: "Tết".into(),
                panel_title: "Trang trí Tết".into(),
                tree_label: "Cây Tết".into(),
                ornament_tab: "Trang trí".into(),
                replace_gift: "Thay quà trong mục trang trí đã chọn".into(),
                attach_tree: "Bám theo cây Tết".into(),
                live_subtitle: "Quản lý quà tặng, tương tác và hiệu ứng trên cây Tết.".into(),
            },
        }
    }

    pub fn builtin_for(id: &str) -> Self {
        match id {
            "tet" => Self::builtin_tet(),
            _ => Self::builtin_noel(),
        }
    }

    pub fn from_manifest_bytes(bytes: &[u8]) -> Result<Self, String> {
        let value: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        Self::from_manifest(&value)
    }

    /// Relative asset key (using `/` separators) inside the shared assets root.
    pub fn asset_key(&self, filename: &str) -> Option<String> {
        if !is_safe_filename(filename) {
            return None;
        }
        match &self.assets_subdir {
            Some(subdir) => Some(format!("{subdir}/{filename}")),
            None => Some(filename.to_owned()),
        }
    }

    #[allow(dead_code)]
    pub fn catalog_path(&self, assets_root: &Path) -> PathBuf {
        match &self.assets_subdir {
            Some(subdir) => assets_root.join(subdir).join(&self.catalog_file),
            None => assets_root.join(&self.catalog_file),
        }
    }

    fn from_manifest(value: &Value) -> Result<Self, String> {
        let id = required_str(value, "id")?;
        if !is_valid_id(id) {
            return Err(format!("Mã mùa không hợp lệ: {id}"));
        }
        let flag_key = required_str(value, "flagKey")?;
        if !is_valid_id(flag_key) {
            return Err(format!("Cờ LPS không hợp lệ: {flag_key}"));
        }
        let schema_version = value["schemaVersion"].as_u64().unwrap_or(1) as u32;
        if schema_version != 1 {
            return Err(format!("Không hỗ trợ schemaVersion={schema_version} cho mùa {id}"));
        }
        let order = value["order"].as_u64().unwrap_or(100) as u32;
        let assets_subdir = match value.get("assetsSubdir") {
            None | Some(Value::Null) => None,
            Some(Value::String(subdir)) if subdir.is_empty() => None,
            Some(Value::String(subdir)) => {
                let normalized = normalize_rel_dir(subdir)
                    .ok_or_else(|| format!("Thư mục tài nguyên không an toàn: {subdir}"))?;
                Some(normalized)
            }
            _ => return Err(format!("assetsSubdir không hợp lệ ở mùa {id}")),
        };
        let catalog_file = value["catalogFile"].as_str().unwrap_or("catalog.json");
        if !is_safe_filename(catalog_file) {
            return Err(format!("catalogFile không hợp lệ: {catalog_file}"));
        }
        let labels = value
            .get("labels")
            .and_then(Value::as_object)
            .ok_or_else(|| format!("Thiếu khối labels ở mùa {id}"))?;
        let display_name = label_str(labels, "displayName", id);
        let panel_title = label_str(labels, "panelTitle", &format!("Trang trí {display_name}"));
        let tree_label = label_str(labels, "treeLabel", &format!("Cây {display_name}"));
        let ornament_tab = label_str(labels, "ornamentTab", "Trang trí");
        let replace_gift = label_str(labels, "replaceGift", "Thay quà trong mục đang chọn");
        let attach_tree = label_str(labels, "attachTree", &format!("Bám theo {tree_label}"));
        let live_subtitle = label_str(
            labels,
            "liveSubtitle",
            &format!("Quản lý quà tặng, tương tác và hiệu ứng trên {tree_label}."),
        );
        Ok(Self {
            id: id.to_owned(),
            schema_version,
            flag_key: flag_key.to_owned(),
            order,
            assets_subdir,
            catalog_file: catalog_file.to_owned(),
            labels: SeasonLabels {
                display_name,
                panel_title,
                tree_label,
                ornament_tab,
                replace_gift,
                attach_tree,
                live_subtitle,
            },
        })
    }
}

#[derive(Clone, Debug)]
pub struct SeasonRegistry {
    seasons: Vec<SeasonSpec>,
}

impl SeasonRegistry {
    #[allow(dead_code)]
    pub fn discover(assets_root: &Path) -> Self {
        let mut seasons = Vec::new();
        let seasons_dir = assets_root.join("seasons");
        if let Ok(entries) = fs::read_dir(&seasons_dir) {
            for entry in entries.flatten() {
                if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let manifest_path = entry.path().join("manifest.json");
                if !manifest_path.is_file() {
                    continue;
                }
                let parsed = fs::read(&manifest_path)
                    .map_err(|error| error.to_string())
                    .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).map_err(|error| error.to_string()))
                    .and_then(|value| SeasonSpec::from_manifest(&value));
                match parsed {
                    Ok(spec) => {
                        if !seasons.iter().any(|existing: &SeasonSpec| existing.id == spec.id) {
                            seasons.push(spec);
                        }
                    }
                    Err(error) => {
                        // Isolate faulty season manifests so other seasons keep running.
                        eprintln!("Bỏ qua manifest mùa {}: {error}", manifest_path.display());
                    }
                }
            }
        }
        if !seasons.iter().any(|spec| spec.id == DEFAULT_SEASON_ID) {
            seasons.push(SeasonSpec::builtin_noel());
        }
        seasons.sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.id.cmp(&b.id)));
        Self { seasons }
    }

    #[allow(dead_code)]
    pub fn all(&self) -> &[SeasonSpec] {
        &self.seasons
    }

    pub fn get(&self, id: &str) -> Option<&SeasonSpec> {
        self.seasons.iter().find(|spec| spec.id == id)
    }

    #[allow(dead_code)]
    pub fn default_spec(&self) -> &SeasonSpec {
        self.get(DEFAULT_SEASON_ID).unwrap_or(&self.seasons[0])
    }
}

fn required_str<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| format!("Thiếu trường {key}"))
}

fn label_str(map: &serde_json::Map<String, Value>, key: &str, fallback: &str) -> String {
    map.get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn is_valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
}

pub fn is_safe_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.contains('\\')
        && Path::new(name).file_name().and_then(|file| file.to_str()) == Some(name)
        && name != "."
        && name != ".."
}

/// Validates a relative asset key (`trees-0.png` or `seasons/tet/trees-0.png`) with zero traversal.
pub fn is_safe_asset_key(key: &str) -> bool {
    if key.is_empty() || key.contains('\\') || key.starts_with('/') || key.ends_with('/') {
        return false;
    }
    let mut count = 0usize;
    for component in Path::new(key).components() {
        match component {
            Component::Normal(part) => {
                let Some(segment) = part.to_str() else { return false };
                if segment.is_empty() || segment == "." || segment == ".." {
                    return false;
                }
                count += 1;
            }
            _ => return false,
        }
    }
    count > 0 && count <= 4
}

fn normalize_rel_dir(raw: &str) -> Option<String> {
    let normalized = raw.trim().trim_matches('/');
    if !is_safe_asset_key(normalized) {
        return None;
    }
    Some(normalized.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_official_noel_and_tet_specs_and_isolates_invalid_manifests() {
        let noel = SeasonSpec::builtin_noel();
        let tet = SeasonSpec::builtin_tet();
        assert_eq!(noel.labels.ornament_tab, "Châu");
        assert_eq!(tet.labels.display_name, "Tết");
        assert_eq!(tet.labels.ornament_tab, "Trang trí");
        assert_eq!(noel.asset_key("trees-0.png").as_deref(), Some("trees-0.png"));
        assert_eq!(tet.asset_key("trees-0.png").as_deref(), Some("seasons/tet/trees-0.png"));
        let parsed = SeasonSpec::from_manifest_bytes(r#"{
            "id": "tet", "schemaVersion": 1, "flagKey": "fgs_season_tet", "order": 1,
            "assetsSubdir": "seasons/tet", "catalogFile": "catalog.json",
            "labels": { "displayName": "Tết", "ornamentTab": "Trang trí" }
        }"#.as_bytes()).unwrap();
        assert_eq!(parsed.id, "tet");
        assert_eq!(parsed.labels.display_name, "Tết");
    }

    #[test]
    fn rejects_unsafe_paths_and_malformed_manifests() {
        assert!(is_safe_asset_key("trees-0.png"));
        assert!(is_safe_asset_key("seasons/tet/decor-0.png"));
        assert!(!is_safe_asset_key("../Cargo.toml"));
        assert!(!is_safe_asset_key("seasons/../Cargo.toml"));
        assert!(!is_safe_asset_key("/etc/passwd"));
        assert!(!is_safe_asset_key(r"seasons\tet\trees-0.png"));

        let dir = std::env::temp_dir().join(format!("fgs-season-test-{}", std::process::id()));
        let bad = dir.join("seasons").join("broken");
        fs::create_dir_all(&bad).unwrap();
        fs::write(bad.join("manifest.json"), b"{\"id\":\"../evil\",\"flagKey\":\"fgs_x\"}").unwrap();
        let registry = SeasonRegistry::discover(&dir);
        fs::remove_dir_all(&dir).unwrap();
        assert!(registry.get("noel").is_some());
        assert_eq!(registry.all().len(), 1);
    }
}
