use serde_json::{Value, json};
use std::{fs, io, path::Path};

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
        let restored=restored.unwrap();
        assert_eq!(restored["objects"],original["objects"]);
        assert_eq!(restored["safePoly"],original["safePoly"]);
        assert_eq!(restored["live"]["heartTotal"],1800);
        assert_eq!(restored["tree"],original["tree"]);
    }
}
