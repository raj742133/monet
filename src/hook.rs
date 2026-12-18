//! Global shortcuts. Monet owns the Windows key:
//!
//! - Win tapped alone opens Monet's launcher (Windows' Start menu and search never see it).
//! - Win+S opens the launcher; Win+N and Win+A open the notification shade.
//! - Every other Win+key shortcut (Win+E, Win+D, Win+Shift+S, ...) still reaches Windows.
//!
//! The hook runs in a helper process (`monet --hook <pid>`): Windows does not
//! call a low-level hook for keys going to a window of the hook's own process,
//! so a hook inside Monet would miss the Win key whenever Monet's launcher or
//! dock was in front. The helper writes one byte per shortcut to its stdout.
//!
//! A low-level keyboard hook on its own thread swallows the Win key when it
//! goes down. If another key follows, the hook replays Win-down followed by
//! that key (marked so it does not see them again), so Windows gets the
//! shortcut. If Win goes up alone, Windows never saw it, so no Start menu opens.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    thread,
};

use eframe::egui;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LWIN, VK_RWIN},
        WindowsAndMessaging::{CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP},
    },
};

/// dwExtraInfo of keys the hook replays itself: passed through untouched.
const PASS: usize = 0x4D4F_4E50;
/// dwExtraInfo the test scripts in tools/ use: treated as physical keys.
pub const TEST: usize = 0x4D4F_4E54;

pub const LAUNCHER: u8 = 1;
pub const PANEL: u8 = 2;

static ACTIONS: AtomicU8 = AtomicU8::new(0);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_SENT: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
static WIN_VK: AtomicU32 = AtomicU32::new(0);
static SWALLOWED: AtomicU32 = AtomicU32::new(0);
static CTX: OnceLock<egui::Context> = OnceLock::new();
pub static CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static TICKS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DEBUG: AtomicBool = AtomicBool::new(false);
static LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Debug key log lines collected by the hook (it must not do file I/O itself).
pub fn take_log() -> Vec<String> {
    LOG.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}

/// Shortcuts pressed since the last call (`LAUNCHER`, `PANEL` bits).
pub fn take() -> u8 {
    ACTIONS.swap(0, Ordering::AcqRel)
}

static OUT: OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<u8>>> = OnceLock::new();

fn fire(action: u8) {
    if let Some(out) = OUT.get() {
        // Helper process: hand it to the writer thread (no I/O in the hook).
        if let Ok(tx) = out.lock() {
            let _ = tx.send(action);
        }
        return;
    }
    ACTIONS.fetch_or(action, Ordering::AcqRel);
    if let Some(ctx) = CTX.get() {
        ctx.request_repaint();
    }
}

fn key(vk: u32, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32 {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk as u16), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: PASS } },
    }
}

static SENDER: OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Vec<INPUT>>>> = OnceLock::new();

