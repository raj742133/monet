//! Live system state and controls for the quick settings: radios (Wi-Fi,
//! Bluetooth, airplane mode), volume and microphone, screen brightness,
//! dark theme, eye comfort (a warm display tint), power mode, do not
//! disturb, battery. One worker thread owns the COM objects;
//! the UI reads a snapshot and sends commands.

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use windows::{
    Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState},
    Win32::{
        Media::Audio::{Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
        System::{
            Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
        },
    },
};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct State {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub airplane: bool,
    pub volume: f32,
    pub muted: bool,
    pub mic_muted: Option<bool>,
    /// 0..1, None when the screen's brightness can't be controlled.
    pub brightness: Option<f32>,
    pub dark: bool,
    pub eye_comfort: bool,
    /// 0 best efficiency, 1 balanced, 2 best performance.
    pub power_mode: Option<u8>,
    pub dnd: bool,
    pub battery: Option<u8>,
    pub charging: bool,
}

#[derive(Clone, Copy)]
pub enum Cmd {
    ToggleWifi,
    ToggleBluetooth,
    ToggleAirplane,
    Volume(f32),
    ToggleMute,
    ToggleMic,
    Brightness(f32),
    ToggleDark,
    ToggleEyeComfort,
    CyclePowerMode,
    ToggleDnd,
    Refresh,
}

pub struct System {
    pub state: Arc<Mutex<State>>,
    tx: mpsc::Sender<Cmd>,
}

