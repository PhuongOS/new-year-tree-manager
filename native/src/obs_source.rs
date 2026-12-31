//! Manage only the named Festival output; never replace unrelated OBS inputs.
use super::{Scene, request_data};
use serde_json::{Value, json};
use std::net::TcpStream;
use tungstenite::WebSocket;

pub const INPUT_NAME: &str = "Festival Gift Studio - Noel (Native)";
pub struct Report { pub visible: bool, pub message: String }
fn owned_url(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| url.scheme() == "http" && url.host_str() == Some("127.0.0.1")
        && url.path() == "/festival-overlay/index.html")
}
fn settings(url: &str) -> Value {
    json!({"url":url,"width":720,"height":1280,"fps":30,"fps_custom":true,
        "is_local_file":false,"shutdown":false,"restart_when_active":false,
        "css":"body { margin: 0; background-color: rgba(0,0,0,0); overflow: hidden; }"})
}
pub fn ensure(socket: &mut WebSocket<TcpStream>, scene: &Scene, url: &str, force: bool) -> Result<Report, String> {
    let inputs = request_data(socket, "GetInputList", json!({}))?;
    let inputs = inputs["inputs"].as_array().ok_or("OBS · danh sách Source không hợp lệ")?;
    let existing = inputs.iter().find(|input| input["inputName"] == INPUT_NAME);
    let mut created = false;
    let mut visible = true;
    let item_id;
    if let Some(input) = existing {
        if input["inputKind"] != "browser_source" {
            return Err(format!("Source '{INPUT_NAME}' đã được dùng cho loại khác. Hãy đổi tên Source đó trong OBS."));
        }
        let current = request_data(socket, "GetInputSettings", json!({"inputName":INPUT_NAME}))?;
        let old_url = current["inputSettings"]["url"].as_str().unwrap_or("");
        if !owned_url(old_url) {
            return Err(format!("Source '{INPUT_NAME}' không phải đầu ra do app quản lý. Hãy đổi tên Source đó trong OBS."));
        }
        if old_url != url || current["inputSettings"]["width"] != 720 || current["inputSettings"]["height"] != 1280 {
            request_data(socket, "SetInputSettings", json!({"inputName":INPUT_NAME,"inputSettings":settings(url),"overlay":true}))?;
        }
        let items = request_data(socket, "GetSceneItemList", json!({"sceneName":scene.name}))?;
        let items = items["sceneItems"].as_array().ok_or("OBS · danh sách lớp trong Scene không hợp lệ")?;
        if let Some(item) = items.iter().find(|item| item["sourceName"] == INPUT_NAME) {
            item_id = item["sceneItemId"].as_i64().ok_or("OBS · thiếu ID lớp Source")?;
            visible = item["sceneItemEnabled"].as_bool().unwrap_or(true);
            if force {
                request_data(socket, "SetSceneItemEnabled", json!({"sceneName":scene.name,"sceneItemId":item_id,"sceneItemEnabled":true}))?;
                let top = items.iter().filter_map(|item| item["sceneItemIndex"].as_i64()).max().unwrap_or(0);
                request_data(socket, "SetSceneItemIndex", json!({"sceneName":scene.name,"sceneItemId":item_id,"sceneItemIndex":top}))?;
                visible = true;
            }
        } else {
            let item = request_data(socket, "CreateSceneItem", json!({"sceneName":scene.name,"sourceName":INPUT_NAME,"sceneItemEnabled":true}))?;
            item_id = item["sceneItemId"].as_i64().ok_or("OBS · thiếu ID lớp mới")?;
            created = true;
        }
    } else {
        let created_input = request_data(socket, "CreateInput", json!({"sceneName":scene.name,
            "inputName":INPUT_NAME,"inputKind":"browser_source","inputSettings":settings(url),"sceneItemEnabled":true}))?;
        item_id = created_input["sceneItemId"].as_i64().ok_or("OBS · chưa tạo được lớp Source")?;
        created = true;
    }
    if created || force {
        let video = request_data(socket, "GetVideoSettings", json!({}))?;
        let width = video["baseWidth"].as_f64().filter(|value| *value > 0.0).ok_or("OBS · thiếu chiều rộng canvas")?;
        let height = video["baseHeight"].as_f64().filter(|value| *value > 0.0).ok_or("OBS · thiếu chiều cao canvas")?;
        let scale = (width / 720.0).min(height / 1280.0);
        request_data(socket, "SetSceneItemTransform", json!({"sceneName":scene.name,"sceneItemId":item_id,
            "sceneItemTransform":{"positionX":(width - 720.0 * scale)/2.0,"positionY":(height - 1280.0 * scale)/2.0,
                "rotation":0.0,"scaleX":scale,"scaleY":scale,"alignment":5,"boundsType":"OBS_BOUNDS_NONE",
                "cropLeft":0,"cropRight":0,"cropTop":0,"cropBottom":0}}))?;
    }
    Ok(Report {visible,message: if visible {
        format!("Đã đưa '{INPUT_NAME}' vào Scene '{}'.", scene.name)
    } else { "Source đang bị ẩn trong OBS. Bấm Đưa Source vào OBS để hiện và đặt lại khung.".into() }})
}

