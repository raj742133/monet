//! Start with Windows: the per-user Run key, repaired at every launch.
//!
//! What the user wants is kept in config.json. If the registry entry has gone
//! missing or points at a file that no longer exists, it is written again.
//! A user who switched Monet off in Task Manager stays switched off.

use std::sync::atomic::{AtomicU8, Ordering};

use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_BINARY, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegGetValueW, RegSetValueExW,
    },
    core::{HSTRING, PCWSTR, w},
};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Task Manager's Startup page: an odd first byte means "disabled".
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("Monet");

/// 0 = not read yet, 1 = off, 2 = on.
static CACHE: AtomicU8 = AtomicU8::new(0);

fn run_value() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = size_of_val(&buf) as u32;
    // SAFETY: `buf` and `size` describe the same local buffer.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    r.is_ok().then(|| String::from_utf16_lossy(&buf[..(size as usize / 2).saturating_sub(1)]))
}

fn disabled_in_task_manager() -> bool {
    let mut buf = [0u8; 64];
    let mut size = buf.len() as u32;
    // SAFETY: as above.
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut size)) };
    r.is_ok() && size > 0 && buf[0] & 1 == 1
}

fn with_key(path: PCWSTR, f: impl FnOnce(HKEY) -> bool) -> bool {
    let mut key = HKEY::default();
    // SAFETY: the key is closed before returning.
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, path, None, None, REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut key, None).is_err() {
            return false;
        }
        let ok = f(key);
        let _ = RegCloseKey(key);
        ok
    }
}

fn write(on: bool) -> bool {
    if !on {
        // SAFETY: valid open key.
        with_key(RUN, |k| unsafe {
            let _ = RegDeleteValueW(k, NAME);
            true
        });
        return run_value().is_none();
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let line = HSTRING::from(format!("\"{}\" --startup", exe.display()));
    let bytes: Vec<u8> = line.iter().chain(&[0]).flat_map(|c| c.to_le_bytes()).collect();
    // SAFETY: valid open keys, buffers outlive the calls.
    with_key(RUN, |k| unsafe { RegSetValueExW(k, NAME, None, REG_SZ, Some(&bytes)).is_ok() })
        && with_key(APPROVED, |k| unsafe { RegSetValueExW(k, NAME, None, REG_BINARY, Some(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])).is_ok() })
}

/// The program a Run line starts: `"C:\a b\x.exe" --flag` or `C:\x.exe --flag`.
fn program(line: &str) -> &str {
    match line.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        None => line.split(" --").next().unwrap_or(line),
    }
}

pub fn enabled() -> bool {
    if CACHE.load(Ordering::Relaxed) == 0 {
        let on = run_value().is_some() && !disabled_in_task_manager();
        CACHE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    }
    CACHE.load(Ordering::Relaxed) == 2
}

pub fn set(on: bool) {
    let mut c = crate::apps::load_config();
    c.autostart = Some(on);
    crate::apps::save_config(&c);
    if write(on) {
        CACHE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
    }
}

/// At launch: puts a lost or stale entry back.
pub fn heal() {
    let run = run_value();
    let mut c = crate::apps::load_config();
    if c.autostart.is_none() && run.is_some() {
        c.autostart = Some(true);
        crate::apps::save_config(&c);
    }
    let stale = run.as_deref().is_none_or(|l| !std::path::Path::new(program(l)).exists());
    if c.autostart == Some(true) && stale && !disabled_in_task_manager() {
        write(true);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_program_from_a_run_line() {
        assert_eq!(super::program(r#""C:\a b\monet.exe" --startup"#), r"C:\a b\monet.exe");
        assert_eq!(super::program(r"C:\x\monet.exe --startup"), r"C:\x\monet.exe");
        assert_eq!(super::program(r"C:\x\monet.exe"), r"C:\x\monet.exe");
    }
}