impl System {
    pub fn start(wake: impl Fn() + Send + 'static) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = mpsc::channel();
        let shared = state.clone();
        let _ = thread::Builder::new().name("monet-system".into()).spawn(move || worker(rx, shared, wake));
        Self { state, tx }
    }
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

fn radios() -> Vec<Radio> {
    let ok = Radio::RequestAccessAsync().ok().and_then(|o| o.join().ok()) == Some(RadioAccessStatus::Allowed);
    if !ok {
        return Vec::new();
    }
    Radio::GetRadiosAsync().ok().and_then(|o| o.join().ok()).map(|v| v.into_iter().collect()).unwrap_or_default()
}

fn find(radios: &[Radio], kind: RadioKind) -> Option<&Radio> {
    radios.iter().find(|r| r.Kind().ok() == Some(kind))
}

fn volume_control() -> Option<IAudioEndpointVolume> {
    // SAFETY: standard COM activation of the default render endpoint.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn mic_control() -> Option<IAudioEndpointVolume> {
    // SAFETY: standard COM activation of the default capture endpoint.
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(windows::Win32::Media::Audio::eCapture, eConsole).ok()?;
        device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn read(radios: &[Radio], vol: Option<&IAudioEndpointVolume>, mic: Option<&IAudioEndpointVolume>) -> State {
    let on = |k| find(radios, k).and_then(|r| r.State().ok()).map(|s| s == RadioState::On);
    let mut st = State { wifi: on(RadioKind::WiFi), bluetooth: on(RadioKind::Bluetooth), ..Default::default() };
    st.airplane = !radios.is_empty() && radios.iter().all(|r| r.State().ok() != Some(RadioState::On));
    // SAFETY: live COM object owned by this thread.
    st.mic_muted = mic.and_then(|m| unsafe { m.GetMute() }.ok()).map(|b| b.as_bool());
    st.dark = crate::theme::is_dark_mode();
    st.eye_comfort = EYE_COMFORT.load(std::sync::atomic::Ordering::Acquire);
    st.power_mode = power_mode();
    st.dnd = dnd();
    // SAFETY: the interface pointers are live COM objects owned by this thread.
    unsafe {
        if let Some(v) = vol {
            st.volume = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
            st.muted = v.GetMute().map(|m| m.as_bool()).unwrap_or(false);
        }
        let mut p = SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut p).is_ok() {
            st.battery = (p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent);
            st.charging = p.ACLineStatus == 1;
        }
    }
    st
}

fn worker(rx: mpsc::Receiver<Cmd>, shared: Arc<Mutex<State>>, wake: impl Fn() + Send + 'static) {
    // SAFETY: first COM initialisation on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut radios = radios();
    let mut vol = volume_control();
    let mut mic = mic_control();
    let mut brightness = brightness::read();
    let mut airplane_restore: Vec<RadioKind> = Vec::new();
    let mut ticks = 0u32;
    // Commands taken off the channel while coalescing brightness, kept in order.
    let mut pending: std::collections::VecDeque<Cmd> = std::collections::VecDeque::new();
    loop {
        let next = match pending.pop_front() {
            Some(c) => Ok(c),
            None => rx.recv_timeout(Duration::from_millis(500)),
        };
        match next {
            Ok(Cmd::ToggleWifi) => toggle(&radios, RadioKind::WiFi),
            Ok(Cmd::ToggleBluetooth) => toggle(&radios, RadioKind::Bluetooth),
            Ok(Cmd::ToggleAirplane) => {
                let on: Vec<RadioKind> = radios.iter().filter(|r| r.State().ok() == Some(RadioState::On)).filter_map(|r| r.Kind().ok()).collect();
                if on.is_empty() {
                    // Leaving airplane mode: back to what was on (or everything).
                    for r in &radios {
                        let kind = r.Kind().ok();
                        if airplane_restore.is_empty() || kind.is_some_and(|k| airplane_restore.contains(&k)) {
                            let _ = r.SetStateAsync(RadioState::On).and_then(|o| o.join());
                        }
                    }
                } else {
                    airplane_restore = on;
                    for r in &radios {
                        let _ = r.SetStateAsync(RadioState::Off).and_then(|o| o.join());
                    }
                }
            }
            Ok(Cmd::Volume(mut v)) => {
                // Held keys and dragging: only the latest level matters.
                while let Ok(c) = rx.try_recv() {
                    match c {
                        Cmd::Volume(next) => v = next,
                        other => pending.push_back(other),
                    }
                }
                if let Some(c) = &vol {
                    // SAFETY: live COM object.
                    unsafe {
                        let _ = c.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                        let _ = c.SetMute(false, std::ptr::null());
                    }
                }
            }
            Ok(Cmd::ToggleMute) => toggle_mute(vol.as_ref()),
            Ok(Cmd::ToggleMic) => toggle_mute(mic.as_ref()),
            Ok(Cmd::Brightness(mut b)) => {
                // While dragging, only the latest value matters.
                // Anything else that arrived meanwhile still runs, in order.
                while let Ok(c) = rx.try_recv() {
                    match c {
                        Cmd::Brightness(next) => b = next,
                        other => pending.push_back(other),
                    }
                }
                brightness::set(b);
                brightness = Some(b.clamp(0.0, 1.0));
            }
            Ok(Cmd::ToggleDark) => set_dark(!crate::theme::is_dark_mode()),
            Ok(Cmd::ToggleEyeComfort) => {
                let on = !EYE_COMFORT.load(std::sync::atomic::Ordering::Acquire);
                EYE_COMFORT.store(on, std::sync::atomic::Ordering::Release);
                apply_eye_comfort(on);
            }
            Ok(Cmd::CyclePowerMode) => set_power_mode((power_mode().unwrap_or(1) + 1) % 3),
            Ok(Cmd::ToggleDnd) => set_dnd(!dnd()),
            Ok(Cmd::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        ticks += 1;
        // Headphones plugged in, a new default device, a Bluetooth stick, or
        // a sign-in where Windows was still starting: follow all of them.
        if ticks % 2 == 0 {
            vol = volume_control();
            mic = mic_control();
        }
        if ticks % 20 == 0 || (radios.is_empty() && ticks % 4 == 0) {
            radios = self::radios();
        }
        // Every tick: the brightness keys should show in the island at once.
        brightness = brightness::read().or(brightness);
        if ticks % 5 == 0 {
            // Display changes reset the gamma ramp: keep the tint applied.
            if EYE_COMFORT.load(std::sync::atomic::Ordering::Acquire) {
                apply_eye_comfort(true);
            }
        }
        let mut now = read(&radios, vol.as_ref(), mic.as_ref());
        now.brightness = brightness;
        // Only a real change is worth a redraw.
        let changed = shared.lock().is_ok_and(|mut s| std::mem::replace(&mut *s, now) != now);
        if changed {
            wake();
        }
    }
}

fn toggle_mute(c: Option<&IAudioEndpointVolume>) {
    if let Some(c) = c {
        // SAFETY: live COM object.
        unsafe {
            let muted = c.GetMute().map(|m| m.as_bool()).unwrap_or(false);
            let _ = c.SetMute(!muted, std::ptr::null());
        }
    }
}

static EYE_COMFORT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A warm tint through the display's gamma ramp (Monet's own night light).
pub fn apply_eye_comfort(on: bool) {
    use windows::Win32::{Graphics::Gdi::{GetDC, ReleaseDC}, UI::ColorSystem::SetDeviceGammaRamp};
    let (r, g, b) = if on { (1.0f32, 0.84, 0.66) } else { (1.0, 1.0, 1.0) };
    let mut ramp = [[0u16; 256]; 3];
    for i in 0..256 {
        let v = i as f32 * 257.0;
        ramp[0][i] = (v * r) as u16;
        ramp[1][i] = (v * g) as u16;
        ramp[2][i] = (v * b) as u16;
    }
    // SAFETY: the screen DC is released; the ramp is 3x256 u16 as required.
    unsafe {
        let dc = GetDC(None);
        let _ = SetDeviceGammaRamp(dc, ramp.as_ptr() as *const _);
        ReleaseDC(None, dc);
    }
}

/// Puts the display's colours back (Monet is exiting).
pub fn reset_display() {
    if EYE_COMFORT.load(std::sync::atomic::Ordering::Acquire) {
        apply_eye_comfort(false);
    }
}

const PERSONALIZE: windows::core::PCWSTR = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

fn set_dword(key: windows::core::PCWSTR, name: windows::core::PCWSTR, v: u32) {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, RegSetKeyValueW};
    // SAFETY: the value buffer is a live u32.
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some(&v as *const u32 as *const _), 4);
    }
}

