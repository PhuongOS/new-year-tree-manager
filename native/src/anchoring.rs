//! Tree-local coordinates are authoritative; x/y/size/rot are resolved by Rust for both renderers.
use crate::{interaction::{Transform, tree_transform}, project::number};
use crate::geom::{Pos2, Rot2, pos2, vec2};
use serde_json::{Value, json};

pub fn tree(project: &Value) -> Option<Transform> {
    let width=project["treeImage"]["width"].as_f64()? as f32;
    let height=project["treeImage"]["height"].as_f64()? as f32;
    (width>0. && height>0.).then(||tree_transform(project,vec2(width,height)).0)
}
pub fn to_local(tree: Transform, point: Pos2) -> Pos2 {
    let local=Rot2::from_angle(-tree.rotation)*(point-tree.center);
    pos2(local.x/tree.size.x+0.5,local.y/tree.size.y+0.5)
}
pub fn to_world(tree: Transform, uv: Pos2) -> Pos2 {
    tree.center+Rot2::from_angle(tree.rotation)*(vec2(uv.x-0.5,uv.y-0.5)*tree.size)
}
fn components(object: &Value) -> [f32;4] {
    [number(object,"x",360.),number(object,"y",680.),number(object,"size",94.),number(object,"rot",0.)]
}
pub fn capture(object: &mut Value, tree: Transform) {
    let [x,y,size,rotation]=components(object);
    let uv=to_local(tree,pos2(x,y));
    object["treeAttached"]=json!(true);
    object["treeAnchor"]=json!({"u":uv.x,"v":uv.y,"sizeRatio":size/tree.size.y,
        "rotation":rotation-tree.rotation.to_degrees()});
    object["anchorLast"]=json!([x,y,size,rotation]);
}
pub fn hook_cord_length(project: &Value, size: f32) -> f32 {
    let cfg = &project["live"];
    let global = number(cfg, "globalScale", 100.0).clamp(20.0, 300.0) / 100.0;
    let max_size = number(cfg, "maxGiftSize", 260.0).clamp(40.0, 500.0);
    let reference = (size * global).min(max_size);
    reference * (0.48 + number(cfg, "cord", 65.0).clamp(0.0, 200.0) / 100.0)
}

pub fn rest_from_hook(hook: Pos2, rotation: f32, cord_length: f32) -> Pos2 {
    pos2(
        hook.x - rotation.sin() * cord_length,
        hook.y + rotation.cos() * cord_length,
    )
}

pub fn hang_point_uv(project: &Value, index: usize) -> Option<Pos2> {
    let point = project["hangPoints"].as_array()?.get(index)?;
    let u = point["u"].as_f64()? as f32;
    let v = point["v"].as_f64()? as f32;
    (u.is_finite() && v.is_finite()).then_some(pos2(u, v))
}

pub fn target_hang_point_count(project: &Value) -> usize {
    let max = project["live"]["max"].as_u64().unwrap_or(50);
    if max == 0 {
        20
    } else {
        max.min(100) as usize
    }
}

/// Keeps `project["hangPoints"]` matched to `live.max` and strictly inside opaque pixels of `mask`.
pub fn sync_hang_points(project: &mut Value, mask: &AlphaMask, force_reset: bool) -> bool {
    let target = target_hang_point_count(project);
    let tree_src = project["treeImage"]["src"].as_str().unwrap_or("").to_owned();
    let image_w = number(&project["treeImage"], "width", 1.0).max(1.0);
    let image_h = number(&project["treeImage"], "height", 1.0).max(1.0);
    let aspect = (image_w / image_h).clamp(0.1, 10.0);
    let same_tree = !force_reset
        && !tree_src.is_empty()
        && project["hangPointsTree"].as_str() == Some(tree_src.as_str());

    let mut current: Vec<Pos2> = if same_tree {
        project["hangPoints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let u = p["u"].as_f64()? as f32;
                let v = p["v"].as_f64()? as f32;
                (u.is_finite() && v.is_finite()).then_some(pos2(u, v))
            })
            .collect()
    } else {
        Vec::new()
    };

    let original_len = current.len();
    let mut changed = !same_tree || !project["hangPoints"].is_array();

    // Ensure every retained point sits on a solid (non-transparent) pixel of the current PNG.
    for uv in &mut current {
        if !mask.solid(*uv) {
            if let Some(snapped) = mask.nearest_solid(*uv, aspect) {
                *uv = snapped;
                changed = true;
            }
        }
    }
    current.retain(|uv| mask.solid(*uv));

    if current.len() > target {
        current.truncate(target);
        changed = true;
    } else if current.len() < target {
        let added = mask.sample_points(target - current.len(), &current, aspect);
        if !added.is_empty() {
            current.extend(added);
            changed = true;
        }
    }

    if changed || current.len() != original_len {
        let points: Vec<Value> = current
            .into_iter()
            .map(|uv| json!({"u": uv.x, "v": uv.y}))
            .collect();
        project["hangPoints"] = Value::Array(points);
        if !tree_src.is_empty() {
            project["hangPointsTree"] = json!(tree_src);
        }
        true
    } else {
        false
    }
}

