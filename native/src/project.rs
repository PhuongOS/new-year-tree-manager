use serde_json::{Value, json};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub fn blank_for_season(season_id: &str) -> Value {
    let default_name = match season_id {
        "tet" => "Tết 2026",
        _ => "Giáng sinh 2026",
    };
    json!({"name": default_name, "seasonId": season_id, "tree": 0, "treeScale": 100, "treeX": 0, "treeY": 0, "lightsOn": true,
           "objects": [], "nextId": 1})
}

pub fn blank() -> Value {
    blank_for_season(crate::season::DEFAULT_SEASON_ID)
}

pub fn season_id(project: &Value) -> &str {
    project["seasonId"]
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or(crate::season::DEFAULT_SEASON_ID)
}

pub fn autosave_path_for(season_id: &str) -> PathBuf {
    let safe = if season_id.is_empty() {
        crate::season::DEFAULT_SEASON_ID
    } else {
        season_id
    };
    crate::vault::app_data_root().join(format!("autosave-{safe}.json"))
}

fn atomic_replace(from: &Path, to: &Path) -> io::Result<()> {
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
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)
    }
}

pub fn save_autosave_to(path: &Path, project: &Value) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(&crate::live::sanitized(project))?;
    fs::write(&tmp, &bytes)?;
    atomic_replace(&tmp, path)
}

pub fn save_autosave_atomic(project: &Value) -> io::Result<()> {
    let path = autosave_path_for(season_id(project));
    save_autosave_to(&path, project)
}

pub fn load_autosave_from<F, G>(
    path: &Path,
    expected_season: &str,
    tree_count: F,
    has_tree3d: G,
) -> Option<Value>
where
    F: Fn(&str) -> usize,
    G: Fn(&str) -> bool,
{
    let text = fs::read_to_string(path).ok()?;
    let mut project: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if !project.is_object() {
        return None;
    }
    if !project["objects"]
        .as_array()
        .is_some_and(|arr| arr.iter().all(Value::is_object))
    {
        return None;
    }
    project["seasonId"] = json!(expected_season);

    // Clamp 2D tree index safely so a changed catalog never breaks startup restore
    let count = tree_count(expected_season);
    let idx = project["tree"].as_u64().unwrap_or(0);
    if count > 0 && idx >= count as u64 {
        project["tree"] = json!(0);
    }

    // Validate 3D tree ID; if a previously imported user 3D tree was deleted, fall back cleanly
    if project["treeMode"].as_str() == Some("3d") {
        let valid_3d = project["tree3dId"]
            .as_str()
            .is_some_and(&has_tree3d);
        if !valid_3d {
            project["treeMode"] = json!("2d");
            project["tree3dId"] = Value::Null;
        }
    }

    let mut clean = crate::live::sanitized(&project);
    crate::live::separate_project_rules(&mut clean);
    Some(clean)
}

pub fn load_autosave_for_season<F, G>(
    expected_season: &str,
    tree_count: F,
    has_tree3d: G,
) -> Option<Value>
where
    F: Fn(&str) -> usize,
    G: Fn(&str) -> bool,
{
    let path = autosave_path_for(expected_season);
    load_autosave_from(&path, expected_season, tree_count, has_tree3d)
}

#[cfg(test)]
pub fn load(path: &Path, trees: usize) -> Result<Value, String> {
    load_for_season(path, |_| Some(trees))
}

pub fn load_for_season<F>(path: &Path, tree_count: F) -> Result<Value, String>
where
    F: Fn(&str) -> Option<usize>,
{
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut project: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|error| error.to_string())?;
    let sid = season_id(&project).to_owned();
    let Some(trees) = tree_count(&sid) else {
        return Err(format!("Chủ đề '{sid}' trong tệp dự án không tồn tại trong bản cài đặt."));
    };
    let valid_tree = project["tree"]
        .as_u64()
        .is_some_and(|tree| (trees == 0 && tree == 0) || tree < trees as u64);
    if project["objects"].as_array().is_some_and(|objects| objects.iter().all(Value::is_object))
        && valid_tree
    {
        project["seasonId"] = json!(sid);
        Ok(crate::live::sanitized(&project))
    } else {
        Err("JSON thiếu danh sách đối tượng hoặc mẫu cây không hợp lệ.".into())
    }
}