#[cfg(test)]
mod tests {
    use super::*;
    use tungstenite::Message;
    fn mock(steps: Vec<(&'static str, Value)>, check: impl Fn(&str, &Value) + Send + 'static)
        -> (WebSocket<TcpStream>, std::thread::JoinHandle<()>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let stream = listener.accept().unwrap().0;
            stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            for (kind, data) in steps {
                let call = super::super::read(&mut socket).unwrap();
                assert_eq!(call["d"]["requestType"], kind);
                check(kind, &call["d"]["requestData"]);
                socket.send(Message::Text(json!({"op":7,"d":{"requestId":kind,
                    "requestStatus":{"result":true},"responseData":data}}).to_string().into())).unwrap();
            }
        });
        let stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(std::time::Duration::from_secs(3))).unwrap();
        let socket = tungstenite::client(format!("ws://{address}"),stream).unwrap().0;
        (socket, server)
    }
    fn scene() -> Scene { Scene {name:"Scene 2".into(),uuid:"scene-id".into(),collection:"Noel".into()} }
    const URL: &str = "http://127.0.0.1:17844/festival-overlay/index.html";
    #[test]
    fn creates_browser_source_in_selected_scene_with_portrait_fit() {
        let (mut socket, server) = mock(vec![
            ("GetInputList",json!({"inputs":[]})), ("CreateInput",json!({"sceneItemId":12})),
            ("GetVideoSettings",json!({"baseWidth":1920,"baseHeight":1080})), ("SetSceneItemTransform",json!({}))
        ], |kind, data| {
            if kind == "CreateInput" {
                assert_eq!(data["sceneName"],"Scene 2");assert_eq!(data["inputKind"],"browser_source");
                assert_eq!(data["inputSettings"]["url"],URL);assert_eq!(data["inputSettings"]["width"],720);
                assert_eq!(data["sceneItemEnabled"],true);
            }
            if kind == "SetSceneItemTransform" { assert_eq!(data["sceneItemTransform"]["scaleX"],0.84375); }
        });
        assert!(ensure(&mut socket,&scene(),URL,false).unwrap().visible);
        server.join().unwrap();
    }
    #[test]
    fn reuses_source_after_restart_without_duplicate_or_moving_existing_item() {
        let (mut socket, server) = mock(vec![
            ("GetInputList",json!({"inputs":[{"inputName":INPUT_NAME,"inputKind":"browser_source"}]})),
            ("GetInputSettings",json!({"inputSettings":settings(URL)})),
            ("GetSceneItemList",json!({"sceneItems":[{"sourceName":INPUT_NAME,"sceneItemId":12,"sceneItemEnabled":false}]}))
        ],|_,_|{});
        assert!(!ensure(&mut socket,&scene(),URL,false).unwrap().visible);
        server.join().unwrap();
    }
    #[test]
    fn updates_endpoint_and_attaches_existing_source_to_another_scene() {
        let new_url = "http://127.0.0.1:20000/festival-overlay/index.html";
        let (mut socket, server) = mock(vec![
            ("GetInputList",json!({"inputs":[{"inputName":INPUT_NAME,"inputKind":"browser_source"}]})),
            ("GetInputSettings",json!({"inputSettings":settings(URL)})),
            ("SetInputSettings",json!({})), ("GetSceneItemList",json!({"sceneItems":[]})),
            ("CreateSceneItem",json!({"sceneItemId":15})),
            ("GetVideoSettings",json!({"baseWidth":1080,"baseHeight":1920})), ("SetSceneItemTransform",json!({}))
        ],move |kind,data| {
            if kind == "SetInputSettings" { assert_eq!(data["inputSettings"]["url"],new_url); }
            if kind == "CreateSceneItem" { assert_eq!(data["sourceName"],INPUT_NAME); }
        });
        assert!(ensure(&mut socket,&scene(),new_url,false).unwrap().visible);server.join().unwrap();
    }
    #[test]
    fn refuses_to_replace_unrelated_input() {
        let (mut socket, server) = mock(vec![("GetInputList",json!({"inputs":[{"inputName":INPUT_NAME,"inputKind":"image_source"}]}))],|_,_|{});
        assert!(ensure(&mut socket,&scene(),URL,true).is_err());server.join().unwrap();
    }
}
