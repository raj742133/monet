//! Win-key tap: opens Monet's launcher instead of Windows' Start menu.
//!
//! A low-level keyboard hook on its own thread watches the Windows keys. A tap
//! (Win pressed and released with no other key between) is answered by
//! injecting the unassigned virtual key 0xE8, which tells Windows the key was
//! used in a combination so it opens no Start menu, and by raising a flag the
//! UI polls. Win+key shortcuts pass through untouched.

use std::{
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use eframe::egui;
use windows::Win32::{
    Foundation::{LPARAM, LRESULT, WPARAM},
    UI::{
        Input::KeyboardAndMouse::{INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_LWIN, VK_RWIN},
        WindowsAndMessaging::{CallNextHookEx, DispatchMessageW, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, SetWindowsHookExW, TranslateMessage, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP},
    },
};

static TAP: AtomicBool = AtomicBool::new(false);
static WIN_DOWN: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
static CTX: OnceLock<egui::Context> = OnceLock::new();

/// True once per Win-key tap.
pub fn take_tap() -> bool {
    TAP.swap(false, Ordering::AcqRel)
}

fn key(vk: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 },
        },
    }
}

unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: for WH_KEYBOARD_LL with code >= 0, lparam points to a KBDLLHOOKSTRUCT.
    unsafe {
        if code >= 0 {
            let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // Injected keys are ignored, except those carrying the test marker (tools/).
            if info.flags.0 & LLKHF_INJECTED.0 == 0 || info.dwExtraInfo == 0x4D4F4E54 {
                let is_win = info.vkCode == VK_LWIN.0 as u32 || info.vkCode == VK_RWIN.0 as u32;
                let msg = wparam.0 as u32;
                let down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
                let up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
                if is_win && down {
                    if !WIN_DOWN.swap(true, Ordering::AcqRel) {
                        COMBO.store(false, Ordering::Release);
                    }
                } else if is_win && up {
                    WIN_DOWN.store(false, Ordering::Release);
                    if !COMBO.load(Ordering::Acquire) {
                        let inputs = [key(0xE8, false), key(0xE8, true)];
                        SendInput(&inputs, size_of::<INPUT>() as i32);
                        TAP.store(true, Ordering::Release);
                        if let Some(ctx) = CTX.get() {
                            ctx.request_repaint();
                        }
                    }
                } else if down && WIN_DOWN.load(Ordering::Acquire) {
                    COMBO.store(true, Ordering::Release);
                }
            }
        }
        CallNextHookEx(None, code, wparam, lparam)
    }
}

pub fn start(ctx: egui::Context) {
    let _ = CTX.set(ctx);
    let _ = thread::Builder::new().name("monet-hook".into()).spawn(|| {
        // SAFETY: the hook procedure is a plain function; the loop keeps the hook alive.
        unsafe {
            let module = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok().map(|m| windows::Win32::Foundation::HINSTANCE(m.0));
            if let Err(e) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), module, 0) {
                let _ = std::fs::write(std::env::temp_dir().join("monet-hook.log"), format!("hook failed: {e:?}"));
                return;
            }
            let _ = std::fs::write(std::env::temp_dir().join("monet-hook.log"), "hook installed");
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    });
}
