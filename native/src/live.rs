//! Noel LIVE rules. Network/SDK transport stays outside this deterministic engine.
use serde_json::{Value,json};
use std::collections::{HashMap,HashSet,VecDeque};
use crate::{interaction::Transform,tiktok::Event,project::number};
use crate::geom::{Pos2, Rot2, pos2, vec2};
pub const HEART_EFFECT_IDS: &[&str] = &[
    "snow",
    "garland_sweep",
    "star_twinkle",
    "star_crown",
    "festive_spin",
];
pub fn normalize_heart_effects(value:&Value)->Vec<String>{
    let Some(arr)=value.as_array() else{return vec!["snow".into(),"garland_sweep".into()]};
    let mut out=Vec::new();
    for item in arr{
        if let Some(id)=item.as_str() && HEART_EFFECT_IDS.contains(&id) && !out.iter().any(|x|x==id){
            out.push(id.to_owned());
        }
    }
    out
}
pub fn normalize_heart_effect_mode(value:&Value)->&'static str{
    match value.as_str(){
        Some("cycle")=>"cycle",
        _=>"all",
    }
}
pub fn trigger_heart_storm_with_entitlement(project:&mut Value,time:u64,multi_fx:bool)->bool{
    ensure(project);
    let mut selected=normalize_heart_effects(&project["live"]["heartEffects"]);
    if !multi_fx{
        selected.retain(|id|id=="snow");
    }
    if selected.is_empty(){return false}
    let mode=if multi_fx{normalize_heart_effect_mode(&project["live"]["heartEffectMode"])}else{"all"};
    let seq=count(&project["live"],&["heartStormSeq"],0).saturating_add(1);
    let active=if mode=="cycle"{
        let idx=((seq-1) as usize)%selected.len();
        vec![selected[idx].clone()]
    }else{
        selected
    };
    let duration_s=count(&project["live"],&["heartBurstDuration"],15).clamp(5,30);
    project["live"]["heartStormSeq"]=json!(seq);
    project["live"]["heartStormFrom"]=json!(time);
    project["live"]["heartStormUntil"]=json!(time+duration_s*1000);
    project["live"]["heartStormEffects"]=json!(active);
    true
}
pub fn effective_cap(cfg:&Value,entitlement_cap:Option<u32>)->usize{
    let configured=count(cfg,&["max"],50);
    if let Some(limit)=entitlement_cap{
        let lim=limit.clamp(5,100) as usize;
        if configured==0{lim}else{(configured as usize).min(lim).max(1)}
    }else if configured==0{
        0
    }else{
        configured.min(100) as usize
    }
}
#[allow(dead_code)]
pub fn enforce_cap(project:&mut Value,cap:u32)->bool{
    let limit=cap.clamp(5,100) as usize;
    let Some(objects)=project["objects"].as_array_mut() else{return false};
    let mut trimmed=false;
    while objects.iter().filter(|o|o["live"]==true).count()>limit{
        let Some(oldest)=objects.iter().enumerate().filter(|(_,o)|o["live"]==true).min_by_key(|(_,o)|count(o,&["updated"],0)).map(|(i,_)|i) else{break};
        objects.remove(oldest);
        trimmed=true;
    }
    trimmed
}
pub fn defaults()->Value{
    let mut base = json!({"enabled":true,"mode":"group","max":50,"showHangPoints":true,"names":true,"avatars":true,"auto":true,"tier":true,
        "ttl":60,"decay":true,"drop":false,"dropScale":55,"globalScale":100,"maxGiftSize":260,"minCoins":0,"userSlots":3,"shapePool":[],
        "swing":true,"cord":65,"swingSpeed":100,"swingIntensity":100,
        "fx100":true,"fx1000":true,"realCount":0,"realCoins":0,"testCount":0,"testCoins":0,"heartTotal":0,"heartTestTotal":0,
        "heartMilestone":10000,"heartBurstDuration":15,"heartEffects":["snow","garland_sweep"],"heartEffectMode":"all",
        "heartStormUntil":0,"heartStormFrom":0,"heartStormEffects":[],"heartStormSeq":0,"history":[]});
    base["lionRules"] = json!([]);
    base["lionRuntime"] = json!({});
    base["lionSeq"] = json!(0);
    base["lionRoundRobin"] = json!(0);
    base["scene3dRuntime"] = json!({});
    base
}

/// Duration in milliseconds of each Eteru V2 Lion Dance clip (matches `src/packs/lan/motion.js`).
pub fn lion_clip_duration_ms(clip_id: u64) -> u64 {
    match clip_id {
        0 => 1000,  1 => 5000,  2 => 3000,  3 => 2100,  4 => 3000,
        5 => 1800,  6 => 1760,  7 => 1860,  8 => 2480,  9 => 1550,
        10 => 2770, 11 => 3750, 12 => 3700, 13 => 24000, 14 => 2230,
        15 => 1340, 16 => 2450, 17 => 1840, 18 => 1980, 19 => 2060,
        20 => 1740, 21 => 3150, 22 => 3000, 23 => 5500, 24 => 2500,
        25 => 36000, 26 => 1860, 27 => 2480, 28 => 1840, 29 => 1980,
        30 => 2060, 31 => 11000, 32 => 2230, 33 => 1740, 34 => 1980,
        35 => 1980,
        _ => 3000,
    }
}

/// 1-click recommended Tet 3D Interaction rules covering small/medium/big gifts + heart milestone
/// combining BOTH 3D Tree effects (bloom, wind gust, petal storm, garland, spin) and 3D Lion Dance actions.
pub fn default_tet_lion_rules() -> Vec<Value> {
    vec![
        json!({
            "id": "preset-small-gift",
            "enabled": true,
            "name": "Quà nhỏ (1–99 xu) → Cây nở hoa + Lân gật kép",
            "priority": 10,
            "trigger": { "type": "gift_coins", "giftIds": [], "minCoins": 1, "maxCoins": 99, "minCombo": 1, "keyword": "" },
            "target": { "mode": "round_robin", "lionIds": [] },
            "action": {
                "lionEnabled": true,
                "clip": 15,
                "repeat": 1,
                "speedOverride": null,
                "treeActions": ["bloom"],
                "treeDurationSec": 7,
                "windStrength": 1.6,
                "petalDensity": 44,
                "coupletOverride": { "enabled": false, "line1": "", "line2": "", "holdSeconds": 4.0 }
            },
            "policy": { "interrupt": "drop_if_busy", "cooldownMs": 2000, "returnToIdle": true }
        }),
        json!({
            "id": "preset-mid-gift",
            "enabled": true,
            "name": "Quà vừa (100–999 xu) → Gió mạnh + Hoa rơi + Lân múa ba nhịp",
            "priority": 45,
            "trigger": { "type": "gift_coins", "giftIds": [], "minCoins": 100, "maxCoins": 999, "minCombo": 1, "keyword": "" },
            "target": { "mode": "all", "lionIds": [] },
            "action": {
                "lionEnabled": true,
                "clip": 21,
                "repeat": 1,
                "speedOverride": null,
                "treeActions": ["wind_gust", "petal_storm"],
                "treeDurationSec": 10,
                "windStrength": 2.0,
                "petalDensity": 58,
                "coupletOverride": { "enabled": false, "line1": "", "line2": "", "holdSeconds": 4.0 }
            },
            "policy": { "interrupt": "higher_priority", "cooldownMs": 3000, "returnToIdle": true }
        }),
        json!({
            "id": "preset-vip-gift",
            "enabled": true,
            "name": "Quà lớn (≥ 1.000 xu) → Nở hoa + Dây sáng + Lân chúc Tết & Câu đối",
            "priority": 85,
            "trigger": { "type": "gift_coins", "giftIds": [], "minCoins": 1000, "maxCoins": 0, "minCombo": 1, "keyword": "" },
            "target": { "mode": "all", "lionIds": [] },
            "action": {
                "lionEnabled": true,
                "clip": 31,
                "repeat": 1,
                "speedOverride": null,
                "treeActions": ["bloom", "wind_gust", "petal_storm", "garland_sweep", "star_burst"],
                "treeDurationSec": 14,
                "windStrength": 2.2,
                "petalDensity": 64,
                "coupletOverride": {
                    "enabled": true,
                    "line1": "CẢM ƠN\n{sender}",
                    "line2": "TẶNG {gift}\n×{qty}",
                    "holdSeconds": 5.0
                }
            },
            "policy": { "interrupt": "higher_priority", "cooldownMs": 2000, "returnToIdle": true }
        }),
        json!({
            "id": "preset-heart-milestone",
            "enabled": true,
            "name": "Đạt mốc Tim → Xoay lung linh + Bão hoa rơi + Đại náo 36 giây",
            "priority": 95,
            "trigger": { "type": "heart_milestone", "giftIds": [], "minCoins": 0, "maxCoins": 0, "minCombo": 1, "keyword": "" },
            "target": { "mode": "all", "lionIds": [] },
            "action": {
                "lionEnabled": true,
                "clip": 25,
                "repeat": 1,
                "speedOverride": null,
                "treeActions": ["petal_storm", "garland_sweep", "festive_spin"],
                "treeDurationSec": 15,
                "windStrength": 1.9,
                "petalDensity": 64,
                "coupletOverride": {
                    "enabled": true,
                    "line1": "ĐẠT MỐC TIM\n{hearts}",
                    "line2": "CHÚC MỪNG\nNĂM MỚI",
                    "holdSeconds": 5.0
                }
            },
            "policy": { "interrupt": "higher_priority", "cooldownMs": 5000, "returnToIdle": true }
        }),
    ]
}

#[allow(clippy::too_many_arguments)]
fn tree_rule(
    id: &str,
    name: &str,
    priority: u64,
    trigger: Value,
    actions: &[&str],
    dur: u64,
    wind: f64,
    petal: u64,
    cooldown_ms: u64,
) -> Value {
    json!({
        "id": id,
        "enabled": true,
        "name": name,
        "priority": priority,
        "trigger": trigger,
        "target": { "mode": "all", "lionIds": [] },
        "action": {
            "lionEnabled": false,
            "clip": 1,
            "repeat": 1,
            "speedOverride": null,
            "treeActions": actions,
            "treeDurationSec": dur,
            "windStrength": wind,
            "petalDensity": petal,
            "coupletOverride": { "enabled": false, "line1": "", "line2": "", "holdSeconds": 4.0 }
        },
        "policy": { "interrupt": "immediate", "cooldownMs": cooldown_ms, "returnToIdle": true }
    })
}

#[allow(clippy::too_many_arguments)]
fn lion_rule(
    id: &str,
    name: &str,
    priority: u64,
    trigger: Value,
    target_mode: &str,
    clip: u64,
    interrupt: &str,
    cooldown_ms: u64,
    couplet: Option<(&str, &str, f64)>,
) -> Value {
    let cp = match couplet {
        Some((l1, l2, hold)) => json!({ "enabled": true, "line1": l1, "line2": l2, "holdSeconds": hold }),
        None => json!({ "enabled": false, "line1": "", "line2": "", "holdSeconds": 4.0 }),
    };
    json!({
        "id": id,
        "enabled": true,
        "name": name,
        "priority": priority,
        "trigger": trigger,
        "target": { "mode": target_mode, "lionIds": [] },
        "action": {
            "lionEnabled": true,
            "clip": clip,
            "repeat": 1,
            "speedOverride": null,
            "treeActions": [],
            "treeDurationSec": 8,
            "windStrength": 1.6,
            "petalDensity": 40,
            "coupletOverride": cp
        },
        "policy": { "interrupt": interrupt, "cooldownMs": cooldown_ms, "returnToIdle": true }
    })
}

