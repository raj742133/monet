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

/// One monitor, in physical pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Screen {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

/// Every monitor, the primary one first.
pub fn screens() -> Vec<Screen> {
    use windows::{
        Win32::{
            Foundation::RECT,
            Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR},
        },
        core::BOOL,
    };
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, r: *mut RECT, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the vector below and `r` the monitor's rectangle,
        // both alive for the whole enumeration.
        unsafe {
            let r = *r;
            (*(out.0 as *mut Vec<Screen>)).push(Screen { left: r.left as f32, top: r.top as f32, width: (r.right - r.left) as f32, height: (r.bottom - r.top) as f32 });
        }
        true.into()
    }
    let mut out: Vec<Screen> = Vec::new();
    // SAFETY: the callback only runs during the call, while `out` is alive.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut out as *mut _ as isize)) };
    if out.is_empty() {
        let (width, height) = screen_size();
        out.push(Screen { left: 0.0, top: 0.0, width, height });
    }
    // The primary monitor is the one at the origin.
    out.sort_by_key(|s| (s.left != 0.0 || s.top != 0.0, s.left as i32, s.top as i32));
    // Test hook: MONET_SPLIT treats the halves of one monitor as two, to try
    // the second dock without a second monitor.
    if out.len() == 1 && std::env::var_os("MONET_SPLIT").is_some() {
        let half = out[0].width / 2.0;
        out[0].width = half;
        out.push(Screen { left: half, ..out[0] });
    }
    out
}

