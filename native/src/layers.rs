use crate::interaction::Target;
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub enum Move {
    Up,
    Down,
    Front,
    Back,
}

pub fn key(project: &Value, target: Target) -> String {
    match target {
        Target::Tree => "tree".into(),
        Target::Object(index) => project["objects"][index]["id"]
            .as_u64()
            .map(|id| format!("object:{id}"))
            .unwrap_or_else(|| format!("index:{index}")),
    }
}

/// Back to front. Preserve legacy tree/non-banner/banner order until the user changes it.
pub fn order(project: &Value) -> Vec<Target> {
    let objects = project["objects"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let default = std::iter::once(Target::Tree)
        .chain(
            objects
                .iter()
                .enumerate()
                .filter(|(_, o)| o["type"] != "banner")
                .map(|(i, _)| Target::Object(i)),
        )
        .chain(
            objects
                .iter()
                .enumerate()
                .filter(|(_, o)| o["type"] == "banner")
                .map(|(i, _)| Target::Object(i)),
        )
        .collect::<Vec<_>>();
    let mut result = Vec::new();
    if let Some(saved) = project["layerOrder"].as_array() {
        for entry in saved {
            if let Some(target) = default
                .iter()
                .find(|&&target| entry.as_str() == Some(key(project, target).as_str()))
            {
                if !result.contains(target) {
                    result.push(*target);
                }
            }
        }
    }
    for target in default {
        if !result.contains(&target) {
            result.push(target);
        }
    }
    result
}

pub fn shifted(project: &Value, target: Target, direction: Move) -> Option<Value> {
    let mut order = order(project);
    let from = order.iter().position(|item| *item == target)?;
    let to = match direction {
        Move::Up => (from + 1).min(order.len() - 1),
        Move::Down => from.saturating_sub(1),
        Move::Front => order.len() - 1,
        Move::Back => 0,
    };
    if from == to {
        return None;
    }
    order.remove(from);
    order.insert(to, target);
    Some(json!(
        order
            .into_iter()
            .map(|target| key(project, target))
            .collect::<Vec<_>>()
    ))
}

pub fn reorder(project: &Value, from_key: &str, to_key: &str) -> Option<Value> {
    if from_key == to_key {
        return None;
    }
    let mut keys: Vec<String> = order(project)
        .into_iter()
        .map(|target| key(project, target))
        .collect();
    let from = keys.iter().position(|item| item == from_key)?;
    let to = keys.iter().position(|item| item == to_key)?;
    if from == to {
        return None;
    }
    let moved = keys.remove(from);
    keys.insert(to, moved);
    Some(json!(keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_tree_and_banner_order_and_preserves_original_objects() {
        let mut p = json!({"objects":[{"id":7,"type":"banner"},{"id":9,"type":"media"}]});
        let original = p["objects"].clone();
        assert_eq!(order(&p), vec![Target::Tree, Target::Object(1), Target::Object(0)]);
        p["layerOrder"] = shifted(&p, Target::Tree, Move::Front).unwrap();
        assert_eq!(order(&p).last(), Some(&Target::Tree));
        p["layerOrder"] = shifted(&p, Target::Object(0), Move::Back).unwrap();
        assert_eq!(order(&p)[0], Target::Object(0));
        assert_eq!(p["objects"], original);
        let restored: Value = serde_json::from_str(&p.to_string()).unwrap();
        assert_eq!(order(&restored), order(&p));
    }

    #[test]
    fn deleted_and_duplicated_keys_are_ignored_and_new_layers_go_to_front() {
        let p = json!({"objects":[{"id":4},{"id":8}],"layerOrder":["object:4","object:4","object:99","tree"]});
        assert_eq!(order(&p), vec![Target::Object(0), Target::Tree, Target::Object(1)]);
        assert!(shifted(&p, Target::Object(1), Move::Up).is_none());
    }

    #[test]
    fn drag_reorder_moves_key_cleanly() {
        let mut p = json!({"objects":[{"id":1,"type":"sticker"},{"id":2,"type":"sticker"}]});
        p["layerOrder"] = reorder(&p, "tree", "object:2").unwrap();
        assert_eq!(order(&p), vec![Target::Object(0), Target::Object(1), Target::Tree]);
    }
}
