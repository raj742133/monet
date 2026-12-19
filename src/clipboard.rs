//! Clipboard history for the launcher: the text copied since Monet started.
//!
//! Kept in memory only, never written to disk. Copies that password managers
//! mark as private (the `ExcludeClipboardContentFromMonitorProcessing` and
//! `CanIncludeInClipboardHistory = 0` formats Windows defines) are skipped.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::{
    Win32::{
        Foundation::{HANDLE, HGLOBAL},
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
            Ole::CF_UNICODETEXT,
        },
    },
    core::w,
};

const KEEP: usize = 60;

#[derive(Clone)]
pub struct Clip {
    pub text: String,
    pub at: Instant,
}

#[derive(Clone, Default)]
pub struct History(Arc<Mutex<Vec<Clip>>>);

impl History {
    pub fn start() -> Self {
        let h = History::default();
        let shared = h.0.clone();
        let _ = std::thread::Builder::new().name("monet-clipboard".into()).spawn(move || {
            // SAFETY: reads the sequence number, no clipboard ownership.
            let mut seq = unsafe { GetClipboardSequenceNumber() };
            loop {
                std::thread::sleep(Duration::from_millis(400));
                // SAFETY: as above.
                let now = unsafe { GetClipboardSequenceNumber() };
                if now == seq {
                    continue;
                }
                seq = now;
                if let Some(text) = read_text() {
                    let mut v = shared.lock().unwrap_or_else(|e| e.into_inner());
                    v.retain(|c| c.text != text);
                    v.insert(0, Clip { text, at: Instant::now() });
                    v.truncate(KEEP);
                }
            }
        });
        h
    }

    /// Newest first.
    pub fn items(&self) -> Vec<Clip> {
        self.0.lock().map(|v| v.clone()).unwrap_or_default()
    }

    pub fn clear(&self) {
        if let Ok(mut v) = self.0.lock() {
            v.clear();
        }
    }
}

fn read_text() -> Option<String> {
    // SAFETY: the clipboard is opened, read under GlobalLock, and closed on
    // every path; the text is copied out before unlocking.
    unsafe {
        let private = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        let history_ok = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        let mut opened = false;
        for _ in 0..5 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if !opened {
            return None;
        }
        let mut out = None;
        let skip = (private != 0 && IsClipboardFormatAvailable(private).is_ok()) || (history_ok != 0 && dword_is_zero(history_ok));
        if !skip
            && IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_ok()
            && let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32)
        {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let mut n = 0;
                while n < max && *p.add(n) != 0 {
                    n += 1;
                }
                let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                let _ = GlobalUnlock(g);
                let t = text.trim();
                if !t.is_empty() && t.len() <= 20_000 {
                    out = Some(text);
                }
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// Whether a clipboard format holding a DWORD is present and zero.
unsafe fn dword_is_zero(format: u32) -> bool {
    // SAFETY: called with the clipboard open; the data is read under GlobalLock.
    unsafe {
        if IsClipboardFormatAvailable(format).is_err() {
            return false;
        }
        let Ok(h): Result<HANDLE, _> = GetClipboardData(format) else { return false };
        let g = HGLOBAL(h.0);
        let p = GlobalLock(g) as *const u32;
        if p.is_null() {
            return false;
        }
        let zero = GlobalSize(g) >= 4 && *p == 0;
        let _ = GlobalUnlock(g);
        zero
    }
}

/// Puts text on the clipboard directly (egui's copy is lost when the
/// window that asked for it closes in the same frame).
pub fn set_text(text: &str) -> bool {
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE},
        System::{
            DataExchange::{EmptyClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc},
        },
    };
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the buffer is filled under GlobalLock; ownership passes to the
    // clipboard on success and is freed by us on failure.
    unsafe {
        let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else { return false };
        let p = GlobalLock(g) as *mut u16;
        if p.is_null() {
            let _ = GlobalFree(Some(g));
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        let _ = GlobalUnlock(g);
        let mut opened = false;
        for _ in 0..10 {
            if OpenClipboard(None).is_ok() {
                opened = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if !opened {
            let _ = GlobalFree(Some(g));
            return false;
        }
        let _ = EmptyClipboard();
        let ok = SetClipboardData(CF_UNICODETEXT.0 as u32, Some(HANDLE(g.0))).is_ok();
        if !ok {
            let _ = GlobalFree(Some(g));
        }
        let _ = CloseClipboard();
        ok
    }
}