/// With several monitors the front window says nothing about the others: what
/// counts for a dock is the topmost app window on its own monitor. Whether
/// that window reaches into the given rectangle (physical pixels).
pub fn covered_on(at: &Screen, left: f32, top: f32, right: f32, bottom: f32) -> bool {
    use windows::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GW_HWNDNEXT, GetTopWindow, GetWindow, GetWindowRect, IsIconic},
    };
    // SAFETY: plain queries walking the z-order; handles that have gone stale
    // only end the walk.
    unsafe {
        let mut next = GetTopWindow(None).ok();
        while let Some(h) = next.filter(|h| !h.is_invalid()) {
            let mut r = RECT::default();
            if crate::apps::is_app_window(h) && !IsIconic(h).as_bool() && GetWindowRect(h, &mut r).is_ok() {
                let (l, t, rr, b) = (r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
                // Maximised windows spill their invisible border onto the
                // monitor next door: that does not put them there.
                if l + 12.0 < at.left + at.width && rr - 12.0 > at.left && t + 12.0 < at.top + at.height && b - 12.0 > at.top {
                    return l < right && rr > left && t < bottom && b > top;
                }
            }
            next = GetWindow(h, GW_HWNDNEXT).ok();
        }
    }
    false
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
            if pid == std::process::id() && IsWindowVisible(hwnd).as_bool() && !window_title(hwnd).starts_with("Monet widget") {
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

fn window_title(hwnd: windows::Win32::Foundation::HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: the buffer is ours; only called for windows of this process.
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Keeps the desktop widgets right above the desktop icons and under every
/// app, also after "Show desktop" lifts the desktop above other windows.
pub fn settle_widgets() {
    use windows::Win32::{
        Foundation::{HWND, LPARAM, TRUE},
        UI::WindowsAndMessaging::{EnumWindows, FindWindowExW, GW_HWNDPREV, GetWindow, GetWindowThreadProcessId, HWND_BOTTOM, IsWindowVisible, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos},
    };
    use windows::core::BOOL;
    #[derive(Default)]
    struct Scan {
        /// Widgets, each with "an app's window is somewhere below it".
        widgets: Vec<(HWND, bool)>,
        misplaced: Vec<HWND>,
        desktop: Option<HWND>,
    }
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the Scan below, alive for the whole enumeration.
        unsafe {
            let s = &mut *(l.0 as *mut Scan);
            if !IsWindowVisible(hwnd).as_bool() {
                return TRUE;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() && window_title(hwnd).starts_with("Monet widget") {
                if s.desktop.is_some() { s.misplaced.push(hwnd) } else { s.widgets.push((hwnd, false)) }
            } else if s.desktop.is_none() {
                if FindWindowExW(Some(hwnd), None, w!("SHELLDLL_DefView"), None).is_ok_and(|h| !h.is_invalid()) {
                    s.desktop = Some(hwnd);
                } else {
                    s.widgets.iter_mut().for_each(|w| w.1 = true);
                }
            }
        }
        TRUE
    }
    let mut s = Scan::default();
    // SAFETY: the callback only touches `s`; the rest are z-order calls on our own windows.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
        let move_these = s.widgets.iter().filter(|w| w.1).map(|w| w.0).chain(s.misplaced.iter().copied());
        for w in move_these {
            let after = s.desktop.and_then(|d| GetWindow(d, GW_HWNDPREV).ok()).filter(|h| !h.is_invalid());
            if after == Some(w) {
                continue;
            }
            let _ = SetWindowPos(w, Some(after.unwrap_or(HWND_BOTTOM)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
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

/// Set when somebody starts Monet while it is already running.
static KNOCK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// False when another Monet is running (it has been told to show itself).
pub fn first_instance() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError},
        System::Threading::{CreateEventW, SetEvent},
    };
    // SAFETY: a named auto-reset event, kept open for the life of the process.
    unsafe {
        let Ok(e) = CreateEventW(None, false, false, w!(r"Local\MonetShell")) else { return true };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = SetEvent(e);
            let _ = CloseHandle(e);
            // It may be on its way out (an update, a quick restart): take over once it is gone.
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                let Ok(e) = CreateEventW(None, false, false, w!(r"Local\MonetShell")) else { return false };
                if GetLastError() != ERROR_ALREADY_EXISTS {
                    KNOCK.store(e.0 as isize, std::sync::atomic::Ordering::Relaxed);
                    return true;
                }
                let _ = CloseHandle(e);
            }
            return false;
        }
        KNOCK.store(e.0 as isize, std::sync::atomic::Ordering::Relaxed);
    }
    true
}

/// Someone started Monet a second time since the last call.
pub fn knocked() -> bool {
    use windows::Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        System::Threading::WaitForSingleObject,
    };
    let e = KNOCK.load(std::sync::atomic::Ordering::Relaxed);
    // SAFETY: our own event handle; a zero timeout never blocks.
    e != 0 && unsafe { WaitForSingleObject(HANDLE(e as *mut _), 0) } == WAIT_OBJECT_0
}

/// Waits until the taskbar exists, so its real settings can be read.
pub fn wait_for_explorer(limit: std::time::Duration) {
    let t = std::time::Instant::now();
    while taskbar_windows().is_empty() && t.elapsed() < limit {
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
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
/// The left mouse button is down (anywhere).
pub fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    // SAFETY: reads the key state.
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

pub fn cursor() -> (f32, f32) {
    use windows::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut pt = POINT::default();
    // SAFETY: writes into a local.
    let _ = unsafe { GetCursorPos(&mut pt) };
    (pt.x as f32, pt.y as f32)
}

/// Whether the foreground window (not Monet's, not the desktop) covers the
/// given physical-pixel rectangle, or fills the screen.
/// None while focus is in between windows, or on one of our own: the caller
/// keeps its last answer then.
pub fn foreground_covers(left: f32, top: f32, right: f32, bottom: f32) -> Option<bool> {
    use windows::Win32::{
        Foundation::RECT,
        UI::WindowsAndMessaging::{GW_HWNDNEXT, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic},
    };
    // SAFETY: plain queries on the foreground handle and the ones below it.
    unsafe {
        let mut h = GetForegroundWindow();
        if h.is_invalid() {
            return None;
        }
        // One of Monet's own windows has focus: what counts is the app under it.
        let mut owner = 0u32;
        GetWindowThreadProcessId(h, Some(&mut owner));
        if owner == std::process::id() {
            while !crate::apps::is_app_window(h) {
                match GetWindow(h, GW_HWNDNEXT) {
                    Ok(next) if !next.is_invalid() => h = next,
                    _ => return Some(false),
                }
            }
        }
        if IsIconic(h).as_bool() {
            return Some(false);
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(h, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return Some(false);
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() {
            return Some(false);
        }
        Some((r.left as f32) < right && (r.right as f32) > left && (r.top as f32) < bottom && (r.bottom as f32) > top)
    }
}

/// Watches the pointer and the front window on a small thread and calls
/// `wake` only when they matter to the shell: the pointer is moving near the
/// top or bottom edge, or another window came to the front or moved. The
/// interface used to redraw 16 times a second just to find this out.
pub fn start_pulse(wake: impl Fn() + Send + 'static) {
    use std::time::{Duration, Instant};
    use windows::Win32::{
        Foundation::RECT,
        UI::{
            HiDpi::GetDpiForSystem,
            WindowsAndMessaging::{GetForegroundWindow, GetWindowRect},
        },
    };
    std::thread::spawn(move || {
        let mut last = ((-1.0, -1.0), 0isize, RECT::default());
        // Keeps the shell lively for a moment after the last change, for
        // everything that waits a few hundred milliseconds (dwell, linger).
        let mut until = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(30));
            // SAFETY: plain queries; the rectangle is a live local.
            let (scale, front, rect) = unsafe {
                let f = GetForegroundWindow();
                let mut r = RECT::default();
                let _ = GetWindowRect(f, &mut r);
                (GetDpiForSystem() as f32 / 96.0, f.0 as isize, r)
            };
            let at = cursor();
            let all = screens();
            let near = |(x, y): (f32, f32)| all.iter().any(|s| x >= s.left && x < s.left + s.width && y >= s.top && y < s.top + s.height && (y <= s.top + 56.0 * scale || y >= s.top + s.height - 150.0 * scale));
            let moved = at != last.0 && (near(at) || near(last.0));
            if moved || front != last.1 || rect != last.2 {
                until = Instant::now() + Duration::from_millis(900);
            }
            last = (at, front, rect);
            if Instant::now() < until {
                wake();
            }
        }
    });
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
        if style & WS_EX_NOACTIVATE.0 as isize == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        }
        true
    }
}

/// Brings this process's window titled `title` to the foreground, even when
/// another app holds it (Windows refuses plain SetForegroundWindow then): the
/// foreground thread's input is attached to ours for the switch.
pub fn force_foreground(title: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a plain lookup by title.
    let found = unsafe { FindWindowW(None, PCWSTR(t.as_ptr())) };
    found.is_ok_and(|h| bring_forward(h.0 as isize))
}

/// The same for any window, restoring it first when it is minimized.
pub fn bring_forward(hwnd: isize) -> bool {
    use windows::Win32::{
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow},
        },
    };
    let h = windows::Win32::Foundation::HWND(hwnd as *mut _);
    // SAFETY: plain Win32 calls on a handle that may have gone stale; the
    // thread input is detached again before returning.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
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

