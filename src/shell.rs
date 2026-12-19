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

fn taskbar_windows() -> Vec<windows::Win32::Foundation::HWND> {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;
    let mut out = Vec::new();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut prev = None;
        // SAFETY: plain window lookups.
        while let Ok(h) = unsafe { FindWindowExW(None, prev, class, None) } {
            if h.is_invalid() {
                break;
            }
            out.push(h);
            prev = Some(h);
        }
    }
    out
}

fn taskbar_state_file() -> Option<std::path::PathBuf> {
    Some(std::path::Path::new(&std::env::var_os("APPDATA")?).join("Monet").join("taskbar-autohide-was"))
}

fn taskbar_autohide() -> bool {
    // SAFETY: `data` is a local, correctly sized APPBARDATA.
    unsafe {
        let mut data = APPBARDATA { cbSize: size_of::<APPBARDATA>() as u32, ..Default::default() };
        SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE != 0
    }
}

/// Hides the Windows taskbar (Monet's dock replaces it). Auto-hide is turned
/// on so maximised windows use the full screen; the user's own setting is
/// remembered in a file, so even after a crash the next exit restores it.
pub fn hide_taskbar() {
    if let Some(f) = taskbar_state_file()
        && !f.exists()
    {
        let _ = std::fs::create_dir_all(f.parent().unwrap_or(&f));
        let _ = std::fs::write(&f, if taskbar_autohide() { "1" } else { "0" });
    }
    set_taskbar_autohide(true);
    keep_taskbar_hidden();
}

/// Hides the taskbar windows again (Explorer re-shows them now and then).
pub fn keep_taskbar_hidden() {
    use windows::Win32::UI::WindowsAndMessaging::{IsWindowVisible, SW_HIDE, ShowWindow};
    for h in taskbar_windows() {
        // SAFETY: handles just looked up.
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

/// Shows the taskbar and puts back the user's auto-hide setting.
pub fn restore_taskbar() {
    use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWNA, ShowWindow};
    let was = taskbar_state_file().and_then(|f| {
        let v = std::fs::read_to_string(&f).ok();
        let _ = std::fs::remove_file(&f);
        v
    });
    set_taskbar_autohide(was.as_deref() == Some("1"));
    for h in taskbar_windows() {
        // SAFETY: handles just looked up.
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
}

/// Cursor position in physical pixels.
pub fn cursor() -> (f32, f32) {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut pt = POINT::default();
    // SAFETY: writes into a local.
    let _ = unsafe { GetCursorPos(&mut pt) };
    (pt.x as f32, pt.y as f32)
}

/// Whether the foreground window (not Monet's, not the desktop) covers the
/// given physical-pixel rectangle, or fills the screen.
pub fn foreground_covers(left: f32, top: f32, right: f32, bottom: f32) -> bool {
    use windows::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic},
    };
    // SAFETY: plain queries on the foreground handle.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() || IsIconic(h).as_bool() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return false;
        }
        (r.left as f32) < right && (r.right as f32) > left && (r.top as f32) < bottom && (r.bottom as f32) > top
    }
}

/// Locks the PC.
pub fn lock() {
    // SAFETY: no arguments.
    let _ = unsafe { windows::Win32::System::Shutdown::LockWorkStation() };
}

/// Makes this process's window titled `title` never take focus when clicked
/// (the dock), so the app in front stays in front. True once done.
pub fn make_noactivate(title: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowThreadProcessId, SetWindowLongPtrW, WS_EX_NOACTIVATE};
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: plain window lookups and style changes on our own window.
    unsafe {
        let Ok(h) = FindWindowW(None, PCWSTR(t.as_ptr())) else { return false };
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != std::process::id() {
            return false;
        }
        let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
        SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        true
    }
}

/// Brings this process's window titled `title` to the foreground, even when
/// another app holds it (Windows refuses plain SetForegroundWindow then): the
/// foreground thread's input is attached to ours for the switch.
pub fn force_foreground(title: &str) -> bool {
    use windows::Win32::{
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{BringWindowToTop, FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow},
        },
    };
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: plain Win32 calls; the thread input is detached again before returning.
    unsafe {
        let Ok(h) = FindWindowW(None, PCWSTR(t.as_ptr())) else { return false };
        let fg = GetForegroundWindow();
        if fg == h {
            return true;
        }
        let fg_thread = GetWindowThreadProcessId(fg, None);
        let me = GetCurrentThreadId();
        let attached = fg_thread != 0 && fg_thread != me && AttachThreadInput(me, fg_thread, true).as_bool();
        let _ = BringWindowToTop(h);
        let ok = SetForegroundWindow(h).as_bool();
        let _ = SetFocus(Some(h));
        if attached {
            let _ = AttachThreadInput(me, fg_thread, false);
        }
        ok
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    Shutdown,
}

