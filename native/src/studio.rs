//! Unified Standalone Studio Core (Pro Forever, zero LPS dependency).
//! Connects:
//! - GitHub Raw single-season feature flag + encrypted `.fgspack` vault (`remote_config` + `vault`)
//! - Internal realtime TikTok LIVE tracking service (`tiktok`)
//! - Automatic GitHub Release updater with SHA-256 + Ed25519 (`updater`)
//! - Local OBS Browser Source server + OBS WebSocket auto-sync (`output` + `obs`)
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Instant,
};

use crate::{
    anchoring,
    artwork::Artwork,
    dialog,
    geom::pos2,
    interaction::Target,
    layers,
    license,
    live,
    media,
    obs,
    output,
    project,
    remote_config::{self, SyncEvent},
    tiktok,
    updater,
    vault::AssetVault,
};

pub enum PushKind {
    None,
    Status,
    Full,
}

pub struct TickOutcome {
    pub push: PushKind,
    pub notice: Option<String>,
    pub exit_for_update: bool,
}

pub struct Studio {
    pub obs: obs::Connection,
    pub tiktok: tiktok::Service,
    pub remote: remote_config::Service,
    pub updater: updater::Service,
    pub license: license::Service,
    pub live_engine: live::Engine,
    pub output: Option<output::Output>,
    pub artwork: Artwork,
    pub vault: Arc<RwLock<AssetVault>>,
    pub ready_gate: Arc<AtomicBool>,
    vault_ready: bool,
    autosave_loaded: bool,
    pub project: Value,
    undo: Vec<Value>,
    redo: Vec<Value>,
    live_preferences: String,
    live_saved_at: Instant,
    saved_rev: u64,
    autosave_last_at: Instant,
    autosave_saved_ms: u64,
    catalog_status: String,
    media_reply: Option<mpsc::Receiver<Result<Value, String>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
    rev: u64,
    last_status_sig: String,
    last_ready: bool,
}

impl Studio {
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let vault = Arc::new(RwLock::new(AssetVault::default()));
        let ready_gate = Arc::new(AtomicBool::new(false));
        let artwork = Artwork::empty(vault.clone(), crate::season::DEFAULT_SEASON_ID);

        let mut initial_project = project::blank();
        live::restore_preferences(&mut initial_project);
        live::separate_project_rules(&mut initial_project);

        let output = match output::Output::start(
            vault.clone(),
            &artwork.catalog,
            &json!({"treeHidden": true, "objects": []}),
            ready_gate.clone(),
        ) {
            Ok(out) => Some(out),
            Err(error) => {
                eprintln!("Không mở được máy chủ đầu ra OBS: {error}");
                None
            }
        };
        let obs = obs::Connection::auto(
            wake.clone(),
            output.as_ref().map(|out| out.url.clone()),
            ready_gate.clone(),
        );
        let tiktok = tiktok::Service::new(wake.clone());
        let remote = remote_config::Service::start(wake.clone());
        let updater = updater::Service::start(wake.clone());
        let license = license::Service::new();