fn scenario_pack_rules(pack_id: &str) -> Option<(&'static str, &'static str, Vec<Value>)> {
    match pack_id {
        "tree-standard" => Some((
            "Cây 3D · Chuẩn phòng LIVE",
            "trees",
            vec![
                tree_rule("sc-ts-small", "Quà nhỏ (1–99 xu) · Nở hoa", 15, json!({"type":"gift_coins","minCoins":1,"maxCoins":99}), &["bloom"], 7, 1.4, 32, 2000),
                tree_rule("sc-ts-mid", "Quà vừa (100–999 xu) · Gió & Mưa hoa", 45, json!({"type":"gift_coins","minCoins":100,"maxCoins":999}), &["wind_gust","petal_storm"], 10, 2.0, 56, 3000),
                tree_rule("sc-ts-vip", "Quà lớn (≥ 1.000 xu) · Rực rỡ toàn cây", 85, json!({"type":"gift_coins","minCoins":1000,"maxCoins":0}), &["bloom","wind_gust","petal_storm","garland_sweep","star_burst"], 14, 2.2, 64, 2000),
                tree_rule("sc-ts-combo", "Combo ≥ ×5 · Mưa hoa & Dây sáng", 60, json!({"type":"gift_combo","minCombo":5}), &["petal_storm","garland_sweep"], 9, 1.8, 52, 3000),
                tree_rule("sc-ts-heart", "Đạt mốc Tim · Xoay 3D & Bão hoa", 95, json!({"type":"heart_milestone"}), &["petal_storm","garland_sweep","festive_spin"], 15, 1.9, 64, 5000),
                tree_rule("sc-ts-join", "Vào phòng (mỗi 5 người) · Nở hoa chào", 20, json!({"type":"member_join","everyN":5,"memberFilter":""}), &["bloom"], 6, 1.3, 28, 8000),
            ],
        )),
        "tree-hyper" => Some((
            "Cây 3D · Tương tác mạnh",
            "trees",
            vec![
                tree_rule("sc-th-rose", "Hoa hồng (1 xu) · Nở hoa tức thì", 25, json!({"type":"gift_id","giftIds":["5655"]}), &["bloom"], 5, 1.4, 34, 1500),
                tree_rule("sc-th-mid", "Quà từ 10 xu · Gió & Cánh hoa rơi", 45, json!({"type":"gift_coins","minCoins":10,"maxCoins":499}), &["wind_gust","petal_storm"], 9, 1.9, 54, 2000),
                tree_rule("sc-th-vip", "Quà VIP (≥ 500 xu) · Full 6 hiệu ứng 3D", 90, json!({"type":"gift_coins","minCoins":500,"maxCoins":0}), &["bloom","wind_gust","petal_storm","garland_sweep","festive_spin","star_burst"], 15, 2.3, 64, 2000),
                tree_rule("sc-th-follow", "Theo dõi mới · Nở hoa & Bùng sao", 40, json!({"type":"follow"}), &["bloom","star_burst"], 6, 1.5, 36, 3000),
                tree_rule("sc-th-share", "Chia sẻ LIVE · Dây phát sáng thân cây", 40, json!({"type":"share"}), &["garland_sweep"], 7, 1.4, 32, 4000),
                tree_rule("sc-th-chat", "Bình luận “nở hoa” · Nở hoa & Mưa cánh", 50, json!({"type":"chat_keyword","keyword":"nở hoa"}), &["bloom","petal_storm"], 8, 1.6, 48, 6000),
                tree_rule("sc-th-join", "Vào phòng (mỗi 3 người) · Cánh hoa rơi nhẹ", 15, json!({"type":"member_join","everyN":3,"memberFilter":""}), &["petal_storm"], 5, 1.3, 30, 5000),
            ],
        )),
        "tree-chill" => Some((
            "Cây 3D · Nhẹ nhàng Chill",
            "trees",
            vec![
                tree_rule("sc-tc-mid", "Quà ≥ 50 xu · Nở hoa nhẹ", 30, json!({"type":"gift_coins","minCoins":50,"maxCoins":499}), &["bloom"], 6, 1.3, 28, 4000),
                tree_rule("sc-tc-vip", "Quà ≥ 500 xu · Nở hoa & Cánh hoa dịu", 75, json!({"type":"gift_coins","minCoins":500,"maxCoins":0}), &["bloom","petal_storm"], 10, 1.5, 38, 4000),
                tree_rule("sc-tc-heart", "Đạt mốc Tim · Dây sáng & Hoa rơi", 90, json!({"type":"heart_milestone"}), &["garland_sweep","petal_storm"], 12, 1.5, 42, 8000),
                tree_rule("sc-tc-follow", "Theo dõi mới · Nở hoa cảm ơn", 25, json!({"type":"follow"}), &["bloom"], 5, 1.2, 24, 6000),
            ],
        )),
        "lion-full" => Some((
            "Lân 3D · Đầy đủ phòng LIVE",
            "lions",
            vec![
                lion_rule("sc-lf-join", "Vào phòng (mỗi 5 người) · Quét đầu & Chào tên", 20, json!({"type":"member_join","everyN":5,"memberFilter":""}), "round_robin", 14, "drop_if_busy", 8000, Some(("CHÀO MỪNG\n{sender}", "VÀO PHÒNG LIVE", 3.8))),
                lion_rule("sc-lf-follow", "Theo dõi mới · Cúi chào cảm ơn", 30, json!({"type":"follow"}), "round_robin", 2, "queue", 4000, None),
                lion_rule("sc-lf-share", "Chia sẻ LIVE · Lướt nhanh vui mừng", 30, json!({"type":"share"}), "round_robin", 28, "queue", 4000, None),
                lion_rule("sc-lf-small", "Quà nhỏ (1–99 xu) · Gật kép luân phiên", 25, json!({"type":"gift_coins","minCoins":1,"maxCoins":99}), "round_robin", 15, "drop_if_busy", 2000, None),
                lion_rule("sc-lf-mid", "Quà vừa (100–999 xu) · Múa ba nhịp", 55, json!({"type":"gift_coins","minCoins":100,"maxCoins":999}), "all", 21, "higher_priority", 3000, None),
                lion_rule("sc-lf-vip", "Quà lớn (≥ 1.000 xu) · Chúc Tết 11s & Câu đối", 88, json!({"type":"gift_coins","minCoins":1000,"maxCoins":0}), "all", 31, "higher_priority", 2000, Some(("CẢM ƠN\n{sender}", "TẶNG {gift}\n×{qty}", 5.0))),
                lion_rule("sc-lf-heart", "Đạt mốc Tim · Đại náo ngày Tết 36s", 95, json!({"type":"heart_milestone"}), "all", 25, "higher_priority", 5000, Some(("ĐẠT MỐC TIM\n{hearts}", "CHÚC MỪNG\nNĂM MỚI", 5.0))),
            ],
        )),
        "lion-pk-gifts" => Some((
            "Lân 3D · Săn Quà & PK Sôi Động",
            "lions",
            vec![
                lion_rule("sc-lp-small", "Quà 1–49 xu · Gật kép tốc độ", 15, json!({"type":"gift_coins","minCoins":1,"maxCoins":49}), "round_robin", 15, "drop_if_busy", 1500, None),
                lion_rule("sc-lp-mid", "Quà 50–499 xu · Hạ thấp bật cao", 45, json!({"type":"gift_coins","minCoins":50,"maxCoins":499}), "all", 16, "higher_priority", 2000, None),
                lion_rule("sc-lp-combo", "Combo ≥ ×5 · Đứng hai chân cổ vũ", 65, json!({"type":"gift_combo","minCombo":5}), "all", 22, "higher_priority", 3000, None),
                lion_rule("sc-lp-big", "Quà 500–2.999 xu · Chúc Tết 11s & Câu đối", 85, json!({"type":"gift_coins","minCoins":500,"maxCoins":2999}), "all", 31, "higher_priority", 2000, Some(("CẢM ƠN\n{sender}", "TẶNG {gift}\n×{qty}", 4.8))),
                lion_rule("sc-lp-super", "Siêu VIP (≥ 3.000 xu) · Đại náo 36s cắt ngang", 100, json!({"type":"gift_coins","minCoins":3000,"maxCoins":0}), "all", 25, "immediate", 1000, Some(("SIÊU VIP\n{sender}", "TẶNG {gift}\n×{qty}", 6.5))),
                lion_rule("sc-lp-chat", "Bình luận “múa lân” · Múa ba nhịp", 40, json!({"type":"chat_keyword","keyword":"múa lân"}), "round_robin", 21, "queue", 8000, None),
            ],
        )),
        "lion-welcome" => Some((
            "Lân 3D · Chào Khách & Kéo Tương Tác",
            "lions",
            vec![
                lion_rule("sc-lw-join", "Vào phòng (mỗi 3 người) · Quét đầu & Câu đối", 30, json!({"type":"member_join","everyN":3,"memberFilter":""}), "round_robin", 14, "queue", 6000, Some(("CHÀO MỪNG\n{sender}", "VÀO PHÒNG LIVE", 3.6))),
                lion_rule("sc-lw-follow", "Theo dõi mới · Đứng hai chân & Cảm ơn", 45, json!({"type":"follow"}), "all", 22, "queue", 4000, Some(("CẢM ƠN\n{sender}", "ĐÃ THEO DÕI", 4.0))),
                lion_rule("sc-lw-share", "Chia sẻ LIVE · Nhảy sang phải & Cảm ơn", 45, json!({"type":"share"}), "all", 33, "queue", 4000, Some(("CẢM ƠN\n{sender}", "ĐÃ CHIA SẺ", 4.0))),
                lion_rule("sc-lw-chat", "Bình luận “chúc tết” · Mở câu đối Chúc Tết", 55, json!({"type":"chat_keyword","keyword":"chúc tết"}), "all", 23, "higher_priority", 6000, Some(("CHÚC MỪNG\nNĂM MỚI", "VẠN SỰ NHƯ Ý", 4.5))),
                lion_rule("sc-lw-heart", "Đạt mốc Tim · Chúc Tết 11 giây", 85, json!({"type":"heart_milestone"}), "all", 31, "higher_priority", 5000, Some(("ĐẠT MỐC TIM\n{hearts}", "CẢM ƠN CẢ NHÀ", 5.0))),
            ],
        )),
        "lion-squad" => Some((
            "Lân 3D · Song Lân / Đội Lân Đồng Diễn",
            "lions",
            vec![
                lion_rule("sc-ls-small", "Quà nhỏ (1–99 xu) · Luân phiên từng Lân nhảy", 25, json!({"type":"gift_coins","minCoins":1,"maxCoins":99}), "round_robin", 20, "drop_if_busy", 1500, None),
                lion_rule("sc-ls-join", "Vào phòng (mỗi 5 người) · 1 Lân gật đầu chào", 18, json!({"type":"member_join","everyN":5,"memberFilter":""}), "round_robin", 2, "drop_if_busy", 6000, None),
                lion_rule("sc-ls-mid", "Quà vừa (100–999 xu) · Cả đội múa ba nhịp", 60, json!({"type":"gift_coins","minCoins":100,"maxCoins":999}), "all", 21, "higher_priority", 2500, None),
                lion_rule("sc-ls-vip", "Quà lớn (≥ 1.000 xu) · Cả đội Chúc Tết & Câu đối", 88, json!({"type":"gift_coins","minCoins":1000,"maxCoins":0}), "all", 31, "higher_priority", 2000, Some(("CẢM ƠN\n{sender}", "TẶNG {gift}\n×{qty}", 5.0))),
                lion_rule("sc-ls-heart", "Đạt mốc Tim · Cả đội Đại náo 36 giây", 95, json!({"type":"heart_milestone"}), "all", 25, "higher_priority", 5000, Some(("ĐẠT MỐC TIM\n{hearts}", "AN KHANG THỊNH VƯỢNG", 5.5))),
            ],
        )),
        "combo-tet-live" => {
            let mut combined = scenario_pack_rules("tree-standard")?.2;
            combined.extend(scenario_pack_rules("lion-full")?.2);
            Some(("Combo Trọn Gói Tết LIVE (Cây + Lân)", "combo", combined))
        }
        _ => None,
    }
}

pub fn scenario_packs_catalog() -> Value {
    json!([
        {
            "id": "combo-tet-live",
            "scope": "combo",
            "recommended": true,
            "title": "Combo Trọn Gói Tết LIVE (Cây 3D + Lân 3D)",
            "desc": "1 bấm cài đồng bộ 13 luật hoàn chỉnh cho cả Cây 3D và Con Lân 3D (Vào phòng, Follow, Share, Quà xu, Combo, Mốc tim + Câu đối động).",
            "count": 13,
            "tags": ["Cây 3D", "Lân 3D", "Vào phòng", "Quà xu", "Combo", "Mốc tim", "Câu đối"]
        },
        {
            "id": "tree-standard",
            "scope": "trees",
            "recommended": true,
            "title": "Cây 3D · Chuẩn phòng LIVE",
            "desc": "Cân bằng, mượt mà: Quà nhỏ nở hoa, Quà vừa tăng gió + mưa hoa, Quà lớn full hiệu ứng, Combo, Mốc tim xoay 3D & chào khách vào phòng.",
            "count": 6,
            "tags": ["Quà xu", "Combo", "Mốc tim", "Vào phòng"]
        },
        {
            "id": "tree-hyper",
            "scope": "trees",
            "recommended": false,
            "title": "Cây 3D · Tương tác mạnh (Kéo mắt xem)",
            "desc": "Phản hồi sôi động từ Hoa hồng 1 xu, Follow, Share, bình luận “nở hoa”, khách vào phòng cho tới Quà VIP full 6 hiệu ứng 3D.",
            "count": 7,
            "tags": ["Hoa hồng", "Quà xu", "Follow", "Share", "Bình luận", "Vào phòng"]
        },
        {
            "id": "tree-chill",
            "scope": "trees",
            "recommended": false,
            "title": "Cây 3D · Nhẹ nhàng Chill (Mượt máy yếu)",
            "desc": "Hiệu ứng dịu mắt, tối ưu cho máy cấu hình trung bình hoặc phiên LIVE trò chuyện nhẹ nhàng.",
            "count": 4,
            "tags": ["Quà xu", "Mốc tim", "Follow"]
        },
        {
            "id": "lion-full",
            "scope": "lions",
            "recommended": true,
            "title": "Lân 3D · Đầy đủ phòng LIVE",
            "desc": "Đầy đủ từ chào khách vào phòng (hiện câu đối {sender}), Follow, Share, Quà nhỏ/vừa/lớn (Chúc Tết 11s + câu đối) đến Mốc tim Đại náo 36s.",
            "count": 7,
            "tags": ["Vào phòng", "Follow", "Share", "Quà xu", "Mốc tim", "Câu đối"]
        },
        {
            "id": "lion-pk-gifts",
            "scope": "lions",
            "recommended": false,
            "title": "Lân 3D · Săn Quà & PK Sôi Động",
            "desc": "Ưu tiên cao cho quà & combo liên tiếp: Siêu VIP ≥ 3.000 xu cắt ngang diễn Đại náo 36s ngay lập tức + bình luận “múa lân”.",
            "count": 6,
            "tags": ["Quà xu", "Siêu VIP", "Combo", "Bình luận", "Câu đối"]
        },
        {
            "id": "lion-welcome",
            "scope": "lions",
            "recommended": false,
            "title": "Lân 3D · Chào Khách & Kéo Tương Tác",
            "desc": "Tập trung giữ chân khán giả mới: tự động nhả câu đối cảm ơn tên người Vào phòng, Theo dõi, Chia sẻ và gõ “chúc tết”.",
            "count": 5,
            "tags": ["Vào phòng", "Follow", "Share", "Bình luận", "Mốc tim"]
        },
        {
            "id": "lion-squad",
            "scope": "lions",
            "recommended": false,
            "title": "Lân 3D · Song Lân / Đội Lân Đồng Diễn",
            "desc": "Dành cho sân khấu 2–6 Con Lân: quà nhỏ & vào phòng múa luân phiên từng con, quà lớn & mốc tim cả đội đồng diễn đều tăm tắp.",
            "count": 5,
            "tags": ["2+ Con Lân", "Luân phiên", "Đồng diễn", "Quà xu", "Mốc tim"]
        }
    ])
}

