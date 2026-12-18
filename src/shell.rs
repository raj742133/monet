//! Small Win32 helpers: screen size, the taskbar's auto-hide switch, settings pages.

use windows::{
    Win32::{
        UI::{
            Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage, ShellExecuteW},
            WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNORMAL},
        },
        Foundation::LPARAM,
    },
    core::{PCWSTR, w},
};

pub fn screen_size() -> (f32, f32) {
    // SAFETY: plain metric queries.
    unsafe { (GetSystemMetrics(SM_CXSCREEN) as f32, GetSystemMetrics(SM_CYSCREEN) as f32) }
}

/// Turns the Windows taskbar's auto-hide on or off.
pub fn set_taskbar_autohide(on: bool) {
    // SAFETY: `data` is a local, correctly sized APPBARDATA.
    unsafe {
        let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
        let _ = SHAppBarMessage(ABM_GETSTATE, &mut data);
        data.lParam = LPARAM(if on { (ABS_AUTOHIDE | ABS_ALWAYSONTOP) as isize } else { ABS_ALWAYSONTOP as isize });
        let _ = SHAppBarMessage(ABM_SETSTATE, &mut data);
    }
}

/// Opens a `ms-settings:` page or any shell target.
pub fn open(target: &str) {
    let t: Vec<u16> = target.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the buffer outlives the call.
    unsafe {
        ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), None, None, SW_SHOWNORMAL);
    }
}

/// Keeps every window of this process above the others (also above windows
/// that are topmost themselves, which win by being raised later).
pub fn raise_all() {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, TRUE},
        UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos},
    };
    use windows::core::BOOL;
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: plain Win32 calls on a handle just enumerated.
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() && IsWindowVisible(hwnd).as_bool() {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        TRUE
    }
    // SAFETY: the callback takes no state.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}
