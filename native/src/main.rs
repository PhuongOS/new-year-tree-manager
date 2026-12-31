#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Only literal paths from the application's route table can be read.
// Debug sessions read the working tree. Release builds remain self-contained.
macro_rules! dev_asset {
    ($path:literal) => {{
        #[cfg(debug_assertions)]
        {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join($path);
            std::fs::read(&path).map_err(|e| eprintln!("{}: {e}", path.display()))
                .ok().map(std::borrow::Cow::Owned)
        }
        #[cfg(not(debug_assertions))]
        {
            Some(std::borrow::Cow::Borrowed(
                &include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path))[..],
            ))
        }
    }};
}

mod anchoring;
mod artwork;
mod dialog;
mod geom;
mod hanging;
mod instance;
mod interaction;
mod layers;
mod license;
mod live;
mod media;
mod obs;
mod output;
mod project;
mod remote_config;
mod season;
mod studio;
mod tiktok;
mod updater;
mod vault;

use serde_json::Value;
use std::{
    borrow::Cow,
    fs,
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use studio::{PushKind, Studio};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::{Fullscreen, Icon, ResizeDirection, WindowBuilder},
};
use wry::{
    WebViewBuilder,
    http::{Response, header},
};

const CSP: &str = "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; img-src 'self' data: blob: https: http://127.0.0.1:*; media-src 'self' blob: http://127.0.0.1:*; connect-src 'self' http://127.0.0.1:*; base-uri 'none'; form-action 'none'";

enum UserEvent {
    Wake,
    Tick,
    Ipc(Value),
}

fn trusted_origin(url: &str) -> bool {
    matches!(
        url,
        "http://festival.localhost/"
            | "festival://localhost/"
            | "http://festival.localhost/index.html"
            | "festival://localhost/index.html"
    )
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
            && let Ok(val) = u8::from_str_radix(hex, 16)
        {
            out.push(val);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn read_vault_artwork(vault: &RwLock<vault::AssetVault>, raw_path: &str) -> Option<(&'static str, Vec<u8>)> {
    let encoded = raw_path.strip_prefix("/artwork/")?;
    let key = percent_decode(encoded);
    if !vault::is_supported_image_key(&key) || !season::is_safe_asset_key(&key) {
        return None;
    }
    let bytes = vault.read().ok()?.read_asset(&key).ok()?;
    Some((vault::mime_for_asset_key(&key), bytes))
}

fn app_icon() -> Option<Icon> {
    let size = 64usize;
    let mut rgba = vec![0u8; size * size * 4];
    let radius = 15.0_f32;
    for y in 0..size {
        let py = y as f32 + 0.5;
        for x in 0..size {
            let px = x as f32 + 0.5;
            let dx = (px - 32.0).abs() - (30.0 - radius);
            let dy = (py - 32.0).abs() - (30.0 - radius);
            let dist = (dx.max(0.0).hypot(dy.max(0.0)) + dx.min(dy).min(0.0)) - radius;
            let alpha = (0.6 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let t = ((px + py) / 128.0).clamp(0.0, 1.0);
            let mut r = (128.0 - t * 86.0) as u8;
            let mut g = (58.0 + t * 44.0) as u8;
            let mut b = (224.0 - t * 52.0) as u8;
            let in_stem = (19.0..=26.5).contains(&px) && (15.0..=49.0).contains(&py);
            let in_top = (19.0..=44.0).contains(&px) && (15.0..=22.0).contains(&py);
            let in_mid = (19.0..=39.0).contains(&px) && (29.0..=35.5).contains(&py);
            if in_stem || in_top || in_mid {
                r = 255;
                g = 255;
                b = 255;
            }
            let idx = (y * size + x) * 4;
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    Icon::from_rgba(rgba, size as u32, size as u32).ok()
}

#[cfg(windows)]
fn set_window_border_color(window: &tao::window::Window, season: &str, palette: &str) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attribute: u32,
            value: *const core::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    const DWMWA_BORDER_COLOR: u32 = 34;
    // Unified TikTok Dark Red-Black border (#2A2A36 in COLORREF 0x00BBGGRR)
    let border_color: u32 = 0x0036_2A2A;
    let _ = (season, palette);
    let hwnd = window.hwnd();
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border_color).cast(), 4);
    }
}

#[cfg(not(windows))]
fn set_window_border_color(_window: &tao::window::Window, _season: &str, _palette: &str) {}

#[cfg(windows)]
fn configure_native_window(window: &tao::window::Window) {
    use tao::platform::windows::WindowExtWindows;
    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: isize,
            attribute: u32,
            value: *const core::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    let hwnd = window.hwnd();
    let round: u32 = 2;
    let border_color: u32 = 0x0036_2A2A;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_BORDER_COLOR, (&raw const border_color).cast(), 4);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
    }
}

