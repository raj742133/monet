//! Global shortcuts. Monet owns the Windows key:
//!
//! - Win tapped alone opens Monet's launcher (Windows' Start menu and search never see it).
//! - Win+S opens the launcher; Win+N and Win+A open the notification shade.
//! - The volume keys are Monet's, so the island shows the level instead of
//!   Windows' own pop-up.
//! - Alt+Tab is Monet's switcher (Shift and the arrows move, Esc gives up).
//!   Windows keeps its own over a full-screen game, or while Monet is stuck.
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
        atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, Ordering},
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
const VOLUME_UP: u8 = 4;
const VOLUME_DOWN: u8 = 8;
const MUTE: u8 = 16;
const SWITCH_NEXT: u8 = 32;
const SWITCH_PREV: u8 = 33;
const SWITCH_PICK: u8 = 34;
const SWITCH_DROP: u8 = 35;

static ACTIONS: AtomicU8 = AtomicU8::new(0);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_SENT: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
static WIN_VK: AtomicU32 = AtomicU32::new(0);
static SWALLOWED: AtomicU32 = AtomicU32::new(0);
static CTX: OnceLock<egui::Context> = OnceLock::new();
/// Volume key presses and mute toggles not yet applied.
static STEPS: AtomicI32 = AtomicI32::new(0);
static MUTES: AtomicU8 = AtomicU8::new(0);
static MUTE_HELD: AtomicBool = AtomicBool::new(false);
/// In the hook: an Alt+Tab is under way, and which of its keys are held.
static SWITCHING: AtomicBool = AtomicBool::new(false);
static SWITCH_HELD: AtomicU8 = AtomicU8::new(0);
/// In the hook: Alt+Tab is Windows' for now.
static LEAVE_ALT_TAB: AtomicBool = AtomicBool::new(false);
/// In Monet: what `take_switch` has not collected yet.
static PRESSES: AtomicU32 = AtomicU32::new(0);
static TURNS: AtomicI32 = AtomicI32::new(0);
static END: AtomicU8 = AtomicU8::new(0);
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

/// Volume presses since the last call (up minus down), and whether mute flipped.
pub fn take_volume() -> (i32, bool) {
    (STEPS.swap(0, Ordering::AcqRel), MUTES.swap(0, Ordering::AcqRel) & 1 == 1)
}

/// What Alt+Tab did since the last call.
#[derive(Default, Debug, PartialEq)]
pub struct Switch {
    pub presses: u32,
    /// Places to move along (negative with Shift).
    pub turns: i32,
    /// Alt was let go (`Some(true)`) or Esc pressed (`Some(false)`).
    pub end: Option<bool>,
}

pub fn take_switch() -> Switch {
    let end = END.swap(0, Ordering::AcqRel);
    Switch { presses: PRESSES.swap(0, Ordering::AcqRel), turns: TURNS.swap(0, Ordering::AcqRel), end: (end != 0).then_some(end == 1) }
}

/// Notes an action for `take` / `take_volume` / `take_switch`. Volume presses are counted, so
/// a held key does not collapse into one step.
fn record(action: u8) {
    match action {
        VOLUME_UP => {
            STEPS.fetch_add(1, Ordering::AcqRel);
        }
        VOLUME_DOWN => {
            STEPS.fetch_sub(1, Ordering::AcqRel);
        }
        MUTE => {
            MUTES.fetch_add(1, Ordering::AcqRel);
        }
        SWITCH_NEXT | SWITCH_PREV => {
            PRESSES.fetch_add(1, Ordering::AcqRel);
            TURNS.fetch_add(if action == SWITCH_NEXT { 1 } else { -1 }, Ordering::AcqRel);
        }
        SWITCH_PICK => END.store(1, Ordering::Release),
        SWITCH_DROP => END.store(2, Ordering::Release),
        other => {
            ACTIONS.fetch_or(other & (LAUNCHER | PANEL), Ordering::AcqRel);
        }
    }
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
    record(action);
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
    // Volume mute, down and up (VK_VOLUME_*).
    if (0xAD..=0xAF).contains(&vk) {
        if down {
            if WIN_DOWN.load(Ordering::Acquire) {
                COMBO.store(true, Ordering::Release);
            }
            match vk {
                0xAF => fire(VOLUME_UP),
                0xAE => fire(VOLUME_DOWN),
                // Holding the mute key must not flip it back and forth.
                _ if !MUTE_HELD.swap(true, Ordering::AcqRel) => fire(MUTE),
                _ => {}
            }
        } else if up && vk == 0xAD {
            MUTE_HELD.store(false, Ordering::Release);
        }
        return down || up;
    }
    if let Some(swallow) = switcher_key(vk, msg) {
        return swallow;
    }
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

#[cfg(not(test))]
fn shift_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    // SAFETY: plain call.
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}

#[cfg(test)]
fn shift_down() -> bool {
    tests::SHIFT.load(Ordering::Acquire)
}

