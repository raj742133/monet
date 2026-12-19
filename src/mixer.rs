//! Per-app volume: the default speaker's audio sessions, grouped by app.

use std::path::PathBuf;
use windows::{
    Win32::{
        Foundation::S_OK,
        Media::Audio::{AudioSessionStateExpired, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, eConsole, eRender},
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::Interface,
};

/// One app's sessions (Chrome has several) as one slider.
pub struct App {
    pub name: String,
    pub exe: Option<PathBuf>,
    pub volume: f32,
    pub muted: bool,
    pub active: bool,
    controls: Vec<ISimpleAudioVolume>,
}

impl App {
    pub fn set_volume(&self, v: f32) {
        for c in &self.controls {
            // SAFETY: COM call on a live session interface.
            unsafe {
                let _ = c.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null());
                if v > 0.0 {
                    let _ = c.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn set_mute(&self, m: bool) {
        for c in &self.controls {
            // SAFETY: as above.
            unsafe {
                let _ = c.SetMute(m, std::ptr::null());
            }
        }
    }
}

/// Apps with audio sessions on the default output, playing ones first.
pub fn apps() -> Vec<App> {
    // SAFETY: COM on this thread (a second init returns S_FALSE or
    // RPC_E_CHANGED_MODE, both harmless here); interfaces are reference-counted.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return Vec::new() };
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eConsole) else { return Vec::new() };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return Vec::new() };
        let Ok(list) = mgr.GetSessionEnumerator() else { return Vec::new() };
        let n = list.GetCount().unwrap_or(0);
        let mut out: Vec<App> = Vec::new();
        for i in 0..n {
            let Ok(ctl) = list.GetSession(i) else { continue };
            let state = ctl.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(ctl2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
            let system = ctl2.IsSystemSoundsSession() == S_OK;
            let pid = ctl2.GetProcessId().unwrap_or(0);
            if pid == std::process::id() {
                continue;
            }
            let exe = if system { None } else { crate::apps::exe_of(pid) };
            let name = if system {
                "System sounds".to_owned()
            } else {
                match &exe {
                    Some(e) => crate::apps::display_name(e),
                    None => continue,
                }
            };
            let volume = vol.GetMasterVolume().unwrap_or(1.0);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let active = state.0 == 1;
            match out.iter_mut().find(|a| a.name == name) {
                Some(a) => {
                    a.active |= active;
                    a.controls.push(vol);
                }
                None => out.push(App { name, exe, volume, muted, active, controls: vec![vol] }),
            }
        }
        // Playing apps first, system sounds last.
        out.sort_by_key(|a| (a.exe.is_none(), !a.active, a.name.to_lowercase()));
        out
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "probe: lists this machine's audio sessions (read only)"]
    fn probe() {
        for a in super::apps() {
            println!("{} vol={:.2} muted={} active={}", a.name, a.volume, a.muted, a.active);
        }
    }
}