/// Also captures edits from sliders/drag handles, so the next tree move retains those edits.
pub fn sync(project: &mut Value) -> bool {
    let Some(tree)=tree(project) else{return false};
    let drop_enabled=project["live"]["drop"]==true;let time=crate::live::now();
    let hang_points: Vec<Pos2> = project["hangPoints"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| Some(pos2(p["u"].as_f64()? as f32, p["v"].as_f64()? as f32)))
        .collect();
    let cfg_cord = project["live"].clone();
    let mut changed=false;
    for object in project["objects"].as_array_mut().into_iter().flatten() {
        if object["live"]!=true {continue}
        if drop_enabled&&object["liveDropAt"].as_u64().is_some_and(|at|at>0&&time>=at){
            if object["dropRotation"].is_null(){object["dropRotation"]=json!(number(object,"rot",0.));}
            continue;
        }
        if let Some(map)=object.as_object_mut(){map.remove("dropRotation");}
        if object["treeAttached"]==false {
            if let Some(map)=object.as_object_mut(){map.remove("treeAnchor");map.remove("anchorLast");map.remove("attachmentUnavailable");map.remove("hangIndex");}
            continue;
        }
        // When a LIVE gift is pinned to a visible hang point, keep its hook locked onto that node.
        if let Some(slot) = object["hangIndex"].as_u64().map(|i| i as usize).filter(|&i| i < hang_points.len()) {
            let current = components(object);
            let pos_edited = object["anchorLast"].as_array().is_some_and(|last| {
                last.len() == 4
                    && (0..2).any(|i| last[i].as_f64().is_none_or(|v| (v as f32 - current[i]).abs() > 0.5))
            });
            let size_edited = object["anchorLast"].as_array().is_some_and(|last| {
                last.len() == 4
                    && last[2].as_f64().is_none_or(|v| (v as f32 - current[2]).abs() > 0.5)
            });
            if pos_edited {
                // User manually dragged the gift itself away from the node -> detach slot and capture custom anchor.
                if let Some(map) = object.as_object_mut() {
                    map.remove("hangIndex");
                }
                if size_edited {
                    object["manualSize"] = json!(true);
                }
                capture(object, tree);
                changed = true;
            } else {
                let size = if size_edited {
                    object["manualSize"] = json!(true);
                    current[2].clamp(12., 1200.)
                } else if let Some(ratio) = object["treeAnchor"]["sizeRatio"].as_f64() {
                    (ratio as f32 * tree.size.y).clamp(12., 1200.)
                } else {
                    current[2].clamp(12., 1200.)
                };
                let rotation = tree.rotation.to_degrees();
                let hook = to_world(tree, hang_points[slot]);
                let global = number(&cfg_cord, "globalScale", 100.0).clamp(20.0, 300.0) / 100.0;
                let max_size = number(&cfg_cord, "maxGiftSize", 260.0).clamp(40.0, 500.0);
                let reference = if object["manualSize"] == true {
                    size.clamp(16.0, 600.0)
                } else {
                    (size * global).min(max_size)
                };
                let cord_len = reference * (0.48 + number(&cfg_cord, "cord", 65.0).clamp(0.0, 200.0) / 100.0);
                let rest = rest_from_hook(hook, tree.rotation, cord_len);
                let resolved = [rest.x, rest.y, size, rotation];
                if current.iter().zip(resolved).any(|(a, b)| (a - b).abs() > 0.001) {
                    object["x"] = json!(rest.x);
                    object["y"] = json!(rest.y);
                    object["size"] = json!(size);
                    object["rot"] = json!(rotation);
                    changed = true;
                }
                object["treeAnchor"] = json!({
                    "u": hang_points[slot].x,
                    "v": hang_points[slot].y,
                    "sizeRatio": size / tree.size.y,
                    "rotation": 0.0
                });
                object["anchorLast"] = json!(resolved);
                object["attachmentUnavailable"] = json!(false);
                continue;
            }
        }
        let current=components(object);
        let edited=object["anchorLast"].as_array().is_none_or(|last|last.len()!=4 ||
            current.iter().enumerate().any(|(i,n)|last[i].as_f64().is_none_or(|v|(v as f32-n).abs()>0.001)));
        if !object["treeAnchor"].is_object() || edited {
            capture(object,tree);changed=true;
        }
        let anchor=&object["treeAnchor"];
        let point=to_world(tree,pos2(number(anchor,"u",0.5),number(anchor,"v",0.5)));
        let size=(number(anchor,"sizeRatio",0.1)*tree.size.y).clamp(12.,1200.);
        let rotation=number(anchor,"rotation",0.)+tree.rotation.to_degrees();
        let resolved=[point.x,point.y,size,rotation];
        if current.iter().zip(resolved).any(|(a,b)|(a-b).abs()>0.001) {
            object["x"]=json!(point.x);object["y"]=json!(point.y);object["size"]=json!(size);object["rot"]=json!(rotation);
            changed=true;
        }
        object["anchorLast"]=json!(resolved);
    }
    changed
}

