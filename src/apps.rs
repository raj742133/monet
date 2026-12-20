//! What the dock shows: pinned apps and running windows, with their icons.

use std::{collections::HashMap, path::{Path, PathBuf}};

use eframe::egui::ColorImage;
use serde::{Deserialize, Serialize};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, TRUE},
        Graphics::{
            Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
            Gdi::{BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC},
        },
        Storage::FileSystem::FILE_ATTRIBUTE_NORMAL,
        System::Threading::{OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        UI::{
            Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW, ShellExecuteW},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, PCWSTR, PWSTR, w},
};

#[derive(Clone, Debug)]
pub struct Win {
    pub hwnd: isize,
    pub title: String,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub exe: PathBuf,
    pub name: String,
    pub pinned: bool,
    pub windows: Vec<Win>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct Config {
    pub pins: Vec<PathBuf>,
    /// "smart" (hide when a window covers the dock), "always" or "never".
    #[serde(default = "default_autohide")]
    pub autohide: String,
    /// Leave the Windows taskbar visible.
    #[serde(default)]
    pub keep_taskbar: bool,
    /// Theme colour: "wallpaper" or a seed like "#1B6EF3".
    #[serde(default = "default_source")]
    pub theme_source: String,
    /// Material scheme style: tonal, vibrant, expressive, neutral, monochrome, fruit.
    #[serde(default = "default_style")]
    pub theme_style: String,
    /// "system", "dark" or "light".
    #[serde(default = "default_mode")]
    pub theme_mode: String,
    /// App icons: "adaptive", "original", "squircle" or "themed" (Material You monochrome).
    #[serde(default = "default_icons")]
    pub icon_style: String,
    /// The island stays out of the way unless something is live.
    #[serde(default = "yes")]
    pub island_autohide: bool,
    /// Horizontal offset of the island from the screen centre, in points.
    #[serde(default)]
    pub island_x: f32,
    /// Show what Claude Code is working on in the island.
    #[serde(default = "yes")]
    pub claude_activity: bool,
}

fn yes() -> bool {
    true
}

fn default_source() -> String {
    "wallpaper".into()
}
fn default_style() -> String {
    "tonal".into()
}
fn default_mode() -> String {
    "system".into()
}
fn default_icons() -> String {
    "adaptive".into()
}

fn default_autohide() -> String {
    "smart".into()
}

fn config_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("config.json"))
}

pub fn load_config() -> Config {
    let saved = config_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str::<Config>(&s).ok());
    saved.unwrap_or_else(|| Config {
        pins: default_pins(),
        autohide: default_autohide(),
        keep_taskbar: false,
        theme_source: default_source(),
        theme_style: default_style(),
        theme_mode: default_mode(),
        icon_style: default_icons(),
        island_autohide: true,
        island_x: 0.0,
        claude_activity: true,
    })
}

pub fn save_config(config: &Config) {
    if let Some(path) = config_path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(config) {
            let _ = std::fs::write(path, text);
        }
    }
}

fn default_pins() -> Vec<PathBuf> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    [
        format!(r"{windir}\explorer.exe"),
        r"C:\Program Files\Google\Chrome\Application\chrome.exe".into(),
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe".into(),
        format!(r"{windir}\System32\notepad.exe"),
        format!(r"{windir}\System32\cmd.exe"),
    ]
    .into_iter()
    .map(PathBuf::from)
    .filter(|p| p.exists())
    .collect()
}

fn own_pid() -> u32 {
    std::process::id()
}

pub fn exe_of(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is closed before returning; the buffer length is passed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_FORMAT(0), PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
    }
}

pub fn display_name(exe: &Path) -> String {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // "chrome" reads better as "Chrome".
    let mut c = stem.chars();
    match c.next() {
        Some(f) if stem.chars().all(|ch| !ch.is_uppercase()) => f.to_uppercase().chain(c).collect(),
        _ => stem,
    }
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the `&mut Vec<(isize, String, PathBuf)>` passed by `open_windows`.
    unsafe {
        let out = &mut *(lparam.0 as *mut Vec<(isize, String, PathBuf)>);
        if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return TRUE;
        }
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
            return TRUE;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        if cloaked != 0 {
            return TRUE;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return TRUE;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n as usize]);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == own_pid() {
            return TRUE;
        }
        if let Some(exe) = exe_of(pid) {
            out.push((hwnd.0 as isize, title, exe));
        }
        TRUE
    }
}

/// Dock entries: pins first (in order), then other running apps.
pub fn entries(pins: &[PathBuf]) -> Vec<Entry> {
    let mut found: Vec<(isize, String, PathBuf)> = Vec::new();
    // SAFETY: `found` outlives the synchronous enumeration.
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM((&mut found as *mut _) as isize));
    }
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let mut out: Vec<Entry> = pins
        .iter()
        .map(|p| Entry { exe: p.clone(), name: display_name(p), pinned: true, windows: Vec::new() })
        .collect();
    let mut index: HashMap<String, usize> = out.iter().enumerate().map(|(i, e)| (key(&e.exe), i)).collect();
    for (hwnd, title, exe) in found {
        let i = *index.entry(key(&exe)).or_insert_with(|| {
            out.push(Entry { name: display_name(&exe), exe: exe.clone(), pinned: false, windows: Vec::new() });
            out.len() - 1
        });
        out[i].windows.push(Win { hwnd, title });
    }
    out
}