        Self {
            obs,
            tiktok,
            remote,
            updater,
            license,
            live_engine: live::Engine::default(),
            output,
            artwork,
            vault,
            ready_gate,
            vault_ready: false,
            autosave_loaded: false,
            project: initial_project,
            undo: Vec::new(),
            redo: Vec::new(),
            live_preferences: String::new(),
            live_saved_at: Instant::now(),
            saved_rev: 1,
            autosave_last_at: Instant::now(),
            autosave_saved_ms: 0,
            catalog_status: "Đang tải kho tài nguyên mã hóa…".into(),
            media_reply: None,
            wake,
            rev: 1,
            last_status_sig: String::new(),
            last_ready: false,
        }
    }

    pub fn objects(&self) -> &[Value] {
        self.project["objects"].as_array().map_or(&[], Vec::as_slice)
    }

    pub fn output_base(&self) -> Option<String> {
        self.output
            .as_ref()
            .and_then(|out| out.url.split("index.html").next())
            .map(str::to_owned)
    }

    fn is_ready(&self) -> bool {
        self.ready_gate.load(Ordering::Relaxed)
    }

    fn update_ready_gate(&self) {
        self.ready_gate
            .store(self.vault_ready && self.license.is_active(), Ordering::Relaxed);
    }

    fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    pub fn flush_autosave(&mut self) {
        if !self.vault_ready || !self.autosave_loaded {
            return;
        }
        if project::save_autosave_atomic(&self.project).is_ok() {
            self.saved_rev = self.rev;
            self.autosave_last_at = Instant::now();
            self.autosave_saved_ms = live::now();
        }
        let prefs = live::sanitized(&self.project)["live"].to_string();
        if prefs != self.live_preferences && live::save_preferences(&self.project).is_ok() {
            self.live_preferences = prefs;
            self.live_saved_at = Instant::now();
        }
    }

    fn autosave_json(&self) -> Value {
        json!({
            "enabled": true,
            "saving": self.autosave_loaded && self.rev != self.saved_rev,
            "savedAt": self.autosave_saved_ms,
        })
    }

    fn ensure_default_tree3d(&mut self) {
        if self.project["treeMode"].as_str() == Some("3d")
            && self.project["tree3dId"]
                .as_str()
                .is_some_and(|id| self.artwork.has_tree3d(id))
        {
            return;
        }
        let preferred = if self.artwork.has_tree3d("dao-long-thang") {
            Some("dao-long-thang".to_owned())
        } else {
            self.artwork
                .items("trees3d")
                .first()
                .and_then(|t| t["id"].as_str().map(str::to_owned))
        };
        let Some(id) = preferred else { return };
        let cat_defaults = self
            .artwork
            .items("trees3d")
            .iter()
            .find(|t| t["id"].as_str() == Some(id.as_str()))
            .and_then(|t| t["defaults"].as_object())
            .cloned();
        self.project["treeMode"] = json!("3d");
        self.project["tree3dId"] = json!(id);
        self.project["customTree"] = Value::Null;
        self.project["treeHidden"] = json!(false);
        if !self.project["tree3dOptions"].is_object() {
            self.project["tree3dOptions"] = json!({
                "BranchGrowth": 5, "FlowerCount": 8000,
                "WindEnabled": 1, "WindStrength": 1.0, "WindDirection": 15, "GustFrequency": 3,
                "PetalFallEnabled": 1, "PetalDensity": 18, "AnimationSpeed": 1.0, "Bloom": 1.0,
                "viewYaw": 0, "viewPitch": 7, "viewZoom": 1.0
            });
        }
        if let Some(defs) = cat_defaults {
            for (k, v) in defs {
                if k == "TreeForm" || self.project["tree3dOptions"].get(&k).is_none() {
                    self.project["tree3dOptions"][k] = v;
                }
            }
        }
    }

    fn spawn_lion3d_internal(&mut self, actor_id: &str, fallback_palette: Option<u64>) -> Result<(u64, String, usize), String> {
        let current_lions = self.objects().iter().filter(|o| o["type"] == "lion3d").count();
        if current_lions >= 6 {
            return Err("Tối đa 6 Con Lân 3D xuất hiện cùng lúc.".into());
        }
        let actor = self
            .artwork
            .items("actors3d")
            .iter()
            .find(|a| a["id"].as_str() == Some(actor_id))
            .cloned();
        let module_id = actor
            .as_ref()
            .and_then(|a| a["moduleId"].as_str())
            .unwrap_or("lan-eteru-v4")
            .to_owned();
        let palette = actor
            .as_ref()
            .and_then(|a| a["defaults"]["palette"].as_u64())
            .unwrap_or_else(|| fallback_palette.unwrap_or(0));
        let label = actor
            .as_ref()
            .and_then(|a| a["vi"].as_str())
            .unwrap_or("Lân 3D")
            .to_owned();
        let spawn_positions: &[(f64, f64, f64)] = &[
            (1.29, 2.38, -20.0),
            (-1.29, 2.38, 20.0),
            (0.0, 2.65, 0.0),
            (2.15, 1.85, -35.0),
            (-2.15, 1.85, 35.0),
            (0.0, 1.45, 0.0),
        ];
        let (x3d, z3d, yaw_deg) = spawn_positions[current_lions % spawn_positions.len()];
        let lion_obj = json!({
            "type": "lion3d",
            "moduleId": module_id,
            "actorId": actor_id,
            "name": format!("{} #{}", label, current_lions + 1),
            "hidden": false,
            "locked": false,
            "palette": palette,
            "x3d": x3d,
            "y3d": 0.0,
            "z3d": z3d,
            "scale3d": 0.282,
            "yawDeg": yaw_deg,
            "idleClip": 1,
            "activeClip": 25,
            "loop": true,
            "danceSpeed": 1.0,
            "force": 1.0,
            "headPower": 1.0,
            "bounds": 2.1,
            "power": true,
            "enableUpright": true,
            "follow": 1.0,
            "travelMode": true,
            "fabric": true,
            "rigDebug": false,
            "faceCameraOnBanner": true,
            "couplet": {
                "preset": 0,
                "line1": "CHÚC MỪNG NĂM MỚI",
                "line2": "",
                "layout": 0,
                "fontScale": 100,
                "bgColor": "#b70919",
                "textColor": "#ffe383",
                "holdSeconds": 3.4,
                "holdOpen": false
            },
            "manualSeq": 0,
            "manualAction": ""
        });
        let id = self.add_object_internal(lion_obj);
        Ok((id, label, current_lions + 1))
    }

    fn checkpoint(&mut self) {
        if self.undo.len() == 40 {
            self.undo.remove(0);
        }
        self.undo.push(self.project.clone());
        self.redo.clear();
    }

    fn sync_tree(&mut self) -> Option<live::Region> {
        let region = self.artwork.live_region(&mut self.project)?;
        let mut moved = false;
        if let Some(mask) = region.mask.as_deref() {
            moved |= anchoring::sync_hang_points(&mut self.project, mask, false);
        }
        moved |= anchoring::sync(&mut self.project);
        let constrained = live::constrain(&mut self.project, &region);
        if moved || constrained {
            self.bump();
        }
        Some(region)
    }

    fn publish_obs(&self) {
        if let Some(output) = &self.output {
            if self.is_ready() {
                output.publish(&self.project);
            } else {
                output.publish(&json!({"treeHidden": true, "objects": [], "fx": []}));
            }
        }
    }

    fn tiktok_json(&self) -> Value {
        let snap = self.tiktok.snapshot();
        let recent: Vec<Value> = snap
            .recent
            .iter()
            .rev()
            .map(|e| json!({"kind": e.kind, "payload": e.payload}))
            .collect();
        json!({
            "connected": snap.connected,
            "connecting": snap.connecting,
            "username": snap.username,
            "roomId": snap.room_id,
            "viewerCount": snap.viewer_count,
            "status": snap.status,
            "error": snap.error,
            "hasApiKey": snap.has_api_key,
            "hasSession": snap.has_session,
            "ttTargetIdc": snap.tt_target_idc,
            "signUrl": snap.sign_url,
            "connectorVersion": snap.connector_version,
            "recentUsernames": snap.recent_usernames,
            "counts": snap.counts,
            "recent": recent,
            "dropped": self.tiktok.dropped(),
            "accepted": self.live_engine.accepted,
            "ignored": self.live_engine.ignored,
            "last": self.live_engine.last,
        })
    }

    fn obs_json(&self) -> Value {
        let snap = self.obs.snapshot();
        let selected_available = snap.selected_available();
        let scenes: Vec<Value> = snap
            .scenes
            .iter()
            .map(|s| json!({"name": s.name, "uuid": s.uuid, "collection": s.collection}))
            .collect();
        let selected = snap
            .selected
            .as_ref()
            .map(|s| json!({"name": s.name, "uuid": s.uuid, "collection": s.collection}));
        json!({
            "connected": snap.connected,
            "message": snap.message,
            "scenes": scenes,
            "selected": selected,
            "selectedAvailable": selected_available,
            "program": snap.program,
            "collection": snap.collection,
            "sourceStatus": snap.source_status,
            "sourceReady": snap.source_ready,
            "hasOutput": snap.output_url.is_some(),
        })
    }

    fn active_season_json(&self) -> Value {
        let spec = self.artwork.season_spec();
        json!({
            "id": spec.id,
            "labels": {
                "displayName": spec.labels.display_name,
                "panelTitle": spec.labels.panel_title,
                "treeLabel": spec.labels.tree_label,
                "ornamentTab": spec.labels.ornament_tab,
                "replaceGift": spec.labels.replace_gift,
                "attachTree": spec.labels.attach_tree,
                "liveSubtitle": spec.labels.live_subtitle,
            }
        })
    }

    pub fn full_snapshot(&self, notice: Option<&str>) -> Value {
        json!({
            "kind": "full",
            "rev": self.rev,
            "version": env!("CARGO_PKG_VERSION"),
            "proForever": true,
            "ready": self.is_ready(),
            "vaultReady": self.vault_ready,
            "license": self.license.snapshot_json(),
            "activeSeason": self.artwork.active_season,
            "season": self.active_season_json(),
            "vaultSync": self.remote.snapshot_json(),
            "update": self.updater.snapshot_json(),
            "autosave": self.autosave_json(),
            "catalog": self.artwork.catalog,
            "catalogStatus": self.catalog_status,
            "scenarioPacks": live::scenario_packs_catalog(),
            "project": self.project,
            "outputBase": self.output_base(),
            "undo": !self.undo.is_empty(),
            "redo": !self.redo.is_empty(),
            "mediaBusy": self.media_reply.is_some(),
            "obs": self.obs_json(),
            "tiktok": self.tiktok_json(),
            "notice": notice,
        })
    }

    pub fn status_snapshot(&self, notice: Option<&str>) -> Value {
        json!({
            "kind": "status",
            "rev": self.rev,
            "version": env!("CARGO_PKG_VERSION"),
            "proForever": true,
            "ready": self.is_ready(),
            "vaultReady": self.vault_ready,
            "license": self.license.snapshot_json(),
            "activeSeason": self.artwork.active_season,
            "season": self.active_season_json(),
            "vaultSync": self.remote.snapshot_json(),
            "update": self.updater.snapshot_json(),
            "autosave": self.autosave_json(),
            "catalogStatus": self.catalog_status,
            "mediaBusy": self.media_reply.is_some(),
            "obs": self.obs_json(),
            "tiktok": self.tiktok_json(),
            "notice": notice,
        })
    }

    fn geometry_sync(&self) -> Value {
        let anchors: Vec<Value> = self
            .objects()
            .iter()
            .filter(|o| o["live"] == true)
            .map(|o| {
                json!({
                    "id": o["id"],
                    "x": o["x"],
                    "y": o["y"],
                    "size": o["size"],
                    "rot": o["rot"],
                    "hangIndex": o["hangIndex"],
                    "treeAttached": o["treeAttached"],
                    "treeAnchor": o["treeAnchor"],
                    "attachmentUnavailable": o["attachmentUnavailable"],
                })
            })
            .collect();
        json!({
            "kind": "patch",
            "rev": self.rev,
            "treeImage": self.project["treeImage"],
            "hangPoints": self.project["hangPoints"],
            "liveObjects": anchors,
            "undo": !self.undo.is_empty(),
            "redo": !self.redo.is_empty(),
        })
    }

    pub fn tick(&mut self) -> TickOutcome {
        let mut project_dirty = false;
        let mut catalog_updated = false;
        let mut notice: Option<String> = None;

        // 0. Propagate remote license activation endpoint from config/flags.json
        let remote_snap = self.remote.snapshot();
        if !remote_snap.license_activate_url.is_empty() {
            self.license
                .set_remote_activate_url(&remote_snap.license_activate_url);
        }

        // 1. Handle remote feature-flag / encrypted vault sync events
        for sync_ev in self.remote.drain_events() {
            match sync_ev {
                SyncEvent::Ready {
                    season_id,
                    shared_path,
                    season_path,
                    asset_version,
                } => {
                    let prev_season = self.artwork.active_season.clone();
                    let was_vault_ready = self.vault_ready;
                    let loaded = self
                        .vault
                        .write()
                        .map_err(|_| "Lỗi khóa AssetVault.".to_owned())
                        .and_then(|mut v| v.load_active(shared_path, &season_id, season_path));
                    match loaded {
                        Ok(()) => {
                            if let Err(err) = self.artwork.reload_from_vault() {
                                eprintln!("Lỗi nạp Artwork từ Vault: {err}");
                                self.vault_ready = false;
                                self.update_ready_gate();
                            } else {
                                self.vault_ready = true;
                                self.update_ready_gate();
                                if !was_vault_ready || prev_season != season_id {
                                    if self.autosave_loaded && prev_season != season_id {
                                        self.flush_autosave();
                                    }
                                    let restored = project::load_autosave_for_season(
                                        &season_id,
                                        |sid| self.artwork.tree_count(sid).unwrap_or(0),
                                        |id| self.artwork.has_tree3d(id),
                                    );
                                    let next_project = match restored {
                                        Some(saved) => saved,
                                        None => {
                                            let mut fresh = project::blank_for_season(&season_id);
                                            live::restore_preferences(&mut fresh);
                                            live::separate_project_rules(&mut fresh);
                                            fresh
                                        }
                                    };
                                    self.project = next_project;
                                    self.autosave_loaded = true;
                                    self.undo.clear();
                                    self.redo.clear();
                                    self.live_engine.reset();
                                    self.live_preferences = live::sanitized(&self.project)["live"].to_string();
                                }
                                let gift_cnt = self.artwork.items("gifts").len();
                                let t3d_cnt = self.artwork.items("trees3d").len();
                                self.catalog_status = format!(
                                    "{gift_cnt} quà · {t3d_cnt} cây 3D · Kho mã hóa v{asset_version}"
                                );
                                if let Some(output) = &self.output {
                                    output.set_catalog(&self.artwork.catalog);
                                }
                                self.sync_tree();
                                self.bump();
                                self.saved_rev = self.rev;
                                project_dirty = true;
                                catalog_updated = true;
                                if was_vault_ready && prev_season != season_id {
                                    notice = Some(format!(
                                        "Cấu hình máy chủ đã chuyển sang chủ đề {}.",
                                        self.artwork.season_spec().labels.display_name
                                    ));
                                }
                            }
                        }
                        Err(err) => {
                            eprintln!("Lỗi mở gói .fgspack: {err}");
                            self.vault_ready = false;
                            self.update_ready_gate();
                            notice = Some(err);
                        }
                    }
                }
                SyncEvent::Blocked { message, .. } => {
                    self.vault_ready = false;
                    self.update_ready_gate();
                    if let Ok(mut v) = self.vault.write() {
                        v.clear();
                    }
                    self.publish_obs();
                    notice = Some(message);
                }
            }
        }

        let ready = self.is_ready();
        let ready_changed = ready != self.last_ready;
        self.last_ready = ready;

        // 2. Process TikTok LIVE events + room gift sync when vault is ready
        if ready {
            let live_gifts = self.tiktok.drain_gifts();
            if !live_gifts.is_empty() {
                let added = self.artwork.merge_live_gifts(&live_gifts);
                let total_gifts = self.artwork.items("gifts").len();
                self.catalog_status = format!("{total_gifts} quà · Đã đồng bộ từ TikTok");
                if let Some(output) = &self.output {
                    output.set_catalog(&self.artwork.catalog);
                }
                if added > 0 {
                    catalog_updated = true;
                    notice = Some(format!("Đã đồng bộ thêm {added} quà mới từ TikTok (Tổng {total_gifts} quà)."));
                }
            }

            let events = self.tiktok.pump();
            if !events.is_empty()
                && let Some(region) = self.sync_tree()
            {
                for event in events {
                    if self.artwork.learn_gift_from_event(&event) {
                        catalog_updated = true;
                        let total_gifts = self.artwork.items("gifts").len();
                        self.catalog_status = format!("{total_gifts} quà · Tự cập nhật từ TikTok LIVE");
                        if let Some(output) = &self.output {
                            output.set_catalog(&self.artwork.catalog);
                        }
                    }
                    // Pro Forever: unlimited LIVE gifts + all 5 heart milestone effects!
                    if self.live_engine.process(
                        &mut self.project,
                        &event,
                        &self.artwork.catalog,
                        &region,
                        live::now(),
                        false,
                    ) {
                        project_dirty = true;
                    }
                }
            }

            if self.live_engine.age(&mut self.project, live::now()) {
                project_dirty = true;
            }

            if let Some(result) = self.media_reply.as_ref().and_then(|rx| rx.try_recv().ok()) {
                self.media_reply = None;
                match result {
                    Ok(object) => {
                        self.add_object_internal(object);
                        project_dirty = true;
                        notice = Some("Đã thêm media nguyên bản vào lớp mới.".into());
                    }
                    Err(error) => {
                        notice = Some(error);
                    }
                }
            }

            if project_dirty {
                self.sync_tree();
                self.bump();
            }

            if self.autosave_loaded
                && self.rev != self.saved_rev
                && self.autosave_last_at.elapsed().as_millis() >= 350
            {
                self.flush_autosave();
            }
        }

        if self.updater.should_exit_for_update() {
            self.flush_autosave();
        }

        self.publish_obs();

        let sig = format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}",
            ready,
            self.vault_ready,
            self.rev == self.saved_rev,
            self.autosave_saved_ms,
            self.license.snapshot_json(),
            self.remote.snapshot_json(),
            self.updater.snapshot_json(),
            self.obs_json(),
            self.tiktok_json(),
        );
        let status_changed = sig != self.last_status_sig;
        self.last_status_sig = sig;

        let push = if project_dirty || catalog_updated || ready_changed {
            PushKind::Full
        } else if status_changed || notice.is_some() {
            PushKind::Status
        } else {
            PushKind::None
        };

        TickOutcome {
            push,
            notice,
            exit_for_update: self.updater.should_exit_for_update(),
        }
    }

    fn add_object_internal(&mut self, mut object: Value) -> u64 {
        self.checkpoint();
        let next = self.project["nextId"].as_u64().unwrap_or(1);
        let greatest = self
            .objects()
            .iter()
            .filter_map(|item| item["id"].as_u64())
            .max()
            .unwrap_or(0);
        let id = next.max(greatest.saturating_add(1));
        object["id"] = json!(id);
        self.project["nextId"] = json!(id.saturating_add(1));
        if let Some(objects) = self.project["objects"].as_array_mut() {
            objects.push(object);
        }
        self.bump();
        id
    }

    fn find_object_index(&self, id: u64) -> Option<usize> {
        self.objects().iter().position(|o| o["id"].as_u64() == Some(id))
    }

    fn parse_target(&self, value: &Value) -> Option<Target> {
        if value.as_str() == Some("tree") {
            return Some(Target::Tree);
        }
        if let Some(id) = value.as_u64() {
            return self.find_object_index(id).map(Target::Object);
        }
        if let Some(key) = value.as_str()
            && let Some(raw_id) = key.strip_prefix("object:")
            && let Ok(id) = raw_id.parse::<u64>()
        {
            return self.find_object_index(id).map(Target::Object);
        }
        None
    }

    pub fn handle_command(&mut self, cmd: &str, payload: &Value) -> Result<Value, String> {
        match cmd {
            "bootstrap" => {
                if self.is_ready() {
                    self.sync_tree();
                }
                return Ok(self.full_snapshot(None));
            }
            "activateLicense" => {
                let key = payload["key"].as_str().unwrap_or("");
                self.license.activate(key)?;
                self.update_ready_gate();
                if self.is_ready() {
                    self.sync_tree();
                    self.bump();
                }
                self.publish_obs();
                return Ok(self.full_snapshot(Some("Kích hoạt bản quyền Pro thành công!")));
            }
            "deactivateLicenseLocal" => {
                self.license.deactivate_local()?;
                self.update_ready_gate();
                self.publish_obs();
                return Ok(self.full_snapshot(Some(
                    "Đã gỡ bản quyền khỏi máy này. Bạn có thể kích hoạt lại bằng key cũ hoặc nhập key mới.",
                )));
            }
            "licenseStatus" => {
                return Ok(self.status_snapshot(None));
            }
            "vaultRefresh" => {
                self.remote.refresh();
                return Ok(self.status_snapshot(Some("Đang kiểm tra lại cấu hình mùa…")));
            }
            "updateCheck" => {
                self.updater.check_now();
                return Ok(self.status_snapshot(Some("Đang kiểm tra phiên bản mới…")));
            }
            "updateInstall" => {
                self.updater.install_update();
                return Ok(self.status_snapshot(Some("Đang tải và xác thực bản cập nhật…")));
            }
            _ => {}
        }

        if !self.is_ready() {
            if !self.license.is_active() {
                return Err("Ứng dụng chưa được kích hoạt bản quyền. Vui lòng nhập Key để tiếp tục.".into());
            }
            return Err("Kho tài nguyên mùa đang đồng bộ hoặc tạm ngưng. Vui lòng chờ hoàn tất.".into());
        }

        match cmd {
            "tiktokConnect" => {
                let params = tiktok::ConnectParams {
                    username: payload["username"].as_str().unwrap_or("").to_owned(),
                    api_key: payload["apiKey"].as_str().map(str::to_owned),
                    clear_api_key: payload["clearApiKey"].as_bool().unwrap_or(false),
                    sign_url: payload["signUrl"].as_str().map(str::to_owned),
                    session_id: payload["sessionId"].as_str().map(str::to_owned),
                    clear_session: payload["clearSession"].as_bool().unwrap_or(false),
                    tt_target_idc: payload["ttTargetIdc"].as_str().map(str::to_owned),
                };
                let msg = self.tiktok.connect(params)?;
                Ok(self.status_snapshot(Some(&msg)))
            }
            "tiktokDisconnect" => {
                self.tiktok.disconnect();
                Ok(self.status_snapshot(Some("Đã ngắt kết nối TikTok LIVE.")))
            }
            "refreshTikTokGifts" => {
                self.tiktok.request_gifts_refresh()?;
                Ok(self.status_snapshot(Some("Đang tải đầy đủ danh sách quà mới nhất từ TikTok…")))
            }
            "renameProject" => {
                let name = payload["name"].as_str().unwrap_or("").trim();
                if name.is_empty() {
                    return Err("Tên dự án không được để trống.".into());
                }
                self.checkpoint();
                self.project["name"] = json!(name);
                self.bump();
                Ok(self.full_snapshot(Some("Đã đổi tên dự án.")))
            }
            "undo" | "redo" => {
                let redo = cmd == "redo";
                let (source, destination) = if redo {
                    (&mut self.redo, &mut self.undo)
                } else {
                    (&mut self.undo, &mut self.redo)
                };
                if let Some(mut next) = source.pop() {
                    live::preserve_session(&mut next, &self.project);
                    destination.push(std::mem::replace(&mut self.project, next));
                    self.sync_tree();
                    self.bump();
                    self.publish_obs();
                }
                Ok(self.full_snapshot(None))
            }
            "openProject" => {
                let Some(path) = dialog::choose_file(false, false) else {
                    return Ok(json!({"cancelled": true}));
                };
                let loaded = project::load_for_season(&path, |sid| self.artwork.tree_count(sid))
                    .map_err(|_| {
                        format!(
                            "Tệp dự án không khớp chủ đề hiện đang mở ({}).",
                            self.artwork.season_spec().labels.display_name
                        )
                    })?;
                self.checkpoint();
                self.project = loaded;
                live::separate_project_rules(&mut self.project);
                if self.project["name"].as_str().is_none_or(|s| s.trim().is_empty()) {
                    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Dự án Festival");
                    self.project["name"] = json!(stem);
                }
                self.live_engine.reset();
                self.artwork.clear_cache();
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some(&format!("Đã mở {}", path.display()))))
            }
            "saveNow" => {
                self.flush_autosave();
                Ok(self.status_snapshot(Some("Đã lưu toàn bộ cài đặt & sân khấu.")))
            }
            "saveProject" => {
                let Some(path) = dialog::choose_file(true, false) else {
                    return Ok(json!({"cancelled": true}));
                };
                project::save(&path, &self.project).map_err(|e| e.to_string())?;
                Ok(json!({"notice": format!("Đã lưu {}", path.display())}))
            }
            "savePng" => {
                let data_url = payload["dataUrl"].as_str().ok_or("Thiếu dữ liệu ảnh PNG.")?;
                let (_, b64) = data_url
                    .split_once("base64,")
                    .ok_or("Định dạng dữ liệu PNG không hợp lệ.")?;
                let bytes = STANDARD.decode(b64).map_err(|_| "Giải mã ảnh PNG thất bại.")?;
                let suggested = payload["suggestedName"]
                    .as_str()
                    .or_else(|| self.project["name"].as_str())
                    .unwrap_or("festival-scene");
                let Some(path) = dialog::choose_png_save(suggested) else {
                    return Ok(json!({"cancelled": true}));
                };
                fs::write(&path, &bytes).map_err(|e| e.to_string())?;
                Ok(json!({"notice": format!("Đã xuất ảnh PNG: {}", path.display())}))
            }
            "importMedia" => {
                if self.media_reply.is_some() {
                    return Err("Đang nạp media, vui lòng chờ…".into());
                }
                let Some(path) = dialog::choose_file(false, true) else {
                    return Ok(json!({"cancelled": true}));
                };
                let (tx, rx) = mpsc::channel();
                self.media_reply = Some(rx);
                let wake = self.wake.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(media::import(&path));
                    wake();
                });
                Ok(json!({"mediaBusy": true, "notice": "Đang nạp media nguyên bản…"}))
            }
            "setTree" => {
                let index = payload["index"].as_u64().ok_or("Thiếu chỉ số cây.")? as usize;
                let count = self.artwork.items("trees").len();
                if index >= count {
                    return Err("Mẫu cây không tồn tại.".into());
                }
                self.checkpoint();
                self.project["treeMode"] = json!("2d");
                self.project["tree3dId"] = Value::Null;
                self.project["tree"] = json!(index);
                self.project["customTree"] = Value::Null;
                self.project["treeHidden"] = json!(false);
                self.sync_tree();
                self.bump();
                self.publish_obs();
                let mut snap = self.full_snapshot(None);
                snap["selectedTarget"] = json!("tree");
                Ok(snap)
            }
            "import3dModule" => {
                let Some(path) = dialog::choose_3d_module() else {
                    return Ok(json!({"cancelled": true}));
                };
                let imported = self
                    .vault
                    .write()
                    .map_err(|_| "Lỗi khóa AssetVault.".to_owned())?
                    .import_user_3d(&path)?;
                self.artwork.reload_from_vault()?;
                if let Some(output) = &self.output {
                    output.set_catalog(&self.artwork.catalog);
                }
                self.bump();
                let name = imported["name"].as_str().unwrap_or("Mẫu 3D");
                let kind_label = if imported["kind"] == "actor3d" { "Lân / Nhân vật 3D" } else { "Cây 3D" };
                let mut snap = self.full_snapshot(Some(&format!(
                    "Đã thêm {kind_label}: {name}"
                )));
                snap["imported3d"] = imported;
                Ok(snap)
            }
            "deleteUser3dModule" => {
                let id = payload["id"].as_str().ok_or("Thiếu mã mẫu 3D cần xóa.")?;
                let removed = self
                    .vault
                    .write()
                    .map_err(|_| "Lỗi khóa AssetVault.".to_owned())?
                    .delete_user_3d(id)?;
                if removed {
                    self.artwork.reload_from_vault()?;
                    if let Some(output) = &self.output {
                        output.set_catalog(&self.artwork.catalog);
                    }
                    self.sync_tree();
                    self.bump();
                    self.publish_obs();
                }
                Ok(self.full_snapshot(Some(if removed {
                    "Đã xóa mẫu 3D."
                } else {
                    "Không tìm thấy mẫu 3D để xóa."
                })))
            }
            "setTree3d" => {
                let id = payload["id"].as_str().ok_or("Thiếu mã cây 3D.")?;
                if !self.artwork.has_tree3d(id) {
                    return Err("Mẫu cây 3D không thuộc chủ đề đang mở.".into());
                }
                self.checkpoint();
                self.project["treeMode"] = json!("3d");
                self.project["tree3dId"] = json!(id);
                self.project["customTree"] = Value::Null;
                self.project["treeHidden"] = json!(false);
                // Seed defaults from catalog entry while preserving user's wind/petal prefs if present
                let cat_defaults = self
                    .artwork
                    .items("trees3d")
                    .iter()
                    .find(|t| t["id"].as_str() == Some(id))
                    .and_then(|t| t["defaults"].as_object())
                    .cloned();
                if !self.project["tree3dOptions"].is_object() {
                    self.project["tree3dOptions"] = json!({
                        "BranchGrowth": 5, "FlowerCount": 8000,
                        "WindEnabled": 1, "WindStrength": 1.0, "WindDirection": 15, "GustFrequency": 3,
                        "PetalFallEnabled": 1, "PetalDensity": 18, "AnimationSpeed": 1.0, "Bloom": 1.0,
                        "viewYaw": 0, "viewPitch": 7, "viewZoom": 1.0
                    });
                }
                if let Some(defs) = cat_defaults {
                    if let Some(tf) = defs.get("TreeForm") {
                        self.project["tree3dOptions"]["TreeForm"] = tf.clone();
                    }
                    for (k, v) in defs {
                        if self.project["tree3dOptions"].get(&k).is_none() {
                            self.project["tree3dOptions"][k] = v;
                        }
                    }
                }
                // Reset per-slot custom offsets when changing tree shape so auto-anchors map cleanly
                self.project["hangPoints3d"] = json!({});
                self.sync_tree();
                self.bump();
                self.publish_obs();
                let mut snap = self.full_snapshot(None);
                snap["selectedTarget"] = json!("tree");
                Ok(snap)
            }
            "patchTree3dOptions" => {
                let fields = payload["fields"].as_object().ok_or("Thiếu tùy chọn cây 3D.")?;
                if payload["checkpoint"] == true {
                    self.checkpoint();
                }
                if !self.project["tree3dOptions"].is_object() {
                    self.project["tree3dOptions"] = json!({});
                }
                const ALLOWED_3D: &[&str] = &[
                    "TreeForm", "BranchGrowth", "FlowerCount",
                    "WindEnabled", "WindStrength", "WindDirection", "GustFrequency",
                    "PetalFallEnabled", "PetalDensity", "AnimationSpeed", "Bloom", "bloomSeq",
                    "viewYaw", "viewPitch", "viewZoom",
                ];
                for (k, v) in fields {
                    if ALLOWED_3D.contains(&k.as_str()) {
                        self.project["tree3dOptions"][k] = v.clone();
                    }
                }
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "moveHangPoint3d" => {
                let slot = payload["slot"].as_u64().ok_or("Thiếu chỉ số điểm bám 3D.")?;
                let dx = payload["dx"].as_f64().unwrap_or(0.0);
                let dy = payload["dy"].as_f64().unwrap_or(0.0);
                let dz = payload["dz"].as_f64().unwrap_or(0.0);
                if payload["checkpoint"] == true {
                    self.checkpoint();
                }
                if !self.project["hangPoints3d"].is_object() {
                    self.project["hangPoints3d"] = json!({});
                }
                self.project["hangPoints3d"][slot.to_string()] = json!({"dx": dx, "dy": dy, "dz": dz});
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "resetHangPoints3d" => {
                self.checkpoint();
                self.project["hangPoints3d"] = json!({});
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã tạo lại điểm bám tự động theo cành cây 3D.")))
            }
            "addLion3d" => {
                let actor_id = payload["actorId"].as_str().unwrap_or("lan-do-son");
                let (id, label, num) =
                    self.spawn_lion3d_internal(actor_id, payload["palette"].as_u64())?;
                self.flush_autosave();
                self.publish_obs();
                let mut snap = self.full_snapshot(Some(&format!("Đã thêm {label} #{num} vào sân khấu.")));
                snap["selectedTarget"] = json!(format!("object:{id}"));
                Ok(snap)
            }
            "setCustomTreeFromObject" => {
                let id = payload["id"].as_u64().ok_or("Thiếu ID lớp ảnh.")?;
                let Some(index) = self.find_object_index(id) else {
                    return Err("Không tìm thấy lớp ảnh.".into());
                };
                let obj = &self.objects()[index];
                if obj["type"] != "media" || obj["mediaKind"] != "image" {
                    return Err("Chỉ đặt được ảnh tĩnh PNG/JPG/WebP làm cây treo quà.".into());
                }
                let src = obj["src"].as_str().unwrap_or("").to_owned();
                let name = obj["name"].as_str().unwrap_or("Cây tùy chỉnh").to_owned();
                if src.is_empty() {
                    return Err("Ảnh không có dữ liệu.".into());
                }
                self.checkpoint();
                self.project["treeMode"] = json!("2d");
                self.project["tree3dId"] = Value::Null;
                self.project["customTree"] = json!({"src": src, "name": name});
                self.project["treeHidden"] = json!(false);
                if let Some(arr) = self.project["objects"].as_array_mut() {
                    arr.remove(index);
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                let mut snap = self.full_snapshot(Some(
                    "Đã đặt ảnh làm cây chính và tự tạo nốt bám treo quà.",
                ));
                snap["selectedTarget"] = json!("tree");
                Ok(snap)
            }
            "addObject" => {
                let mut object = payload["object"].clone();
                if !object.is_object() {
                    return Err("Đối tượng không hợp lệ.".into());
                }
                if object["type"] == "ball" && object["born"].is_null() {
                    object["born"] = json!(live::now());
                }
                let id = self.add_object_internal(object);
                self.sync_tree();
                self.publish_obs();
                let mut snap = self.full_snapshot(None);
                snap["selectedTarget"] = json!(format!("object:{id}"));
                Ok(snap)
            }
            "replaceBallGift" => {
                let id = payload["id"].as_u64().ok_or("Thiếu ID trái châu.")?;
                let Some(index) = self.find_object_index(id) else {
                    return Err("Không tìm thấy trái châu đã chọn.".into());
                };
                if self.objects()[index]["type"] != "ball" {
                    return Err("Lớp đang chọn không phải trái châu.".into());
                }
                let src = payload["src"].as_str().unwrap_or("");
                let name = payload["name"].as_str().unwrap_or("Quà");
                self.checkpoint();
                self.project["objects"][index]["src"] = json!(src);
                self.project["objects"][index]["name"] = json!(name);
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some(&format!("Đã đổi quà trong châu thành {name}."))))
            }
            "patchTree" => {
                let fields = payload["fields"].as_object().ok_or("Thiếu trường cập nhật.")?;
                if payload["checkpoint"] == true {
                    self.checkpoint();
                }
                const ALLOWED: &[&str] = &[
                    "treeScale",
                    "treeX",
                    "treeY",
                    "treeRot",
                    "treeOpacity",
                    "treeHidden",
                    "treeLocked",
                    "treeName",
                    "treeFilter",
                ];
                for (k, v) in fields {
                    if ALLOWED.contains(&k.as_str()) {
                        self.project[k] = v.clone();
                    }
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "patchObject" => {
                let id = payload["id"].as_u64().ok_or("Thiếu ID đối tượng.")?;
                let fields = payload["fields"].as_object().ok_or("Thiếu trường cập nhật.")?;
                let Some(index) = self.find_object_index(id) else {
                    return Err("Không tìm thấy đối tượng.".into());
                };
                if payload["checkpoint"] == true {
                    self.checkpoint();
                }
                const ALLOWED: &[&str] = &[
                    "name",
                    "x",
                    "y",
                    "size",
                    "rot",
                    "opacity",
                    "hidden",
                    "locked",
                    "enabled",
                    "anim",
                    "cord",
                    "speed",
                    "intensity",
                    "born",
                    "treeAttached",
                    "manualSize",
                    "light",
                    "sat",
                    "hue",
                    "contrast",
                    "glow",
                    "shape",
                    "sticker",
                    "banner",
                    // Lion Dance 3D independent controls (full Dao-Mai-Lan-V4 parity)
                    "moduleId",
                    "palette",
                    "x3d",
                    "y3d",
                    "z3d",
                    "scale3d",
                    "yawDeg",
                    "idleClip",
                    "activeClip",
                    "loop",
                    "danceSpeed",
                    "force",
                    "headPower",
                    "bounds",
                    "power",
                    "enableUpright",
                    "follow",
                    "travelMode",
                    "fabric",
                    "rigDebug",
                    "faceCameraOnBanner",
                    "couplet",
                    "manualSeq",
                    "manualAction",
                ];
                for (k, v) in fields {
                    if ALLOWED.contains(&k.as_str()) {
                        self.project["objects"][index][k] = v.clone();
                    }
                }
                if fields.contains_key("size") && self.project["objects"][index]["live"] == true {
                    self.project["objects"][index]["manualSize"] = json!(true);
                }
                if fields.contains_key("anim") && self.project["objects"][index]["anim"] == 10 {
                    if self.project["objects"][index]["born"].is_null() {
                        self.project["objects"][index]["born"] = json!(live::now());
                    }
                    if self.project["objects"][index]["cord"].is_null() {
                        self.project["objects"][index]["cord"] = json!(65);
                    }
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "resetTransform" => {
                let mode = payload["mode"].as_str().unwrap_or("basic");
                let Some(target) = self.parse_target(&payload["target"]) else {
                    return Err("Chưa chọn lớp để đặt lại.".into());
                };
                self.checkpoint();
                match target {
                    Target::Tree => {
                        if mode == "effects" {
                            self.project["treeFilter"] =
                                json!({"light": 100, "sat": 100, "hue": 0, "contrast": 100, "glow": 0});
                        } else {
                            self.project["treeScale"] = json!(100);
                            self.project["treeX"] = json!(0);
                            self.project["treeY"] = json!(0);
                            self.project["treeRot"] = json!(0);
                            self.project["treeOpacity"] = json!(100);
                        }
                    }
                    Target::Object(index) => {
                        let obj = &mut self.project["objects"][index];
                        if mode == "effects" {
                            obj["light"] = json!(100);
                            obj["sat"] = json!(100);
                            obj["hue"] = json!(0);
                            obj["contrast"] = json!(100);
                            obj["glow"] = json!(0);
                        } else if obj["type"] == "lion3d" {
                            obj["x3d"] = json!(1.29);
                            obj["y3d"] = json!(0.0);
                            obj["z3d"] = json!(2.38);
                            obj["scale3d"] = json!(0.282);
                            obj["yawDeg"] = json!(-20.0);
                            obj["danceSpeed"] = json!(1.0);
                            obj["force"] = json!(1.0);
                            obj["headPower"] = json!(1.0);
                            obj["bounds"] = json!(2.1);
                            obj["follow"] = json!(1.0);
                            obj["power"] = json!(true);
                            obj["enableUpright"] = json!(true);
                            obj["travelMode"] = json!(true);
                            obj["fabric"] = json!(true);
                        } else {
                            let default_size = match obj["type"].as_str() {
                                Some("banner") => 420,
                                Some("media") => 300,
                                Some("heartjar") => 200,
                                Some("sticker") => 105,
                                _ => 94,
                            };
                            obj["size"] = json!(default_size);
                            obj["x"] = json!(360);
                            obj["y"] = json!(if obj["type"] == "banner" { 92 } else { 680 });
                            obj["rot"] = json!(0);
                            obj["opacity"] = json!(100);
                        }
                    }
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã đặt lại thông số lớp.")))
            }
            "duplicateObject" => {
                let id = payload["id"].as_u64().ok_or("Thiếu ID đối tượng.")?;
                let Some(index) = self.find_object_index(id) else {
                    return Err("Không tìm thấy đối tượng.".into());
                };
                let mut duplicate = self.objects()[index].clone();
                if duplicate["type"] == "lion3d" {
                    let current_lions = self.objects().iter().filter(|o| o["type"] == "lion3d").count();
                    if current_lions >= 6 {
                        return Err("Tối đa 6 Con Lân 3D xuất hiện cùng lúc.".into());
                    }
                    let old_x = project::number(&duplicate, "x3d", 0.0) as f64;
                    duplicate["x3d"] = json!((if old_x >= 0.0 { old_x - 1.4 } else { old_x + 1.4 }).clamp(-4.2, 4.2));
                    duplicate["manualSeq"] = json!(0);
                }
                if let Some(map) = duplicate.as_object_mut() {
                    map.remove("live");
                    map.remove("liveKey");
                    map.remove("hangIndex");
                    map.remove("treeAnchor");
                    map.remove("anchorLast");
                }
                let prev_name = duplicate["name"].as_str().unwrap_or("Đối tượng");
                duplicate["name"] = json!(format!("{prev_name} (2)"));
                duplicate["x"] = json!((project::number(&duplicate, "x", 360.0) + 18.0).min(720.0));
                duplicate["y"] = json!((project::number(&duplicate, "y", 680.0) + 18.0).min(1280.0));
                duplicate["locked"] = json!(false);
                let new_id = self.add_object_internal(duplicate);
                self.publish_obs();
                let mut snap = self.full_snapshot(None);
                snap["selectedTarget"] = json!(format!("object:{new_id}"));
                Ok(snap)
            }
            "deleteObject" => {
                let id = payload["id"].as_u64().ok_or("Thiếu ID đối tượng.")?;
                let Some(index) = self.find_object_index(id) else {
                    return Err("Không tìm thấy đối tượng.".into());
                };
                self.checkpoint();
                if let Some(arr) = self.project["objects"].as_array_mut() {
                    arr.remove(index);
                }
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(None))
            }
            "moveLayer" => {
                let Some(target) = self.parse_target(&payload["target"]) else {
                    return Err("Không tìm thấy lớp.".into());
                };
                let direction = match payload["direction"].as_str() {
                    Some("up") => layers::Move::Up,
                    Some("down") => layers::Move::Down,
                    Some("front") => layers::Move::Front,
                    Some("back") => layers::Move::Back,
                    _ => return Err("Hướng di chuyển lớp không hợp lệ.".into()),
                };
                if let Some(order) = layers::shifted(&self.project, target, direction) {
                    self.checkpoint();
                    self.project["layerOrder"] = order;
                    self.bump();
                    self.publish_obs();
                }
                Ok(self.full_snapshot(None))
            }
            "reorderLayer" => {
                let from = payload["from"].as_str().ok_or("Thiếu lớp nguồn.")?;
                let to = payload["to"].as_str().ok_or("Thiếu lớp đích.")?;
                if let Some(order) = layers::reorder(&self.project, from, to) {
                    self.checkpoint();
                    self.project["layerOrder"] = order;
                    self.bump();
                    self.publish_obs();
                }
                Ok(self.full_snapshot(None))
            }
            "toggleFx" => {
                let id = payload["id"].as_u64().ok_or("Thiếu mã hiệu ứng.")?;
                let enabled = payload["enabled"].as_bool().unwrap_or(false);
                self.checkpoint();
                let mut effects = self.project["fx"].as_array().cloned().unwrap_or_default();
                effects.retain(|effect| effect.as_u64() != Some(id));
                if enabled {
                    effects.push(json!(id));
                }
                self.project["fx"] = json!(effects);
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(None))
            }
            "patchLive" => {
                let fields = payload["fields"].as_object().ok_or("Thiếu cấu hình LIVE.")?;
                live::ensure(&mut self.project);
                if payload["checkpoint"] != false {
                    self.checkpoint();
                }
                const SETTINGS: &[&str] = &[
                    "enabled",
                    "auto",
                    "names",
                    "avatars",
                    "mode",
                    "max",
                    "showHangPoints",
                    "userSlots",
                    "minCoins",
                    "ttl",
                    "globalScale",
                    "maxGiftSize",
                    "heartMilestone",
                    "heartBurstDuration",
                    "heartEffects",
                    "heartEffectMode",
                    "dropScale",
                    "tier",
                    "decay",
                    "drop",
                    "fx100",
                    "fx1000",
                    "shapePool",
                    "swing",
                    "cord",
                    "swingSpeed",
                    "swingIntensity",
                    "lionRules",
                ];
                for (k, v) in fields {
                    if SETTINGS.contains(&k.as_str()) {
                        let value = match k.as_str() {
                            "heartEffects" => json!(live::normalize_heart_effects(v)),
                            "heartEffectMode" => json!(live::normalize_heart_effect_mode(v)),
                            _ => v.clone(),
                        };
                        self.project["live"][k] = value;
                    }
                }
                if fields.contains_key("lionRules") {
                    live::separate_project_rules(&mut self.project);
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(None))
            }
            "moveHangPoint" => {
                let idx = payload["index"].as_u64().ok_or("Thiếu chỉ số nốt bám.")? as usize;
                let u = payload["u"].as_f64().ok_or("Thiếu tọa độ u.")? as f32;
                let v = payload["v"].as_f64().ok_or("Thiếu tọa độ v.")? as f32;
                if payload["checkpoint"] == true {
                    self.checkpoint();
                }
                let image_w = project::number(&self.project["treeImage"], "width", 1.0).max(1.0);
                let image_h = project::number(&self.project["treeImage"], "height", 1.0).max(1.0);
                let aspect = (image_w / image_h).clamp(0.1, 10.0);
                let snapped = self
                    .artwork
                    .live_region(&mut self.project)
                    .and_then(|region| region.mask)
                    .and_then(|mask| mask.nearest_solid(pos2(u, v), aspect))
                    .unwrap_or_else(|| pos2(u.clamp(0.0, 0.9999), v.clamp(0.0, 0.9999)));
                if let Some(slot) = self
                    .project["hangPoints"]
                    .as_array_mut()
                    .and_then(|a| a.get_mut(idx))
                {
                    *slot = json!({"u": snapped.x, "v": snapped.y});
                }
                anchoring::sync(&mut self.project);
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "resetHangPoints" => {
                if let Some(region) = self.artwork.live_region(&mut self.project)
                    && let Some(mask) = region.mask.as_deref()
                {
                    self.checkpoint();
                    anchoring::sync_hang_points(&mut self.project, mask, true);
                    anchoring::sync(&mut self.project);
                    self.bump();
                    self.publish_obs();
                    return Ok(self.full_snapshot(Some(
                        "Đã rải lại các nốt bám trên vùng không trong suốt của ảnh.",
                    )));
                }
                Err("Cần hiển thị ảnh cây để rải nốt bám.".into())
            }
            "simulateGift" => {
                let qty = payload["qty"].as_u64().unwrap_or(1).clamp(1, 50);
                let Some(region) = self.sync_tree() else {
                    return Err(format!(
                        "Cần hiển thị {} để thử treo quà.",
                        self.artwork.season_spec().labels.tree_label
                    ));
                };
                let gid = self.artwork.catalog["gifts"][0]["id"].clone();
                let source = self.artwork.catalog["gifts"][0]["src"].clone();
                let time = live::now();
                let steps = if qty > 1 {
                    vec![(1, false), (qty, false), (qty, true)]
                } else {
                    vec![(1, true)]
                };
                for (count, end) in steps {
                    let event = tiktok::Event {
                        kind: "tiktok.gift".into(),
                        payload: json!({
                            "event": "tiktok.gift",
                            "data": {
                                "giftId": gid,
                                "giftName": "Quà thử LIVE",
                                "giftPictureUrl": source,
                                "userId": "festival-test-user",
                                "nickname": "Khách thử LIVE",
                                "giftType": 1,
                                "groupId": format!("test-{time}"),
                                "repeatCount": count,
                                "repeatEnd": end,
                                "diamondCount": 100,
                                "testImage": if source.is_null() { "heart_star.png" } else { "" }
                            }
                        }),
                    };
                    self.live_engine.process(
                        &mut self.project,
                        &event,
                        &self.artwork.catalog,
                        &region,
                        time,
                        true,
                    );
                }
                self.sync_tree();
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(None))
            }
            "triggerHeartEffect" => {
                if !live::trigger_heart_storm_with_entitlement(&mut self.project, live::now(), true) {
                    return Ok(self.status_snapshot(Some(
                        "Hãy chọn ít nhất 1 hiệu ứng mốc tim trước khi phát thử.",
                    )));
                }
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đang phát thử hiệu ứng mốc tim…")))
            }
            "simulateLikes" => {
                let count = payload["count"].as_u64().unwrap_or(1000).clamp(1, 100_000);
                let Some(region) = self.sync_tree() else {
                    return Err("Cần hiển thị cây để thử sự kiện tim.".into());
                };
                let event = tiktok::Event {
                    kind: "tiktok.like".into(),
                    payload: json!({"data": {"likeCount": count}}),
                };
                self.live_engine.process(
                    &mut self.project,
                    &event,
                    &self.artwork.catalog,
                    &region,
                    live::now(),
                    true,
                );
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(None))
            }
            "saveLionRules" => {
                let rules = payload["rules"]
                    .as_array()
                    .ok_or("Danh sách quy tắc tương tác 3D không hợp lệ.")?
                    .clone();
                live::ensure(&mut self.project);
                self.checkpoint();
                self.project["live"]["lionRules"] = json!(rules);
                live::separate_project_rules(&mut self.project);
                self.bump();
                self.flush_autosave();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã lưu quy tắc tương tác 3D.")))
            }
            "applyScenarioPack" => {
                let pack_id = payload["packId"].as_str().ok_or("Thiếu mã gói kịch bản.")?;
                let replace = payload["mode"].as_str().unwrap_or("replace") != "merge";
                let setup_stage = payload["setupStage"].as_bool().unwrap_or(false);
                self.checkpoint();
                let (title, scope, added) =
                    live::apply_scenario_pack(&mut self.project, pack_id, replace)?;
                if setup_stage {
                    if matches!(scope, "trees" | "combo") {
                        self.ensure_default_tree3d();
                    }
                    if matches!(scope, "lions" | "combo") && !self.artwork.items("actors3d").is_empty() {
                        let visible_lions = self
                            .objects()
                            .iter()
                            .filter(|o| o["type"] == "lion3d" && o["hidden"] != true)
                            .count();
                        let desired = if pack_id == "lion-squad" { 2 } else { 1 };
                        let presets = ["lan-do-son", "lan-hoang-kim"];
                        for slot in visible_lions..desired {
                            let _ = self.spawn_lion3d_internal(presets[slot % presets.len()], Some(slot as u64));
                        }
                    }
                }
                self.sync_tree();
                self.bump();
                self.flush_autosave();
                self.publish_obs();
                Ok(self.full_snapshot(Some(&format!(
                    "Đã áp dụng “{title}” ({added} luật sẵn sàng dùng ngay)."
                ))))
            }
            "resetWorkspace" => {
                let keep_live = payload["keepLiveSettings"].as_bool().unwrap_or(false);
                self.checkpoint();
                let sid = self.artwork.active_season.clone();
                let old_live = live::sanitized(&self.project)["live"].clone();
                let mut fresh = project::blank_for_season(&sid);
                live::ensure(&mut fresh);
                if keep_live && old_live.is_object() {
                    fresh["live"] = old_live;
                }
                self.project = fresh;
                self.live_engine.reset();
                self.sync_tree();
                self.bump();
                self.flush_autosave();
                self.publish_obs();
                Ok(self.full_snapshot(Some(if keep_live {
                    "Đã đặt lại sân khấu về mặc định (giữ nguyên cấu hình LIVE)."
                } else {
                    "Đã đặt lại toàn bộ sân khấu và cài đặt về mặc định."
                })))
            }
            "applyTetLionRulePresets" => {
                live::ensure(&mut self.project);
                let tree = payload["target"] == "trees";
                let event = payload["event"].as_str().unwrap_or("gift_coins");
                let mut presets = live::default_tet_lion_rules();
                live::separate_rules(&mut presets);
                let mut rules = self.project["live"]["lionRules"].as_array().cloned().unwrap_or_default();
                let before = rules.len();
                for mut preset in presets {
                    if (preset["action"]["lionEnabled"] == false) != tree
                        || preset["trigger"]["type"] != event
                        || rules.iter().any(|r| r["id"] == preset["id"])
                    {
                        continue;
                    }
                    if let Some(name) = preset["name"].as_str().and_then(|s| s.split('→').next()) {
                        preset["name"] = json!(name.trim());
                    }
                    rules.push(preset);
                }
                if rules.len() == before {
                    return Ok(self.status_snapshot(Some("Các luật mẫu đã có trong nhóm này.")));
                }
                self.checkpoint();
                self.project["live"]["lionRules"] = json!(rules);
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã thêm luật mẫu vào nhóm đang chọn.")))
            }
            "testLionRule" => {
                let rule_id = payload["ruleId"].as_str().ok_or("Thiếu mã quy tắc cần thử.")?;
                if self.live_engine.test_lion_rule(&mut self.project, rule_id, live::now()) {
                    self.bump();
                    self.publish_obs();
                    Ok(self.full_snapshot(Some("Đang chạy thử hiệu ứng tương tác 3D trên sân khấu & OBS…")))
                } else {
                    Err(if payload["target"] == "trees" {
                        "Hãy chọn ít nhất một hiệu ứng cho cây."
                    } else {
                        "Hãy thêm hoặc bật hiển thị Lân đã chọn để thử bài múa."
                    }.into())
                }
            }
            "clearLionQueue" => {
                match payload["target"].as_str() {
                    Some("trees") => {
                        let live = &mut self.project["live"];
                        if live["scene3dRuntime"]["starUntil"].is_number()
                            && live["scene3dRuntime"]["starUntil"] == live["giftBurstUntil"]
                        {
                            live["giftBurstUntil"] = json!(0);
                        }
                        live["scene3dRuntime"] = json!({});
                    }
                    Some("lions") => self.project["live"]["lionRuntime"] = json!({}),
                    _ => live::clear_lion_runtime(&mut self.project),
                }
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã dừng hiệu ứng đang chạy.")))
            }
            "clearLive" => {
                let test_only = payload["testOnly"].as_bool().unwrap_or(false);
                self.live_engine.clear(&mut self.project, test_only);
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some(if test_only {
                    "Đã xóa quà và số liệu thử."
                } else {
                    "Đã dọn toàn bộ quà LIVE."
                })))
            }
            "obsRefresh" => {
                self.obs.refresh();
                Ok(self.status_snapshot(Some("Đang tải lại danh sách Scene OBS…")))
            }
            "obsSelect" => {
                let name = payload["name"].as_str().ok_or("Thiếu tên Scene.")?.to_owned();
                let uuid = payload["uuid"].as_str().unwrap_or("").to_owned();
                let collection = payload["collection"].as_str().unwrap_or("").to_owned();
                self.obs.select(obs::Scene { name: name.clone(), uuid, collection })?;
                Ok(self.status_snapshot(Some(&format!("Đã lưu Scene OBS: {name}"))))
            }
            "obsPublishSource" => {
                self.obs.publish_source();
                Ok(self.status_snapshot(Some("Đang đưa Source vào OBS…")))
            }
            _ => Err(format!("Lệnh không hợp lệ: {cmd}")),
        }
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.flush_autosave();
    }
}
