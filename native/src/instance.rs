//! Single-instance lock preventing concurrent processes from competing over OBS Sources or LPS sessions.
#[cfg(windows)]
use core::ffi::c_void;

pub const MUTEX_NAME: &str = "Local\\FestivalGiftStudio-SingleInstance-v1";
pub const WINDOW_TITLE: &str = "Festival Gift Studio · OBS Output";

#[cfg(windows)]
const ERROR_ALREADY_EXISTS: u32 = 183;
#[cfg(windows)]
const SW_SHOW: i32 = 5;
#[cfg(windows)]
const SW_RESTORE: i32 = 9;

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(lp_mutex_attributes: *const c_void, b_initial_owner: i32, lp_name: *const u16) -> *mut c_void;
    fn GetLastError() -> u32;
    fn CloseHandle(h_object: *mut c_void) -> i32;
}

#[cfg(windows)]
#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> *mut c_void;
    fn IsIconic(h_wnd: *mut c_void) -> i32;
    fn ShowWindow(h_wnd: *mut c_void, n_cmd_show: i32) -> i32;
    fn SetForegroundWindow(h_wnd: *mut c_void) -> i32;
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct SingleInstance {
    #[cfg(windows)]
    handle: *mut c_void,
}

impl SingleInstance {
    /// Acquires a named OS mutex. Returns `Ok(None)` if another instance already holds it.
    pub fn acquire(name: &str) -> Result<Option<Self>, String> {
        #[cfg(windows)]
        {
            let wide_name = wide(name);
            let handle = unsafe { CreateMutexW(std::ptr::null(), 0, wide_name.as_ptr()) };
            if handle.is_null() {
                let code = unsafe { GetLastError() };
                return Err(format!("Không tạo được khóa single-instance (mã lỗi {code})."));
            }
            if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
                unsafe {
                    CloseHandle(handle);
                }
                return Ok(None);
            }
            Ok(Some(Self { handle }))
        }
        #[cfg(not(windows))]
        {
            let _ = name;
            Ok(Some(Self {}))
        }
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        #[cfg(windows)]
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

/// Attempts to bring an already-running Festival Gift Studio window to the foreground.
pub fn focus_existing_window(title: &str) -> bool {
    #[cfg(windows)]
    {
        let wide_title = wide(title);
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide_title.as_ptr()) };
        if hwnd.is_null() {
            return false;
        }
        unsafe {
            let cmd = if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW };
            ShowWindow(hwnd, cmd);
            SetForegroundWindow(hwnd);
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = title;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_instance_lock_blocks_second_holder_until_dropped() {
        let name = format!("Local\\FestivalGiftStudio-TestLock-{}", std::process::id());
        let first = SingleInstance::acquire(&name).unwrap();
        assert!(first.is_some(), "first acquisition must succeed");

        let second = SingleInstance::acquire(&name).unwrap();
        assert!(second.is_none(), "second acquisition while held must report already running");

        drop(first);

        let third = SingleInstance::acquire(&name).unwrap();
        assert!(third.is_some(), "acquisition after drop must succeed");
    }
}