/// Brings the app's window forward, minimizes it if it is already in front,
/// or launches the app when nothing of it is open.
pub fn focus_window(hwnd: isize) {
    // SAFETY: plain Win32 calls on a handle that may have gone stale.
    unsafe {
        let h = HWND(hwnd as *mut _);
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
}

pub fn activate(entry: &Entry) {
    // SAFETY: plain Win32 calls on handles that may have gone stale; failures are ignored.
    unsafe {
        if let Some(win) = entry.windows.first() {
            let h = HWND(win.hwnd as *mut _);
            if GetForegroundWindow() == h {
                let _ = ShowWindow(h, SW_MINIMIZE);
            } else {
                if IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                let _ = SetForegroundWindow(h);
            }
        } else {
            let file: Vec<u16> = entry.exe.to_string_lossy().encode_utf16().chain(Some(0)).collect();
            ShellExecuteW(None, w!("open"), PCWSTR(file.as_ptr()), None, None, SW_SHOWNORMAL);
        }
    }
}

/// The app's icon as an image, via the shell.
pub fn icon(exe: &Path) -> Option<ColorImage> {
    let file: Vec<u16> = exe.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: structures are local; the icon and bitmaps are released below.
    unsafe {
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(PCWSTR(file.as_ptr()), FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let image = hicon_image(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        image
    }
}

/// The icon of a shell item named by its parsing name, such as
/// `shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude` (Store apps).
pub fn shell_icon(name: &Path) -> Option<ColorImage> {
    use windows::Win32::UI::Shell::{SHGFI_PIDL, SHParseDisplayName};
    let wide: Vec<u16> = name.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: the PIDL is freed below; structures are local.
    unsafe {
        let mut pidl = std::ptr::null_mut();
        SHParseDisplayName(PCWSTR(wide.as_ptr()), None, &mut pidl, 0, None).ok()?;
        let mut info = SHFILEINFOW::default();
        let r = SHGetFileInfoW(PCWSTR(pidl as *const u16), FILE_ATTRIBUTE_NORMAL, Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON);
        windows::Win32::System::Com::CoTaskMemFree(Some(pidl as *const _));
        if r == 0 || info.hIcon.is_invalid() {
            return None;
        }
        let image = hicon_image(info.hIcon);
        let _ = DestroyIcon(info.hIcon);
        image
    }
}

/// A shortcut's icon without the arrow overlay the shell adds to `.lnk` files:
/// the icon the shortcut names, else its target's.
pub fn lnk_icon(lnk: &Path) -> Option<ColorImage> {
    use windows::Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
        UI::Shell::{IShellLinkW, ShellLink},
    };
    let file: Vec<u16> = lnk.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: COM objects are used on this thread only; buffers have the sizes passed.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = windows::core::Interface::cast(&link).ok()?;
        persist.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        let mut loc = [0u16; 520];
        let mut index = 0i32;
        let _ = link.GetIconLocation(&mut loc, &mut index);
        let mut target = [0u16; 520];
        let _ = link.GetPath(&mut target, std::ptr::null_mut(), 0);
        let text = |b: &[u16]| {
            let n = b.iter().position(|&c| c == 0).unwrap_or(0);
            String::from_utf16_lossy(&b[..n])
        };
        let expand = |s: String| -> String {
            let mut out = s.clone();
            for (k, v) in std::env::vars() {
                out = out.replace(&format!("%{k}%"), &v).replace(&format!("%{}%", k.to_uppercase()), &v);
            }
            out
        };
        let loc_path = expand(text(&loc));
        let target_path = text(&target);
        let source = if !loc_path.is_empty() { loc_path } else { target_path };
        if source.is_empty() {
            return None;
        }
        let src: Vec<u16> = source.encode_utf16().chain(Some(0)).collect();
        let mut large = [HICON::default()];
        let n = windows::Win32::UI::Shell::ExtractIconExW(PCWSTR(src.as_ptr()), index, Some(large.as_mut_ptr()), None, 1);
        if n == 0 || large[0].is_invalid() {
            return icon(Path::new(&source));
        }
        let image = hicon_image(large[0]);
        let _ = DestroyIcon(large[0]);
        image
    }
}

fn hicon_image(hicon: HICON) -> Option<ColorImage> {
    // SAFETY: structures are local; bitmaps are released below.
    unsafe {
        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_ok() {
            let mut bm = BITMAP::default();
            GetObjectW(icon_info.hbmColor.into(), size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast()));
            let (w, h) = (bm.bmWidth, bm.bmHeight);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let lines = GetDIBits(dc, icon_info.hbmColor, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            let _ = DeleteObject(icon_info.hbmColor.into());
            let _ = DeleteObject(icon_info.hbmMask.into());
            (lines != 0 && w > 0 && h > 0).then(|| {
                // BGRA to RGBA; icons without an alpha channel are opaque.
                let opaque = px.chunks_exact(4).all(|p| p[3] == 0);
                for p in px.chunks_exact_mut(4) {
                    p.swap(0, 2);
                    if opaque {
                        p[3] = 255;
                    }
                }
                ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px)
            })
        } else {
            None
        }
    }
}

/// The program a shortcut (.lnk) points at.
pub fn lnk_target(lnk: &Path) -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
        UI::Shell::{IShellLinkW, ShellLink},
    };
    let file: Vec<u16> = lnk.to_string_lossy().encode_utf16().chain(Some(0)).collect();
    // SAFETY: COM objects are used on this thread only; the buffer has the size passed.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = windows::core::Interface::cast(&link).ok()?;
        persist.Load(PCWSTR(file.as_ptr()), STGM_READ).ok()?;
        let mut target = [0u16; 520];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        let n = target.iter().position(|&c| c == 0).unwrap_or(0);
        let path = PathBuf::from(String::from_utf16_lossy(&target[..n]));
        path.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")).then_some(path)
    }
}