fn get_dword(key: windows::core::PCWSTR, name: windows::core::PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
    let mut v = 0u32;
    let mut len = 4u32;
    // SAFETY: the out buffer is a live u32 of the size passed.
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)) }.is_ok().then_some(v)
}

fn broadcast_setting(name: &str) {
    use windows::Win32::{Foundation::{LPARAM, WPARAM}, UI::WindowsAndMessaging::{HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE}};
    let w: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the string outlives the (timed) broadcast.
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w.as_ptr() as isize), SMTO_ABORTIFHUNG, 500, None);
    }
}

/// Switches Windows (apps and shell) between dark and light.
fn set_dark(dark: bool) {
    let light = u32::from(!dark);
    set_dword(PERSONALIZE, windows::core::w!("AppsUseLightTheme"), light);
    set_dword(PERSONALIZE, windows::core::w!("SystemUsesLightTheme"), light);
    broadcast_setting("ImmersiveColorSet");
}

const PUSH: windows::core::PCWSTR = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\PushNotifications");
const NOTIF_SETTINGS: windows::core::PCWSTR = windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings");

/// Do not disturb: Windows stops showing notification banners.
pub fn dnd() -> bool {
    get_dword(NOTIF_SETTINGS, windows::core::w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED")) == Some(0) || get_dword(PUSH, windows::core::w!("ToastEnabled")) == Some(0)
}

fn set_dnd(on: bool) {
    set_dword(NOTIF_SETTINGS, windows::core::w!("NOC_GLOBAL_SETTING_TOASTS_ENABLED"), u32::from(!on));
    set_dword(PUSH, windows::core::w!("ToastEnabled"), u32::from(!on));
    broadcast_setting("Notifications");
}

type OverlayFn = unsafe extern "system" fn(*mut windows::core::GUID) -> u32;

/// The power-mode ("overlay scheme") calls are exported by powrprof.dll but
/// not by its import library, so they are looked up at run time.
fn overlay_fn(name: windows::core::PCSTR) -> Option<OverlayFn> {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    // SAFETY: the symbol has the signature of OverlayFn.
    unsafe {
        let lib = LoadLibraryW(windows::core::w!("powrprof.dll")).ok()?;
        GetProcAddress(lib, name).map(|f| std::mem::transmute::<_, OverlayFn>(f))
    }
}

const POWER_MODES: [windows::core::GUID; 3] = [
    windows::core::GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a), // best efficiency
    windows::core::GUID::zeroed(),                                          // balanced
    windows::core::GUID::from_u128(0xded574b5_45a0_4f42_8737_46345c09c238), // best performance
];

fn power_mode() -> Option<u8> {
    let mut g = windows::core::GUID::zeroed();
    let get = overlay_fn(windows::core::s!("PowerGetEffectiveOverlayScheme"))?;
    // SAFETY: writes one GUID.
    if unsafe { get(&mut g) } != 0 {
        return None;
    }
    Some(POWER_MODES.iter().position(|m| *m == g).unwrap_or(1) as u8)
}