/// Alt+Tab. With Alt held Windows sends Tab as a system key; with Ctrl held
/// too it does not, so Ctrl+Alt+Tab stays Windows'. `None`: not the switcher's.
fn switcher_key(vk: u32, msg: u32) -> Option<bool> {
    let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let bit: u8 = match vk {
        0x09 => 1, // Tab
        0x1B => 2, // Esc
        0x25 => 4, // Left
        0x27 => 8, // Right
        0x12 | 0xA4 | 0xA5 => {
            // Alt itself always reaches Windows, or it would stay held there.
            if !down && SWITCHING.swap(false, Ordering::AcqRel) {
                fire(SWITCH_PICK);
            }
            return None;
        }
        _ => return None,
    };
    if !down {
        return (SWITCH_HELD.fetch_and(!bit, Ordering::AcqRel) & bit != 0).then_some(true);
    }
    if msg != WM_SYSKEYDOWN {
        // No Alt: if a switch was under way, its release went unseen.
        SWITCHING.store(false, Ordering::Release);
        return None;
    }
    if WIN_DOWN.load(Ordering::Acquire) {
        return None;
    }
    let switching = SWITCHING.load(Ordering::Acquire);
    match vk {
        0x09 => {
            if !switching {
                if LEAVE_ALT_TAB.load(Ordering::Acquire) {
                    return None;
                }
                SWITCHING.store(true, Ordering::Release);
                // A key between Alt's press and release keeps the release
                // from opening the menu of the app in front.
                send(&[key(0xE8, false), key(0xE8, true)]);
            }
            fire(if shift_down() { SWITCH_PREV } else { SWITCH_NEXT });
        }
        _ if !switching => return None,
        0x1B => {
            SWITCHING.store(false, Ordering::Release);
            fire(SWITCH_DROP);
        }
        0x25 => fire(SWITCH_PREV),
        _ => fire(SWITCH_NEXT),
    }
    SWITCH_HELD.fetch_or(bit, Ordering::AcqRel);
    Some(true)
}

/// A full-screen game draws over every window, so its player needs Windows' switcher.
fn full_screen_game() -> bool {
    use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    // SAFETY: plain call.
    unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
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
        LEAVE_ALT_TAB.store(!crate::apps::load_config().alt_tab, Ordering::Release);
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
                record(b);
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
    let _ = thread::Builder::new().name("monet-watch".into()).spawn(move || Watch::run(parent));
    hook_loop(Some(parent));
    std::process::exit(0)
}

/// Watches Monet from outside: with the taskbar hidden, a frozen or crashed
/// Monet would leave no way to reach anything, so it is brought back.
struct Watch {
    pid: u32,
    handle: windows::Win32::Foundation::HANDLE,
    hung: u32,
}

impl Watch {
    fn new(pid: u32) -> Self {
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
        // SAFETY: plain call; the handle lives as long as this process.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid) }.unwrap_or_default();
        Self { pid, handle, hung: 0 }
    }

    /// Runs on its own thread: asking a frozen window waits for it, and the
    /// keyboard hook next door must never wait.
    fn run(pid: u32) {
        let mut watch = Self::new(pid);
        let (mut wanted, mut rounds) = (true, 0u32);
        while watch.tick() {
            // The setting is read from disk, so a change takes a few seconds.
            if rounds % 3 == 0 {
                wanted = crate::apps::load_config().alt_tab;
            }
            rounds = rounds.wrapping_add(1);
            LEAVE_ALT_TAB.store(!wanted || watch.hung > 0 || full_screen_game(), Ordering::Release);
            thread::sleep(std::time::Duration::from_secs(1));
        }
        std::process::exit(0);
    }

    /// Returns false once Monet is gone.
    fn tick(&mut self) -> bool {
        use windows::Win32::{Foundation::WAIT_TIMEOUT, System::Threading::{GetExitCodeProcess, TerminateProcess, WaitForSingleObject}};
        // SAFETY: calls on a handle this struct owns.
        unsafe {
            if self.handle.is_invalid() {
                return false;
            }
            if WaitForSingleObject(self.handle, 0) != WAIT_TIMEOUT {
                let mut code = 0u32;
                let _ = GetExitCodeProcess(self.handle, &mut code);
                if code != 0 {
                    crate::shell::restore_taskbar();
                    if crashed(code) {
                        revive("crashed");
                    }
                }
                return false;
            }
            self.hung = if window_hung(self.pid) { self.hung + 1 } else { 0 };
            // Five silent rounds of two seconds each: more than any real work takes.
            if self.hung >= 5 {
                let _ = TerminateProcess(self.handle, 1);
                let _ = WaitForSingleObject(self.handle, 3000);
                crate::shell::restore_taskbar();
                revive("froze");
                return false;
            }
        }
        true
    }
}