/// Carries out a power action. With MONET_DRYRUN set it is only logged (tests).
pub fn power(action: Power) {
    if std::env::var_os("MONET_DRYRUN").is_some() {
        let _ = std::fs::write(std::env::temp_dir().join("monet-power.log"), format!("{action:?}"));
        return;
    }
    use std::os::windows::process::CommandExt;
    let shutdown = |args: &[&str]| {
        let _ = std::process::Command::new("shutdown").args(args).creation_flags(0x0800_0000).spawn();
    };
    match action {
        Power::Lock => lock(),
        // SAFETY: plain calls.
        Power::Sleep => unsafe {
            let _ = windows::Win32::System::Power::SetSuspendState(false, false, false);
        },
        Power::SignOut => unsafe {
            let _ = windows::Win32::System::Shutdown::ExitWindowsEx(windows::Win32::System::Shutdown::EWX_LOGOFF, windows::Win32::System::Shutdown::SHUTDOWN_REASON(0));
        },
        Power::Restart => shutdown(&["/r", "/t", "0"]),
        Power::Shutdown => shutdown(&["/s", "/t", "0"]),
    }
}

/// Windows 11 frames every top-level window with a 1 px border and rounded
/// corners, and with OpenGL it may ignore the surface's alpha, which shows our
/// transparent margins as a black box. This turns both off for our window
/// titled `title`: no border, no system rounding, and per-pixel alpha through
/// blur-behind with an empty region (the classic trick for GL windows). Cheap
/// to call every frame: it only touches a window once.
pub fn clean_window(title: &str) {
    use std::{collections::HashMap, sync::Mutex};
    use windows::Win32::{
        Graphics::{
            Dwm::{DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DwmEnableBlurBehindWindow, DwmSetWindowAttribute},
            Gdi::{CreateRectRgn, DeleteObject},
        },
        UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId},
    };
    static DONE: Mutex<Option<HashMap<String, (isize, std::time::Instant)>>> = Mutex::new(None);
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: lookups and DWM attributes on our own window.
    unsafe {
        let Ok(h) = FindWindowW(None, PCWSTR(t.as_ptr())) else { return };
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid != std::process::id() {
            return;
        }
        // winit keeps WS_CAPTION on borderless windows and hides the frame
        // through WM_NCCALCSIZE; Windows 11 still paints a 1 px line along the
        // top of such windows. A plain popup has no frame to paint.
        {
            use windows::Win32::UI::WindowsAndMessaging::{
                GWL_STYLE, GetWindowLongPtrW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WS_CAPTION, WS_MAXIMIZEBOX,
                WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
            };
            let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
            let frame = (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME).0;
            if style & frame != 0 {
                SetWindowLongPtrW(h, GWL_STYLE, ((style & !frame) | WS_POPUP.0) as isize);
                let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
            }
        }
        let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
        let map = done.get_or_insert_with(HashMap::new);
        // Windows can restore the frame after style changes: re-assert it
        // every couple of seconds (and at once for a new window).
        if map.get(title).is_some_and(|(hw, at)| *hw == h.0 as isize && at.elapsed() < std::time::Duration::from_secs(2)) {
            return;
        }
        map.insert(title.to_owned(), (h.0 as isize, std::time::Instant::now()));
        // winit shifts the client area down one pixel on borderless windows to
        // keep a drop shadow, which leaves a 1 px line along the top. Answer
        // WM_NCCALCSIZE ourselves: the client area is the whole window.
        {
            use windows::Win32::UI::{
                Shell::SetWindowSubclass,
                WindowsAndMessaging::{SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos},
            };
            let _ = SetWindowSubclass(h, Some(no_frame_proc), 0x4D4F, 0);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
        }
        // No open/close fade: a fading launcher looked like a ghost window.
        let on: u32 = 1;
        let _ = DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_TRANSITIONS_FORCEDISABLED, (&on as *const u32).cast(), 4);
        // No non-client rendering at all: no frame, border or system shadow.
        let disabled: u32 = 1; // DWMNCRP_DISABLED
        let _ = DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_NCRENDERING_POLICY, (&disabled as *const u32).cast(), 4);
        let none: u32 = 0xFFFF_FFFE; // DWMWA_COLOR_NONE
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, (&none as *const u32).cast(), 4);
        let corner = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&corner as *const _ as *const u32).cast(), 4);
        let region = CreateRectRgn(0, 0, -1, -1);
        let bb = DWM_BLURBEHIND { dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION, fEnable: true.into(), hRgnBlur: region, fTransitionOnMaximized: false.into() };
        let _ = DwmEnableBlurBehindWindow(h, &bb);
        let _ = DeleteObject(region.into());
    }
}

/// A soft system chime (timer finished).
pub fn chime() {
    use windows::Win32::{System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MB_ICONASTERISK};
    // SAFETY: plays a system sound.
    unsafe {
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}

/// Subclass procedure for Monet's windows: no non-client area at all.
unsafe extern "system" fn no_frame_proc(
    h: windows::Win32::Foundation::HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::{Foundation::LRESULT, UI::{Shell::DefSubclassProc, WindowsAndMessaging::WM_NCCALCSIZE}};
    if msg == WM_NCCALCSIZE && wp.0 != 0 {
        // Leaving the proposed rectangle as is makes the client area the window.
        return LRESULT(0);
    }
    // SAFETY: forwards to the next procedure in the chain (winit's).
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}
