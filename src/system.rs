//! Live system state and controls for the quick settings: Wi-Fi and Bluetooth
//! radios, master volume, battery. One worker thread owns the COM objects;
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

#[derive(Clone, Copy, Default)]
pub struct State {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub volume: f32,
    pub muted: bool,
    pub battery: Option<u8>,
    pub charging: bool,
}

pub enum Cmd {
    ToggleWifi,
    ToggleBluetooth,
    Volume(f32),
    ToggleMute,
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

fn read(radios: &[Radio], vol: Option<&IAudioEndpointVolume>) -> State {
    let on = |k| find(radios, k).and_then(|r| r.State().ok()).map(|s| s == RadioState::On);
    let mut st = State { wifi: on(RadioKind::WiFi), bluetooth: on(RadioKind::Bluetooth), ..Default::default() };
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
    let radios = radios();
    let vol = volume_control();
    loop {
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Cmd::ToggleWifi) => toggle(&radios, RadioKind::WiFi),
            Ok(Cmd::ToggleBluetooth) => toggle(&radios, RadioKind::Bluetooth),
            Ok(Cmd::Volume(v)) => {
                if let Some(c) = &vol {
                    // SAFETY: live COM object.
                    unsafe {
                        let _ = c.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null());
                        let _ = c.SetMute(false, std::ptr::null());
                    }
                }
            }
            Ok(Cmd::ToggleMute) => {
                if let Some(c) = &vol {
                    // SAFETY: live COM object.
                    unsafe {
                        let muted = c.GetMute().map(|m| m.as_bool()).unwrap_or(false);
                        let _ = c.SetMute(!muted, std::ptr::null());
                    }
                }
            }
            Ok(Cmd::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let now = read(&radios, vol.as_ref());
        if let Ok(mut s) = shared.lock() {
            *s = now;
        }
        wake();
    }
}

fn toggle(radios: &[Radio], kind: RadioKind) {
    if let Some(r) = find(radios, kind) {
        let next = if r.State().ok() == Some(RadioState::On) { RadioState::Off } else { RadioState::On };
        let _ = r.SetStateAsync(next).and_then(|o| o.join());
    }
}