/// Paints the system title bar of one of our normal windows in the theme's
/// own colours, so it reads as part of the page below it.
pub fn title_colors(title: &str, bg: eframe::egui::Color32, fg: eframe::egui::Color32) {
    use windows::Win32::{
        Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        UI::WindowsAndMessaging::FindWindowW,
    };
    static LAST: std::sync::Mutex<(isize, u32)> = std::sync::Mutex::new((0, 0));
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let rgb = |c: eframe::egui::Color32| u32::from(c.r()) | u32::from(c.g()) << 8 | u32::from(c.b()) << 16;
    // SAFETY: a lookup and DWM attributes on our own window.
    unsafe {
        let Ok(h) = FindWindowW(None, PCWSTR(t.as_ptr())) else { return };
        let want = (h.0 as isize, rgb(bg));
        if let Ok(mut last) = LAST.lock() {
            if *last == want {
                return;
            }
            *last = want;
        }
        let dark = i32::from(bg.intensity() < 0.5);
        let _ = DwmSetWindowAttribute(h, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), 4);
        for (attr, color) in [(DWMWA_CAPTION_COLOR, bg), (DWMWA_TEXT_COLOR, fg), (DWMWA_BORDER_COLOR, bg)] {
            let v = rgb(color);
            let _ = DwmSetWindowAttribute(h, attr, (&raw const v).cast(), 4);
        }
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
        // Once per window: re-applying the frame change and blur every few
        // seconds made Windows repaint the window, a visible flicker. (The
        // style check above still catches a frame coming back.)
        if map.get(title).is_some_and(|(hw, _)| *hw == h.0 as isize) {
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
    use windows::Win32::{
        Foundation::LRESULT,
        UI::{
            Shell::DefSubclassProc,
            WindowsAndMessaging::{GWL_STYLE, STYLESTRUCT, WM_NCCALCSIZE, WM_STYLECHANGING, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME},
        },
    };
    // winit re-applies the caption/frame style whenever a window is shown:
    // refuse it, or a title bar flashes for a frame.
    if msg == WM_STYLECHANGING && wp.0 as i32 == GWL_STYLE.0 && lp.0 != 0 {
        // SAFETY: for this message lParam points to a STYLESTRUCT.
        let st = unsafe { &mut *(lp.0 as *mut STYLESTRUCT) };
        let frame = (WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_THICKFRAME).0;
        st.styleNew = (st.styleNew & !frame) | WS_POPUP.0;
    }
    // Losing or gaining focus (a new window of ours opening) made Windows
    // paint a title bar over the top of the window for a frame: no
    // non-client painting at all, and no caption redraw on activation.
    const WM_NCPAINT: u32 = 0x0085;
    const WM_NCACTIVATE: u32 = 0x0086;
    if msg == WM_NCPAINT {
        return LRESULT(0);
    }
    if msg == WM_NCACTIVATE {
        // SAFETY: lParam -1 tells the default handler not to repaint the frame.
        return unsafe { DefSubclassProc(h, msg, wp, windows::Win32::Foundation::LPARAM(-1)) };
    }
    if msg == WM_NCCALCSIZE && wp.0 != 0 {
        // Leaving the proposed rectangle as is makes the client area the window.
        return LRESULT(0);
    }
    // SAFETY: forwards to the next procedure in the chain (winit's).
    unsafe { DefSubclassProc(h, msg, wp, lp) }
}

/// Window layouts for snapping.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Left,
    Right,
    Top,
    Bottom,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    LeftThird,
    CenterThird,
    RightThird,
    LeftTwoThirds,
    RightTwoThirds,
    Maximize,
    Center,
}