pub fn apply_scenario_pack(
    project: &mut Value,
    pack_id: &str,
    replace_scope: bool,
) -> Result<(String, &'static str, usize), String> {
    let Some((title, scope, pack_rules)) = scenario_pack_rules(pack_id) else {
        return Err("Không tìm thấy gói kịch bản yêu cầu.".into());
    };
    ensure(project);
    let mut rules = project["live"]["lionRules"]
        .as_array()
        .cloned()
        .unwrap_or_default();

    if replace_scope {
        rules.retain(|r| {
            let is_tree_rule = r["action"]["lionEnabled"] == false;
            match scope {
                "trees" => !is_tree_rule,
                "lions" => is_tree_rule,
                _ => false,
            }
        });
    }

    let mut existing_ids: HashSet<String> = rules
        .iter()
        .filter_map(|r| r["id"].as_str().map(str::to_owned))
        .collect();
    let mut added = 0usize;
    for rule in pack_rules {
        let rid = rule["id"].as_str().unwrap_or("").to_owned();
        if !rid.is_empty() && existing_ids.contains(&rid) {
            continue;
        }
        if !rid.is_empty() {
            existing_ids.insert(rid);
        }
        rules.push(rule);
        added += 1;
    }

    project["live"]["lionRules"] = json!(rules);
    separate_project_rules(project);
    Ok((title.to_owned(), scope, added))
}

#[derive(Clone, Debug, Default)]
pub struct LionEventContext {
    pub event_type: String,
    pub gift_id: String,
    pub gift_name: String,
    pub coins: u64,
    pub qty: u64,
    pub combo: u64,
    pub hearts: u64,
    pub sender: String,
    pub sender_id: String,
    pub chat_text: String,
}

pub fn expand_couplet_template(tpl: &str, ctx: &LionEventContext) -> String {
    let sender = if ctx.sender.trim().is_empty() { "KHÁN GIẢ" } else { ctx.sender.trim() };
    let gift = if ctx.gift_name.trim().is_empty() { "QUÀ LIVE" } else { ctx.gift_name.trim() };
    let replaced = tpl
        .replace("{sender}", sender)
        .replace("{gift}", gift)
        .replace("{qty}", &ctx.qty.max(1).to_string())
        .replace("{coins}", &ctx.coins.to_string())
        .replace("{hearts}", &ctx.hearts.to_string());
    replaced.chars().take(88).collect()
}

// Split legacy combined rules once when opening a project or restoring its preferences.
// Keep the existing list format so older projects and the event dispatcher still work.
pub fn separate_rules(rules: &mut Vec<Value>) {
    let mut ids: HashSet<String> = rules.iter()
        .filter_map(|r| r["id"].as_str().map(str::to_owned)).collect();
    let mut trees = Vec::new();
    for rule in rules.iter_mut() {
        if rule["action"]["lionEnabled"] == false
            || !rule["action"]["treeActions"].as_array().is_some_and(|a| !a.is_empty())
        {
            continue;
        }
        let mut tree = rule.clone();
        let mut id = format!("{}-tree", rule["id"].as_str().unwrap_or("rule"));
        while !ids.insert(id.clone()) {
            id.push_str("-tree");
        }
        tree["id"] = json!(id);
        tree["action"]["lionEnabled"] = json!(false);
        rule["action"]["treeActions"] = json!([]);
        trees.push(tree);
    }
    rules.extend(trees);
}

pub fn separate_project_rules(project: &mut Value) {
    if let Some(rules) = project["live"]["lionRules"].as_array_mut() {
        separate_rules(rules);
    }
}

pub fn clear_lion_runtime(project: &mut Value) {
    ensure(project);
    project["live"]["lionRuntime"] = json!({});
    project["live"]["scene3dRuntime"] = json!({});
}

fn dispatch_tree_actions(project: &mut Value, rule: &Value, time: u64) -> bool {
    let Some(actions) = rule["action"]["treeActions"].as_array() else {
        return false;
    };
    if actions.is_empty() {
        return false;
    }
    if !project["live"]["scene3dRuntime"].is_object() {
        project["live"]["scene3dRuntime"] = json!({});
    }
    let dur_ms = count(&rule["action"], &["treeDurationSec"], 8).clamp(3, 30).saturating_mul(1000);
    let until = time.saturating_add(dur_ms);
    let wind_strength = rule["action"]["windStrength"]
        .as_f64()
        .filter(|v| v.is_finite())
        .unwrap_or(2.0)
        .clamp(0.8, 2.5);
    let petal_density = count(&rule["action"], &["petalDensity"], 60).clamp(16, 64);

    let mut fired = false;
    let mut trigger_stars = false;
    {
        let rt = &mut project["live"]["scene3dRuntime"];
        for item in actions {
            match item.as_str().unwrap_or("") {
                "bloom" => {
                    let next_seq = count(rt, &["bloomSeq"], 0).saturating_add(1);
                    rt["bloomSeq"] = json!(next_seq);
                    rt["bloomAt"] = json!(time);
                    fired = true;
                }
                "wind_gust" => {
                    rt["windFrom"] = json!(time);
                    rt["windUntil"] = json!(count(rt, &["windUntil"], 0).max(until));
                    rt["windStrength"] = json!(wind_strength);
                    fired = true;
                }
                "petal_storm" => {
                    rt["petalFrom"] = json!(time);
                    rt["petalUntil"] = json!(count(rt, &["petalUntil"], 0).max(until));
                    rt["petalDensity"] = json!(petal_density);
                    fired = true;
                }
                "garland_sweep" => {
                    rt["garlandFrom"] = json!(time);
                    rt["garlandUntil"] = json!(count(rt, &["garlandUntil"], 0).max(until));
                    fired = true;
                }
                "festive_spin" => {
                    rt["spinFrom"] = json!(time);
                    rt["spinUntil"] = json!(count(rt, &["spinUntil"], 0).max(until));
                    fired = true;
                }
                "star_burst" => {
                    rt["starFrom"] = json!(time);
                    rt["starUntil"] = json!(count(rt, &["starUntil"], 0).max(until));
                    trigger_stars = true;
                    fired = true;
                }
                _ => {}
            }
        }
    }
    if trigger_stars {
        let old = count(&project["live"], &["giftBurstUntil"], 0);
        project["live"]["giftBurstFrom"] = json!(time);
        project["live"]["giftBurstUntil"] = json!(old.max(until));
    }
    fired
}

fn rule_matches(rule: &Value, ctx: &LionEventContext) -> bool {
    if rule["enabled"] == false {
        return false;
    }
    let trig = &rule["trigger"];
    match trig["type"].as_str().unwrap_or("") {
        "gift_any" => ctx.event_type == "gift",
        "gift_id" => {
            if ctx.event_type != "gift" {
                return false;
            }
            let Some(ids) = trig["giftIds"].as_array() else { return false };
            if ids.is_empty() {
                return false;
            }
            let gname_low = ctx.gift_name.to_lowercase();
            ids.iter().any(|v| {
                if let Some(s) = v.as_str() {
                    let s = s.trim();
                    !s.is_empty() && (s == ctx.gift_id || gname_low.contains(&s.to_lowercase()))
                } else if let Some(n) = v.as_u64() {
                    n.to_string() == ctx.gift_id
                } else {
                    false
                }
            })
        }
        "gift_coins" => {
            if ctx.event_type != "gift" {
                return false;
            }
            let min_c = count(trig, &["minCoins"], 0);
            let max_c = count(trig, &["maxCoins"], 0);
            ctx.coins >= min_c && (max_c == 0 || ctx.coins <= max_c)
        }
        "gift_combo" => {
            if ctx.event_type != "gift" {
                return false;
            }
            let min_combo = count(trig, &["minCombo"], 2).max(1);
            ctx.combo >= min_combo
        }
        "heart_milestone" => ctx.event_type == "heart_milestone",
        "follow" => ctx.event_type == "follow",
        "share" => ctx.event_type == "share",
        "member_join" => {
            if ctx.event_type != "member" {
                return false;
            }
            let filter = trig["memberFilter"].as_str().unwrap_or("").trim();
            if filter.is_empty() {
                true
            } else {
                let low_name = ctx.sender.to_lowercase();
                let low_id = ctx.sender_id.trim_start_matches('@').to_lowercase();
                filter
                    .split(',')
                    .map(|s| s.trim().trim_start_matches('@'))
                    .filter(|s| !s.is_empty())
                    .any(|f| {
                        let fl = f.to_lowercase();
                        low_name.contains(&fl) || (!low_id.is_empty() && low_id.contains(&fl))
                    })
            }
        }
        "chat_keyword" => {
            if ctx.event_type != "chat" {
                return false;
            }
            let kw = trig["keyword"].as_str().unwrap_or("").trim();
            !kw.is_empty() && ctx.chat_text.to_lowercase().contains(&kw.to_lowercase())
        }
        _ => false,
    }
}