fn set_power_mode(mode: u8) {
    if let Some(set) = overlay_fn(windows::core::s!("PowerSetActiveOverlayScheme")) {
        let mut g = POWER_MODES[mode as usize % 3];
        // SAFETY: reads one GUID.
        unsafe {
            set(&mut g);
        }
    }
}

/// Screen brightness: the laptop panel through the display driver, else WMI.
mod brightness {
    use windows::Win32::{
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE},
        Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING},
        System::IO::DeviceIoControl,
    };

    const QUERY: u32 = 0x0023_0498;
    const SET: u32 = 0x0023_04A0;

    fn lcd<T>(f: impl FnOnce(windows::Win32::Foundation::HANDLE) -> Option<T>) -> Option<T> {
        // SAFETY: the handle is closed after use.
        unsafe {
            let h = CreateFileW(windows::core::w!(r"\\.\LCD"), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None).ok()?;
            let r = f(h);
            let _ = CloseHandle(h);
            r
        }
    }

    pub fn read() -> Option<f32> {
        lcd(|h| {
            let mut b = [0u8; 3];
            let mut n = 0u32;
            // SAFETY: a 3-byte DISPLAY_BRIGHTNESS out buffer.
            unsafe { DeviceIoControl(h, QUERY, None, 0, Some(b.as_mut_ptr() as *mut _), 3, Some(&mut n), None) }.ok()?;
            let on_ac = crate::system::on_ac();
            Some(f32::from(if on_ac { b[1] } else { b[2] }) / 100.0)
        })
        .or_else(|| {
            // No laptop panel: WMI runs a PowerShell, so ask it rarely, and
            // never again once it has failed.
            use std::sync::atomic::{AtomicU32, Ordering};
            static CALLS: AtomicU32 = AtomicU32::new(0);
            let n = CALLS.fetch_add(1, Ordering::Relaxed);
            if n == u32::MAX || n % 60 != 0 {
                return None;
            }
            let r = wmi_read();
            if r.is_none() {
                CALLS.store(u32::MAX, Ordering::Relaxed);
            }
            r
        })
    }

    pub fn set(v: f32) {
        let pct = (v.clamp(0.0, 1.0) * 100.0).round() as u8;
        let ok = lcd(|h| {
            let b = [3u8, pct, pct]; // policy: both AC and DC
            let mut n = 0u32;
            // SAFETY: a 3-byte DISPLAY_BRIGHTNESS in buffer.
            unsafe { DeviceIoControl(h, SET, Some(b.as_ptr() as *const _), 3, None, 0, Some(&mut n), None) }.ok()
        });
        if ok.is_none() {
            wmi(&format!("(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightnessMethods) | Invoke-CimMethod -MethodName WmiSetBrightness -Arguments @{{Timeout=0;Brightness={pct}}} | Out-Null"));
        }
    }

    fn wmi_read() -> Option<f32> {
        wmi("(Get-CimInstance -Namespace root/wmi -ClassName WmiMonitorBrightness).CurrentBrightness")?.trim().lines().next()?.trim().parse::<f32>().ok().map(|v| v / 100.0)
    }

    fn wmi(script: &str) -> Option<String> {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", script]).creation_flags(0x0800_0000).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

pub fn on_ac() -> bool {
    let mut p = SYSTEM_POWER_STATUS::default();
    // SAFETY: writes a local struct.
    unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.ACLineStatus == 1
}

fn toggle(radios: &[Radio], kind: RadioKind) {
    if let Some(r) = find(radios, kind) {
        let next = if r.State().ok() == Some(RadioState::On) { RadioState::Off } else { RadioState::On };
        let _ = r.SetStateAsync(next).and_then(|o| o.join());
    }
}

#[cfg(test)]
mod probe {
    #[test]
    #[ignore = "reads this PC's settings"]
    fn read_controls() {
        let t = std::time::Instant::now();
        eprintln!("brightness={:?} ({:?})", super::brightness::read(), t.elapsed());
        eprintln!("power_mode={:?} dnd={} dark={}", super::power_mode(), super::dnd(), crate::theme::is_dark_mode());
        // SAFETY: COM for the capture endpoint.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        eprintln!("mic={:?}", super::mic_control().map(|m| unsafe { m.GetMute() }.map(|b| b.as_bool())));
    }
}
