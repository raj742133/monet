//! Live window previews for the dock: DWM thumbnails of an app's windows,
//! composited by Windows into Monet's preview window.

use std::collections::HashMap;

use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Dwm::{DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties},
};

#[derive(Default)]
pub struct Thumbs {
    dest: isize,
    /// Source window -> thumbnail handle.
    live: HashMap<isize, isize>,
}

impl Thumbs {
    /// The source window's size, once registered (for fitting the preview).
    pub fn source_size(&self, src: isize) -> Option<(f32, f32)> {
        let t = *self.live.get(&src)?;
        // SAFETY: a live thumbnail handle.
        let s = unsafe { DwmQueryThumbnailSourceSize(t) }.ok()?;
        (s.cx > 0 && s.cy > 0).then_some((s.cx as f32, s.cy as f32))
    }

    /// Shows each source window at its rectangle (physical pixels in the
    /// destination's client area) and drops thumbnails no longer listed.
    pub fn sync(&mut self, dest: isize, items: &[(isize, [i32; 4], u8)]) {
        if dest != self.dest {
            self.clear();
            self.dest = dest;
        }
        let keep: Vec<isize> = items.iter().map(|i| i.0).collect();
        self.live.retain(|src, t| {
            let stay = keep.contains(src);
            if !stay {
                // SAFETY: a handle we registered.
                let _ = unsafe { DwmUnregisterThumbnail(*t) };
            }
            stay
        });
        for &(src, r, opacity) in items {
            let t = match self.live.get(&src) {
                Some(t) => *t,
                None => {
                    // SAFETY: both handles are windows; failure just skips the preview.
                    let Ok(t) = (unsafe { DwmRegisterThumbnail(HWND(dest as *mut _), HWND(src as *mut _)) }) else { continue };
                    self.live.insert(src, t);
                    t
                }
            };
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
                rcDestination: RECT { left: r[0], top: r[1], right: r[2], bottom: r[3] },
                opacity,
                fVisible: true.into(),
                fSourceClientAreaOnly: false.into(),
                ..Default::default()
            };
            // SAFETY: a live handle and a local struct.
            let _ = unsafe { DwmUpdateThumbnailProperties(t, &props) };
        }
    }

    pub fn clear(&mut self) {
        for (_, t) in self.live.drain() {
            // SAFETY: handles we registered.
            let _ = unsafe { DwmUnregisterThumbnail(t) };
        }
        self.dest = 0;
    }
}

/// Whether the window is minimized (DWM has no live image for it then).
pub fn minimized(hwnd: isize) -> bool {
    // SAFETY: a plain query on a handle that may be stale.
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsIconic(HWND(hwnd as *mut _)).as_bool() }
}

/// Asks the window to close, as its own close button would.
pub fn close(hwnd: isize) {
    use windows::Win32::{Foundation::{LPARAM, WPARAM}, UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE}};
    // SAFETY: posting a message to a window handle that may be stale.
    let _ = unsafe { PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// The handle of Monet's own top-level window with this title.
pub fn own_window(title: &str) -> Option<isize> {
    use windows::{Win32::UI::WindowsAndMessaging::FindWindowW, core::PCWSTR};
    let t: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the buffer outlives the call.
    unsafe { FindWindowW(None, PCWSTR(t.as_ptr())) }.ok().map(|h| h.0 as isize)
}