/// Injects keys from a separate thread. Injecting inside the hook procedure
/// would run the injected keys through this same, still busy, hook: Windows
/// then times the hook out and, after a few times, silently removes it.
fn send(inputs: &[INPUT]) {
    if cfg!(test) {
        return;
    }
    let tx = SENDER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Vec<INPUT>>();
        let _ = thread::Builder::new().name("monet-keys".into()).spawn(move || {
            for batch in rx {
                // SAFETY: a slice of fully initialised INPUT structs.
                unsafe {
                    SendInput(&batch, size_of::<INPUT>() as i32);
                }
            }
        });
        std::sync::Mutex::new(tx)
    });
    if let Ok(tx) = tx.lock() {
        let _ = tx.send(inputs.to_vec());
    }
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a KBDLLHOOKSTRUCT.
    unsafe {
        CALLS.fetch_add(1, Ordering::Relaxed);
        if code < 0 {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
        if injected && info.dwExtraInfo != TEST {
            return CallNextHookEx(None, code, wparam, lparam);
        }
        let swallow = handle(info.vkCode, wparam.0 as u32);
        if DEBUG.load(Ordering::Relaxed)
            && let Ok(mut log) = LOG.lock()
        {
            log.push(format!("vk={:#x} msg={:#x} injected={injected} extra={:#x} swallow={swallow}", info.vkCode, wparam.0, info.dwExtraInfo));
        }
        if swallow {
            return LRESULT(1);
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

/// Returns true when the key event is swallowed.
fn handle(vk: u32, msg: u32) -> bool {
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    let is_win = vk == VK_LWIN.0 as u32 || vk == VK_RWIN.0 as u32;
    if is_win {
        if down {
            if !WIN_DOWN.swap(true, Ordering::AcqRel) {
                COMBO.store(false, Ordering::Release);
                WIN_SENT.store(false, Ordering::Release);
                WIN_VK.store(vk, Ordering::Release);
            }
            return true;
        }
        if up {
            if !WIN_DOWN.swap(false, Ordering::AcqRel) {
                // A release whose press this hook never saw: not ours.
                return false;
            }
            if WIN_SENT.swap(false, Ordering::AcqRel) {
                send(&[key(WIN_VK.load(Ordering::Acquire), true)]);
            } else if !COMBO.load(Ordering::Acquire) {
                // An unassigned key gives this process the last input
                // event, which lets the launcher take the foreground.
                send(&[key(0xE8, false), key(0xE8, true)]);
                fire(LAUNCHER);
            }
            return true;
        }
        return false;
    }
    if WIN_DOWN.load(Ordering::Acquire) && down {
        COMBO.store(true, Ordering::Release);
        let own = match vk {
            0x4E | 0x41 => Some(PANEL), // N, A
            0x53 => Some(LAUNCHER),     // S
            _ => None,
        };
        if let Some(action) = own
            && !WIN_SENT.load(Ordering::Acquire)
        {
            SWALLOWED.store(vk, Ordering::Release);
            send(&[key(0xE8, false), key(0xE8, true)]);
            fire(action);
            return true;
        }
        if !WIN_SENT.swap(true, Ordering::AcqRel) {
            // Replay Win, then this key, so Windows sees the shortcut in order.
            send(&[key(WIN_VK.load(Ordering::Acquire), false), key(vk, false)]);
            return true;
        }
        return false;
    }
    if up && SWALLOWED.load(Ordering::Acquire) == vk {
        SWALLOWED.store(0, Ordering::Release);
        return true;
    }
    false
}

/// In Monet: starts the helper process and turns its bytes into actions.
/// Falls back to an in-process hook if the helper cannot start.
pub fn start(ctx: egui::Context) {
    use std::{io::Read, os::windows::process::CommandExt, process::{Command, Stdio}};
    let _ = CTX.set(ctx);
    let child = std::env::current_exe().ok().and_then(|exe| {
        Command::new(exe)
            .args(["--hook", &std::process::id().to_string()])
            .stdout(Stdio::piped())
            .stdin(Stdio::null())
            .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
            .spawn()
            .ok()
    });
    let Some(mut child) = child else {
        let _ = thread::Builder::new().name("monet-hook".into()).spawn(|| hook_loop(None));
        return;
    };
    let Some(mut out) = child.stdout.take() else { return };
    let _ = HELPER.set(std::sync::Mutex::new(child));
    let _ = thread::Builder::new().name("monet-hook-reader".into()).spawn(move || {
        let mut buf = [0u8; 16];
        while let Ok(n) = out.read(&mut buf) {
            if n == 0 {
                break;
            }
            for &b in &buf[..n] {
                ACTIONS.fetch_or(b & (LAUNCHER | PANEL), Ordering::AcqRel);
            }
            if let Some(ctx) = CTX.get() {
                ctx.request_repaint();
            }
        }
    });
}

static HELPER: OnceLock<std::sync::Mutex<std::process::Child>> = OnceLock::new();

/// Ends the helper process (Monet is exiting).
pub fn stop() {
    if let Some(h) = HELPER.get()
        && let Ok(mut c) = h.lock()
    {
        let _ = c.kill();
    }
}

/// The helper process: runs the hook until Monet (`parent`) exits.
pub fn run_helper(parent: u32) -> ! {
    use std::io::Write;
    DEBUG.store(std::env::var_os("MONET_DEBUG").is_some(), Ordering::Relaxed);
    let (tx, rx) = std::sync::mpsc::channel::<u8>();
    let _ = OUT.set(std::sync::Mutex::new(tx));
    let _ = thread::Builder::new().name("monet-hook-writer".into()).spawn(move || {
        let mut stdout = std::io::stdout();
        for action in rx {
            // This process sent the last input, so it may hand Monet the foreground.
            // SAFETY: plain call.
            let _ = unsafe { windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(parent) };
            if stdout.write_all(&[action]).and_then(|_| stdout.flush()).is_err() {
                std::process::exit(0);
            }
        }
    });
    hook_loop(Some(parent));
    std::process::exit(0)
}

fn parent_alive(pid: u32) -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, WAIT_TIMEOUT},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };
    // SAFETY: the handle is closed before returning.
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        let _ = CloseHandle(h);
        alive
    }
}