pub fn save(path: &Path, project: &Value) -> io::Result<()> {
    fs::write(path, serde_json::to_vec_pretty(&crate::live::sanitized(project))?)
}

pub fn number(object: &Value, field: &str, default: f32) -> f32 {
    object[field].as_f64().map_or(default, |value| value as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noel_json_round_trip_retains_unmigrated_fields() {
        let path = std::env::temp_dir().join(format!("festival-project-{}.json", std::process::id()));
        let original = json!({
            "tree": 4, "objects": [{"id": 7, "type": "ball", "x": 360, "giftId": "42"}],
            "live": {"heartTotal": 1800}, "safePoly": [{"x": 30, "y": 50}]
        });
        save(&path, &original).unwrap();
        let restored = load(&path, 20);
        fs::remove_file(path).unwrap();
        let restored = restored.unwrap();
        assert_eq!(restored["objects"], original["objects"]);
        assert_eq!(restored["safePoly"], original["safePoly"]);
        assert_eq!(restored["live"]["heartTotal"], 1800);
        assert_eq!(restored["tree"], original["tree"]);
    }

    #[test]
    fn autosave_round_trip_preserves_full_3d_scene_and_strips_transient_live_gifts() {
        let path = std::env::temp_dir().join(format!("fgs-autosave-test-{}.json", std::process::id()));
        let mut proj = blank_for_season("tet");
        proj["name"] = json!("Phòng LIVE Tết VIP");
        proj["treeMode"] = json!("3d");
        proj["tree3dId"] = json!("dao-long-thang");
        proj["treeScale"] = json!(118);
        proj["tree3dOptions"] = json!({"TreeForm": 5, "WindStrength": 1.6, "PetalDensity": 42});
        proj["hangPoints3d"] = json!({"0": {"dx": 0.12, "dy": -0.05, "dz": 0.03}});
        proj["fx"] = json!([2, 5]);
        proj["objects"] = json!([
            {"id": 1, "type": "lion3d", "name": "Lân Đỏ #1", "palette": 0, "x3d": 1.2, "scale3d": 0.34, "couplet": {"line1": "TẾT AN KHANG"}},
            {"id": 2, "type": "ball", "live": true, "giftName": "Quà tạm", "x": 360, "y": 600}
        ]);
        proj["live"] = json!({"globalScale": 145, "maxGiftSize": 320, "heartTotal": 5500, "lionRules": [{"id": "r1", "enabled": true, "trigger": {"type": "member_join"}, "action": {"lionEnabled": true, "clip": 2}}]});

        save_autosave_to(&path, &proj).unwrap();
        let restored = load_autosave_from(&path, "tet", |_| 10, |id| id == "dao-long-thang").unwrap();
        let _ = fs::remove_file(&path);

        assert_eq!(restored["name"], "Phòng LIVE Tết VIP");
        assert_eq!(restored["treeMode"], "3d");
        assert_eq!(restored["tree3dId"], "dao-long-thang");
        assert_eq!(restored["treeScale"], 118);
        assert_eq!(restored["tree3dOptions"]["WindStrength"], 1.6);
        assert_eq!(restored["hangPoints3d"]["0"]["dx"], 0.12);
        assert_eq!(restored["fx"], json!([2, 5]));
        // Manual Lion 3D kept, transient live gift stripped!
        assert_eq!(restored["objects"].as_array().unwrap().len(), 1);
        assert_eq!(restored["objects"][0]["type"], "lion3d");
        assert_eq!(restored["objects"][0]["couplet"]["line1"], "TẾT AN KHANG");
        assert_eq!(restored["live"]["globalScale"], 145);
        assert_eq!(restored["live"]["maxGiftSize"], 320);
        assert_eq!(restored["live"]["heartTotal"], 5500);
        assert_eq!(restored["live"]["lionRules"].as_array().unwrap().len(), 1);

        // If the saved 3D tree ID no longer exists, restore falls back to 2D while keeping Lions & rules!
        save_autosave_to(&path, &proj).unwrap();
        let fallback = load_autosave_from(&path, "tet", |_| 10, |_| false).unwrap();
        let _ = fs::remove_file(&path);
        assert_eq!(fallback["treeMode"], "2d");
        assert!(fallback["tree3dId"].is_null());
        assert_eq!(fallback["objects"].as_array().unwrap().len(), 1);
        assert_eq!(fallback["live"]["lionRules"].as_array().unwrap().len(), 1);
    }
}