impl Layout {
    /// The layout's rectangle as fractions of the work area: x, y, w, h.
    pub fn frac(self) -> (f32, f32, f32, f32) {
        let t = 1.0 / 3.0;
        match self {
            Layout::Left => (0.0, 0.0, 0.5, 1.0),
            Layout::Right => (0.5, 0.0, 0.5, 1.0),
            Layout::Top => (0.0, 0.0, 1.0, 0.5),
            Layout::Bottom => (0.0, 0.5, 1.0, 0.5),
            Layout::TopLeft => (0.0, 0.0, 0.5, 0.5),
            Layout::TopRight => (0.5, 0.0, 0.5, 0.5),
            Layout::BottomLeft => (0.0, 0.5, 0.5, 0.5),
            Layout::BottomRight => (0.5, 0.5, 0.5, 0.5),
            Layout::LeftThird => (0.0, 0.0, t, 1.0),
            Layout::CenterThird => (t, 0.0, t, 1.0),
            Layout::RightThird => (2.0 * t, 0.0, t, 1.0),
            Layout::LeftTwoThirds => (0.0, 0.0, 2.0 * t, 1.0),
            Layout::RightTwoThirds => (t, 0.0, 2.0 * t, 1.0),
            Layout::Maximize => (0.0, 0.0, 1.0, 1.0),
            Layout::Center => (0.15, 0.1, 0.7, 0.8),
        }
    }
}

