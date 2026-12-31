//! Localhost OBS Browser Source HTTP server backed strictly by RAM-decrypted `AssetVault`.
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

use crate::vault::AssetVault;

const PREFIX: &str = "/festival-overlay/";

struct State {
    project: Value,
    bytes: Arc<Vec<u8>>,
    revision: u64,
    catalog: Arc<Vec<u8>>,
    allowed: Arc<HashSet<String>>,
    vault: Arc<RwLock<AssetVault>>,
    ready_gate: Arc<AtomicBool>,
    token: String,
}

fn build_catalog_snapshot(catalog: &Value) -> std::io::Result<(Arc<Vec<u8>>, Arc<HashSet<String>>)> {
    let minimal = json!({
        "trees": catalog["trees"],
        "stickers": catalog["stickers"],
        "balls": catalog["balls"],
        "banners": catalog["banners"],
        "trees3d": catalog["trees3d"],
        "actors3d": catalog["actors3d"],
    });
    let mut allowed = HashSet::from(["heart_star.png".to_string()]);
    for group in ["trees", "stickers", "balls", "banners", "trees3d", "actors3d"] {
        if let Some(items) = minimal[group].as_array() {
            for item in items {
                if let Some(source) = item["src"]
                    .as_str()
                    .filter(|src| crate::season::is_safe_asset_key(src))
                {
                    allowed.insert(source.to_owned());
                }
            }
        }
    }
    Ok((Arc::new(serde_json::to_vec(&minimal)?), Arc::new(allowed)))
}

pub struct Output {
    pub url: String,
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
}