fn hook_loop(parent: Option<u32>) {
    use windows::Win32::UI::WindowsAndMessaging::{SetTimer, UnhookWindowsHookEx, WM_TIMER};
    let install = || {
        // SAFETY: the hook procedure is a plain function.
        unsafe {
            let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok().map(|m| windows::Win32::Foundation::HINSTANCE(m.0));
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module, 0)
        }
    };
    let mut hook = match install() {
        Ok(h) => h,
        Err(e) => {
            let _ = std::fs::write(std::env::temp_dir().join("monet-hook.log"), format!("hook failed: {e:?}"));
            return;
        }
    };
    let _ = std::fs::write(std::env::temp_dir().join("monet-hook.log"), format!("hook installed (helper: {})", parent.is_some()));
    // SAFETY: a thread timer; its messages arrive in this loop.
    unsafe {
        SetTimer(None, 0, 1000, None);
    }
    let mut msg = MSG::default();
    let mut ticks = 0u32;
    // SAFETY: the standard message loop that keeps the hook alive.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER {
                ticks += 1;
                TICKS.fetch_add(1, Ordering::Relaxed);
                if let Some(pid) = parent
                    && !parent_alive(pid)
                {
                    return;
                }
                let lines = take_log();
                if !lines.is_empty() {
                    use std::io::Write;
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-keys.log")) {
                        for l in lines {
                            let _ = writeln!(f, "{l}");
                        }
                    }
                }
                // Windows silently drops a hook that once answers too slowly,
                // so it is put back every few seconds.
                if ticks % 5 == 0 && !WIN_DOWN.load(Ordering::Acquire) {
                    if let Ok(new) = install() {
                        let _ = UnhookWindowsHookEx(hook);
                        hook = new;
                    }
                }
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reset() {
        WIN_DOWN.store(false, Ordering::Release);
        WIN_SENT.store(false, Ordering::Release);
        COMBO.store(false, Ordering::Release);
        SWALLOWED.store(0, Ordering::Release);
        ACTIONS.store(0, Ordering::Release);
    }

    // One test (they share the hook's statics).
    #[test]
    fn win_key_state_machine() {
        let win = VK_LWIN.0 as u32;
        // Tap: swallowed, launcher fires.
        reset();
        assert!(handle(win, WM_KEYDOWN));
        assert!(handle(win, WM_KEYUP));
        assert_eq!(take(), LAUNCHER);
        // Win+N: both swallowed, shade fires, no launcher on release.
        reset();
        assert!(handle(win, WM_KEYDOWN));
        assert!(handle(0x4E, WM_KEYDOWN));
        assert!(handle(0x4E, WM_KEYUP));
        assert!(handle(win, WM_KEYUP));
        assert_eq!(take(), PANEL);
        // Win+E: the E press is replayed with Win (swallowed here), its release passes.
        reset();
        assert!(handle(win, WM_KEYDOWN));
        assert!(handle(0x45, WM_KEYDOWN));
        assert!(WIN_SENT.load(Ordering::Acquire));
        assert!(!handle(0x45, WM_KEYUP));
        assert!(handle(win, WM_KEYUP));
        assert_eq!(take(), 0);
        // A release without a press passes through and opens nothing.
        reset();
        assert!(!handle(win, WM_KEYUP));
        assert_eq!(take(), 0);
    }
}