/// Target rectangle (left, top, right, bottom) for a layout in a work area,
/// with an even gap around and between windows.
pub fn layout_rect(work: (i32, i32, i32, i32), l: Layout, gap: i32) -> (i32, i32, i32, i32) {
    let (wl, wt, wr, wb) = work;
    let (w, h) = ((wr - wl) as f32, (wb - wt) as f32);
    let (fx, fy, fw, fh) = l.frac();
    let mut r = (wl + (fx * w).round() as i32, wt + (fy * h).round() as i32, wl + ((fx + fw) * w).round() as i32, wt + ((fy + fh) * h).round() as i32);
    // Full gap at screen edges, half between neighbours.
    let half = gap / 2;
    r.0 += if r.0 == wl { gap } else { half };
    r.1 += if r.1 == wt { gap } else { half };
    r.2 -= if r.2 == wr { gap } else { half };
    r.3 -= if r.3 == wb { gap } else { half };
    r
}

/// Moves the window into a layout on its monitor.
pub fn snap(hwnd: isize, l: Layout) {
    use windows::Win32::{
        Foundation::{HWND, RECT},
        Graphics::{
            Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
            Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        },
        UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsZoomed, SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, ShowWindow},
    };
    let h = HWND(hwnd as *mut _);
    // SAFETY: plain Win32 calls on a handle that may have gone stale.
    unsafe {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() {
            return;
        }
        if l == Layout::Maximize {
            let _ = ShowWindow(h, SW_MAXIMIZE);
            return;
        }
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let w = mi.rcWork;
        let (l_, t, r, b) = layout_rect((w.left, w.top, w.right, w.bottom), l, 8);
        // Windows 10/11 windows carry invisible resize borders: aim the
        // visible frame, not the outer rectangle, at the target.
        let mut outer = RECT::default();
        let mut frame = RECT::default();
        let _ = GetWindowRect(h, &mut outer);
        let ok = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&mut frame as *mut RECT).cast(), std::mem::size_of::<RECT>() as u32).is_ok();
        let (dl, dt, dr, db) = if ok { (frame.left - outer.left, frame.top - outer.top, outer.right - frame.right, outer.bottom - frame.bottom) } else { (0, 0, 0, 0) };
        let _ = SetWindowPos(h, None, l_ - dl, t - dt, (r - l_) + dl + dr, (b - t) + dt + db, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The foreground window, unless it is one of Monet's or the desktop.
pub fn foreground_app() -> Option<isize> {
    use windows::Win32::UI::WindowsAndMessaging::{GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries.
    unsafe {
        let h = GetForegroundWindow();
        if h.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let mut buf = [0u16; 64];
        let n = GetClassNameW(h, &mut buf);
        let class = String::from_utf16_lossy(&buf[..n as usize]);
        (!matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd")).then_some(h.0 as isize)
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    #[test]
    fn rects() {
        let work = (0, 0, 1920, 1080);
        assert_eq!(layout_rect(work, Layout::Left, 8), (8, 8, 956, 1072));
        assert_eq!(layout_rect(work, Layout::Right, 8), (964, 8, 1912, 1072));
        assert_eq!(layout_rect(work, Layout::BottomRight, 8), (964, 544, 1912, 1072));
        assert_eq!(layout_rect(work, Layout::CenterThird, 0), (640, 0, 1280, 1080));
    }
}

/// Keeps the PC and display awake while on (held by the calling thread,
/// which for Monet is the UI thread that lives as long as the app).
pub fn keep_awake(on: bool) {
    use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    // SAFETY: plain call; ES_CONTINUOUS alone clears the request.
    unsafe {
        SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED } else { ES_CONTINUOUS });
    }
}
