//! Original user media; stored video is referenced by content hash, never decorated as a gift ball.
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

const HIDDEN: u32 = 0x08000000;

pub fn directory() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("FestivalGiftStudio/media")
}

fn executable(name: &str) -> PathBuf {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("runtime/media").join(format!("{name}.exe"))));
    if let Some(path) = bundled
        && path.is_file()
    {
        return path;
    }
    #[cfg(feature = "development")]
    {
        let installed = PathBuf::from(format!(r"C:\ffmpeg\bin\{name}.exe"));
        return if installed.is_file() {
            installed
        } else {
            PathBuf::from(name)
        };
    }
    #[cfg(not(feature = "development"))]
    std::env::current_exe()
        .unwrap_or_default()
        .with_file_name("runtime")
        .join("media")
        .join(format!("{name}.exe"))
}

pub fn valid_name(name: &str) -> bool {
    let Some((hash, extension)) = name.rsplit_once('.') else {
        return false;
    };
    hash.len() == 64
        && hash.bytes().all(|c| c.is_ascii_hexdigit())
        && ["webm", "mp4", "mov", "mkv", "gif"].contains(&extension)
}

pub fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("") {
        "webm" => "video/webm",
        "mp4" => "video/mp4",
        "mov" => "video/quicktime",
        "gif" => "image/gif",
        _ => "video/x-matroska",
    }
}

fn metadata(path: &Path) -> Result<(u32, u32, String), String> {
    let result = Command::new(executable("ffprobe"))
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height,codec_name", "-of", "json"])
        .arg(path)
        .creation_flags(HIDDEN)
        .output()
        .map_err(|_| "Thiếu FFmpeg/FFprobe để kiểm tra video. Cần cung cấp công cụ này trước khi đóng gói.".to_string())?;
    if !result.status.success() {
        return Err("Không đọc được nội dung video đã chọn.".into());
    }
    let data: Value = serde_json::from_slice(&result.stdout).map_err(|_| "Metadata video không hợp lệ")?;
    let stream = &data["streams"][0];
    let w = stream["width"]
        .as_u64()
        .filter(|v| *v > 0 && *v <= 8192)
        .ok_or("Chiều rộng media không hợp lệ")? as u32;
    let h = stream["height"]
        .as_u64()
        .filter(|v| *v > 0 && *v <= 8192)
        .ok_or("Chiều cao media không hợp lệ")? as u32;
    Ok((w, h, stream["codec_name"].as_str().unwrap_or("").into()))
}

pub fn import(path: &Path) -> Result<Value, String> {
    let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Media");
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let length = fs::metadata(path).map_err(|error| error.to_string())?.len();
    let animated = ["webm", "mp4", "mov", "mkv", "gif"].contains(&extension.as_str());
    let (src, w, h, kind) = if animated {
        if length > 512 * 1024 * 1024 {
            return Err("Video vượt giới hạn nhập 512 MB.".into());
        }
        let (w, h, _) = metadata(path)?;
        let mut input = fs::File::open(path).map_err(|error| error.to_string())?;
        let mut hash = Sha256::new();
        let mut chunk = [0; 65536];
        loop {
            let read = input.read(&mut chunk).map_err(|error| error.to_string())?;
            if read == 0 {
                break;
            }
            hash.update(&chunk[..read]);
        }
        let key = format!("{:x}.{extension}", hash.finalize());
        let folder = directory();
        fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        if !folder.join(&key).exists() {
            fs::copy(path, folder.join(&key)).map_err(|error| error.to_string())?;
        }
        (format!("media:{key}"), w, h, if extension == "gif" { "animation" } else { "video" })
    } else {
        if length > 64 * 1024 * 1024 {
            return Err("Ảnh vượt giới hạn nhập 64 MB.".into());
        }
        let bytes = fs::read(path).map_err(|error| error.to_string())?;
        let format = image::guess_format(&bytes).map_err(|_| "Định dạng ảnh không được hỗ trợ")?;
        let mime = match format {
            image::ImageFormat::Png => "png",
            image::ImageFormat::Jpeg => "jpeg",
            image::ImageFormat::WebP => "webp",
            _ => return Err("Chọn PNG, JPG, WebP, GIF, WebM, MP4, MOV hoặc MKV.".into()),
        };
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|error| error.to_string())?;
        let (w, h) = reader.into_dimensions().map_err(|error| error.to_string())?;
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return Err("Kích thước ảnh vượt giới hạn 8192 px.".into());
        }
        (format!("data:image/{mime};base64,{}", STANDARD.encode(bytes)), w, h, "image")
    };
    Ok(json!({
        "type": "media",
        "src": src,
        "name": name,
        "mediaKind": kind,
        "aspect": w as f32 / h as f32,
        "x": 360,
        "y": 640,
        "size": 300,
        "opacity": 100,
        "rot": 0
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_is_a_plain_media_layer_with_original_alpha_and_aspect() {
        let path = std::env::temp_dir().join(format!("festival-media-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(80, 40, image::Rgba([255, 0, 0, 60])).save(&path).unwrap();
        let layer = import(&path).unwrap();
        assert_eq!(layer["type"], "media");
        assert_eq!(layer["aspect"], 2.0);
        assert!(layer.get("shape").is_none());
        let encoded = layer["src"].as_str().unwrap().split_once(',').unwrap().1;
        let decoded = image::load_from_memory(&STANDARD.decode(encoded).unwrap()).unwrap().into_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 60]);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn managed_file_names_cannot_escape_media_directory() {
        assert!(!valid_name("../secret.webm"));
        assert!(!valid_name("token.txt"));
        assert!(valid_name(&format!("{}.webm", "a".repeat(64))));
    }
}