/// Whether an exit code means the program fell over (a Rust panic or a
/// Windows exception) rather than being closed or ended by someone.
fn crashed(code: u32) -> bool {
    code == 101 || (0xC000_0000..0xFFFF_0000).contains(&code) && code != 0xC000_013A && code != 0xC000_0142
}

fn window_hung(pid: u32) -> bool {
    use windows::{
        Win32::{
            Foundation::{HWND, LPARAM, WPARAM},
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SMTO_BLOCK, SendMessageTimeoutW, WM_NULL},
        },
        core::BOOL,
    };
    unsafe extern "system" fn each(hwnd: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `(u32, bool)` below, alive during the enumeration.
        unsafe {
            let state = &mut *(l.0 as *mut (u32, bool));
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == state.0 && IsWindowVisible(hwnd).as_bool() {
                // All windows live on one thread, so the first one speaks for all.
                state.1 = SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_BLOCK, 2000, None).0 == 0;
                return false.into();
            }
        }
        true.into()
    }
    let mut state = (pid, false);
    // SAFETY: `state` outlives the synchronous call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut state as *mut _ as isize));
    }
    state.1
}

/// Starts Monet again, unless that was already tried a moment ago.
fn revive(why: &str) {
    let mark = std::env::temp_dir().join("monet-revived.txt");
    let recent = std::fs::metadata(&mark).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e.as_secs() < 90);
    let _ = std::fs::write(&mark, why);
    if !recent && let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).spawn();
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

    pub static SHIFT: AtomicBool = AtomicBool::new(false);

    fn reset() {
        SHIFT.store(false, Ordering::Release);
        SWITCHING.store(false, Ordering::Release);
        SWITCH_HELD.store(0, Ordering::Release);
        LEAVE_ALT_TAB.store(false, Ordering::Release);
        take_switch();
        WIN_DOWN.store(false, Ordering::Release);
        WIN_SENT.store(false, Ordering::Release);
        COMBO.store(false, Ordering::Release);
        SWALLOWED.store(0, Ordering::Release);
        ACTIONS.store(0, Ordering::Release);
        MUTE_HELD.store(false, Ordering::Release);
        take_volume();
    }

    #[test]
    fn only_real_crashes_revive() {
        assert!(crashed(101) && crashed(0xC000_0005) && crashed(0xC000_0409));
        // Task Manager, Stop-Process and Ctrl+C are someone's choice.
        assert!(!crashed(1) && !crashed(u32::MAX) && !crashed(0xC000_013A));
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
        // Volume keys are swallowed and counted; a held mute key flips once.
        reset();
        assert!(handle(0xAF, WM_KEYDOWN) && handle(0xAF, WM_KEYDOWN) && handle(0xAF, WM_KEYDOWN));
        assert!(handle(0xAE, WM_KEYDOWN));
        assert!(handle(0xAD, WM_KEYDOWN) && handle(0xAD, WM_KEYDOWN) && handle(0xAD, WM_KEYUP));
        assert_eq!(take_volume(), (2, true));
        assert_eq!(take_volume(), (0, false));
        assert_eq!(take(), 0);
        // Alt+Tab: Tab is swallowed and counted, Alt is not, its release picks.
        let (tab, alt, esc) = (0x09, 0xA4, 0x1B);
        reset();
        assert!(!handle(alt, WM_SYSKEYDOWN));
        assert!(handle(tab, WM_SYSKEYDOWN) && handle(tab, WM_SYSKEYUP));
        assert!(handle(tab, WM_SYSKEYDOWN) && handle(tab, WM_SYSKEYUP));
        SHIFT.store(true, Ordering::Release);
        assert!(handle(tab, WM_SYSKEYDOWN) && handle(tab, WM_SYSKEYUP));
        assert_eq!(take_switch(), Switch { presses: 3, turns: 1, end: None });
        assert!(!handle(alt, WM_KEYUP));
        assert_eq!(take_switch(), Switch { presses: 0, turns: 0, end: Some(true) });
        // Esc gives up; the Alt release after it picks nothing.
        reset();
        assert!(handle(tab, WM_SYSKEYDOWN) && handle(esc, WM_SYSKEYDOWN) && handle(esc, WM_SYSKEYUP));
        assert!(!handle(alt, WM_KEYUP));
        assert_eq!(take_switch().end, Some(false));
        // Plain Tab, Ctrl+Alt+Tab and Alt+Esc are not ours.
        reset();
        assert!(!handle(tab, WM_KEYDOWN) && !handle(tab, WM_KEYUP) && !handle(esc, WM_SYSKEYDOWN));
        // Left to Windows when asked, without swallowing the release.
        LEAVE_ALT_TAB.store(true, Ordering::Release);
        assert!(!handle(tab, WM_SYSKEYDOWN) && !handle(tab, WM_SYSKEYUP));
        assert_eq!(take_switch(), Switch::default());
        assert_eq!(take(), 0);
        // A release without a press passes through and opens nothing.
        reset();
        assert!(!handle(win, WM_KEYUP));
        assert_eq!(take(), 0);
    }
}
