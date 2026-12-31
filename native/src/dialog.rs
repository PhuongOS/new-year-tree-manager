use std::{ffi::OsString, os::windows::ffi::OsStringExt, path::PathBuf};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};

pub fn choose_file(save: bool, image: bool) -> Option<PathBuf> {
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> = if image {
        "Media (ảnh / video)\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.webm;*.mp4;*.mov;*.mkv\0Ảnh\0*.png;*.jpg;*.jpeg;*.webp;*.gif\0Video\0*.webm;*.mp4;*.mov;*.mkv\0\0"
    } else {
        "Dự án Festival (*.json)\0*.json\0\0"
    }
    .encode_utf16()
    .collect();
    let extension = [b'j' as u16, b's' as u16, b'o' as u16, b'n' as u16, 0];
    let mut request = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: if image { std::ptr::null() } else { extension.as_ptr() },
        Flags: OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST },
        ..Default::default()
    };
    let accepted = unsafe {
        if save {
            GetSaveFileNameW(&mut request)
        } else {
            GetOpenFileNameW(&mut request)
        }
    };
    let end = file.iter().position(|&unit| unit == 0)?;
    (accepted != 0).then(|| PathBuf::from(OsString::from_wide(&file[..end])))
}

pub fn choose_png_save(suggested: &str) -> Option<PathBuf> {
    let mut file = vec![0u16; 32768];
    let sanitized: String = suggested
        .chars()
        .filter(|c| !matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'))
        .take(80)
        .collect();
    let initial = if sanitized.trim().is_empty() {
        "festival-scene.png".to_owned()
    } else if sanitized.to_ascii_lowercase().ends_with(".png") {
        sanitized
    } else {
        format!("{}.png", sanitized.trim())
    };
    for (dst, unit) in file.iter_mut().zip(initial.encode_utf16()) {
        *dst = unit;
    }
    let filter: Vec<u16> = "Ảnh PNG trong suốt (*.png)\0*.png\0\0".encode_utf16().collect();
    let extension = [b'p' as u16, b'n' as u16, b'g' as u16, 0];
    let mut request = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: extension.as_ptr(),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_OVERWRITEPROMPT,
        ..Default::default()
    };
    let accepted = unsafe { GetSaveFileNameW(&mut request) };
    let end = file.iter().position(|&unit| unit == 0)?;
    (accepted != 0).then(|| PathBuf::from(OsString::from_wide(&file[..end])))
}

pub fn choose_3d_module() -> Option<PathBuf> {
    let mut file = vec![0u16; 32768];
    let filter: Vec<u16> =
        "Mô-đun 3D Eteru (*.fgs3d; *.vfx.json)\0*.fgs3d;*.json\0Gói mô-đun 3D (*.fgs3d)\0*.fgs3d\0Preset Eteru (*.vfx.json)\0*.json\0\0"
            .encode_utf16()
            .collect();
    let mut request = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        lpstrFile: file.as_mut_ptr(),
        nMaxFile: file.len() as u32,
        lpstrDefExt: std::ptr::null(),
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_FILEMUSTEXIST,
        ..Default::default()
    };
    let accepted = unsafe { GetOpenFileNameW(&mut request) };
    let end = file.iter().position(|&unit| unit == 0)?;
    (accepted != 0).then(|| PathBuf::from(OsString::from_wide(&file[..end])))
}
