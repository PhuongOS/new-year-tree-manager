#[path = "obs_source.rs"]
mod source;
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{net::{TcpStream, SocketAddr}, path::{Path, PathBuf}, sync::{Arc, Mutex, mpsc::{self, Sender}, atomic::{AtomicBool, Ordering}}, time::Duration};
use tungstenite::{Message, WebSocket};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    pub name: String,
    pub uuid: String,
    pub collection: String,
}
impl Scene {
    fn matches(&self, other: &Self) -> bool {
        self.collection == other.collection &&
            if !self.uuid.is_empty() && !other.uuid.is_empty() { self.uuid == other.uuid }
            else { self.name == other.name }
    }
}
#[derive(Clone, Default)]
pub struct Snapshot {
    pub connected: bool,
    pub message: String,
    pub scenes: Vec<Scene>,
    pub selected: Option<Scene>,
    pub program: String,
    pub collection: String,
    pub source_status: String,
    pub source_ready: bool,
    pub output_url: Option<String>,
}
impl Snapshot {
    pub fn selected_available(&self) -> bool {
        self.connected && self.selected.as_ref().is_some_and(|selected| self.scenes.iter().any(|scene| scene.matches(selected)))
    }
}
enum Command { Refresh, PublishSource }
pub struct Connection {
    state: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    commands: Sender<Command>,
    settings: PathBuf,
}
pub type Wake = Arc<dyn Fn() + Send + Sync>;
impl Connection {
    pub fn auto(wake: Wake, url: Option<String>, gate: Arc<AtomicBool>) -> Self {
        let settings = std::env::var_os("APPDATA").map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir).join("FestivalGiftStudio/obs.json");
        Self::start_with_output(wake, settings, None, url, gate)
    }
    #[cfg(test)]
    fn start(wake: Wake, settings: PathBuf, address: Option<SocketAddr>) -> Self {
        Self::start_with_output(wake, settings, address, None, Arc::new(AtomicBool::new(true)))
    }
    fn start_with_output(wake: Wake, settings: PathBuf, address: Option<SocketAddr>, url: Option<String>, gate: Arc<AtomicBool>) -> Self {
        let state = Arc::new(Mutex::new(Snapshot {
            output_url: url.clone(), source_status: if url.is_some() { "Chọn Scene để đưa trang trí vào OBS.".into() } else { "Không khởi động được máy chủ hình OBS.".into() },
            selected: load_selection(&settings), message: "OBS · đang tìm…".into(), ..Default::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (commands, receiver) = mpsc::channel();
        let connection = Self { state: state.clone(), stop: stop.clone(), commands, settings: settings.clone() };
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let result = match address { Some(address) => connect_to(address, &Value::Null), None => connect() };
                match result {
                    Ok(mut socket) => {
                        let mut force_source = false;
                        loop {
                            if stop.load(Ordering::Relaxed) { break; }
                            let update = fetch_scenes(&mut socket);
                            match update {
                                Ok((collection, program, scenes)) => {
                                    let mut current = state.lock().unwrap();
                                    current.connected = true;
                                    current.message = format!("OBS · đã kết nối · {} Scene", scenes.len());
                                    current.collection = collection;
                                    current.program = program;
                                    current.scenes = scenes;
                                    // UUID retains the destination when a Scene is renamed in OBS.
                                    let renamed = current.selected.as_ref().and_then(|selected|
                                        current.scenes.iter().find(|scene| scene.matches(selected))).cloned();
                                    if let Some(renamed) = renamed {
                                        if current.selected.as_ref() != Some(&renamed) {
                                            // Save before changing memory so failures are visible and retryable.
                                            if let Err(error) = save_selection(&settings, &renamed) {
                                                current.message = format!("OBS · đã kết nối; không lưu được Scene: {error}");
                                            } else { current.selected = Some(renamed); }
                                        }
                                    }
                                    drop(current);
                                    wake();
                                }
                                Err(error) => { disconnected(&state, &wake, error); break; }
                            }
                            let snapshot = state.lock().unwrap().clone();
                            if snapshot.selected_available() && gate.load(Ordering::Relaxed) {
                                if let (Some(scene), Some(url)) = (&snapshot.selected, &url) {
                                    let result = source::ensure(&mut socket, scene, url, force_source);
                                    force_source = result.is_err();
                                    let mut current = state.lock().unwrap();
                                    if current.selected == snapshot.selected {
                                        match result {
                                            Ok(report) => { current.source_ready = report.visible; current.source_status = report.message; }
                                            Err(error) => { current.source_ready = false; current.source_status = error; }
                                        }
                                    }
                                    drop(current);
                                    wake();
                                }
                            } else {
                                let mut current = state.lock().unwrap();
                                current.source_ready = false;
                                if current.selected.is_some() { current.source_status = "Đang chờ Scene đã lưu trong OBS.".into(); }
                            }
                            match receiver.recv_timeout(Duration::from_secs(2)) {
                                Ok(Command::PublishSource) => force_source = true,
                                _ => {}
                            }
                        }
                        let _ = socket.close(None);
                    }
                    Err(error) => disconnected(&state, &wake, error),
                }
                if !stop.load(Ordering::Relaxed) { let _ = receiver.recv_timeout(Duration::from_secs(2)); }
            }
        });
        connection
    }
    pub fn snapshot(&self) -> Snapshot { self.state.lock().unwrap().clone() }
    pub fn refresh(&self) { let _ = self.commands.send(Command::Refresh); }
    pub fn publish_source(&self) { let _ = self.commands.send(Command::PublishSource); }
    pub fn select(&self, scene: Scene) -> Result<(), String> {
        let mut current = self.state.lock().unwrap();
        if !current.connected || !current.scenes.iter().any(|item| item.matches(&scene)) {
            return Err("Scene không còn khả dụng. Hãy tải lại danh sách OBS.".into());
        }
        save_selection(&self.settings, &scene).map_err(|error| format!("Không lưu được Scene OBS: {error}"))?;
        current.selected = Some(scene);
        current.source_ready = false;
        current.source_status = "Đang đưa Source vào Scene đã chọn…".into();
        drop(current);
        self.publish_source();
        Ok(())
    }
}
impl Drop for Connection {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); self.refresh(); }
}
fn disconnected(state: &Mutex<Snapshot>, wake: &Wake, message: String) {
    let mut current = state.lock().unwrap();
    let changed = current.connected || current.message != message;
    current.connected = false;
    current.source_ready = false;
    current.source_status = "Chờ OBS kết nối lại để khôi phục Source.".into();
    current.scenes.clear();
    current.program.clear();
    current.message = message;
    drop(current);
    if changed { wake(); }
}
fn load_selection(path: &Path) -> Option<Scene> {
    let data: Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(Scene {
        name: data["sceneName"].as_str()?.to_owned(),
        uuid: data["sceneUuid"].as_str().unwrap_or("").to_owned(),
        collection: data["collection"].as_str().unwrap_or("").to_owned(),
    })
}
fn save_selection(path: &Path, scene: &Scene) -> std::io::Result<()> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let data = serde_json::to_vec_pretty(&json!({"schemaVersion":1,
        "sceneName":scene.name,"sceneUuid":scene.uuid,"collection":scene.collection}))?;
    let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temporary, data)?;
    // Atomic replace on Windows, including when the destination already exists.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let source: Vec<u16> = temporary.as_os_str().encode_wide().chain(Some(0)).collect();
        let target: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileExW(source.as_ptr(), target.as_ptr(),
            windows_sys::Win32::Storage::FileSystem::MOVEFILE_REPLACE_EXISTING | windows_sys::Win32::Storage::FileSystem::MOVEFILE_WRITE_THROUGH) };
        if ok == 0 { return Err(std::io::Error::last_os_error()); }
        Ok(())
    }
    #[cfg(not(windows))]
    std::fs::rename(temporary, path)
}
fn fetch_scenes(socket: &mut WebSocket<TcpStream>) -> Result<(String, String, Vec<Scene>), String> {
    let collections = request(socket, "GetSceneCollectionList")?;
    let collection = collections["currentSceneCollectionName"].as_str().ok_or("OBS · thiếu tên bộ Scene")?.to_owned();
    let data = request(socket, "GetSceneList")?;
    let items = data["scenes"].as_array().ok_or("OBS · danh sách Scene không hợp lệ")?;
    let scenes = items.iter().map(|item| {
        Ok(Scene { name: item["sceneName"].as_str().ok_or("OBS · thiếu tên Scene")?.to_owned(),
            uuid: item["sceneUuid"].as_str().unwrap_or("").to_owned(), collection: collection.clone() })
    }).collect::<Result<Vec<_>, String>>()?;
    Ok((collection, data["currentProgramSceneName"].as_str().unwrap_or("").into(), scenes))
}
fn connect() -> Result<WebSocket<TcpStream>, String> {
    let path = std::env::var_os("APPDATA").map(std::path::PathBuf::from)
        .map(|dir| dir.join("obs-studio/plugin_config/obs-websocket/config.json"));
    let config: Value = path.and_then(|path| std::fs::read(path).ok())
        .and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or(Value::Null);
    let port = config["server_port"].as_u64().filter(|port| *port > 0 && *port <= 65535).unwrap_or(4455) as u16;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    connect_to(address, &config)
}
fn connect_to(address: SocketAddr, config: &Value) -> Result<WebSocket<TcpStream>, String> {
    let port = address.port();
    let stream = TcpStream::connect_timeout(&address, Duration::from_millis(500))
        .map_err(|_| "OBS · chờ mở OBS và bật điều khiển từ xa".to_string())?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).map_err(|_| "OBS · lỗi socket")?;
    stream.set_write_timeout(Some(Duration::from_secs(2))).map_err(|_| "OBS · lỗi socket")?;
    let (mut socket, _) = tungstenite::client(format!("ws://127.0.0.1:{port}"), stream)
        .map_err(|_| "OBS · chưa thể kết nối")?;
    let hello = read(&mut socket)?;
    if hello["op"] != 0 { return Err("OBS · cần OBS WebSocket v5".into()); }
    let mut identify = json!({"rpcVersion":1,"eventSubscriptions":0});
    if let Some(auth) = hello["d"]["authentication"].as_object() {
        let password = config["server_password"].as_str().ok_or("OBS · cần mật khẩu WebSocket")?;
        let salt = auth.get("salt").and_then(Value::as_str).ok_or("OBS · thiếu salt")?;
        let challenge = auth.get("challenge").and_then(Value::as_str).ok_or("OBS · thiếu challenge")?;
        identify["authentication"] = json!(authentication(password, salt, challenge));
    }
    socket.send(Message::Text(json!({"op":1,"d":identify}).to_string().into())).map_err(|_| "OBS · lỗi Identify")?;
    if read(&mut socket)?["op"] != 2 { return Err("OBS · xác thực thất bại".into()); }
    Ok(socket)
}
fn authentication(password: &str, salt: &str, challenge: &str) -> String {
    let secret = STANDARD.encode(Sha256::digest(format!("{password}{salt}").as_bytes()));
    STANDARD.encode(Sha256::digest(format!("{secret}{challenge}").as_bytes()))
}
fn read(socket: &mut WebSocket<TcpStream>) -> Result<Value, String> {
    for _ in 0..16 {
        let message = socket.read().map_err(|_| "OBS · mất kết nối / sai mật khẩu")?;
        if let Message::Text(text) = message {
            return serde_json::from_str(&text).map_err(|_| "OBS · dữ liệu không hợp lệ".into());
        }
    }
    Err("OBS · không nhận được phản hồi".into())
}
fn request(socket: &mut WebSocket<TcpStream>, kind: &str) -> Result<Value, String> {
    request_data(socket, kind, json!({}))
}
fn request_data(socket: &mut WebSocket<TcpStream>, kind: &str, data: Value) -> Result<Value, String> {
    socket.send(Message::Text(json!({"op":6,"d":{"requestType":kind,"requestId":kind,"requestData":data}})
        .to_string().into())).map_err(|_| "OBS · mất kết nối")?;
    for _ in 0..32 {
        let reply = read(socket)?;
        if reply["op"] == 7 && reply["d"]["requestId"] == kind {
            return if reply["d"]["requestStatus"]["result"] == true {
                Ok(reply["d"]["responseData"].clone())
            } else { Err(format!("OBS · {}", reply["d"]["requestStatus"]["comment"].as_str().unwrap_or("từ chối yêu cầu"))) };
        }
    }
    Err("OBS · thiếu phản hồi".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    fn reply(socket: &mut WebSocket<TcpStream>, kind: &str, data: Value) {
        let call = read(socket).unwrap();
        assert_eq!(call["d"]["requestType"], kind);
        socket.send(Message::Text(json!({"op":7,"d":{"requestId":kind,
            "requestStatus":{"result":true},"responseData":data}}).to_string().into())).unwrap();
    }
    fn hello(stream: TcpStream, password: Option<&str>) -> WebSocket<TcpStream> {
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        let mut data = json!({"rpcVersion":1});
        if password.is_some() { data["authentication"] = json!({"salt":"salt","challenge":"challenge"}); }
        socket.send(Message::Text(json!({"op":0,"d":data}).to_string().into())).unwrap();
        let identify = read(&mut socket).unwrap();
        assert_eq!(identify["op"], 1);
        if let Some(password) = password {
            assert_eq!(identify["d"]["authentication"], authentication(password, "salt", "challenge"));
        }
        socket.send(Message::Text(json!({"op":2,"d":{"negotiatedRpcVersion":1}}).to_string().into())).unwrap();
        socket
    }
    fn scenes(socket: &mut WebSocket<TcpStream>, name: &str) {
        reply(socket, "GetSceneCollectionList", json!({"currentSceneCollectionName":"Noel"}));
        reply(socket, "GetSceneList", json!({"currentProgramSceneName":"Camera", "scenes":[
            {"sceneName":"Camera", "sceneUuid":"camera"},
            {"sceneName":name,"sceneUuid":"decor"},
            {"sceneName":"Karaoke","sceneUuid":"karaoke"}]}));
    }
    #[test]
    fn authenticates_and_reads_every_scene() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut socket = hello(listener.accept().unwrap().0, Some("secret"));
            scenes(&mut socket, "Trang trí");
        });
        let mut socket = connect_to(address, &json!({"server_password":"secret"})).unwrap();
        let (collection, program, scenes) = fetch_scenes(&mut socket).unwrap();
        assert_eq!(collection, "Noel"); assert_eq!(program, "Camera");
        assert_eq!(scenes.len(), 3); assert_eq!(scenes[1].name, "Trang trí");
        server.join().unwrap();
    }
    #[test]
    fn selection_survives_restart_and_atomic_replacement() {
        let path = std::env::temp_dir().join(format!("festival-obs-save-{}.json", std::process::id()));
        let mut selected = Scene { name:"Trang trí".into(), uuid:"decor".into(), collection:"Noel".into() };
        save_selection(&path, &selected).unwrap();
        assert_eq!(load_selection(&path), Some(selected.clone()));
        selected.name = "Trang trí mới".into();
        save_selection(&path, &selected).unwrap();
        assert_eq!(load_selection(&path), Some(selected.clone()));
        let offline = Snapshot {selected:load_selection(&path), ..Default::default()};
        assert!(!offline.selected_available());
        assert_eq!(offline.selected, Some(selected.clone()));
        let wrong_collection = Snapshot {connected:true, selected:Some(selected.clone()),
            scenes:vec![Scene { collection:"Other".into(), ..selected }], ..Default::default()};
        assert!(!wrong_collection.selected_available());
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn reconnects_and_restores_renamed_scene_by_uuid() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let path = std::env::temp_dir().join(format!("festival-obs-reconnect-{}.json", std::process::id()));
        save_selection(&path, &Scene{name:"Old name".into(),uuid:"decor".into(),collection:"Noel".into()}).unwrap();
        let server = std::thread::spawn(move || {
            // First connection drops after initial Scene list; the second renames the saved Scene.
            for name in ["Old name", "New name"] {
                let mut socket = hello(listener.accept().unwrap().0, None);
                scenes(&mut socket, name);
                if name == "Old name" { drop(socket); }
                else { std::thread::sleep(Duration::from_millis(400)); }
            }
        });
        let connection = Connection::start(Arc::new(|| {}), path.clone(), Some(address));
        let deadline = std::time::Instant::now() + Duration::from_secs(12);
        let mut restored = false;
        while std::time::Instant::now() < deadline {
            let state = connection.snapshot();
            if state.selected.as_ref().is_some_and(|s| s.name == "New name") && state.selected_available() {
                restored = true; break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(connection);
        server.join().unwrap();
        assert!(restored, "worker did not reconnect and restore destination");
        assert_eq!(load_selection(&path).unwrap().name, "New name");
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    #[ignore = "requires OBS WebSocket enabled on the local workstation"]
    fn reads_local_obs_scenes() {
        let mut socket = connect().unwrap();
        let (collection, program, scenes) = fetch_scenes(&mut socket).unwrap();
        println!("Collection: {collection}; Program: {program}; Scenes: {}", scenes.len());
        for scene in scenes { println!("Scene: {}", scene.name); }
        let _ = socket.close(None);
    }
    #[test]
    #[ignore = "requires the running Festival dev app and local OBS"]
    fn captures_running_festival_source_and_checks_live_state(){
        let mut socket=connect().unwrap();
        let settings=request_data(&mut socket,"GetInputSettings",json!({"inputName":source::INPUT_NAME})).unwrap();
        let url=settings["inputSettings"]["url"].as_str().expect("Festival browser source URL");
        let state_url=format!("{}state",url.split("index.html").next().unwrap());
        let client=reqwest::blocking::Client::builder().timeout(Duration::from_secs(3)).build().unwrap();
        let state:Value=serde_json::from_str(&client.get(state_url).send().unwrap().text().unwrap()).unwrap();
        assert!(state["live"].is_object(),"OBS is still pointing at an older app instance");
        if let Some(tree)=crate::anchoring::tree(&state){
            let mut attached=0;
            for object in state["objects"].as_array().into_iter().flatten().filter(|o|o["treeAttached"]==true){
                if state["live"]["drop"]==true&&object["liveDropAt"].as_u64().is_some_and(|at|at>0&&crate::live::now()>=at){continue}
                let anchor=&object["treeAnchor"];let point=crate::anchoring::to_world(tree,crate::geom::pos2(crate::project::number(anchor,"u",0.5),crate::project::number(anchor,"v",0.5)));
                assert!((point.x-crate::project::number(object,"x",0.)).abs()<0.02);
                assert!((point.y-crate::project::number(object,"y",0.)).abs()<0.02);
                let size=(crate::project::number(anchor,"sizeRatio",0.1)*tree.size.y).clamp(12.,1200.);
                assert!((size-crate::project::number(object,"size",0.)).abs()<0.02);
                let rotation=crate::project::number(anchor,"rotation",0.)+tree.rotation.to_degrees();
                assert!((rotation-crate::project::number(object,"rot",0.)).abs()<0.02);attached+=1;
            }
            if std::env::var_os("FESTIVAL_EXPECT_ATTACHED").is_some(){assert!(attached>0,"No attached gift in OBS state");}
            println!("OBS atomic frame: {attached} attached gifts match Rust tree position, scale and rotation");
        }else{assert!(std::env::var_os("FESTIVAL_EXPECT_ATTACHED").is_none(),"Missing tree geometry in OBS state");}
        if let Some(path)=std::env::var_os("FESTIVAL_OBS_PREVIOUS_STATE"){
            let previous:Value=serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();let mut checked=0;
            for object in state["objects"].as_array().into_iter().flatten().filter(|o|o["treeAttached"]==true){
                if let Some(old)=previous["objects"].as_array().into_iter().flatten().find(|old|old["id"]==object["id"]){
                    for key in ["u","v","sizeRatio"]{
                        assert!((crate::project::number(&old["treeAnchor"],key,0.)-crate::project::number(&object["treeAnchor"],key,0.)).abs()<0.001,"GUI tree edit changed local gift anchor {key}");
                    }
                    assert!(old["x"]!=object["x"]||old["y"]!=object["y"],"Gift did not follow the GUI tree edit");checked+=1;
                }
            }
            assert!(checked>0,"No matching LIVE gifts across GUI tree edits");
            println!("GUI transform regression: {checked} LIVE gifts moved with the tree and kept their local anchors");
        }
        if let Some(path)=std::env::var_os("FESTIVAL_OBS_STATE_CAPTURE"){std::fs::write(path,serde_json::to_vec_pretty(&state).unwrap()).unwrap();}
        println!("OBS source LIVE state: testCount={}, testHearts={}, realCount={}, objects={}",state["live"]["testCount"],state["live"]["heartTestTotal"],state["live"]["realCount"],state["objects"].as_array().unwrap().len());
        let response=request_data(&mut socket,"GetSourceScreenshot",json!({"sourceName":source::INPUT_NAME,"imageFormat":"png","imageWidth":720,"imageHeight":1280})).unwrap();
        let data=response["imageData"].as_str().unwrap().split_once(',').unwrap().1;
        let bytes=STANDARD.decode(data).unwrap();let image=image::load_from_memory(&bytes).unwrap().into_rgba8();
        assert_eq!((image.width(),image.height()),(720,1280));
        assert!(image.pixels().any(|p|p[3]>0),"OBS source is blank");
        assert!(image.pixels().any(|p|p[3]==0),"OBS source lost transparency");
        if let Some(path)=std::env::var_os("FESTIVAL_OBS_CAPTURE"){std::fs::write(path,bytes).unwrap();}
        let _=socket.close(None);
    }
}
