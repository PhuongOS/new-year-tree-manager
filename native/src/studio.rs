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
    pub live_engine: live::Engine,
    pub output: Option<output::Output>,
    pub artwork: Artwork,
    pub vault: Arc<RwLock<AssetVault>>,
    pub ready_gate: Arc<AtomicBool>,
    pub project: Value,
    undo: Vec<Value>,
    redo: Vec<Value>,
    live_preferences: String,
    live_saved_at: Instant,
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

        Self {
            obs,
            tiktok,
            remote,
            updater,
            live_engine: live::Engine::default(),
            output,
            artwork,
            vault,
            ready_gate,
            project: initial_project,
            undo: Vec::new(),
            redo: Vec::new(),
            live_preferences: String::new(),
            live_saved_at: Instant::now(),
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

    fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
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
            "activeSeason": self.artwork.active_season,
            "season": self.active_season_json(),
            "vaultSync": self.remote.snapshot_json(),
            "update": self.updater.snapshot_json(),
            "catalog": self.artwork.catalog,
            "catalogStatus": self.catalog_status,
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
            "activeSeason": self.artwork.active_season,
            "season": self.active_season_json(),
            "vaultSync": self.remote.snapshot_json(),
            "update": self.updater.snapshot_json(),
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
                    let was_ready = self.is_ready();
                    let loaded = self
                        .vault
                        .write()
                        .map_err(|_| "Lỗi khóa AssetVault.".to_owned())
                        .and_then(|mut v| v.load_active(shared_path, &season_id, season_path));
                    match loaded {
                        Ok(()) => {
                            if let Err(err) = self.artwork.reload_from_vault() {
                                eprintln!("Lỗi nạp Artwork từ Vault: {err}");
                                self.ready_gate.store(false, Ordering::Relaxed);
                            } else {
                                self.ready_gate.store(true, Ordering::Relaxed);
                                if !was_ready || prev_season != season_id {
                                    let _ = live::save_preferences(&self.project);
                                    let mut fresh = project::blank_for_season(&season_id);
                                    live::restore_preferences(&mut fresh);
                                    self.project = fresh;
                                    self.undo.clear();
                                    self.redo.clear();
                                    self.live_engine.reset();
                                    self.live_preferences.clear();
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
                                project_dirty = true;
                                catalog_updated = true;
                                if was_ready && prev_season != season_id {
                                    notice = Some(format!(
                                        "Cấu hình máy chủ đã chuyển sang chủ đề {}.",
                                        self.artwork.season_spec().labels.display_name
                                    ));
                                }
                            }
                        }
                        Err(err) => {
                            eprintln!("Lỗi mở gói .fgspack: {err}");
                            self.ready_gate.store(false, Ordering::Relaxed);
                            notice = Some(err);
                        }
                    }
                }
                SyncEvent::Blocked { message, .. } => {
                    self.ready_gate.store(false, Ordering::Relaxed);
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
                self.catalog_status = format!("{total_gifts} quà · Đồng bộ từ TikTok LIVE");
                if added > 0 {
                    catalog_updated = true;
                }
            }

            let events = self.tiktok.pump();
            if !events.is_empty()
                && let Some(region) = self.sync_tree()
            {
                for event in events {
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

            let preferences = live::sanitized(&self.project)["live"].to_string();
            if preferences != self.live_preferences && self.live_saved_at.elapsed().as_secs() >= 1 {
                if live::save_preferences(&self.project).is_ok() {
                    self.live_preferences = preferences;
                }
                self.live_saved_at = Instant::now();
            }
        }

        self.publish_obs();

        let sig = format!(
            "{}:{}:{}:{}:{}:{}",
            ready,
            self.remote.snapshot_json(),
            self.updater.snapshot_json(),
            self.obs_json(),
            self.tiktok_json(),
            self.media_reply.is_some()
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
            "vaultRefresh" => {
                self.remote.refresh();
                return Ok(self.status_snapshot(Some("Đang kiểm tra lại cấu hình mùa từ GitHub…")));
            }
            "updateCheck" => {
                self.updater.check_now();
                return Ok(self.status_snapshot(Some("Đang kiểm tra phiên bản mới từ GitHub…")));
            }
            "updateInstall" => {
                self.updater.install_update();
                return Ok(self.status_snapshot(Some("Đang tải và xác thực bản cập nhật…")));
            }
            _ => {}
        }

        if !self.is_ready() {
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
                if !self.project["tree3dOptions"].is_object() {
                    self.project["tree3dOptions"] = json!({"spinSpeed": 1.0, "wind": 1.0, "decorations": true});
                }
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
                    self.project["tree3dOptions"] = json!({"spinSpeed": 1.0, "wind": 1.0, "decorations": true});
                }
                for (k, v) in fields {
                    if matches!(k.as_str(), "spinSpeed" | "wind" | "decorations" | "paused") {
                        self.project["tree3dOptions"][k] = v.clone();
                    }
                }
                self.bump();
                self.publish_obs();
                Ok(self.geometry_sync())
            }
            "resetHangPoints3d" => {
                self.checkpoint();
                self.project["hangPoints3d"] = json!({});
                self.bump();
                self.publish_obs();
                Ok(self.full_snapshot(Some("Đã đặt lại các điểm bám trên cây 3D.")))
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
                    "light",
                    "sat",
                    "hue",
                    "contrast",
                    "glow",
                    "shape",
                    "sticker",
                    "banner",
                ];
                for (k, v) in fields {
                    if ALLOWED.contains(&k.as_str()) {
                        self.project["objects"][index][k] = v.clone();
                    }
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
        if self.is_ready() {
            let _ = live::save_preferences(&self.project);
        }
    }
}
