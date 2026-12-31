//! Scene-space gestures: fixed opposite corner, aspect ratio preserved, rotated layers supported.
#![allow(dead_code)]
use crate::geom::{Pos2, Rect, Rot2, Vec2, pos2, vec2};
use serde_json::{Value, json};
use crate::project::number;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target { Tree, Object(usize) }
impl Target {
    pub fn editable(self, project: &Value) -> bool {
        match self {
            Self::Tree => project["treeLocked"] != true && project["treeHidden"] != true,
            Self::Object(index) => project["objects"].get(index).is_some_and(|object|
                object["locked"] != true && object["hidden"] != true && (object["type"] != "heartjar" || object["enabled"] != false)),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Transform { pub center: Pos2, pub size: Vec2, pub rotation: f32 }
impl Transform {
    pub fn corners(self) -> [Pos2; 4] {
        let half = self.size / 2.0;
        let rotation = Rot2::from_angle(self.rotation);
        [vec2(-half.x,-half.y),vec2(half.x,-half.y),vec2(half.x,half.y),vec2(-half.x,half.y)]
            .map(|corner| self.center + rotation * corner)
    }
    pub fn contains(self, point: Pos2) -> bool {
        let local = self.center + Rot2::from_angle(-self.rotation) * (point - self.center);
        Rect::from_center_size(self.center,self.size).contains(local)
    }
}
pub fn object_transform(object: &Value) -> Transform {
    Transform {center:crate::artwork::object_center(object), size:crate::artwork::object_size(object),
        rotation:number(object,"rot",0.0).to_radians()}
}
pub fn tree_transform(project: &Value, image_size: Vec2) -> (Transform, f32) {
    let base = image_size * (670.0 / image_size.x).min(1020.0 / image_size.y);
    let amount = number(project,"treeScale",100.0).clamp(10.0,400.0) / 100.0;
    let offset = 440.0 - base.y / 2.0;
    (Transform {center:pos2(360.0+number(project,"treeX",0.0),680.0+number(project,"treeY",0.0)+offset*amount),
        size:base*amount,rotation:number(project,"treeRot",0.0).to_radians()},offset)
}
#[derive(Clone, Copy)]
pub struct Gesture {
    target: Target,
    initial: Transform,
    pointer: Pos2,
    amount: f32,
    corner: Option<usize>,
    tree_offset: f32,
    object_offset: Vec2,
}
impl Gesture {
    pub fn begin(target: Target, initial: Transform, pointer: Pos2, amount: f32, tree_offset: f32, corner: Option<usize>) -> Self {
        Self {target,initial,pointer,amount,corner,tree_offset,object_offset:Vec2::ZERO}
    }
    pub fn with_rest_center(mut self,center:Pos2)->Self{self.object_offset=self.initial.center-center;self}
    pub fn resizing(&self) -> bool { self.corner.is_some() }
    pub fn apply(&self, project: &mut Value, pointer: Pos2) {
        if !self.target.editable(project) { return; }
        let delta = pointer - self.pointer;
        let mut center = self.initial.center + delta;
        let mut amount = self.amount;
        if let Some(corner) = self.corner {
            let corners = self.initial.corners();
            let anchor = corners[(corner+2)%4];
            let diagonal = corners[corner] - anchor;
            let ratio = ((diagonal + delta).dot(diagonal) / diagonal.length_sq().max(0.001)).max(0.001);
            amount = match self.target { Target::Tree => (self.amount*ratio).clamp(10.0,400.0),
                Target::Object(_) => (self.amount*ratio).clamp(12.0,1200.0) };
            center = anchor + diagonal * (amount/self.amount) * 0.5;
        }
        match self.target {
            Target::Tree => {
                project["treeX"] = json!((center.x-360.0).clamp(-360.0,360.0));
                project["treeY"] = json!((center.y-680.0-self.tree_offset*amount/100.0).clamp(-640.0,640.0));
                project["treeScale"] = json!(amount);
            }
            Target::Object(index) => {
                center-=self.object_offset*(amount/self.amount);
                let object = &mut project["objects"][index];
                object["x"] = json!(center.x.clamp(0.0,720.0));
                object["y"] = json!(center.y.clamp(0.0,1280.0));
                object["size"] = json!(amount);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn near(a:Pos2,b:Pos2) { assert!(a.distance(b)<0.01,"{a:?} != {b:?}"); }
    #[test]
    fn rotated_corner_resize_keeps_opposite_corner_and_does_not_accumulate_delta() {
        let mut project=json!({"objects":[{"x":360,"y":640,"size":100,"rot":37}]});
        let before=object_transform(&project["objects"][0]);let corners=before.corners();
        let gesture=Gesture::begin(Target::Object(0),before,corners[2],100.0,0.0,Some(2));
        let pointer=corners[2]+(corners[2]-corners[0])*0.5;
        gesture.apply(&mut project,pointer);
        let after=object_transform(&project["objects"][0]);
        near(after.corners()[0],corners[0]);assert!((after.size.x-150.0).abs()<0.01);
        let once=project.clone();gesture.apply(&mut project,pointer);assert_eq!(project,once);
    }
    #[test]
    fn tree_resize_preserves_anchor_despite_base_offset_and_rotation() {
        let mut project=json!({"treeScale":100,"treeX":0,"treeY":0,"treeRot":23});
        let (before,offset)=tree_transform(&project,vec2(700.0,1200.0));let corners=before.corners();
        let gesture=Gesture::begin(Target::Tree,before,corners[0],100.0,offset,Some(0));
        gesture.apply(&mut project,corners[0]+(corners[0]-corners[2])*0.2);
        let (after,_)=tree_transform(&project,vec2(700.0,1200.0));
        near(after.corners()[2],corners[2]);assert!((number(&project,"treeScale",0.0)-120.0).abs()<0.01);
    }
    #[test]
    fn movement_uses_start_pointer_and_locked_layers_do_not_change() {
        let mut project=json!({"objects":[{"x":360,"y":640,"size":100}]});
        let initial=object_transform(&project["objects"][0]);
        let gesture=Gesture::begin(Target::Object(0),initial,initial.center,100.0,0.0,None);
        gesture.apply(&mut project,initial.center+vec2(20.0,30.0));
        gesture.apply(&mut project,initial.center+vec2(25.0,35.0));
        near(object_transform(&project["objects"][0]).center,pos2(385.0,675.0));
        project["objects"][0]["locked"]=json!(true);let before=project.clone();
        gesture.apply(&mut project,initial.center+vec2(100.0,100.0));assert_eq!(project,before);
    }
    #[test]fn moving_a_swinging_gift_does_not_commit_the_animation_offset(){
        let mut p=json!({"objects":[{"x":360,"y":640,"size":100}]});
        let visible=Transform{center:pos2(380.,630.),size:vec2(100.,100.),rotation:0.2};
        let gesture=Gesture::begin(Target::Object(0),visible,visible.center,100.,0.,None).with_rest_center(pos2(360.,640.));
        gesture.apply(&mut p,visible.center);near(object_transform(&p["objects"][0]).center,pos2(360.,640.));
        gesture.apply(&mut p,visible.center+vec2(25.,35.));near(object_transform(&p["objects"][0]).center,pos2(385.,675.));
    }
}