/// Small cached alpha grid. It describes solid pixels of the selected image, not a shared triangle.
pub struct AlphaMask { width: usize, height: usize, pixels: Vec<u8> }
impl AlphaMask {
    pub fn from_image(image: &image::RgbaImage) -> Self {
        let resized=image::imageops::resize(image,96,144,image::imageops::FilterType::Triangle);
        Self{width:96,height:144,pixels:resized.pixels().map(|p|p[3]).collect()}
    }
    pub fn solid(&self, uv: Pos2) -> bool {
        if !(0.0..1.0).contains(&uv.x) || !(0.0..1.0).contains(&uv.y){return false}
        self.pixels[(uv.y*self.height as f32) as usize*self.width+(uv.x*self.width as f32) as usize]>=180
    }
    fn cell_alpha(&self, col: usize, row: usize) -> u8 {
        self.pixels[row * self.width + col]
    }
    fn cell_uv(&self, col: usize, row: usize) -> Pos2 {
        pos2(
            (col as f32 + 0.5) / self.width as f32,
            (row as f32 + 0.5) / self.height as f32,
        )
    }
    /// Finds the nearest solid (non-transparent) pixel in UV space, strictly clamped inside the image.
    pub fn nearest_solid(&self, uv: Pos2, aspect: f32) -> Option<Pos2> {
        let clamped = pos2(uv.x.clamp(0.0, 0.9999), uv.y.clamp(0.0, 0.9999));
        if self.solid(clamped) {
            return Some(clamped);
        }
        let mut best: Option<(f32, Pos2)> = None;
        for row in 0..self.height {
            for col in 0..self.width {
                if self.cell_alpha(col, row) < 180 {
                    continue;
                }
                let candidate = self.cell_uv(col, row);
                let dx = (candidate.x - clamped.x) * aspect;
                let dy = candidate.y - clamped.y;
                let dist = dx * dx + dy * dy;
                if best.is_none_or(|(best_dist, _)| dist < best_dist) {
                    best = Some((dist, candidate));
                }
            }
        }
        best.map(|(_, pos)| pos)
    }
    /// Samples `needed` evenly distributed opaque points using farthest-point sampling.
    pub fn sample_points(&self, needed: usize, existing: &[Pos2], aspect: f32) -> Vec<Pos2> {
        if needed == 0 {
            return Vec::new();
        }
        let mut interior = Vec::new();
        let mut all_solid = Vec::new();
        for row in 0..self.height {
            for col in 0..self.width {
                if self.cell_alpha(col, row) < 180 {
                    continue;
                }
                let uv = self.cell_uv(col, row);
                all_solid.push(uv);
                let inner = row > 0
                    && row + 1 < self.height
                    && col > 0
                    && col + 1 < self.width
                    && self.cell_alpha(col - 1, row) >= 150
                    && self.cell_alpha(col + 1, row) >= 150
                    && self.cell_alpha(col, row - 1) >= 150
                    && self.cell_alpha(col, row + 1) >= 150;
                if inner {
                    interior.push(uv);
                }
            }
        }
        let candidates = if interior.len() >= needed.max(12) {
            &interior
        } else {
            &all_solid
        };
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut chosen: Vec<Pos2> = Vec::with_capacity(needed);
        let mut min_dist = vec![f32::INFINITY; candidates.len()];
        let update_dist = |min_dist: &mut [f32], seed: Pos2| {
            for (idx, candidate) in candidates.iter().enumerate() {
                let dx = (candidate.x - seed.x) * aspect;
                let dy = candidate.y - seed.y;
                let d2 = dx * dx + dy * dy;
                if d2 < min_dist[idx] {
                    min_dist[idx] = d2;
                }
            }
        };
        for &seed in existing {
            update_dist(&mut min_dist, seed);
        }
        if existing.is_empty() {
            // Seed with the opaque pixel closest to the centroid of opaque mass.
            let (sum_x, sum_y) = candidates
                .iter()
                .fold((0.0_f32, 0.0_f32), |(sx, sy), p| (sx + p.x, sy + p.y));
            let center = pos2(sum_x / candidates.len() as f32, sum_y / candidates.len() as f32);
            let first = *candidates
                .iter()
                .min_by(|a, b| {
                    let da = ((a.x - center.x) * aspect).hypot(a.y - center.y);
                    let db = ((b.x - center.x) * aspect).hypot(b.y - center.y);
                    da.total_cmp(&db)
                })
                .unwrap();
            chosen.push(first);
            update_dist(&mut min_dist, first);
        }
        while chosen.len() < needed {
            let Some((best_idx, _)) = min_dist
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.total_cmp(b))
            else {
                break;
            };
            let next = candidates[best_idx];
            chosen.push(next);
            update_dist(&mut min_dist, next);
        }
        chosen
    }
}

