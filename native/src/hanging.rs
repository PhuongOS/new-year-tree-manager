//! Render-only pendulum: the hook stays fixed, scene coordinates never accumulate motion.
#![allow(dead_code)]
use serde_json::{Value, json};
use crate::project::number;

pub fn apply(rest: &Value, visual: &mut Value, time: u64, reference_size: f32, swing: bool) {
    let size = number(visual, "size", 94.0) as f64;
    let length = reference_size as f64 * (0.48 + number(rest, "cord", 65.0).clamp(0.0, 200.0) as f64 / 100.0);
    let base = (number(rest, "rot", 0.0) as f64).to_radians();
    let born = rest["born"].as_u64().unwrap_or(0);
    let updated = rest["updated"].as_u64().unwrap_or(born).max(born);
    let id = rest["id"].as_u64().unwrap_or(0) as f64;
    let speed = number(rest, "speed", 100.0).clamp(0.0, 300.0) as f64 / 100.0;
    let intensity = number(rest, "intensity", 100.0).clamp(0.0, 200.0) as f64 / 100.0;
    let age = time.saturating_sub(born) as f64 / 1000.0;
    let phase = age * speed * 1.75 + id * 1.7;
    let angle = if swing {
        let sway = phase.sin() * 0.30 * intensity;
        let breeze = (phase * 0.43 + id * 0.9).sin() * 0.05 * intensity;
        let kick_age = time.saturating_sub(updated) as f64 / 1000.0;
        let impulse = if updated > 0 && kick_age < 3.5 {
            (-kick_age * 1.35).exp() * (kick_age * 5.2).sin() * 0.24 * intensity
        } else {
            0.0
        };
        (sway + breeze + impulse).clamp(-0.62, 0.62)
    } else {
        0.0
    };
    let rotation = base + angle;
    let hook_x = number(rest, "x", 360.0) as f64 + base.sin() * length;
    let hook_y = number(rest, "y", 680.0) as f64 - base.cos() * length;
    let x = hook_x - rotation.sin() * length;
    let y = hook_y + rotation.cos() * length;
    visual["x"] = json!(x);
    visual["y"] = json!(y);
    visual["rot"] = json!(rotation.to_degrees());
    visual["_hanger"] = json!({
        "x": hook_x,
        "y": hook_y,
        "endX": x + rotation.sin() * size * 0.42,
        "endY": y - rotation.cos() * size * 0.42,
        "width": (size * 0.036).max(2.2),
        "radius": (size * 0.048).max(3.2)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_hook_constant_length_and_no_scene_drift() {
        let rest = json!({"id":7,"x":350,"y":680,"size":90,"rot":23,"born":1000});
        let before = rest.clone();
        let mut a = rest.clone();
        let mut b = rest.clone();
        apply(&rest, &mut a, 1000, 90.0, true);
        apply(&rest, &mut b, 2400, 90.0, true);
        assert_eq!(a["_hanger"]["x"], b["_hanger"]["x"]);
        assert_eq!(a["_hanger"]["y"], b["_hanger"]["y"]);
        assert_ne!(a["x"], b["x"]);
        for v in [&a, &b] {
            let x = v["x"].as_f64().unwrap() - v["_hanger"]["x"].as_f64().unwrap();
            let y = v["y"].as_f64().unwrap() - v["_hanger"]["y"].as_f64().unwrap();
            assert!((x.hypot(y) - 90.0 * 1.13).abs() < 0.001);
        }
        assert_eq!(rest, before);
        let mut small = rest.clone();
        small["size"] = json!(40);
        apply(&rest, &mut small, 2400, 90.0, true);
        assert_eq!(small["_hanger"]["x"], b["_hanger"]["x"]);
        assert_eq!(small["x"], b["x"]);
    }

    #[test]
    fn no_swing_keeps_cord_and_rest_position() {
        let rest = json!({"x":300,"y":650,"size":80,"rot":31});
        let mut v = rest.clone();
        apply(&rest, &mut v, 3000, 80.0, false);
        assert!((v["x"].as_f64().unwrap() - 300.0).abs() < 0.001);
        assert!((v["y"].as_f64().unwrap() - 650.0).abs() < 0.001);
        assert!(v["_hanger"].is_object());
    }

    #[test]
    fn arrival_impulse_amplifies_initial_swing_and_settles_smoothly() {
        let rest = json!({"id":1,"x":360,"y":640,"size":94,"rot":0,"born":1000,"updated":1000});
        let mut early = rest.clone();
        let mut settled = rest.clone();
        apply(&rest, &mut early, 1300, 94.0, true);
        apply(&rest, &mut settled, 6000, 94.0, true);
        let early_rot = early["rot"].as_f64().unwrap().abs();
        assert!(early_rot > 5.0, "expected lively arrival swing, got {early_rot}");
        assert!(settled["rot"].as_f64().unwrap().abs() <= 21.0);
    }
}