#[cfg(not(windows))]
fn configure_native_window(_window: &tao::window::Window) {}

fn js_safe_json(value: &Value) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| "null".into())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn parse_resize_dir(raw: &str) -> Option<ResizeDirection> {
    match raw {
        "n" => Some(ResizeDirection::North),
        "s" => Some(ResizeDirection::South),
        "e" => Some(ResizeDirection::East),
        "w" => Some(ResizeDirection::West),
        "ne" => Some(ResizeDirection::NorthEast),
        "nw" => Some(ResizeDirection::NorthWest),
        "se" => Some(ResizeDirection::SouthEast),
        "sw" => Some(ResizeDirection::SouthWest),
        _ => None,
    }
}

fn main() {
    if let Err(error) = run() {
        let message = format!("Không mở được Festival Gift Studio.\n{error}");
        eprintln!("{message}");
        let log = std::env::temp_dir().join("FestivalGiftStudio-startup.log");
        let _ = fs::write(&log, &message);
        let text: Vec<u16> = format!("{message}\n\nChi tiết: {}", log.display())
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let title: Vec<u16> = "Festival Gift Studio".encode_utf16().chain(Some(0)).collect();
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW(
                std::ptr::null_mut(),
                text.as_ptr(),
                title.as_ptr(),
                windows_sys::Win32::UI::WindowsAndMessaging::MB_OK
                    | windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
            );
        }
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let smoke_marker = args
        .windows(2)
        .find(|pair| pair[0] == "--smoke-marker")
        .map(|pair| PathBuf::from(&pair[1]));

    let Some(_single_instance) = instance::SingleInstance::acquire(instance::MUTEX_NAME)? else {
        if instance::focus_existing_window(instance::WINDOW_TITLE) {
            return Ok(());
        }
        return Err(
            "Festival Gift Studio đang chạy. Hãy đóng cửa sổ đang mở trước khi khởi chạy lại.".into(),
        );
    };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let window = WindowBuilder::new()
        .with_title(instance::WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(1200.0, 660.0))
        .with_min_inner_size(LogicalSize::new(1080.0, 600.0))
        .with_decorations(false)
        .with_window_icon(app_icon())
        .build(&event_loop)?;
    configure_native_window(&window);

    let proxy = event_loop.create_proxy();
    let wake_proxy = proxy.clone();
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        let _ = wake_proxy.send_event(UserEvent::Wake);
    });

    let mut studio = Studio::new(wake);

    let data_dir = vault::app_data_root().join("webview2");
    fs::create_dir_all(&data_dir)?;
    let mut web_context = wry::WebContext::new(Some(data_dir));

    let ipc_proxy = proxy.clone();
    let vault_for_protocol = studio.vault.clone();
    let gate_for_protocol = studio.ready_gate.clone();
    let is_smoke = smoke_marker.is_some();

    let mut builder = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_background_color((2, 2, 7, 255))
        .with_devtools(cfg!(feature = "development"))
        .with_custom_protocol("festival".into(), move |_, request| {
            let path = request.uri().path();
            if path == "/3d/three.min.js" {
                if !gate_for_protocol.load(Ordering::Relaxed) {
                    return Response::builder().status(503).body(Cow::Borrowed(&b"Vault not ready"[..])).unwrap();
                }
                let body = vault_for_protocol.read().ok().and_then(|v| v.three_js().ok());
                return Response::builder()
                    .status(if body.is_some() { 200 } else { 404 })
                    .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store, private")
                    .body(body.map(Cow::Owned).unwrap_or(Cow::Borrowed(&[][..])))
                    .unwrap();
            }
            if path == "/3d/stage.js" {
                if !gate_for_protocol.load(Ordering::Relaxed) {
                    return Response::builder().status(503).body(Cow::Borrowed(&b"Vault not ready"[..])).unwrap();
                }
                let stage: Option<Cow<'static, [u8]>> = dev_asset!("src/stage3d/fgs-3d-stage.js");
                return Response::builder()
                    .status(if stage.is_some() { 200 } else { 404 })
                    .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store, private")
                    .body(stage.unwrap_or(Cow::Borrowed(&[])))
                    .unwrap();
            }
            if let Some(rest) = path.strip_prefix("/3d/module/")
                && let Some(mod_id) = rest.strip_suffix(".js")
            {
                if !gate_for_protocol.load(Ordering::Relaxed) {
                    return Response::builder().status(503).body(Cow::Borrowed(&b"Vault not ready"[..])).unwrap();
                }
                let body = vault_for_protocol
                    .read()
                    .ok()
                    .and_then(|v| v.decrypt_module3d(mod_id).ok());
                return Response::builder()
                    .status(if body.is_some() { 200 } else { 404 })
                    .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store, private")
                    .body(body.map(Cow::Owned).unwrap_or(Cow::Borrowed(&[][..])))
                    .unwrap();
            }
            if let Some(rest) = path.strip_prefix("/3d/tree/")
                && let Some(trimmed) = rest.strip_suffix(".js")
            {
                if !gate_for_protocol.load(Ordering::Relaxed) {
                    return Response::builder().status(503).body(Cow::Borrowed(&b"Vault not ready"[..])).unwrap();
                }
                let (req_season, id) = match trimmed.split_once('/') {
                    Some((s, i)) => (Some(s), i),
                    None => (None, trimmed),
                };
                let body = vault_for_protocol
                    .read()
                    .ok()
                    .and_then(|v| v.decrypt_tree3d(req_season, id).ok());
                return Response::builder()
                    .status(if body.is_some() { 200 } else { 404 })
                    .header(header::CONTENT_TYPE, "application/javascript; charset=utf-8")
                    .header("X-Content-Type-Options", "nosniff")
                    .header("Cache-Control", "no-store, private")
                    .body(body.map(Cow::Owned).unwrap_or(Cow::Borrowed(&[][..])))
                    .unwrap();
            }
            let (content_type, body): (&str, Option<Cow<'static, [u8]>>) = match path {
                "/" | "/index.html" => ("text/html; charset=utf-8", dev_asset!("ui/index.html")),
                "/style.css" => ("text/css; charset=utf-8", dev_asset!("ui/style.css")),
                "/icons.js" => ("application/javascript; charset=utf-8", dev_asset!("ui/icons.js")),
                "/app.js" => ("application/javascript; charset=utf-8", dev_asset!("ui/app.js")),
                "/assets/400Regular.woff" => ("font/woff", dev_asset!("ui/assets/400Regular.woff")),
                "/assets/700Bold.woff" => ("font/woff", dev_asset!("ui/assets/700Bold.woff")),
                _ if gate_for_protocol.load(Ordering::Relaxed) => {
                    match read_vault_artwork(&vault_for_protocol, path) {
                        Some((mime, bytes)) => (mime, Some(Cow::Owned(bytes))),
                        None => ("application/octet-stream", None),
                    }
                }
                _ => ("application/octet-stream", None),
            };
            Response::builder()
                .status(if body.is_some() { 200 } else { 404 })
                .header(header::CONTENT_TYPE, content_type)
                .header("X-Content-Type-Options", "nosniff")
                .header("Content-Security-Policy", CSP)
                .header("Cache-Control", "no-store, private")
                .body(body.unwrap_or(Cow::Borrowed(&[])))
                .unwrap()
        })
        .with_navigation_handler(|url| trusted_origin(&url))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            let origin = request.uri().to_string();
            if !trusted_origin(&origin) || request.body().len() > 64 * 1024 * 1024 {
                return;
            }
            if let Ok(value) = serde_json::from_str::<Value>(request.body()) {
                let _ = ipc_proxy.send_event(UserEvent::Ipc(value));
            }
        })
        .with_url("festival://localhost/");

    if is_smoke {
        builder = builder.with_initialization_script(
            "window.__FGS_SMOKE__ = true; window.addEventListener('error', e => window.ipc?.postMessage(JSON.stringify({cmd:'smokeError', payload:{error:e.message}})));",
        );
    }

    let webview = builder.build(&window)?;

    let stop_ticker = Arc::new(AtomicBool::new(false));
    let ticker_stop = stop_ticker.clone();
    let ticker_proxy = proxy.clone();
    std::thread::spawn(move || {
        while !ticker_stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(120));
            if ticker_proxy.send_event(UserEvent::Tick).is_err() {
                break;
            }
        }
    });

    let mut ui_ready = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                studio.flush_autosave();
                stop_ticker.store(true, Ordering::Relaxed);
                *control_flow = ControlFlow::Exit;
            }
            Event::LoopDestroyed => {
                studio.flush_autosave();
            }
            Event::UserEvent(UserEvent::Wake | UserEvent::Tick) => {
                let outcome = studio.tick();
                if outcome.exit_for_update {
                    stop_ticker.store(true, Ordering::Relaxed);
                    *control_flow = ControlFlow::Exit;
                    return;
                }
                if ui_ready {
                    match outcome.push {
                        PushKind::Full => {
                            let snap = studio.full_snapshot(outcome.notice.as_deref());
                            let _ = webview.evaluate_script(&format!(
                                "window.__fgsPush?.({})",
                                js_safe_json(&snap)
                            ));
                        }
                        PushKind::Status => {
                            let snap = studio.status_snapshot(outcome.notice.as_deref());
                            let _ = webview.evaluate_script(&format!(
                                "window.__fgsPush?.({})",
                                js_safe_json(&snap)
                            ));
                        }
                        PushKind::None => {}
                    }
                }
            }
            Event::UserEvent(UserEvent::Ipc(message)) => {
                let id = message.get("id").and_then(Value::as_u64);
                let cmd = message["cmd"].as_str().unwrap_or("");
                let payload = &message["payload"];

                match cmd {
                    "winDrag" => {
                        let _ = window.drag_window();
                        return;
                    }
                    "winResize" => {
                        if let Some(dir) = payload["dir"].as_str().and_then(parse_resize_dir) {
                            let _ = window.drag_resize_window(dir);
                        }
                        return;
                    }
                    "winMinimize" => {
                        window.set_minimized(true);
                        return;
                    }
                    "winMaximize" => {
                        let maximized = window.is_maximized();
                        window.set_maximized(!maximized);
                        let _ = webview.evaluate_script(&format!(
                            "window.__fgsWindowState?.({{maximized:{}}})",
                            !maximized
                        ));
                        return;
                    }
                    "winFullscreen" => {
                        let next = window
                            .fullscreen()
                            .is_none()
                            .then(|| Fullscreen::Borderless(window.current_monitor()));
                        let is_full = next.is_some();
                        window.set_fullscreen(next);
                        let _ = webview.evaluate_script(&format!(
                            "window.__fgsWindowState?.({{fullscreen:{}}})",
                            is_full
                        ));
                        return;
                    }
                    "winTheme" => {
                        let season = payload["season"].as_str().unwrap_or("noel");
                        let palette = payload["palette"].as_str().unwrap_or("0");
                        set_window_border_color(&window, season, palette);
                        return;
                    }
                    "winClose" => {
                        studio.flush_autosave();
                        stop_ticker.store(true, Ordering::Relaxed);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    "smokeReady" if smoke_marker.is_some() => {
                        if let Some(path) = smoke_marker.as_ref() {
                            let _ = fs::write(
                                path,
                                format!(
                                    "Standalone Pro OK\nSeason: {}\nTrees2D: {}\nTrees3D: {}\nActors3D: {}\nGifts: {}\n",
                                    studio.artwork.active_season,
                                    studio.artwork.items("trees").len(),
                                    studio.artwork.items("trees3d").len(),
                                    studio.artwork.items("actors3d").len(),
                                    studio.artwork.items("gifts").len(),
                                ),
                            );
                        }
                        stop_ticker.store(true, Ordering::Relaxed);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    "smokeError" if smoke_marker.is_some() => {
                        eprintln!("UI smoke error: {}", payload["error"]);
                        stop_ticker.store(true, Ordering::Relaxed);
                        *control_flow = ControlFlow::Exit;
                        return;
                    }
                    _ => {}
                }

                if cmd == "bootstrap" {
                    ui_ready = true;
                }

                let result = studio.handle_command(cmd, payload);
                if let Some(req_id) = id {
                    let script = match result {
                        Ok(data) => format!(
                            "window.__fgsReply?.({req_id}, {}, null)",
                            js_safe_json(&data)
                        ),
                        Err(error) => format!(
                            "window.__fgsReply?.({req_id}, null, {})",
                            js_safe_json(&Value::String(error))
                        ),
                    };
                    let _ = webview.evaluate_script(&script);
                }
            }
            _ => {}
        }
    });
}