#[cfg(test)] mod tests {
    use super::*;
    fn project()->Value{json!({"treeImage":{"width":700,"height":1200},"treeScale":100,"objects":[]})}
    fn near(a:f32,b:f32){assert!((a-b).abs()<0.02,"{a} != {b}")}
    #[test] fn follows_move_scale_rotation_and_is_idempotent(){
        let mut p=project();let initial=tree(&p).unwrap();let uv=pos2(0.4,0.6);let point=to_world(initial,uv);
        p["objects"]=json!([{"live":true,"x":point.x,"y":point.y,"size":50,"rot":12}]);sync(&mut p);
        p["treeX"]=json!(80);p["treeY"]=json!(-70);p["treeScale"]=json!(150);p["treeRot"]=json!(37);
        sync(&mut p);let expected=to_world(tree(&p).unwrap(),uv);let o=&p["objects"][0];
        near(number(o,"x",0.),expected.x);near(number(o,"y",0.),expected.y);near(number(o,"size",0.),75.);near(number(o,"rot",0.),49.);
        let before=p.clone();assert!(!sync(&mut p));assert_eq!(p,before);
    }
    #[test] fn direct_edit_reattaches_and_detach_keeps_world_position(){
        let mut p=project();p["objects"]=json!([{"live":true,"x":360,"y":700,"size":60}]);sync(&mut p);
        p["objects"][0]["x"]=json!(400);p["objects"][0]["size"]=json!(80);sync(&mut p);
        p["treeX"]=json!(20);sync(&mut p);near(number(&p["objects"][0],"x",0.),420.);
        p["objects"][0]["treeAttached"]=json!(false);sync(&mut p);let detached=p["objects"][0].clone();
        p["treeScale"]=json!(200);p["treeRot"]=json!(90);sync(&mut p);assert_eq!(p["objects"][0],detached);
    }
    #[test] fn manual_layers_never_move_with_the_tree(){
        let mut p=project();p["objects"]=json!([{"type":"media","x":300,"y":500,"size":120}]);let before=p["objects"].clone();
        p["treeX"]=json!(100);p["treeRot"]=json!(45);sync(&mut p);assert_eq!(p["objects"],before);
    }
    #[test] fn mask_rejects_transparent_holes_and_edges(){
        let mut image=image::RgbaImage::from_pixel(96,144,image::Rgba([255,0,0,255]));
        for y in 50..90 {for x in 30..60{image.put_pixel(x,y,image::Rgba([0,0,0,0]));}}
        let mask=AlphaMask::from_image(&image);assert!(mask.solid(pos2(0.2,0.4)));assert!(!mask.solid(pos2(0.5,0.5)));assert!(!mask.solid(pos2(-0.1,0.5)));
    }
    #[test] fn fallen_gifts_stop_inheriting_tree_rotation(){
        let mut p=project();p["live"]=json!({"drop":true});p["objects"]=json!([{"live":true,"x":360,"y":700,"size":60,"rot":13}]);sync(&mut p);
        p["objects"][0]["liveDropAt"]=json!(1);sync(&mut p);p["treeRot"]=json!(80);p["treeX"]=json!(40);sync(&mut p);
        assert_eq!(p["objects"][0]["dropRotation"],13.);near(number(&p["objects"][0],"x",0.),360.);
    }
    #[test] fn hang_points_match_live_max_stay_opaque_and_pin_gift_hooks(){
        let mut image = image::RgbaImage::from_pixel(96, 144, image::Rgba([0, 0, 0, 0]));
        for y in 40..85 {
            for x in 10..86 {
                image.put_pixel(x, y, image::Rgba([255, 200, 0, 255]));
            }
        }
        let mask = AlphaMask::from_image(&image);
        let mut p = json!({
            "treeImage": {"src": "seasons/tet/trees-0.png", "width": 2172, "height": 724},
            "treeScale": 100,
            "live": {"max": 8, "cord": 65, "globalScale": 100, "maxGiftSize": 150, "showHangPoints": true},
            "objects": []
        });
        assert!(sync_hang_points(&mut p, &mask, false));
        let pts = p["hangPoints"].as_array().unwrap();
        assert_eq!(pts.len(), 8);
        for pt in pts {
            let uv = pos2(pt["u"].as_f64().unwrap() as f32, pt["v"].as_f64().unwrap() as f32);
            assert!(mask.solid(uv), "every hang point must be on an opaque pixel: {uv:?}");
        }
        // Out-of-bounds and transparent drag targets clamp back onto nearest opaque pixel inside image.
        let snapped = mask.nearest_solid(pos2(-0.5, 1.8), 3.0).unwrap();
        assert!(mask.solid(snapped));
        // Updating live.max preserves existing nodes and adds/trims cleanly.
        p["hangPoints"][0] = json!({"u": snapped.x, "v": snapped.y});
        p["live"]["max"] = json!(12);
        assert!(sync_hang_points(&mut p, &mask, false));
        assert_eq!(p["hangPoints"].as_array().unwrap().len(), 12);
        near(p["hangPoints"][0]["u"].as_f64().unwrap() as f32, snapped.x);
        // Pinning a gift to hangIndex=0 keeps its rendered hook locked to that exact point even after moving the node.
        let tree_tf = tree(&p).unwrap();
        let region = crate::live::Region { tree: tree_tf, mask: Some(std::sync::Arc::new(mask)) };
        let mut engine = crate::live::Engine::default();
        let event = crate::tiktok::Event {
            kind: "tiktok.gift".into(),
            payload: json!({"data":{"userId":"u1","nickname":"A","giftId":1,"repeatCount":1,"diamondCount":10,"msgId":"m1"}}),
        };
        assert!(engine.process(&mut p, &event, &json!({}), &region, 1000, false));
        assert_eq!(p["objects"][0]["hangIndex"], 0);
        let target_hook = to_world(tree_tf, snapped);
        let vis = crate::live::visual(&p["objects"][0], &p, 2000).unwrap();
        near(number(&vis["_hanger"], "x", 0.), target_hook.x);
        near(number(&vis["_hanger"], "y", 0.), target_hook.y);
        // Dragging hang point #0 immediately relocates the attached gift's hook to the new opaque point.
        let moved_uv = pos2(0.5, 0.45);
        p["hangPoints"][0] = json!({"u": moved_uv.x, "v": moved_uv.y});
        assert!(sync(&mut p));
        let moved_hook = to_world(tree_tf, moved_uv);
        let vis_after = crate::live::visual(&p["objects"][0], &p, 2000).unwrap();
        near(number(&vis_after["_hanger"], "x", 0.), moved_hook.x);
        near(number(&vis_after["_hanger"], "y", 0.), moved_hook.y);

        // Resizing a pinned LIVE gift retains its hangIndex AND persists the new size (never snaps back!).
        p["live"]["decay"] = json!(false);
        p["objects"][0]["size"] = json!(185.0);
        assert!(sync(&mut p));
        assert_eq!(p["objects"][0]["hangIndex"], 0);
        assert_eq!(p["objects"][0]["manualSize"], true);
        near(number(&p["objects"][0], "size", 0.), 185.0);
        let vis_resized = crate::live::visual(&p["objects"][0], &p, 2000).unwrap();
        near(number(&vis_resized, "size", 0.), 185.0);
    }
}