fn resolve_target_lions(project: &mut Value, target: &Value) -> Vec<u64> {
    let visible: Vec<u64> = project["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|o| o["type"] == "lion3d" && o["hidden"] != true)
        .filter_map(|o| o["id"].as_u64())
        .collect();
    if visible.is_empty() {
        return Vec::new();
    }
    match target["mode"].as_str().unwrap_or("all") {
        "specific" => {
            let wanted: HashSet<u64> = target["lionIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_u64().or_else(|| v.as_str()?.parse().ok()))
                .collect();
            visible.into_iter().filter(|id| wanted.contains(id)).collect()
        }
        "round_robin" => {
            let cursor = count(&project["live"], &["lionRoundRobin"], 0) as usize;
            let chosen = visible[cursor % visible.len()];
            project["live"]["lionRoundRobin"] = json!((cursor + 1) as u64);
            vec![chosen]
        }
        _ => visible,
    }
}

fn build_lion_command(rule: &Value, ctx: &LionEventContext, seq: u64, time: u64, immediate: bool) -> Value {
    let action = &rule["action"];
    let policy = &rule["policy"];
    let clip = count(action, &["clip"], 25).min(35);
    let repeat = count(action, &["repeat"], 1).clamp(1, 5);
    let priority = count(rule, &["priority"], 50).clamp(1, 100);
    let speed_override = action["speedOverride"]
        .as_f64()
        .filter(|s| s.is_finite() && *s > 0.05 && *s <= 2.5);
    let base_dur = lion_clip_duration_ms(clip).saturating_mul(repeat);
    let eff_dur = if let Some(spd) = speed_override {
        ((base_dur as f64) / spd).round().max(400.0) as u64
    } else {
        base_dur
    };
    let mut cmd = json!({
        "seq": seq,
        "ruleId": rule["id"].as_str().unwrap_or(""),
        "clip": clip,
        "repeat": repeat,
        "priority": priority,
        "startedAt": time,
        "durationMs": eff_dur,
        "endsAt": time.saturating_add(eff_dur),
        "returnToIdle": policy["returnToIdle"] != false,
        "immediate": immediate,
    });
    if let Some(spd) = speed_override {
        cmd["speedOverride"] = json!(spd);
    }
    let cp = &action["coupletOverride"];
    if cp["enabled"] == true {
        let l1 = expand_couplet_template(cp["line1"].as_str().unwrap_or(""), ctx);
        let l2 = expand_couplet_template(cp["line2"].as_str().unwrap_or(""), ctx);
        if !l1.trim().is_empty() {
            cmd["coupletText"] = json!(l1);
            cmd["coupletSecond"] = json!(l2);
            if let Some(hold) = cp["holdSeconds"].as_f64().filter(|h| h.is_finite() && *h >= 1.0) {
                cmd["coupletHoldSeconds"] = json!(hold.clamp(1.0, 15.0));
            }
        }
    }
    cmd
}

fn dispatch_to_lion(project: &mut Value, lion_id: u64, rule: &Value, ctx: &LionEventContext, time: u64) -> bool {
    let key = lion_id.to_string();
    let policy_mode = rule["policy"]["interrupt"].as_str().unwrap_or("higher_priority");
    let new_priority = count(rule, &["priority"], 50).clamp(1, 100);

    if !project["live"]["lionRuntime"].is_object() {
        project["live"]["lionRuntime"] = json!({});
    }

    let (is_busy, current_priority) = match project["live"]["lionRuntime"].get(&key) {
        Some(slot) if slot.is_object() => {
            let ends_at = count(slot, &["endsAt"], 0);
            let active = ends_at > time && count(slot, &["seq"], 0) > 0;
            (active, count(slot, &["priority"], 0))
        }
        _ => (false, 0),
    };

    let should_start_now = !is_busy
        || policy_mode == "immediate"
        || (policy_mode == "higher_priority" && new_priority > current_priority);

    if should_start_now {
        let next_seq = count(&project["live"], &["lionSeq"], 0).saturating_add(1);
        project["live"]["lionSeq"] = json!(next_seq);
        let existing_queue = project["live"]["lionRuntime"]
            .get(&key)
            .and_then(|s| s["queue"].as_array().cloned())
            .unwrap_or_default();
        let mut cmd = build_lion_command(rule, ctx, next_seq, time, policy_mode == "immediate" && is_busy);
        cmd["queue"] = json!(existing_queue);
        project["live"]["lionRuntime"][key] = cmd;
        true
    } else if policy_mode == "drop_if_busy" {
        false
    } else {
        // Enqueue (FIFO ordered by priority desc, capped at 8 pending actions per lion)
        let queued_item = build_lion_command(rule, ctx, 0, time, false);
        let slot = &mut project["live"]["lionRuntime"][key];
        let mut queue = slot["queue"].as_array().cloned().unwrap_or_default();
        if queue.len() >= 8 {
            return false;
        }
        let insert_at = queue
            .iter()
            .position(|item| count(item, &["priority"], 0) < new_priority)
            .unwrap_or(queue.len());
        queue.insert(insert_at, queued_item);
        slot["queue"] = json!(queue);
        true
    }
}
pub fn ensure(project:&mut Value){
    if !project["live"].is_object(){project["live"]=defaults();}
    for (key,value) in defaults().as_object().unwrap(){if project["live"].get(key).is_none(){project["live"][key]=value.clone();}}
}
pub fn now()->u64{std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64}
fn count(value:&Value,keys:&[&str],fallback:u64)->u64{keys.iter().find_map(|key|value.get(*key).and_then(|v|v.as_u64().or_else(||v.as_f64().filter(|n|n.is_finite()&&*n>=0.).map(|n|n as u64)).or_else(||v.as_str()?.parse().ok()))).unwrap_or(fallback)}
fn text(value:&Value,keys:&[&str])->String{keys.iter().find_map(|key|value.get(*key).and_then(|v|v.as_str().map(str::to_owned).or_else(||v.as_u64().map(|n|n.to_string()))).filter(|s|!s.is_empty())).unwrap_or_default()}
fn url(value:&Value)->String{
    if let Some(s)=value.as_str(){return if s.starts_with("https://"){s.into()}else{String::new()}}
    if let Some(a)=value.as_array(){return a.iter().map(url).find(|s|!s.is_empty()).unwrap_or_default()}
    if let Some(object)=value.as_object(){for key in ["urlList","url_list","url"]{if let Some(value)=object.get(key){let s=url(value);if !s.is_empty(){return s}}}}
    String::new()
}
fn first_url(value:&Value,keys:&[&str])->String{keys.iter().map(|key|url(&value[*key])).find(|s|!s.is_empty()).unwrap_or_default()}
fn add(value:&mut Value,key:&str,n:u64){value[key]=json!(value[key].as_u64().unwrap_or(0).saturating_add(n));}
#[derive(Clone)]pub struct Region{pub tree:Transform,pub mask:Option<std::sync::Arc<crate::anchoring::AlphaMask>>}
impl Region{
    #[cfg(test)]pub fn new(tree:Transform)->Self{Self{tree,mask:None}}
    pub fn contains(&self,point:Pos2)->bool{
        let uv=crate::anchoring::to_local(self.tree,point);
        if let Some(mask)=&self.mask{return (0.20..=0.84).contains(&uv.y)&&mask.solid(uv)}
        inside(uv,&[pos2(0.5,0.15),pos2(0.78,0.52),pos2(0.94,0.86),pos2(0.06,0.86),pos2(0.22,0.52)])
    }
    pub fn fits(&self,point:Pos2,size:f32,project:&Value)->bool{
        if !self.contains(point){return false}
        if let Some(poly)=project["safePoly"].as_array().filter(|p|p.len()>=3&&(project["safePolyTree"].is_null()||project["safePolyTree"]==project["treeImage"]["src"] ) ){
            let poly=poly.iter().filter_map(|p|Some(pos2(p["x"].as_f64()? as f32,p["y"].as_f64()? as f32))).collect::<Vec<_>>();
            let unrotated=self.tree.center+Rot2::from_angle(-self.tree.rotation)*(point-self.tree.center);
            let root=pos2(360.+number(project,"treeX",0.),680.+number(project,"treeY",0.));
            let local=pos2(360.,680.)+(unrotated-root)/(number(project,"treeScale",100.).clamp(10.,400.)/100.);
            if !inside(local,&poly){return false}
        }
        if self.mask.is_none(){return true}
        let size=(size*number(&project["live"],"globalScale",100.).clamp(20.,300.)/100.).min(number(&project["live"],"maxGiftSize",260.).clamp(40.,500.));
        let cord=size*(0.48+number(&project["live"],"cord",65.).clamp(0.,200.)/100.);
        if !self.contains(point+Rot2::from_angle(self.tree.rotation)*vec2(0.,-cord)){return false}
        // Test the ornament footprint, not just its center. Labels remain upright outside the ornament.
        (0..8).all(|i|{
            let angle=i as f32*std::f32::consts::FRAC_PI_4;
            self.contains(point+Rot2::from_angle(self.tree.rotation)*vec2(angle.cos(),angle.sin())*size*0.36)
        })
    }
    fn place(&self,objects:&[Value],size:f32,coins:u64,serial:u64,project:&Value,preferred:Option<Pos2>)->Option<(Pos2,f32)>{
        let mut size=size.max(12.);
        for _ in 0..9{
            let mut best:Option<(f32,Pos2)>=None;
            for row in 0..48{for col in 0..32{
                let uv=pos2(col as f32/31.,row as f32/47.);
                let point=crate::anchoring::to_world(self.tree,uv);
                if !self.fits(point,size,project)||point.x<0.||point.x>720.||point.y<0.||point.y>1280.{continue}
                let score=if let Some(preferred)=preferred{-point.distance(preferred)}else{
                    let spacing=objects.iter().filter(|o|o["type"]=="ball"&&o["hidden"]!=true).map(|o|{
                        point.distance(pos2(number(o,"x",360.),number(o,"y",640.)))-(size+number(o,"size",94.))*0.52
                    }).fold(400.,f32::min);
                    let rank=if coins>=1000{0.1}else{0.};let band=0.30+(objects.len().min(18) as f32)*0.024-rank;
                    spacing.min(120.)-(uv.y-band).abs()*110.+((serial+col+row*32)%7) as f32
                };
                if best.is_none_or(|(previous,_)|score>previous){best=Some((score,point));}
            }}
            if let Some((_,point))=best{return Some((point,size))}
            if size<=12.{break}size=(size*0.75).max(12.);
        }
        None
    }
}
/// Revalidate after a template change or a direct edit; moving the whole tree keeps local coordinates.
pub fn constrain(project:&mut Value,region:&Region)->bool{
    let hang_len=project["hangPoints"].as_array().map_or(0,Vec::len);
    let Some(objects)=project["objects"].as_array()else{return false};let mut changes=Vec::new();
    let mut clear_unavailable=Vec::new();
    for (index,object) in objects.iter().enumerate(){
        if object["live"]!=true||object["treeAttached"]==false{continue}
        if project["live"]["drop"]==true&&object["liveDropAt"].as_u64().is_some_and(|at|at>0&&now()>=at){continue}
        if let Some(slot)=object["hangIndex"].as_u64().map(|i|i as usize).filter(|&i|i<hang_len){
            if let Some(uv)=crate::anchoring::hang_point_uv(project,slot){
                if region.mask.as_ref().is_none_or(|mask|mask.solid(uv)){
                    if object["attachmentUnavailable"]==true{clear_unavailable.push(index);}
                    continue;
                }
            }
        }
        let point=pos2(number(object,"x",360.),number(object,"y",680.));let size=number(object,"size",94.);
        if !region.fits(point,size,project){
            changes.push((index,region.place(objects,size,0,index as u64,project,Some(point))));
        }else if object["attachmentUnavailable"]==true{
            changes.push((index,Some((point,size))));
        }
    }
    let mut changed=false;
    for index in clear_unavailable{
        project["objects"][index]["attachmentUnavailable"]=json!(false);
        changed=true;
    }
    for (index,placement) in changes{
        let object=&mut project["objects"][index];
        if let Some((point,size))=placement{
            object["x"]=json!(point.x);object["y"]=json!(point.y);object["size"]=json!(size);object["attachmentUnavailable"]=json!(false);
            crate::anchoring::capture(object,region.tree);changed=true;
        }else{object["attachmentUnavailable"]=json!(true);}
    }
    changed
}
fn inside(p:Pos2,poly:&[Pos2])->bool{if poly.len()<3{return false}let mut yes=false;let mut j=poly.len()-1;for i in 0..poly.len(){let a=poly[i];let b=poly[j];if (a.y>p.y)!=(b.y>p.y)&&p.x<(b.x-a.x)*(p.y-a.y)/(b.y-a.y)+a.x{yes=!yes}j=i;}yes}
#[derive(Clone)]struct Combo{qty:u64,at:u64,ended:bool,key:String}
#[derive(Default)]pub struct Engine{seen:HashSet<String>,seen_order:VecDeque<String>,combos:HashMap<String,Combo>,lion_rule_last_at:HashMap<String,u64>,member_join_counts:HashMap<String,u64>,serial:u64,pub last:String,pub accepted:u64,pub ignored:u64}
impl Engine{
    pub fn reset(&mut self){*self=Self::default();}
    pub fn trigger_lion_rules(&mut self, project: &mut Value, ctx: &LionEventContext, time: u64) -> bool {
        ensure(project);
        let rules = project["live"]["lionRules"].as_array().cloned().unwrap_or_default();
        if rules.is_empty() {
            return false;
        }
        let mut indexed: Vec<(usize, Value)> = rules.into_iter().enumerate().collect();
        indexed.sort_by(|a, b| {
            count(&b.1, &["priority"], 50)
                .cmp(&count(&a.1, &["priority"], 50))
                .then_with(|| a.0.cmp(&b.0))
        });

        let mut triggered_lions: HashSet<u64> = HashSet::new();
        let mut any_changed = false;

        for (_, rule) in indexed {
            if !rule_matches(&rule, ctx) {
                continue;
            }
            let rule_id = rule["id"].as_str().unwrap_or("").to_owned();
            if rule["trigger"]["type"].as_str() == Some("member_join") {
                let every_n = count(&rule["trigger"], &["everyN"], 1).max(1);
                if every_n > 1 {
                    let c = self.member_join_counts.entry(rule_id.clone()).or_insert(0);
                    *c = c.saturating_add(1);
                    if *c % every_n != 0 {
                        continue;
                    }
                }
            }
            let cooldown = count(&rule["policy"], &["cooldownMs"], 0);
            if cooldown > 0
                && !rule_id.is_empty()
                && let Some(&last_at) = self.lion_rule_last_at.get(&rule_id)
                && time.saturating_sub(last_at) < cooldown
            {
                continue;
            }
            let mut rule_fired = false;
            if dispatch_tree_actions(project, &rule, time) {
                rule_fired = true;
                any_changed = true;
            }
            if rule["action"]["lionEnabled"] != false {
                let targets = resolve_target_lions(project, &rule["target"]);
                let fresh_targets: Vec<u64> = targets
                    .into_iter()
                    .filter(|id| !triggered_lions.contains(id))
                    .collect();
                for lion_id in fresh_targets {
                    if dispatch_to_lion(project, lion_id, &rule, ctx, time) {
                        triggered_lions.insert(lion_id);
                        rule_fired = true;
                        any_changed = true;
                    }
                }
            }
            if rule_fired && !rule_id.is_empty() {
                self.lion_rule_last_at.insert(rule_id, time);
            }
        }
        any_changed
    }

    pub fn test_lion_rule(&mut self, project: &mut Value, rule_id: &str, time: u64) -> bool {
        ensure(project);
        let Some(rule) = project["live"]["lionRules"]
            .as_array()
            .and_then(|arr| arr.iter().find(|r| r["id"].as_str() == Some(rule_id)))
            .cloned()
        else {
            return false;
        };
        let trig_type = rule["trigger"]["type"].as_str().unwrap_or("gift_any");
        let hearts = count(&project["live"], &["heartTotal"], 0).max(10000);
        let min_c = count(&rule["trigger"], &["minCoins"], 100).max(1);
        let min_combo = count(&rule["trigger"], &["minCombo"], 5).max(1);
        let ctx = LionEventContext {
            event_type: match trig_type {
                "heart_milestone" => "heart_milestone".into(),
                "follow" => "follow".into(),
                "share" => "share".into(),
                "member_join" => "member".into(),
                "chat_keyword" => "chat".into(),
                _ => "gift".into(),
            },
            gift_id: rule["trigger"]["giftIds"]
                .as_array()
                .and_then(|a| a.first())
                .and_then(|v| v.as_str().map(str::to_owned).or_else(|| v.as_u64().map(|n| n.to_string())))
                .unwrap_or_else(|| "5655".into()),
            gift_name: "Quà VIP".into(),
            coins: min_c,
            qty: min_combo,
            combo: min_combo,
            hearts,
            sender: "MINH ANH".into(),
            sender_id: "minh_anh".into(),
            chat_text: rule["trigger"]["keyword"].as_str().unwrap_or("chúc tết").into(),
        };
        let mut fired = dispatch_tree_actions(project, &rule, time);
        if rule["action"]["lionEnabled"] != false {
            let targets = resolve_target_lions(project, &rule["target"]);
            for lion_id in targets {
                let mut forced_rule = rule.clone();
                forced_rule["policy"]["interrupt"] = json!("immediate");
                if dispatch_to_lion(project, lion_id, &forced_rule, &ctx, time) {
                    fired = true;
                }
            }
        }
        fired
    }

    pub fn process(&mut self,project:&mut Value,event:&Event,catalog:&Value,region:&Region,time:u64,test:bool)->bool{
        self.process_with_entitlement(project,event,catalog,region,time,test,None,true)
    }
    #[allow(clippy::too_many_arguments)]
    pub fn process_with_entitlement(&mut self,project:&mut Value,event:&Event,catalog:&Value,region:&Region,time:u64,test:bool,entitlement_cap:Option<u32>,heart_multi_fx:bool)->bool{
        ensure(project);if project["live"]["enabled"]!=true{return false}
        let d=event.payload.get("data").filter(|v|v.is_object()).unwrap_or(&event.payload);
        let kind=event.kind.trim_start_matches("tiktok.");
        if kind=="like"{return self.likes(project,d,time,test,heart_multi_fx)}
        if matches!(kind, "chat" | "follow" | "share" | "member") {
            let nick = {
                let n = text(d, &["nickname", "nickName", "uniqueId", "username"]);
                if n.is_empty() { "Khán giả".into() } else { n }
            };
            let ctx = LionEventContext {
                event_type: kind.to_owned(),
                sender: nick,
                sender_id: text(d, &["uniqueId", "username", "userId"]),
                chat_text: text(d, &["comment", "content", "text"]),
                hearts: count(&project["live"], &["heartTotal"], 0),
                ..Default::default()
            };
            return self.trigger_lion_rules(project, &ctx, time);
        }
        if kind!="gift"{return false}
        let auto_hang = project["live"]["auto"] == true;
        let has_lion_rules = project["live"]["lionRules"].as_array().is_some_and(|a| !a.is_empty());
        if !auto_hang && !has_lion_rules { return false }
        let gift=&d["gift"];let user=&d["user"];
        let gid={let a=text(d,&["giftId","gift_id"]);if a.is_empty(){text(gift,&["id","giftId"])}else{a}};
        let cat=catalog["gifts"].as_array().and_then(|rows|rows.iter().find(|g|text(g,&["id"])==gid));
        let qty=count(d,&["repeatCount","repeat_count","count"],count(gift,&["repeatCount"],1)).clamp(1,100000);
        let unit=count(d,&["diamondCount","diamond_count","diamonds"],count(gift,&["diamondCount"],cat.map(|c|count(c,&["coins"],0)).unwrap_or(0))).min(1_000_000_000);
        if unit.saturating_mul(qty)<count(&project["live"],&["minCoins"],0){return false}
        let mut identity=text(d,&["userId","user_id","uniqueId","username"]);if identity.is_empty(){identity=text(user,&["userId","id","uniqueId","displayId","username"]);}
        let mut nick=text(d,&["nickname","nickName","sender"]);if nick.is_empty(){nick=text(user,&["nickname","nickName","displayName"]);}if nick.is_empty(){nick=d["user"].as_str().unwrap_or(&identity).to_owned();}if nick.is_empty(){nick="Khán giả".into()}
        let name={let a=text(d,&["giftName","gift_name"]);if a.is_empty(){cat.map(|c|text(c,&["vi","name"])).filter(|s|!s.is_empty()).unwrap_or_else(||"Quà TikTok".into())}else{a}};
        let msg=text(d,&["msgId","msg_id","transactionId","eventId"]);let msg=if msg.is_empty(){text(&d["common"],&["msgId"])}else{msg};
        self.serial+=1;
        if identity.is_empty(){identity=format!("anonymous:{}",if msg.is_empty(){self.serial.to_string()}else{msg.clone()});}
        let prefix=if test{"test"}else{"real"};let mut effective=qty;let mut combo_object=String::new();
        let gift_type=count(d,&["giftType","gift_type"],count(gift,&["type"],0));
        let end=&d["repeatEnd"];let end=if end.is_null(){&d["repeat_end"]}else{end};let ended=end==true||end==1||end=="1"||end=="true";
        if gift_type==1{
            self.combos.retain(|_,c|time.saturating_sub(c.at)<=120000);
            let group=text(d,&["groupId","group_id"]);let group=if group.is_empty()||group=="0"{"active"}else{&group};
            let key=format!("{prefix}:{identity}:{gid}:{group}");
            let prev=self.combos.get(&key).filter(|c|!(c.ended&&!ended&&group=="active"));
            effective=qty.saturating_sub(prev.map(|c|c.qty).unwrap_or(0));
            combo_object=prev.map(|c|c.key.clone()).unwrap_or_else(||format!("combo:{key}:{}",self.serial));
            let maximum=qty.max(prev.map(|c|c.qty).unwrap_or(0));
            self.combos.insert(key,Combo{qty:maximum,at:time,ended,key:combo_object.clone()});
            if effective==0{self.ignored+=1;return false}
        }else if !msg.is_empty()&&msg!="0"{
            let key=format!("{prefix}:{identity}:{gid}:{msg}");
            if !self.seen.insert(key.clone()){self.ignored+=1;return false}
            self.seen_order.push_back(key);if self.seen_order.len()>2500{if let Some(old)=self.seen_order.pop_front(){self.seen.remove(&old);}}
        }
        let coins=unit.saturating_mul(effective);
        // Evaluate Lion Dance event rules independently of whether gift ornament hanging is enabled
        let lion_ctx = LionEventContext {
            event_type: "gift".into(),
            gift_id: gid.clone(),
            gift_name: name.clone(),
            coins,
            qty: effective,
            combo: qty,
            hearts: count(&project["live"], &["heartTotal"], 0),
            sender: nick.clone(),
            sender_id: identity.clone(),
            chat_text: String::new(),
        };
        let lion_fired = self.trigger_lion_rules(project, &lion_ctx, time);
        if !auto_hang {
            if lion_fired {
                self.last = format!("{}{} ×{effective} → Múa Lân", if test { "[THỬ] " } else { "" }, name);
                self.accepted += 1;
            }
            return lion_fired;
        }
        let cfg=project["live"].clone();let mode=cfg["mode"].as_str().unwrap_or("group");
        let key=match mode{"user"=>format!("{prefix}:{identity}"),"group"=>format!("{prefix}:{identity}:{gid}"),_=>if combo_object.is_empty(){format!("{prefix}:event:{}",self.serial)}else{combo_object}};
        let mut src=first_url(d,&["giftPictureUrl","giftImageUrl","gift_image","giftImage"]);if src.is_empty(){src=first_url(gift,&["image","imageUrl"]);}if src.is_empty(){src=cat.map(|c|first_url(c,&["src"])).unwrap_or_default()}
        if test&&d["testImage"].as_str()==Some("heart_star.png"){src="heart_star.png".into()}
        let mut avatar=first_url(d,&["avatarUrl","avatar_url","profilePictureUrl","avatar"]);if avatar.is_empty(){avatar=first_url(user,&["profilePictureUrl","avatarThumb","avatarUrl"]);}
        let objects=project["objects"].as_array().unwrap();
        let existing=objects.iter().position(|o|o["live"]==true&&o["liveKey"]==key);
        let total=existing.map(|i|count(&objects[i],&["liveCoins"],0)).unwrap_or(0).saturating_add(coins);
        let tier=if total>=10000{150.}else if total>=5000{134.}else if total>=1000{115.}else if total>=500{104.}else if total>=100{90.}else{72.};
        let mut size=(if cfg["tier"]==true{tier}else{94.})*number(project,"treeScale",100.)/100.;
        let hang_points: Vec<Pos2> = project["hangPoints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let u = p["u"].as_f64()? as f32;
                let v = p["v"].as_f64()? as f32;
                let uv = pos2(u, v);
                (u.is_finite() && v.is_finite() && region.mask.as_ref().is_none_or(|m| m.solid(uv)))
                    .then_some(uv)
            })
            .collect();
        let mut chosen_slot: Option<usize> = None;
        let point = if existing.is_none() {
            if !hang_points.is_empty() {
                pos2(0., 0.)
            } else {
                let Some((point, fitted)) = region.place(objects, size, coins, self.serial, project, None) else {
                    self.ignored += 1;
                    self.last = "Ảnh cây chưa có vùng treo phù hợp.".into();
                    return false;
                };
                size = fitted;
                point
            }
        } else {
            pos2(0., 0.)
        };
        let greatest=project["objects"].as_array().unwrap().iter().filter_map(|o|o["id"].as_u64()).max().unwrap_or(0);
        let id=count(project,&["nextId"],1).max(greatest.saturating_add(1));
        if existing.is_none(){
            let objects=project["objects"].as_array_mut().unwrap();
            let slots=count(&cfg,&["userSlots"],3);let cap=effective_cap(&cfg,entitlement_cap);
            if slots>0{while objects.iter().filter(|o|o["live"]==true&&o["liveUser"]==identity).count()>=slots.clamp(1,5) as usize{let oldest=objects.iter().enumerate().filter(|(_,o)|o["live"]==true&&o["liveUser"]==identity).min_by_key(|(_,o)|count(o,&["updated"],0)).map(|(i,_)|i).unwrap();objects.remove(oldest);}}
            if cap>0{while objects.iter().filter(|o|o["live"]==true).count()>=cap{let oldest=objects.iter().enumerate().filter(|(_,o)|o["live"]==true).min_by_key(|(_,o)|count(o,&["updated"],0)).map(|(i,_)|i).unwrap();objects.remove(oldest);}}
        }
        let point = if existing.is_none() && !hang_points.is_empty() {
            let used: HashSet<usize> = project["objects"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|o| {
                    o["live"] == true
                        && !(cfg["drop"] == true && count(o, &["liveDropAt"], 0) > 0 && time >= count(o, &["liveDropAt"], 0))
                })
                .filter_map(|o| o["hangIndex"].as_u64().map(|i| i as usize))
                .collect();
            let slot = (0..hang_points.len())
                .find(|i| !used.contains(i))
                .unwrap_or_else(|| (self.serial as usize) % hang_points.len());
            chosen_slot = Some(slot);
            let hook = crate::anchoring::to_world(region.tree, hang_points[slot]);
            let cord_len = crate::anchoring::hook_cord_length(project, size.clamp(12., 1200.));
            crate::anchoring::rest_from_hook(hook, region.tree.rotation, cord_len)
        } else {
            point
        };
        let objects=project["objects"].as_array_mut().unwrap();
        let existing=objects.iter().position(|o|o["live"]==true&&o["liveKey"]==key);
        let index=if let Some(index)=existing{index}else{
            let mut item = json!({"id":id,"type":"ball","live":true,"liveFlyIn":true,"test":test,"liveKey":key,"liveUser":identity,"x":point.x,"y":point.y,"rot":region.tree.rotation.to_degrees(),"size":size.clamp(12.,1200.),"born":time});
            if let Some(slot) = chosen_slot {
                item["hangIndex"] = json!(slot);
            }
            objects.push(item);
            objects.len()-1
        };
        let object=&mut objects[index];add(object,"liveQty",effective);object["liveCoins"]=json!(total);
        if object["anim"].is_null(){object["anim"]=json!(10);}
        object["name"]=json!(format!("{name} · {nick}"));object["giftName"]=json!(name);object["sender"]=json!(nick);object["avatar"]=json!(avatar);object["src"]=json!(src);object["giftId"]=json!(gid);object["updated"]=json!(time);
        object["username"]=json!(text(d,&["username","uniqueId"]));object["userId"]=json!(identity);
        if existing.is_some(){
            let previous_size=number(object,"size",size);
            object["liveGrowFrom"]=json!(previous_size);
            object["liveGrowAt"]=json!(time);
            if cfg["tier"]==true{object["size"]=json!(previous_size.max(size).clamp(24.,240.));}
        }
        if existing.is_none(){
            if let Some(slot) = chosen_slot {
                let uv = hang_points[slot];
                let resolved_size = number(object, "size", size).clamp(12., 1200.);
                let rot = region.tree.rotation.to_degrees();
                object["treeAttached"] = json!(true);
                object["treeAnchor"] = json!({"u": uv.x, "v": uv.y, "sizeRatio": resolved_size / region.tree.size.y, "rotation": 0.0});
                object["anchorLast"] = json!([point.x, point.y, resolved_size, rot]);
            } else {
                crate::anchoring::capture(object,region.tree);
            }
        }
        let ball_count=catalog["balls"].as_array().map(|rows|rows.len() as u64).filter(|&n|n>0).unwrap_or(20);
        let pool=cfg["shapePool"].as_array().map(|pool|pool.iter().filter_map(Value::as_u64).filter(|s|*s>=10&&*s<10+ball_count).collect::<Vec<_>>()).unwrap_or_default();
        if object.get("shape").is_none(){object["shape"]=json!(if pool.is_empty(){10+self.serial%ball_count}else{pool[self.serial as usize%pool.len()]});}
        object["liveTTL"]=json!(count(&cfg,&["ttl"],60).clamp(5,3600)*1000);
        object["liveExpireAt"]=json!(if cfg["decay"]==true{time+count(object,&["liveTTL"],60000)}else{0});
        object["liveDropAt"]=json!(if cfg["drop"]==true{time+60000}else{0});
        project["nextId"]=json!(id.saturating_add(1));
        let live=&mut project["live"];add(live,if test{"testCount"}else{"realCount"},effective);add(live,if test{"testCoins"}else{"realCoins"},coins);
        if (cfg["fx100"]==true&&coins>=100)||(cfg["fx1000"]==true&&coins>1000){live["giftBurstUntil"]=json!(time+3500);live["giftBurstFrom"]=json!(time);}
        if coins>=count(project,&["bannerThreshold"],1000){project["bannerPulse"]=json!(time);}
        let live=&mut project["live"];let mut history=live["history"].as_array().cloned().unwrap_or_default();
        history.insert(0,json!({"test":test,"time":time,"user":nick,"gift":name,"qty":effective,"coins":coins}));history.truncate(100);live["history"]=json!(history);
        self.last=format!("{}{} ×{effective}",if test{"[THỬ] "}else{""},name);self.accepted+=1;true
    }
    fn likes(&mut self,project:&mut Value,d:&Value,time:u64,test:bool,heart_multi_fx:bool)->bool{
        let key=if test{"heartTestTotal"}else{"heartTotal"};let old=count(&project["live"],&[key],0);
        let total=count(d,&["totalLikeCount","totalLikes","likeTotal"],0);
        let next=if !test&&total>0{old.max(total)}else{old.saturating_add(count(d,&["likeCount","count"],0))};if next==old{return false}
        project["live"][key]=json!(next);let goal=count(&project["live"],&["heartMilestone"],10000).max(1);
        if next/goal>old/goal{
            trigger_heart_storm_with_entitlement(project,time,heart_multi_fx);
            let ctx = LionEventContext {
                event_type: "heart_milestone".into(),
                hearts: next,
                sender: text(d, &["nickname", "uniqueId"]),
                ..Default::default()
            };
            self.trigger_lion_rules(project, &ctx, time);
        }
        self.last=format!("{}+{} tim",if test{"[THỬ] "}else{""},next-old);self.accepted+=1;true
    }
    pub fn age(&mut self,project:&mut Value,time:u64)->bool{
        ensure(project);let before=project["objects"].as_array().unwrap().len();let decay=project["live"]["decay"]==true;let drop=project["live"]["drop"]==true;
        project["objects"].as_array_mut().unwrap().retain(|o|!(o["live"]==true&&decay&&count(o,&["liveExpireAt"],0)>0&&time>=count(o,&["liveExpireAt"],0)&&!(drop&&count(o,&["liveDropAt"],0)>0&&time>=count(o,&["liveDropAt"],0))));
        let mut changed = before!=project["objects"].as_array().unwrap().len();

        // Advance queued Lion Dance commands as active actions finish
        if let Some(rt) = project["live"]["lionRuntime"].as_object().cloned() {
            for (lion_key, slot) in rt {
                let ends_at = count(&slot, &["endsAt"], 0);
                if time >= ends_at
                    && let Some(mut queue) = slot["queue"].as_array().cloned()
                    && !queue.is_empty()
                {
                    let mut next_cmd = queue.remove(0);
                    let next_seq = count(&project["live"], &["lionSeq"], 0).saturating_add(1);
                    project["live"]["lionSeq"] = json!(next_seq);
                    let dur = count(&next_cmd, &["durationMs"], 3000);
                    next_cmd["seq"] = json!(next_seq);
                    next_cmd["startedAt"] = json!(time);
                    next_cmd["endsAt"] = json!(time.saturating_add(dur));
                    next_cmd["queue"] = json!(queue);
                    project["live"]["lionRuntime"][lion_key] = next_cmd;
                    changed = true;
                }
            }
        }
        changed
    }
    pub fn clear(&mut self,project:&mut Value,test_only:bool){
        ensure(project);project["objects"].as_array_mut().unwrap().retain(|o|o["live"]!=true||(test_only&&o["test"]!=true));
        for key in ["testCount","testCoins","heartTestTotal"]{project["live"][key]=json!(0);}
        if !test_only{for key in ["realCount","realCoins"]{project["live"][key]=json!(0);}}
        if let Some(history)=project["live"]["history"].as_array_mut(){history.retain(|h|test_only&&h["test"]!=true);}
        for key in ["heartStormUntil","heartStormFrom","giftBurstUntil"]{project["live"][key]=json!(0);}
        project["live"]["heartStormEffects"]=json!([]);
        if !test_only {
            project["live"]["lionRuntime"] = json!({});
            project["live"]["scene3dRuntime"] = json!({});
        }
    }
}
#[allow(dead_code)]
pub fn visual(object:&Value,project:&Value,time:u64)->Option<Value>{
    if object["live"]!=true{
        let mut result=object.clone();
        if object["anim"]==10&&object["type"]!="media"{crate::hanging::apply(object,&mut result,time,number(object,"size",94.),true);}
        return Some(result)
    }
    let cfg=&project["live"];let drop_at=count(object,&["liveDropAt"],0);let dropped=cfg["drop"]==true&&drop_at>0&&time>=drop_at;
    let expiry=count(object,&["liveExpireAt"],0);let ttl=count(object,&["liveTTL"],60000).max(1);
    let left=expiry.saturating_sub(time) as f32/ttl as f32;
    if cfg["decay"]==true&&expiry>0&&time>=expiry&&!dropped{return None}
    if !dropped&&object["treeAttached"]!=false&&object["treeAnchor"].is_object()&&(project["treeHidden"]==true||object["attachmentUnavailable"]==true){return None}
    let mut result=object.clone();
    let inherited=if !dropped&&object["treeAttached"]!=false&&object["treeAnchor"].is_object(){number(project,"treeOpacity",100.).clamp(0.,100.)/100.}else{1.};
    result["opacity"]=json!(number(object,"opacity",100.)*inherited);
    let global=number(cfg,"globalScale",100.).clamp(20.,300.)/100.;
    let decay_scale=if cfg["decay"]==true&&expiry>0{0.48+0.52*left.clamp(0.,1.)}else{1.};
    let target_size=number(object,"size",94.)*decay_scale;
    let grown_size=if let Some(grow_at)=object["liveGrowAt"].as_u64().filter(|&at|at>0&&time>=at&&time.saturating_sub(at)<520) {
        let p=(time.saturating_sub(grow_at) as f32/520.).clamp(0.,1.);
        let ease=1.-(1.-p).powi(3);
        let pop=1.+(p*std::f32::consts::PI).sin()*0.14;
        let from=number(object,"liveGrowFrom",target_size)*decay_scale;
        (from+(target_size-from)*ease)*pop
    }else{target_size};
    let max_size=number(cfg,"maxGiftSize",260.).clamp(40.,500.);
    let eff_size = if object["manualSize"] == true { grown_size.clamp(16., 600.) } else { (grown_size*global).min(max_size) };
    result["size"]=json!(eff_size);
    if cfg["decay"]==true&&expiry>0&&!dropped{result["opacity"]=json!(number(object,"opacity",100.)*inherited*(left*15.).clamp(0.,1.));}
    if dropped{
        let size=(100.*number(cfg,"dropScale",55.)/100.).min(max_size);
        let index=project["objects"].as_array().unwrap().iter().filter(|o|o["live"]==true&&count(o,&["liveDropAt"],0)>0&&time>=count(o,&["liveDropAt"],0)).position(|o|o["id"]==object["id"]).unwrap_or(0);
        let columns=(700./(size+4.)).floor().max(1.) as usize;
        let floor_x=10.+size/2.+(index%columns) as f32*(size+4.);
        let floor_y=1268.-size/2.-(index/columns) as f32*(size+4.);
        let age=(time.saturating_sub(drop_at) as f32)/1000.;
        let bounce=if age<0.35{(std::f32::consts::PI*age/0.35).sin()*size*0.20}else if age<0.55{(std::f32::consts::PI*(age-0.35)/0.20).sin()*size*0.06}else{0.};
        result["size"]=json!(size);result["x"]=json!(floor_x);result["y"]=json!((floor_y-bounce).max(1201.));
        result["rot"]=json!(number(object,"dropRotation",number(object,"rot",0.)));
    }else if object["treeAttached"]!=false&&(object["anim"].is_null()||object["anim"]==10){
        let mut rest=object.clone();
        rest["cord"]=json!(number(cfg,"cord",65.));rest["speed"]=json!(number(cfg,"swingSpeed",100.));rest["intensity"]=json!(number(cfg,"swingIntensity",100.));
        let reference = if object["manualSize"] == true {
            number(object, "size", 94.).clamp(16., 600.)
        } else {
            (number(object, "size", 94.) * global).min(max_size)
        };
        crate::hanging::apply(&rest,&mut result,time,reference,cfg["swing"]!=false);
        let born=count(object,&["born"],0);
        if object["liveFlyIn"]==true&&born>0&&time>=born&&time.saturating_sub(born)<550 {
            let p=(time.saturating_sub(born) as f32/550.).clamp(0.,1.);
            let ease=1.-(1.-p).powi(3);
            let tx=number(&result,"x",360.);let ty=number(&result,"y",680.);
            let x=360.+(tx-360.)*ease+(p*std::f32::consts::TAU).sin()*38.*(1.-p);
            let y=1340.+(ty-1340.)*ease;
            result["x"]=json!(x);result["y"]=json!(y);
            result["size"]=json!(number(&result,"size",94.)*(0.72+0.28*ease));
            if p<0.75{result.as_object_mut().unwrap().remove("_hanger");}
        }
    }
    Some(result)
}
pub fn sanitized(project:&Value)->Value{
    let mut copy=project.clone();if let Some(objects)=copy["objects"].as_array_mut(){objects.retain(|o|o["live"]!=true);}
    ensure(&mut copy);for key in ["realCount","realCoins","testCount","testCoins","heartTestTotal","heartStormUntil","heartStormFrom","heartStormSeq","giftBurstUntil","lionSeq","lionRoundRobin"]{copy["live"][key]=json!(0);}
    copy["live"]["heartStormEffects"]=json!([]);
    copy["live"]["lionRuntime"]=json!({});
    copy["live"]["scene3dRuntime"]=json!({});
    copy["live"]["history"]=json!([]);copy
}
/// Editing history must never roll back events which arrived after the checkpoint.
pub fn preserve_session(next:&mut Value,current:&Value){
    ensure(next);
    for key in ["realCount","realCoins","testCount","testCoins","heartTotal","heartTestTotal","history","heartStormUntil","heartStormFrom","heartStormEffects","heartStormSeq","giftBurstUntil","giftBurstFrom","lionRuntime","lionSeq","lionRoundRobin","scene3dRuntime"]{
        if let Some(value)=current["live"].get(key){next["live"][key]=value.clone();}
    }
    let objects=next["objects"].as_array_mut().unwrap();objects.retain(|o|o["live"]!=true);
    let mut ids:HashSet<u64>=objects.iter().filter_map(|o|o["id"].as_u64()).collect();
    let mut id=ids.iter().copied().max().unwrap_or(0).saturating_add(1);
    for object in current["objects"].as_array().into_iter().flatten().filter(|o|o["live"]==true){
        let mut object=object.clone();if let Some(old)=object["id"].as_u64(){if !ids.insert(old){while ids.contains(&id){id=id.saturating_add(1);}object["id"]=json!(id);ids.insert(id);}}
        objects.push(object);
    }
}
pub fn preference_path_for(season_id:&str)->std::path::PathBuf{
    let base=crate::media::directory().parent().unwrap().to_path_buf();
    if season_id==crate::season::DEFAULT_SEASON_ID {base.join("live-state.json")}
    else {base.join(format!("live-state-{season_id}.json"))}
}
pub fn save_preferences(project:&Value)->std::io::Result<()>{let path=preference_path_for(crate::project::season_id(project));std::fs::create_dir_all(path.parent().unwrap())?;std::fs::write(path,serde_json::to_vec(&sanitized(project)["live"])?) }
pub fn restore_preferences(project:&mut Value){let path=preference_path_for(crate::project::season_id(project));if let Ok(bytes)=std::fs::read(path){if let Ok(value)=serde_json::from_slice::<Value>(&bytes){if value.is_object(){project["live"]=value;}}}ensure(project);}

#[cfg(test)]mod tests{
    use super::*;
    #[test]
    fn legacy_rules_split_once_and_keep_custom_settings() {
        let mut rules = vec![
            json!({"id":"demo","enabled":false,"trigger":{"type":"follow"},
                "action":{"clip":10,"treeActions":["bloom"],"windStrength":1.7}}),
            json!({"id":"demo-tree","action":{"lionEnabled":false,"treeActions":[]}}),
        ];
        separate_rules(&mut rules);
        separate_rules(&mut rules);
        assert_eq!(rules.len(), 3);
        assert_eq!(rules[0]["action"]["treeActions"], json!([]));
        assert_eq!(rules[0]["action"]["clip"], 10);
        assert_eq!(rules[2]["id"], "demo-tree-tree");
        assert_eq!(rules[2]["action"]["lionEnabled"], false);
        assert_eq!(rules[2]["action"]["treeActions"], json!(["bloom"]));
        assert_eq!(rules[2]["action"]["windStrength"], 1.7);
        assert_eq!(rules[2]["enabled"], false);
        assert_eq!(rules[2]["trigger"], rules[0]["trigger"]);
    }

    #[test]fn cord_and_swing_stop_on_floor_or_detach_and_do_not_affect_plain_media(){
        let mut p=json!({"live":{"decay":false,"swing":true},"objects":[]});
        let mut o=json!({"id":7,"live":true,"type":"ball","x":350,"y":680,"size":90,"rot":23,"born":1000});
        let a=visual(&o,&p,1000).unwrap();let b=visual(&o,&p,2400).unwrap();
        assert!(a["_hanger"].is_object());assert_ne!(a["x"],b["x"]);assert_eq!(a["_hanger"]["x"],b["_hanger"]["x"]);
        p["live"]["drop"]=json!(true);o["liveDropAt"]=json!(2000);p["objects"]=json!([o]);
        let floor=visual(&o,&p,2400).unwrap();assert!(floor["_hanger"].is_null());assert!(floor["y"].as_f64().unwrap()>1200.);
        p["live"]["drop"]=json!(false);o["treeAttached"]=json!(false);assert!(visual(&o,&p,2400).unwrap()["_hanger"].is_null());
        let media=json!({"type":"media","anim":10,"x":300,"y":500,"size":90});assert_eq!(visual(&media,&p,2400).unwrap(),media);
    }
    fn setup()->(Engine,Value,Region){let mut p=crate::project::blank();ensure(&mut p);(Engine::default(),p,Region::new(Transform{center:pos2(360.,640.),size:vec2(650.,1000.),rotation:0.}))}
    fn gift(user:&str,id:u64,qty:u64,msg:&str)->Event{Event{kind:"tiktok.gift".into(),payload:json!({"event":"tiktok.gift","data":{"userId":user,"nickname":"Cùng tên","giftId":id,"repeatCount":qty,"diamondCount":10,"msgId":msg,"avatarUrl":"https://example.test/avatar.png","giftPictureUrl":"https://example.test/gift.png"}})}}
    fn send(e:&mut Engine,p:&mut Value,r:&Region,event:&Event,time:u64)->bool{e.process(p,event,&json!({}),r,time,false)}
    #[test]fn combo_counts_deltas_and_ignores_final_and_out_of_order(){
        let(mut e,mut p,r)=setup();let mut event=gift("u1",1,1,"");event.payload["data"]["giftType"]=json!(1);event.payload["data"]["groupId"]=json!("combo1");
        assert!(send(&mut e,&mut p,&r,&event,1000));event.payload["data"]["repeatCount"]=json!(3);assert!(send(&mut e,&mut p,&r,&event,1200));
        event.payload["data"]["repeatEnd"]=json!(true);assert!(!send(&mut e,&mut p,&r,&event,1300));
        event.payload["data"]["repeatCount"]=json!(2);assert!(!send(&mut e,&mut p,&r,&event,1400));
        assert_eq!(p["live"]["realCount"],3);assert_eq!(p["live"]["realCoins"],30);assert_eq!(p["objects"][0]["liveQty"],3);
        assert_eq!(p["objects"][0]["avatar"],"https://example.test/avatar.png");assert_eq!(p["objects"].as_array().unwrap().len(),1);
    }
    #[test]fn duplicate_messages_and_same_display_name_keep_distinct_identities(){
        let(mut e,mut p,r)=setup();let a=gift("user1",1,2,"a");let b=gift("user2",1,2,"a");
        assert!(send(&mut e,&mut p,&r,&a,1));assert!(!send(&mut e,&mut p,&r,&a,2));assert!(send(&mut e,&mut p,&r,&b,3));
        assert_eq!(p["objects"].as_array().unwrap().len(),2);assert_eq!(p["live"]["realCount"],4);
    }
    #[test]fn modes_merge_by_user_or_keep_each_event(){
        for(mode,expected)in [("user",1),("group",2),("each",3)]{
            let(mut e,mut p,r)=setup();p["live"]["mode"]=json!(mode);
            for(id,msg)in [(1,"a"),(2,"b"),(1,"c")]{send(&mut e,&mut p,&r,&gift("u",id,1,msg),1);}
            assert_eq!(p["objects"].as_array().unwrap().len(),expected, "{mode}");
        }
    }
    #[test]fn cap_and_user_slots_only_evict_live_objects_zero_is_unlimited(){
        let(mut e,mut p,r)=setup();p["objects"]=json!([{"id":1,"type":"ball","name":"Trang trí thủ công"}]);p["live"]["max"]=json!(2);p["live"]["userSlots"]=json!(1);
        send(&mut e,&mut p,&r,&gift("u1",1,1,"a"),1);send(&mut e,&mut p,&r,&gift("u1",2,1,"b"),2);assert_eq!(p["objects"].as_array().unwrap().len(),2);
        send(&mut e,&mut p,&r,&gift("u2",1,1,"c"),3);send(&mut e,&mut p,&r,&gift("u3",1,1,"d"),4);
        assert_eq!(p["objects"][0]["name"],"Trang trí thủ công");assert_eq!(p["objects"].as_array().unwrap().len(),3);
        p["live"]["max"]=json!(0);p["live"]["userSlots"]=json!(0);
        for i in 10..18{send(&mut e,&mut p,&r,&gift("u3",i,1,&i.to_string()),i);}
        assert_eq!(p["objects"].as_array().unwrap().len(),11);
    }
    #[test]fn expiry_refresh_decay_drop_and_manual_objects(){
        let(mut e,mut p,r)=setup();p["live"]["ttl"]=json!(5);send(&mut e,&mut p,&r,&gift("u",1,1,"a"),1000);
        assert!(visual(&p["objects"][0],&p,4000).unwrap()["size"].as_f64().unwrap()<72.);
        send(&mut e,&mut p,&r,&gift("u",1,1,"b"),5000);assert_eq!(p["objects"][0]["liveExpireAt"],10000);
        e.age(&mut p,9999);assert_eq!(p["objects"].as_array().unwrap().len(),1);e.age(&mut p,10000);assert_eq!(p["objects"].as_array().unwrap().len(),0);
        p["live"]["drop"]=json!(true);p["live"]["ttl"]=json!(60);send(&mut e,&mut p,&r,&gift("u",1,1,"c"),1000);e.age(&mut p,61000);
        assert_eq!(p["objects"].as_array().unwrap().len(),1);assert!(visual(&p["objects"][0],&p,61000).unwrap()["y"].as_f64().unwrap()>1200.);
    }
    #[test]fn likes_monotonic_milestones_and_simulation_separate(){
        let(mut e,mut p,r)=setup();p["objects"]=json!([{"type":"heartjar","enabled":true,"id":1}]);p["live"]["heartMilestone"]=json!(1000);
        let event=|total,delta|Event{kind:"tiktok.like".into(),payload:json!({"data":{"totalLikeCount":total,"likeCount":delta}})};
        send(&mut e,&mut p,&r,&event(900,10),1);send(&mut e,&mut p,&r,&event(800,10),2);assert_eq!(p["live"]["heartTotal"],900);
        send(&mut e,&mut p,&r,&event(1000,100),3);assert_eq!(p["live"]["heartStormUntil"],15003);
        e.process(&mut p,&event(0,500),&json!({}),&r,4,true);assert_eq!(p["live"]["heartTotal"],1000);assert_eq!(p["live"]["heartTestTotal"],500);
        p["live"]["heartMilestone"]=json!(2000);assert_eq!(p["live"]["heartTotal"],1000);
    }
    #[test]fn heart_milestone_triggers_without_jar_and_supports_all_and_cycle_modes(){
        let(mut e,mut p,r)=setup();
        p["live"]["heartMilestone"]=json!(1000);
        p["live"]["heartBurstDuration"]=json!(12);
        let like=|total|Event{kind:"tiktok.like".into(),payload:json!({"data":{"totalLikeCount":total,"likeCount":1000}})};
        // Triggers without any heartjar object, defaults to snow + garland_sweep
        assert!(send(&mut e,&mut p,&r,&like(1000),100));
        assert_eq!(p["live"]["heartStormFrom"],100);
        assert_eq!(p["live"]["heartStormUntil"],12100);
        assert_eq!(p["live"]["heartStormSeq"],1);
        assert_eq!(p["live"]["heartStormEffects"],json!(["snow","garland_sweep"]));

        // Cycle mode rotates through chosen effects on each subsequent milestone
        p["live"]["heartEffects"]=json!(["snow","garland_sweep","star_crown"]);
        p["live"]["heartEffectMode"]=json!("cycle");
        p["live"]["heartStormSeq"]=json!(0);
        assert!(send(&mut e,&mut p,&r,&like(2000),200));
        assert_eq!(p["live"]["heartStormEffects"],json!(["snow"]));
        assert!(send(&mut e,&mut p,&r,&like(3000),300));
        assert_eq!(p["live"]["heartStormEffects"],json!(["garland_sweep"]));
        assert!(send(&mut e,&mut p,&r,&like(4000),400));
        assert_eq!(p["live"]["heartStormEffects"],json!(["star_crown"]));
        assert!(send(&mut e,&mut p,&r,&like(5000),500));
        assert_eq!(p["live"]["heartStormEffects"],json!(["snow"]));

        // Sanitized keeps user effect preferences but clears transient storm state
        let saved=sanitized(&p);
        assert_eq!(saved["live"]["heartEffects"],json!(["snow","garland_sweep","star_crown"]));
        assert_eq!(saved["live"]["heartEffectMode"],json!("cycle"));
        assert_eq!(saved["live"]["heartStormUntil"],0);
        assert_eq!(saved["live"]["heartStormEffects"],json!([]));

        // Undo/redo preserves active storm effects & sequence
        let mut checkpoint=crate::project::blank();
        preserve_session(&mut checkpoint,&p);
        assert_eq!(checkpoint["live"]["heartStormEffects"],p["live"]["heartStormEffects"]);
        assert_eq!(checkpoint["live"]["heartStormSeq"],p["live"]["heartStormSeq"]);
    }
    #[test]fn catalog_fallback_and_pause_filter(){
        let(mut e,mut p,r)=setup();let mut g=gift("u",42,2,"a");g.payload["data"].as_object_mut().unwrap().remove("diamondCount");g.payload["data"].as_object_mut().unwrap().remove("giftPictureUrl");
        let catalog=json!({"gifts":[{"id":"42","name":"Rose","coins":5,"src":"https://example.test/rose.png"}]});
        p["live"]["minCoins"]=json!(11);assert!(!e.process(&mut p,&g,&catalog,&r,1,false));p["live"]["minCoins"]=json!(10);
        assert!(e.process(&mut p,&g,&catalog,&r,2,false));assert_eq!(p["objects"][0]["src"],"https://example.test/rose.png");assert_eq!(p["live"]["realCoins"],10);
        p["live"]["auto"]=json!(false);assert!(!send(&mut e,&mut p,&r,&gift("other",2,1,"b"),3));
        p["live"]["enabled"]=json!(false);assert!(!send(&mut e,&mut p,&r,&gift("other",2,1,"c"),4));
    }
    #[test]fn save_and_clear_do_not_resurrect_live_or_remove_manual_work(){
        let(mut e,mut p,r)=setup();p["objects"]=json!([{"id":1,"type":"media","src":"my.png"}]);p["live"]["heartTotal"]=json!(1234);
        send(&mut e,&mut p,&r,&gift("real",1,1,"a"),1);e.process(&mut p,&gift("test",1,1,"b"),&json!({}),&r,1,true);
        e.clear(&mut p,true);assert_eq!(p["objects"].as_array().unwrap().len(),2);assert_eq!(p["live"]["realCount"],1);
        let saved=sanitized(&p);assert_eq!(saved["objects"].as_array().unwrap().len(),1);assert_eq!(saved["live"]["heartTotal"],1234);assert_eq!(saved["live"]["realCount"],0);
        e.clear(&mut p,false);assert_eq!(p["objects"].as_array().unwrap().len(),1);assert_eq!(p["live"]["heartTotal"],1234);
    }
    #[test]fn rotated_tree_placement_is_inside_silhouette(){
        let(mut e,mut p,mut r)=setup();r.tree.rotation=0.3;r.tree.size*=0.7;
        for i in 1..12{send(&mut e,&mut p,&r,&gift(&i.to_string(),1,1,&i.to_string()),i);}
        for o in p["objects"].as_array().unwrap(){assert!(r.contains(pos2(number(o,"x",0.),number(o,"y",0.))));}
    }
    #[test]fn undo_of_manual_edits_keeps_later_live_gifts_and_counters(){
        let(mut e,mut current,r)=setup();let mut checkpoint=current.clone();checkpoint["objects"]=json!([{"type":"media","id":1}]);
        send(&mut e,&mut current,&r,&gift("u",1,2,"a"),1000);current["live"]["heartTotal"]=json!(777);
        preserve_session(&mut checkpoint,&current);
        assert_eq!(checkpoint["objects"].as_array().unwrap().len(),2);assert_eq!(checkpoint["live"]["realCount"],2);assert_eq!(checkpoint["live"]["heartTotal"],777);
        assert_ne!(checkpoint["objects"][0]["id"],checkpoint["objects"][1]["id"]);
    }
    #[test]fn every_official_tree_places_gifts_on_opaque_pixels_and_retains_local_anchors(){
        // Synthetic cone/bonsai RGBA masks so tests pass in the public repo without raw PNG files.
        let shapes: &[(u32, u32, &str)] = &[(240, 360, "pine"), (280, 360, "wide-bonsai")];
        for (index, &(w, h, kind)) in shapes.iter().enumerate() {
            let mut image = image::RgbaImage::from_pixel(w, h, image::Rgba([0, 0, 0, 0]));
            for y in 0..h {
                let ny = y as f32 / h as f32;
                if !(0.12..=0.90).contains(&ny) { continue; }
                let half = if kind == "pine" { (ny - 0.08) * 0.48 } else { 0.42 * (1.0 - (ny - 0.52).abs()) };
                let cx = w as f32 * 0.5;
                for x in 0..w {
                    if ((x as f32 - cx).abs() / w as f32) <= half.max(0.14) {
                        image.put_pixel(x, y, image::Rgba([30, 140, 70, 255]));
                    }
                }
            }
            let mask=std::sync::Arc::new(crate::anchoring::AlphaMask::from_image(&image));
            let(mut engine,mut p,_)=setup();p["treeImage"]=json!({"width":image.width(),"height":image.height()});
            p["live"]["decay"]=json!(false);
            let region=Region{tree:crate::anchoring::tree(&p).unwrap(),mask:Some(mask.clone())};
            for user in 0..4{assert!(send(&mut engine,&mut p,&region,&gift(&user.to_string(),1,1,&user.to_string()),1000),"tree {index}: {}",engine.last);}
            for o in p["objects"].as_array().unwrap(){assert!(region.fits(pos2(number(o,"x",0.),number(o,"y",0.)),number(o,"size",0.),&p),"tree {index}");}
            let locals=p["objects"].as_array().unwrap().iter().map(|o|o["treeAnchor"].clone()).collect::<Vec<_>>();
            p["treeX"]=json!(-40);p["treeY"]=json!(-50);p["treeScale"]=json!(125);p["treeRot"]=json!(31);
            crate::anchoring::sync(&mut p);
            let region=Region{tree:crate::anchoring::tree(&p).unwrap(),mask:Some(mask)};
            for (o,anchor) in p["objects"].as_array().unwrap().iter().zip(locals){
                assert_eq!(o["treeAnchor"],anchor);
                assert!(region.fits(pos2(number(o,"x",0.),number(o,"y",0.)),number(o,"size",0.),&p),"transformed tree {index}");
            }
        }
    }
    #[test]fn switching_template_relocates_gifts_from_new_transparent_areas(){
        let(mut engine,mut p,_)=setup();p["treeImage"]=json!({"width":700,"height":1200});p["live"]["decay"]=json!(false);
        let mut image=image::RgbaImage::from_pixel(96,144,image::Rgba([255,0,0,255]));
        let region=Region{tree:crate::anchoring::tree(&p).unwrap(),mask:Some(std::sync::Arc::new(crate::anchoring::AlphaMask::from_image(&image)))};
        send(&mut engine,&mut p,&region,&gift("u",1,1,"first"),1);
        let original=pos2(number(&p["objects"][0],"x",0.),number(&p["objects"][0],"y",0.));
        let uv=crate::anchoring::to_local(region.tree,original);
        for y in 0..144{for x in 0..96{if (x as f32/96.-uv.x).abs()<0.2{image.put_pixel(x,y,image::Rgba([0,0,0,0]));}}}
        let next=Region{tree:region.tree,mask:Some(std::sync::Arc::new(crate::anchoring::AlphaMask::from_image(&image)))};
        assert!(constrain(&mut p,&next));let o=&p["objects"][0];let point=pos2(number(o,"x",0.),number(o,"y",0.));
        assert!(point.distance(original)>20.);assert!(next.fits(point,number(o,"size",0.),&p));
        assert_eq!(p["live"]["realCount"],1);
    }
    #[test]fn custom_region_rotates_with_tree_and_visibility_inherits_parent(){
        let(mut e,mut p,_)=setup();p["treeImage"]=json!({"width":700,"height":1200});p["live"]["decay"]=json!(false);
        let initial=crate::anchoring::tree(&p).unwrap();let uv=pos2(0.5,0.6);let point=crate::anchoring::to_world(initial,uv);
        p["safePoly"]=json!([{"x":point.x-90.,"y":point.y-90.},{"x":point.x+90.,"y":point.y-90.},{"x":point.x+90.,"y":point.y+90.},{"x":point.x-90.,"y":point.y+90.}]);
        p["treeRot"]=json!(45);p["treeScale"]=json!(140);p["treeY"]=json!(-30);
        let region=Region::new(crate::anchoring::tree(&p).unwrap());let point=crate::anchoring::to_world(region.tree,uv);
        assert!(region.fits(point,60.,&p));send(&mut e,&mut p,&region,&gift("u",1,1,"a"),1);
        p["treeOpacity"]=json!(30);assert!((visual(&p["objects"][0],&p,2).unwrap()["opacity"].as_f64().unwrap()-30.).abs()<0.001);
        p["treeHidden"]=json!(true);assert!(visual(&p["objects"][0],&p,2).is_none());
        p["objects"][0]["treeAttached"]=json!(false);assert!(visual(&p["objects"][0],&p,2).is_some());
        p["objects"][0]["treeAttached"]=json!(true);p["live"]["drop"]=json!(true);p["objects"][0]["liveDropAt"]=json!(1);
        assert!(visual(&p["objects"][0],&p,2).unwrap()["y"].as_f64().unwrap()>1200.);
    }
    #[test]fn standard_tier_caps_live_gifts_and_restricts_heart_milestone_to_snow(){
        let(mut e,mut p,r)=setup();
        p["live"]["max"]=json!(0); // Configured unlimited, must be capped on Standard
        p["live"]["decay"]=json!(false);
        p["live"]["heartMilestone"]=json!(100);
        p["live"]["heartEffects"]=json!(["snow","garland_sweep","star_crown"]);
        p["live"]["heartEffectMode"]=json!("cycle");
        p["objects"]=json!([{"id":999,"type":"sticker","x":360,"y":600,"size":100}]);
        for i in 0..30{
            let ev=gift(&format!("user-{i}"),1,10,&format!("msg-{i}"));
            assert!(e.process_with_entitlement(&mut p,&ev,&json!({}),&r,1000+i,false,Some(25),false));
        }
        let live_cnt=p["objects"].as_array().unwrap().iter().filter(|o|o["live"]==true).count();
        assert_eq!(live_cnt,25);
        assert!(p["objects"].as_array().unwrap().iter().any(|o|o["id"]==999));

        // Heart milestone on Standard only emits "snow" even if project had Pro effects
        let like_ev=Event{kind:"tiktok.like".into(),payload:json!({"data":{"likeCount":150}})};
        assert!(e.process_with_entitlement(&mut p,&like_ev,&json!({}),&r,5000,false,Some(25),false));
        assert_eq!(p["live"]["heartStormEffects"],json!(["snow"]));

        // Downgrade trim via enforce_cap preserves manual objects
        assert!(enforce_cap(&mut p,10));
        let after_trim=p["objects"].as_array().unwrap().iter().filter(|o|o["live"]==true).count();
        assert_eq!(after_trim,10);
        assert!(p["objects"].as_array().unwrap().iter().any(|o|o["id"]==999));
    }

    #[test]
    fn lion_rules_match_gifts_hearts_chat_priority_queue_round_robin_and_couplets() {
        let (mut e, mut p, r) = setup();
        p["objects"] = json!([
            {"id": 10, "type": "lion3d", "name": "Lân 1", "hidden": false},
            {"id": 20, "type": "lion3d", "name": "Lân 2", "hidden": false},
            {"id": 30, "type": "lion3d", "name": "Lân Ẩn", "hidden": true}
        ]);
        p["live"]["lionRules"] = json!([
            {
                "id": "r-small",
                "enabled": true,
                "priority": 10,
                "trigger": {"type": "gift_coins", "minCoins": 1, "maxCoins": 99},
                "target": {"mode": "round_robin"},
                "action": {"clip": 15, "repeat": 1},
                "policy": {"interrupt": "queue", "cooldownMs": 0, "returnToIdle": true}
            },
            {
                "id": "r-vip",
                "enabled": true,
                "priority": 90,
                "trigger": {"type": "gift_coins", "minCoins": 500, "maxCoins": 0},
                "target": {"mode": "all"},
                "action": {
                    "clip": 31,
                    "repeat": 1,
                    "coupletOverride": {
                        "enabled": true,
                        "line1": "CẢM ƠN\n{sender}",
                        "line2": "TẶNG {gift}\n×{qty}",
                        "holdSeconds": 5.0
                    }
                },
                "policy": {"interrupt": "higher_priority", "cooldownMs": 0, "returnToIdle": true}
            },
            {
                "id": "r-chat",
                "enabled": true,
                "priority": 40,
                "trigger": {"type": "chat_keyword", "keyword": "múa lân"},
                "target": {"mode": "specific", "lionIds": [20]},
                "action": {"clip": 21, "repeat": 1},
                "policy": {"interrupt": "queue", "cooldownMs": 5000, "returnToIdle": true}
            }
        ]);

        // 1. Small gift -> round_robin hits lion 10 first, never hidden lion 30
        let mut g1 = gift("u1", 1, 2, "m1");
        g1.payload["data"]["diamondCount"] = json!(5); // 10 coins
        assert!(send(&mut e, &mut p, &r, &g1, 1000));
        assert_eq!(p["live"]["lionRuntime"]["10"]["clip"], 15);
        assert!(p["live"]["lionRuntime"].get("20").is_none());
        assert!(p["live"]["lionRuntime"].get("30").is_none());

        // 2. Second small gift -> round_robin hits lion 20
        let mut g2 = gift("u2", 1, 2, "m2");
        g2.payload["data"]["diamondCount"] = json!(5);
        assert!(send(&mut e, &mut p, &r, &g2, 1100));
        assert_eq!(p["live"]["lionRuntime"]["20"]["clip"], 15);

        // 3. VIP gift (1000 coins) -> preempts BOTH visible lions with priority 90 & dynamic couplet!
        let mut g_vip = gift("vip", 99, 5, "m3");
        g_vip.payload["data"]["diamondCount"] = json!(200);
        g_vip.payload["data"]["nickname"] = json!("Minh Anh");
        g_vip.payload["data"]["giftName"] = json!("Hoa Đào");
        assert!(send(&mut e, &mut p, &r, &g_vip, 1200));
        assert_eq!(p["live"]["lionRuntime"]["10"]["clip"], 31);
        assert_eq!(p["live"]["lionRuntime"]["20"]["clip"], 31);
        assert_eq!(p["live"]["lionRuntime"]["10"]["coupletText"], "CẢM ƠN\nMinh Anh");
        assert_eq!(p["live"]["lionRuntime"]["10"]["coupletSecond"], "TẶNG Hoa Đào\n×5");

        // 4. Chat keyword while lion 20 is busy with priority 90 -> enqueued (priority 40 < 90)
        let chat_ev = Event {
            kind: "tiktok.chat".into(),
            payload: json!({"data": {"nickname": "Fan", "comment": "Cho xem MÚA LÂN đi!"}}),
        };
        assert!(send(&mut e, &mut p, &r, &chat_ev, 1500));
        assert_eq!(p["live"]["lionRuntime"]["20"]["clip"], 31);
        assert_eq!(p["live"]["lionRuntime"]["20"]["queue"].as_array().unwrap().len(), 1);
        assert_eq!(p["live"]["lionRuntime"]["20"]["queue"][0]["clip"], 21);

        // 5. Cooldown prevents immediate re-trigger of r-chat at t=2000 (< 5000ms)
        assert!(!send(&mut e, &mut p, &r, &chat_ev, 2000));

        // 6. When VIP clip finishes at t = 1200 + 11000 = 12200, age() automatically pops queued clip 21!
        assert!(e.age(&mut p, 12250));
        assert_eq!(p["live"]["lionRuntime"]["20"]["clip"], 21);
        assert_eq!(p["live"]["lionRuntime"]["20"]["queue"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn scene3d_tree_actions_trigger_without_lions_and_sync_runtime() {
        let (mut e, mut p, r) = setup();
        // Zero lions on stage, only a Tree 3D interaction rule triggered by Rose (giftId 5655)
        p["objects"] = json!([]);
        p["live"]["auto"] = json!(false);
        p["live"]["lionRules"] = json!([
            {
                "id": "r-rose-tree",
                "enabled": true,
                "name": "Hoa Hồng -> Nở hoa + Tăng gió + Mưa cánh hoa",
                "priority": 70,
                "trigger": { "type": "gift_id", "giftIds": ["5655"] },
                "target": { "mode": "all", "lionIds": [] },
                "action": {
                    "lionEnabled": false,
                    "clip": 25,
                    "treeActions": ["bloom", "wind_gust", "petal_storm", "garland_sweep", "festive_spin", "star_burst"],
                    "treeDurationSec": 9,
                    "windStrength": 2.3,
                    "petalDensity": 64
                },
                "policy": { "interrupt": "immediate", "cooldownMs": 0, "returnToIdle": true }
            }
        ]);

        let g = gift("u1", 5655, 1, "m-rose");
        assert!(send(&mut e, &mut p, &r, &g, 2000));
        let rt = &p["live"]["scene3dRuntime"];
        assert_eq!(rt["bloomSeq"], 1);
        assert_eq!(rt["windUntil"], 11000);
        assert_eq!(rt["windStrength"], 2.3);
        assert_eq!(rt["petalUntil"], 11000);
        assert_eq!(rt["petalDensity"], 64);
        assert_eq!(rt["garlandUntil"], 11000);
        assert_eq!(rt["spinUntil"], 11000);
        assert_eq!(rt["starUntil"], 11000);
        assert!(p["live"]["giftBurstUntil"].as_u64().unwrap() >= 11000);

        // test_lion_rule also works cleanly for Tree-only rules without any Lion on stage
        assert!(e.test_lion_rule(&mut p, "r-rose-tree", 3000));
        assert_eq!(p["live"]["scene3dRuntime"]["bloomSeq"], 2);

        // sanitized clears transient runtime, while preserve_session keeps active runtime across undo/redo
        let saved = sanitized(&p);
        assert_eq!(saved["live"]["scene3dRuntime"], json!({}));
        let mut restored = crate::project::blank();
        preserve_session(&mut restored, &p);
        assert_eq!(restored["live"]["scene3dRuntime"]["bloomSeq"], 2);
    }

    #[test]
    fn member_join_triggers_tree_and_lion_with_every_n_and_vip_filter() {
        let (mut e, mut p, r) = setup();
        p["objects"] = json!([
            {"id": 10, "type": "lion3d", "name": "Lân 1", "hidden": false}
        ]);
        p["live"]["lionRules"] = json!([
            {
                "id": "r-join-lion",
                "enabled": true,
                "priority": 35,
                "trigger": { "type": "member_join", "everyN": 2, "memberFilter": "" },
                "target": { "mode": "all", "lionIds": [] },
                "action": {
                    "lionEnabled": true,
                    "clip": 26,
                    "repeat": 1,
                    "coupletOverride": {
                        "enabled": true,
                        "line1": "CHÀO MỪNG\n{sender}",
                        "line2": "VÀO PHÒNG LIVE",
                        "holdSeconds": 4.0
                    }
                },
                "policy": { "interrupt": "queue", "cooldownMs": 0, "returnToIdle": true }
            },
            {
                "id": "r-join-tree-vip",
                "enabled": true,
                "priority": 50,
                "trigger": { "type": "member_join", "everyN": 1, "memberFilter": "vip_phuong" },
                "target": { "mode": "all", "lionIds": [] },
                "action": {
                    "lionEnabled": false,
                    "treeActions": ["bloom", "petal_storm"],
                    "treeDurationSec": 7,
                    "petalDensity": 48
                },
                "policy": { "interrupt": "immediate", "cooldownMs": 0, "returnToIdle": true }
            }
        ]);

        let join = |nick: &str, uid: &str| Event {
            kind: "tiktok.member".into(),
            payload: json!({ "data": { "nickname": nick, "uniqueId": uid } }),
        };

        // 1st non-VIP join: everyN=2 has count=1, should not fire yet
        assert!(!send(&mut e, &mut p, &r, &join("Khách 1", "guest1"), 1000));
        assert!(p["live"]["lionRuntime"].get("10").is_none());

        // 2nd join: everyN=2 reaches 2 -> fires Lion rule with {sender} couplet!
        assert!(send(&mut e, &mut p, &r, &join("Minh Anh", "minh_anh"), 1200));
        assert_eq!(p["live"]["lionRuntime"]["10"]["clip"], 26);
        assert_eq!(p["live"]["lionRuntime"]["10"]["coupletText"], "CHÀO MỪNG\nMinh Anh");
        assert!(p["live"]["scene3dRuntime"]["bloomSeq"].is_null());

        // 3rd join matches VIP filter -> fires Tree 3D bloom + petal_storm immediately!
        assert!(send(&mut e, &mut p, &r, &join("Phương Boss", "vip_phuong"), 1400));
        assert_eq!(p["live"]["scene3dRuntime"]["bloomSeq"], 1);
        assert_eq!(p["live"]["scene3dRuntime"]["petalDensity"], 48);

        // test_lion_rule also simulates member_join cleanly
        assert!(e.test_lion_rule(&mut p, "r-join-tree-vip", 2000));
        assert_eq!(p["live"]["scene3dRuntime"]["bloomSeq"], 2);
    }

    #[test]
    fn scenario_packs_apply_cleanly_without_cross_scope_loss() {
        let (_e, mut p, _r) = setup();
        let catalog = scenario_packs_catalog();
        assert_eq!(catalog.as_array().unwrap().len(), 8);

        // 1. Apply combo pack -> installs 13 rules (6 tree + 7 lion)
        let (_title, scope, added) = apply_scenario_pack(&mut p, "combo-tet-live", true).unwrap();
        assert_eq!(scope, "combo");
        assert_eq!(added, 13);
        let rules = p["live"]["lionRules"].as_array().unwrap();
        assert_eq!(rules.len(), 13);
        assert_eq!(rules.iter().filter(|r| r["action"]["lionEnabled"] == false).count(), 6);
        assert_eq!(rules.iter().filter(|r| r["action"]["lionEnabled"] != false).count(), 7);

        // 2. Replace ONLY trees with tree-chill (4 rules) -> all 7 lion rules MUST remain untouched!
        let (_t2, s2, a2) = apply_scenario_pack(&mut p, "tree-chill", true).unwrap();
        assert_eq!(s2, "trees");
        assert_eq!(a2, 4);
        let rules2 = p["live"]["lionRules"].as_array().unwrap();
        assert_eq!(rules2.iter().filter(|r| r["action"]["lionEnabled"] == false).count(), 4);
        assert_eq!(rules2.iter().filter(|r| r["action"]["lionEnabled"] != false).count(), 7);

        // 3. Replace ONLY lions with lion-squad (5 rules) -> all 4 tree rules MUST remain untouched!
        let (_t3, s3, a3) = apply_scenario_pack(&mut p, "lion-squad", true).unwrap();
        assert_eq!(s3, "lions");
        assert_eq!(a3, 5);
        let rules3 = p["live"]["lionRules"].as_array().unwrap();
        assert_eq!(rules3.iter().filter(|r| r["action"]["lionEnabled"] == false).count(), 4);
        assert_eq!(rules3.iter().filter(|r| r["action"]["lionEnabled"] != false).count(), 5);

        // 4. Merge same pack again -> 0 duplicates added!
        let (_t4, _s4, a4) = apply_scenario_pack(&mut p, "lion-squad", false).unwrap();
        assert_eq!(a4, 0);
        assert_eq!(p["live"]["lionRules"].as_array().unwrap().len(), 9);
    }
}