fn random_token() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut bytes = [0u8; 16];
    if SystemRandom::new().fill(&mut bytes).is_err() {
        let pid = std::process::id().to_le_bytes();
        bytes[..4].copy_from_slice(&pid);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Output {
    pub fn start(
        vault: Arc<RwLock<AssetVault>>,
        catalog: &Value,
        project: &Value,
        ready_gate: Arc<AtomicBool>,
    ) -> std::io::Result<Self> {
        let listener =
            TcpListener::bind(("127.0.0.1", 17844)).or_else(|_| TcpListener::bind(("127.0.0.1", 0)))?;
        Self::serve(listener, vault, catalog, project, ready_gate)
    }

    fn serve(
        listener: TcpListener,
        vault: Arc<RwLock<AssetVault>>,
        catalog: &Value,
        project: &Value,
        ready_gate: Arc<AtomicBool>,
    ) -> std::io::Result<Self> {
        listener.set_nonblocking(true)?;
        let token = random_token();
        let url = format!(
            "http://127.0.0.1:{}{PREFIX}index.html?session={}&t={token}",
            listener.local_addr()?.port(),
            std::process::id()
        );
        let (catalog, allowed) = build_catalog_snapshot(catalog)?;
        let project = render_state(project);
        let state = Arc::new(Mutex::new(State {
            bytes: Arc::new(serde_json::to_vec(&project)?),
            project,
            revision: 1,
            catalog,
            allowed,
            vault,
            ready_gate,
            token,
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let output = Self {
            url,
            state: state.clone(),
            stop: stop.clone(),
        };
        let clients = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        if clients.fetch_add(1, Ordering::Relaxed) >= 8 {
                            clients.fetch_sub(1, Ordering::Relaxed);
                            drop(stream);
                            continue;
                        }
                        let (state, clients) = (state.clone(), clients.clone());
                        std::thread::spawn(move || {
                            let _ = handle(stream, &state);
                            clients.fetch_sub(1, Ordering::Relaxed);
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => break,
                }
            }
        });
        Ok(output)
    }

    pub fn set_catalog(&self, catalog: &Value) {
        if let Ok((catalog_bytes, allowed)) = build_catalog_snapshot(catalog) {
            let mut state = self.state.lock().unwrap();
            state.catalog = catalog_bytes;
            state.allowed = allowed;
            state.revision = state.revision.wrapping_add(1);
        }
    }

    pub fn publish(&self, project: &Value) {
        let mut state = self.state.lock().unwrap();
        if DRAW_FIELDS.iter().any(|key| state.project.get(*key) != project.get(*key)) {
            let frame = render_state(project);
            if let Ok(bytes) = serde_json::to_vec(&frame) {
                state.project = frame;
                state.bytes = Arc::new(bytes);
                state.revision = state.revision.wrapping_add(1);
            }
        }
    }
}

const DRAW_FIELDS: &[&str] = &[
    "seasonId",
    "tree",
    "treeMode",
    "tree3dId",
    "tree3dOptions",
    "hangPoints3d",
    "treeScale",
    "treeX",
    "treeY",
    "treeHidden",
    "treeRot",
    "treeOpacity",
    "treeFilter",
    "customTree",
    "treeImage",
    "objects",
    "layerOrder",
    "fx",
    "fxSpeed",
    "fxPower",
    "live",
    "bannerPulse",
    "bannerThreshold",
];

fn render_state(project: &Value) -> Value {
    let mut state = serde_json::Map::new();
    for key in DRAW_FIELDS {
        if let Some(value) = project.get(*key) {
            state.insert((*key).into(), value.clone());
        }
    }
    Value::Object(state)
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn handle(mut stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while request.len() < 8192 && !request.windows(4).any(|part| part == b"\r\n\r\n") {
        let count = stream.read(&mut buffer)?;
        if count == 0 {
            return Ok(());
        }
        request.extend_from_slice(&buffer[..count]);
    }
    if request.len() >= 8192 {
        return respond(&mut stream, "431 Request Header Fields Too Large", "text/plain", b"", "");
    }
    let request = String::from_utf8_lossy(&request);
    let mut first = request.lines().next().unwrap_or("").split_whitespace();
    if first.next() != Some("GET") {
        return respond(&mut stream, "405 Method Not Allowed", "text/plain", b"GET only", "");
    }
    let raw_target = first.next().unwrap_or("");
    let (path, query) = raw_target.split_once('?').unwrap_or((raw_target, ""));
    let query_token = query.split('&').find_map(|pair| pair.strip_prefix("t="));

    match path.strip_prefix(PREFIX).unwrap_or("") {
        "index.html" => respond(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            include_bytes!("overlay.html"),
            "",
        ),
        "catalog" => {
            let catalog = state.lock().unwrap().catalog.clone();
            respond(&mut stream, "200 OK", "application/json; charset=utf-8", catalog.as_slice(), "")
        }
        "state" => {
            let (bytes, etag) = {
                let st = state.lock().unwrap();
                (st.bytes.clone(), format!("\"{}\"", st.revision))
            };
            let unchanged = request
                .lines()
                .filter_map(|line| line.split_once(':'))
                .any(|(key, value)| key.eq_ignore_ascii_case("If-None-Match") && value.trim() == etag);
            respond(
                &mut stream,
                if unchanged { "304 Not Modified" } else { "200 OK" },
                "application/json; charset=utf-8",
                if unchanged { &[] } else { bytes.as_slice() },
                &format!("ETag: {etag}\r\n"),
            )
        }
        "3d/three.min.js" => {
            let (allowed, vault) = {
                let st = state.lock().unwrap();
                let ok = st.ready_gate.load(Ordering::Relaxed) && query_token == Some(st.token.as_str());
                (ok, st.vault.clone())
            };
            if !allowed {
                return respond(&mut stream, "403 Forbidden", "text/plain", b"Forbidden", "");
            }
            let body = vault.read().ok().and_then(|v| v.three_js().ok());
            match body {
                Some(bytes) => respond_nostore(&mut stream, "application/javascript; charset=utf-8", &bytes),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
            }
        }
        "3d/stage.js" => {
            let (allowed, vault) = {
                let st = state.lock().unwrap();
                let ok = st.ready_gate.load(Ordering::Relaxed) && query_token == Some(st.token.as_str());
                (ok, st.vault.clone())
            };
            if !allowed {
                return respond(&mut stream, "403 Forbidden", "text/plain", b"Forbidden", "");
            }
            let body = vault.read().ok().and_then(|v| v.stage3d_js().ok());
            match body {
                Some(bytes) => respond_nostore(&mut stream, "application/javascript; charset=utf-8", &bytes),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
            }
        }
        file if file.starts_with("3d/module/") && file.ends_with(".js") => {
            let mod_id = &file[10..file.len() - 3];
            let (allowed, vault) = {
                let st = state.lock().unwrap();
                let ok = st.ready_gate.load(Ordering::Relaxed) && query_token == Some(st.token.as_str());
                (ok, st.vault.clone())
            };
            if !allowed {
                return respond(&mut stream, "403 Forbidden", "text/plain", b"Forbidden", "");
            }
            if !crate::vault::is_valid_id(mod_id) {
                return respond(&mut stream, "404 Not Found", "text/plain", b"Not found", "");
            }
            let body = vault.read().ok().and_then(|v| v.decrypt_module3d(mod_id).ok());
            match body {
                Some(bytes) => respond_nostore(&mut stream, "application/javascript; charset=utf-8", &bytes),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
            }
        }
        file if file.starts_with("3d/tree/") && file.ends_with(".js") => {
            let rest = &file[8..file.len() - 3];
            let (req_season, id) = match rest.split_once('/') {
                Some((s, i)) => (Some(s), i),
                None => (None, rest),
            };
            let (allowed, vault) = {
                let st = state.lock().unwrap();
                let ok = st.ready_gate.load(Ordering::Relaxed) && query_token == Some(st.token.as_str());
                (ok, st.vault.clone())
            };
            if !allowed {
                return respond(&mut stream, "403 Forbidden", "text/plain", b"Forbidden", "");
            }
            if !crate::vault::is_valid_id(id)
                || req_season.is_some_and(|s| !crate::vault::is_valid_id(s))
            {
                return respond(&mut stream, "404 Not Found", "text/plain", b"Not found", "");
            }
            let body = vault.read().ok().and_then(|v| v.decrypt_tree3d(req_season, id).ok());
            match body {
                Some(bytes) => respond_nostore(&mut stream, "application/javascript; charset=utf-8", &bytes),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
            }
        }
        file if file.starts_with("media/") && crate::media::valid_name(&file[6..]) => serve_media(
            &mut stream,
            &crate::media::directory().join(&file[6..]),
            &request,
            crate::media::mime(&file[6..]),
        ),
        file if file.starts_with("assets/") => {
            let key = &file[7..];
            let (allowed, vault) = {
                let st = state.lock().unwrap();
                (st.allowed.clone(), st.vault.clone())
            };
            if !crate::season::is_safe_asset_key(key) || !allowed.contains(key) {
                return respond(&mut stream, "404 Not Found", "text/plain", b"Not found", "");
            }
            let body = vault.read().ok().and_then(|v| v.read_asset(key).ok());
            match body {
                Some(bytes) => respond_nostore(&mut stream, crate::vault::mime_for_asset_key(key), &bytes),
                None => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
            }
        }
        _ => respond(&mut stream, "404 Not Found", "text/plain", b"Not found", ""),
    }
}

fn serve_media(stream: &mut TcpStream, path: &std::path::Path, request: &str, mime: &str) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(path) else {
        return respond(stream, "404 Not Found", "text/plain", b"Not found", "");
    };
    let length = file.metadata()?.len();
    let range = request
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("Range"))
        .map(|(_, value)| value.trim());
    let (start, end, partial) = if let Some(range) = range {
        let parsed = range.strip_prefix("bytes=").and_then(|value| value.split_once('-')).and_then(|(a, b)| {
            if a.is_empty() {
                let tail = b.parse::<u64>().ok()?;
                if tail == 0 {
                    return None;
                }
                Some((length.saturating_sub(tail), length.saturating_sub(1)))
            } else {
                Some((
                    a.parse::<u64>().ok()?,
                    if b.is_empty() {
                        length.saturating_sub(1)
                    } else {
                        b.parse::<u64>().ok()?.min(length.saturating_sub(1))
                    },
                ))
            }
        });
        let Some((start, end)) = parsed.filter(|(start, end)| start <= end && *start < length) else {
            return respond(
                stream,
                "416 Range Not Satisfiable",
                mime,
                b"",
                &format!("Content-Range: bytes */{length}\r\n"),
            );
        };
        (start, end, true)
    } else {
        (0, length.saturating_sub(1), false)
    };
    let count = if length == 0 { 0 } else { end - start + 1 };
    write!(
        stream,
        "HTTP/1.1 {}\r\nContent-Type: {mime}\r\nContent-Length: {count}\r\nAccept-Ranges: bytes\r\nAccess-Control-Allow-Origin: http://festival.localhost\r\nVary: Origin\r\nCache-Control: private, max-age=86400\r\nConnection: close\r\n",
        if partial { "206 Partial Content" } else { "200 OK" }
    )?;
    if partial {
        write!(stream, "Content-Range: bytes {start}-{end}/{length}\r\n")?;
    }
    write!(stream, "\r\n")?;
    file.seek(SeekFrom::Start(start))?;
    std::io::copy(&mut file.take(count), stream)?;
    Ok(())
}

fn respond_nostore(stream: &mut TcpStream, mime: &str, body: &[u8]) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-store, private\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

fn respond(stream: &mut TcpStream, status: &str, mime: &str, body: &[u8], extra: &str) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n{extra}\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_vault_assets_and_isolates_active_season_with_token() {
        let dir = std::env::temp_dir().join(format!("fgs-output-vault-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let shared = dir.join("shared.fgspack");
        let noel = dir.join("noel.fgspack");
        let tet = dir.join("tet.fgspack");
        crate::vault::pack_entries(
            "shared",
            "2.0.0",
            &[
                ("three-r187.min.js".into(), b"/*THREE_R187*/".to_vec()),
                ("fgs-3d-stage.js".into(), b"/*STAGE_3D*/".to_vec()),
                ("heart_star.png".into(), b"\x89PNG\r\n\x1a\nSTAR".to_vec()),
            ],
            &shared,
        )
        .unwrap();
        crate::vault::pack_entries(
            "noel",
            "2.0.0",
            &[
                ("trees-0.png".into(), b"\x89PNG\r\n\x1a\nNOEL0".to_vec()),
                ("trees3d_meta.json".into(), b"[]".to_vec()),
                ("actors3d_meta.json".into(), b"[]".to_vec()),
            ],
            &noel,
        )
        .unwrap();
        crate::vault::pack_entries(
            "tet",
            "2.0.0",
            &[
                ("seasons/tet/trees-0.png".into(), b"\x89PNG\r\n\x1a\nTET0".to_vec()),
                (
                    "trees3d_meta.json".into(),
                    serde_json::to_vec(&json!([{"id":"dao-long-thang","vi":"Đào Long thăng","group":"dao","thumb":"seasons/tet/thumbs3d/tree-5.webp","width":680,"height":960,"moduleId":"mai-eteru-v4"}])).unwrap(),
                ),
                (
                    "actors3d_meta.json".into(),
                    serde_json::to_vec(&json!([{"id":"lan-do-son","vi":"Lân Đỏ son","group":"lan","thumb":"seasons/tet/thumbs3d/lan-do-son.png","moduleId":"lan-eteru-v4"}])).unwrap(),
                ),
                ("3d/modules/mai-eteru-v4.js".into(), b"/*MAI_V4*/".to_vec()),
                ("3d/modules/lan-eteru-v4.js".into(), b"/*LAN_V4*/".to_vec()),
            ],
            &tet,
        )
        .unwrap();

        let vault = Arc::new(RwLock::new(AssetVault::default()));
        vault.write().unwrap().load_active(shared.clone(), "noel", noel).unwrap();
        let gate = Arc::new(AtomicBool::new(true));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let output = Output::serve(
            listener,
            vault.clone(),
            &json!({"trees":[{"src":"trees-0.png"}],"stickers":[],"balls":[],"banners":[],"trees3d":[],"actors3d":[]}),
            &json!({"treeMode":"2d"}),
            gate.clone(),
        )
        .unwrap();

        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(2))
            .pool_max_idle_per_host(0)
            .build()
            .unwrap();
        let base = output.url.split("index.html").next().unwrap();
        let token = output.url.split("&t=").nth(1).unwrap();

        // 2D asset from RAM vault
        let img = client.get(format!("{base}assets/trees-0.png")).send().unwrap();
        assert_eq!(img.status(), 200);
        assert_eq!(img.bytes().unwrap().as_ref(), b"\x89PNG\r\n\x1a\nNOEL0");
        assert_eq!(client.get(format!("{base}assets/Cargo.toml")).send().unwrap().status(), 404);

        // 3D requires token + ready_gate
        assert_eq!(client.get(format!("{base}3d/three.min.js")).send().unwrap().status(), 403);
        assert_eq!(client.get(format!("{base}3d/stage.js")).send().unwrap().status(), 403);
        let stage_ok = client.get(format!("{base}3d/stage.js?t={token}")).send().unwrap();
        assert_eq!(stage_ok.status(), 200);
        assert_eq!(stage_ok.text().unwrap(), "/*STAGE_3D*/");
        // Tet modules NOT loaded during Noel -> 404
        assert_eq!(client.get(format!("{base}3d/module/mai-eteru-v4.js?t={token}")).send().unwrap().status(), 404);

        // Exclusively switch vault to Tet -> both Mai & Lan modules decrypt from RAM
        vault.write().unwrap().load_active(shared, "tet", tet).unwrap();
        let r_mai = client.get(format!("{base}3d/module/mai-eteru-v4.js?t={token}")).send().unwrap();
        assert_eq!(r_mai.status(), 200);
        assert_eq!(r_mai.text().unwrap(), "/*MAI_V4*/");
        let r_lan = client.get(format!("{base}3d/module/lan-eteru-v4.js?t={token}")).send().unwrap();
        assert_eq!(r_lan.status(), 200);
        assert_eq!(r_lan.text().unwrap(), "/*LAN_V4*/");

        // Gate off -> 403
        gate.store(false, Ordering::Relaxed);
        assert_eq!(client.get(format!("{base}3d/module/lan-eteru-v4.js?t={token}")).send().unwrap().status(), 403);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
