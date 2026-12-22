//! What the shade's detail panels list: Wi-Fi networks in range, paired
//! Bluetooth devices, and sound outputs and inputs. Two worker threads own the
//! Windows handles; the UI reads snapshots and sends commands.

use std::{
    ffi::c_void,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Media::Audio::{EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::{GUID, HSTRING, Interface, PCWSTR},
};

/// How a network is protected, as far as joining it goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Lock {
    #[default]
    Open,
    /// Encrypted without a password (OWE).
    Enhanced,
    Wpa,
    Wpa2,
    Wpa3,
    /// Needs a user name or certificate: Windows' own dialog handles it.
    Enterprise,
}

impl Lock {
    pub fn needs_password(self) -> bool {
        matches!(self, Lock::Wpa | Lock::Wpa2 | Lock::Wpa3)
    }
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Network {
    pub ssid: String,
    /// 0..100.
    pub signal: u32,
    pub lock: Lock,
    /// Windows has a saved profile for it.
    pub saved: Option<String>,
    pub connected: bool,
}

#[derive(Clone, PartialEq, Default)]
pub struct Wifi {
    pub networks: Vec<Network>,
    /// The network this PC uses to reach the internet (also Ethernet).
    pub online: Option<String>,
    pub wired: bool,
    /// Windows refuses the list until location access is on.
    pub needs_location: bool,
    pub no_adapter: bool,
    pub scanning: bool,
    /// Joining this network now.
    pub joining: Option<String>,
    /// The last attempt failed: network, reason.
    pub failed: Option<(String, String)>,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub glyph: &'static str,
    pub connected: bool,
    pub battery: Option<u8>,
    /// Audio devices can be connected and disconnected from here.
    pub audio: bool,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub detail: String,
    pub glyph: &'static str,
    pub current: bool,
}

#[derive(Clone, PartialEq, Default)]
pub struct Devices {
    pub bluetooth: Vec<Device>,
    /// The first full read has finished.
    pub ready: bool,
    /// Device being connected or disconnected (its id).
    pub busy: Option<String>,
    pub failed: Option<(String, String)>,
    pub outputs: Vec<Endpoint>,
    pub inputs: Vec<Endpoint>,
}

pub enum Cmd {
    Scan,
    /// Join a network Windows already knows, or an open one.
    Join(Network),
    /// Join with the password the user typed.
    JoinWith(Network, String),
    Leave,
    Forget(String),
}

pub enum DevCmd {
    Refresh,
    Bluetooth(Device),
    Use(String),
}

pub struct Net {
    pub wifi: Arc<Mutex<Wifi>>,
    pub devices: Arc<Mutex<Devices>>,
    tx: mpsc::Sender<Cmd>,
    dev_tx: mpsc::Sender<DevCmd>,
    active: Arc<AtomicBool>,
}

impl Net {
    pub fn start(wake: impl Fn() + Send + Clone + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let (dev_tx, dev_rx) = mpsc::channel();
        let net = Self { wifi: Arc::default(), devices: Arc::default(), tx, dev_tx, active: Arc::default() };
        let (shared, active, w) = (net.wifi.clone(), net.active.clone(), wake.clone());
        let _ = thread::Builder::new().name("monet-wifi".into()).spawn(move || wifi_worker(rx, shared, active, w));
        let (shared, active) = (net.devices.clone(), net.active.clone());
        let _ = thread::Builder::new().name("monet-devices".into()).spawn(move || device_worker(dev_rx, shared, active, wake));
        net
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn device(&self, c: DevCmd) {
        let _ = self.dev_tx.send(c);
    }

    /// The shade is open: read often. Closed: hardly at all.
    pub fn set_active(&self, on: bool) {
        if self.active.swap(on, Ordering::Relaxed) != on && on {
            self.send(Cmd::Scan);
            self.device(DevCmd::Refresh);
        }
    }
}

fn publish<T: PartialEq + Clone>(slot: &Mutex<T>, next: &T, wake: &impl Fn()) {
    if let Ok(mut s) = slot.lock()
        && *s != *next
    {
        *s = next.clone();
        drop(s);
        wake();
    }
}

// ---------------------------------------------------------------- Wi-Fi

mod wlan {
    use super::{GUID, HSTRING, Lock, Network, PCWSTR, c_void};
    use windows::Win32::{Foundation::HANDLE, NetworkManagement::WiFi::*};

    pub struct Client(HANDLE);

    impl Drop for Client {
        fn drop(&mut self) {
            // SAFETY: our own handle.
            unsafe {
                WlanCloseHandle(self.0, None);
            }
        }
    }

    pub enum Error {
        Location,
        Other,
    }

    impl Client {
        pub fn open() -> Option<Self> {
            let (mut v, mut h) = (0u32, HANDLE::default());
            // SAFETY: out parameters are locals.
            (unsafe { WlanOpenHandle(2, None, &mut v, &mut h) } == 0).then_some(Self(h))
        }

        pub fn interface(&self) -> Option<GUID> {
            // SAFETY: the list is freed after copying the first entry.
            unsafe {
                let mut list = std::ptr::null_mut();
                if WlanEnumInterfaces(self.0, None, &mut list) != 0 || list.is_null() {
                    return None;
                }
                let g = ((*list).dwNumberOfItems > 0).then(|| (*list).InterfaceInfo[0].InterfaceGuid);
                WlanFreeMemory(list as *const c_void);
                g
            }
        }

        pub fn scan(&self, i: &GUID) {
            // SAFETY: plain call.
            unsafe {
                WlanScan(self.0, i, None, None, None);
            }
        }

        pub fn networks(&self, i: &GUID) -> Result<Vec<Network>, Error> {
            let mut raw = Vec::new();
            // SAFETY: the variable-length list is read within its count, then freed.
            unsafe {
                let mut list = std::ptr::null_mut();
                match WlanGetAvailableNetworkList(self.0, i, 0, None, &mut list) {
                    0 if !list.is_null() => {}
                    5 => return Err(Error::Location),
                    _ => return Err(Error::Other),
                }
                let items = std::slice::from_raw_parts((*list).Network.as_ptr(), (*list).dwNumberOfItems as usize);
                for n in items {
                    let len = (n.dot11Ssid.uSSIDLength as usize).min(32);
                    let ssid = String::from_utf8_lossy(&n.dot11Ssid.ucSSID[..len]).trim_matches('\0').to_owned();
                    if ssid.is_empty() {
                        continue;
                    }
                    let end = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(n.strProfileName.len());
                    let profile = String::from_utf16_lossy(&n.strProfileName[..end]);
                    raw.push(Network {
                        ssid,
                        signal: n.wlanSignalQuality.min(100),
                        lock: lock(n.dot11DefaultAuthAlgorithm, n.bSecurityEnabled.as_bool()),
                        saved: (!profile.is_empty()).then_some(profile),
                        connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0,
                    });
                }
                WlanFreeMemory(list as *const c_void);
            }
            Ok(super::merge(raw))
        }

        pub fn connect(&self, i: &GUID, profile: &str) -> u32 {
            let name = HSTRING::from(profile);
            let p = WLAN_CONNECTION_PARAMETERS {
                wlanConnectionMode: wlan_connection_mode_profile,
                strProfile: PCWSTR(name.as_ptr()),
                dot11BssType: dot11_BSS_type_any,
                ..Default::default()
            };
            // SAFETY: `name` outlives the call.
            unsafe { WlanConnect(self.0, i, &p, None) }
        }

        pub fn disconnect(&self, i: &GUID) {
            // SAFETY: plain call.
            unsafe {
                WlanDisconnect(self.0, i, None);
            }
        }

        pub fn save_profile(&self, i: &GUID, xml: &str) -> u32 {
            let xml = HSTRING::from(xml);
            let mut why = 0u32;
            // SAFETY: strings outlive the call. Per-user profile: no admin needed.
            unsafe { WlanSetProfile(self.0, i, WLAN_PROFILE_USER, &xml, None, true, None, &mut why) }
        }

        pub fn forget(&self, i: &GUID, profile: &str) {
            // SAFETY: the string outlives the call.
            unsafe {
                WlanDeleteProfile(self.0, i, &HSTRING::from(profile), None);
            }
        }
    }

    fn lock(auth: DOT11_AUTH_ALGORITHM, secured: bool) -> Lock {
        match auth.0 {
            4 => Lock::Wpa,
            7 => Lock::Wpa2,
            9 => Lock::Wpa3,
            10 => Lock::Enhanced,
            _ if secured => Lock::Enterprise,
            _ => Lock::Open,
        }
    }
}

/// One entry per name: Windows lists a network once per saved profile and band.
fn merge(raw: Vec<Network>) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for n in raw {
        match out.iter_mut().find(|o| o.ssid == n.ssid) {
            Some(o) => {
                o.signal = o.signal.max(n.signal);
                o.connected |= n.connected;
                o.saved = o.saved.take().or(n.saved);
            }
            None => out.push(n),
        }
    }
    // Signal in four steps, so the list doesn't shuffle while you aim at it.
    out.sort_by(|a, b| (b.connected, b.saved.is_some(), bars(b.signal)).cmp(&(a.connected, a.saved.is_some(), bars(a.signal))).then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase())));
    out
}

/// 1..=4.
pub fn bars(signal: u32) -> u32 {
    match signal {
        0..=30 => 1,
        31..=55 => 2,
        56..=78 => 3,
        _ => 4,
    }
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

fn profile_xml(n: &Network, key: Option<&str>) -> String {
    let (auth, enc) = match n.lock {
        Lock::Open | Lock::Enterprise => ("open", "none"),
        Lock::Enhanced => ("OWE", "AES"),
        Lock::Wpa => ("WPAPSK", "TKIP"),
        Lock::Wpa2 => ("WPA2PSK", "AES"),
        Lock::Wpa3 => ("WPA3SAE", "AES"),
    };
    let ssid = xml_escape(&n.ssid);
    let hex: String = n.ssid.bytes().map(|b| format!("{b:02X}")).collect();
    let key = key.map(|k| format!("<sharedKey><keyType>passPhrase</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", xml_escape(k))).unwrap_or_default();
    format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{ssid}</name><SSIDConfig><SSID><hex>{hex}</hex><name>{ssid}</name></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{enc}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>"
    )
}

/// The connection that carries internet traffic: name, wired.
fn online() -> Option<(String, bool)> {
    use windows::Networking::Connectivity::NetworkInformation;
    let p = NetworkInformation::GetInternetConnectionProfile().ok()?;
    let wifi = p.IsWlanConnectionProfile().unwrap_or(false);
    Some((p.ProfileName().ok()?.to_string(), !wifi))
}

fn wifi_worker(rx: mpsc::Receiver<Cmd>, shared: Arc<Mutex<Wifi>>, active: Arc<AtomicBool>, wake: impl Fn()) {
    // SAFETY: first COM initialisation on this thread (WinRT needs it).
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut client = None;
    let mut st = Wifi::default();
    let mut scanned: Option<Instant> = None;
    loop {
        if client.is_none() {
            // The WLAN service can be late at sign-in, or absent on desktops.
            client = wlan::Client::open();
        }
        let iface = client.as_ref().and_then(|c| c.interface());
        st.no_adapter = iface.is_none();
        let on = online();
        st.wired = on.as_ref().is_some_and(|o| o.1);
        st.online = on.map(|o| o.0);
        if let (Some(c), Some(i)) = (&client, &iface) {
            match c.networks(i) {
                Ok(n) => {
                    st.networks = n;
                    st.needs_location = false;
                }
                Err(wlan::Error::Location) => {
                    st.networks.clear();
                    st.needs_location = true;
                }
                // The radio is off.
                Err(wlan::Error::Other) => st.networks.clear(),
            }
        } else {
            st.networks.clear();
            // The service may have restarted: open it again next time.
            client = None;
        }
        // A scan takes up to four seconds.
        st.scanning = scanned.is_some_and(|t| t.elapsed() < Duration::from_secs(4)) && !st.needs_location;
        publish(&shared, &st, &wake);

        let wait = match (st.scanning, active.load(Ordering::Relaxed)) {
            (true, _) => 700,
            (_, true) => 2500,
            _ => 15_000,
        };
        let cmd = match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(c) => c,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if active.load(Ordering::Relaxed) && scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
                    Cmd::Scan
                } else {
                    continue;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        let (Some(c), Some(i)) = (&client, &iface) else { continue };
        match cmd {
            Cmd::Scan => {
                if scanned.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                    c.scan(i);
                    scanned = Some(Instant::now());
                }
            }
            Cmd::Leave => c.disconnect(i),
            Cmd::Forget(profile) => c.forget(i, &profile),
            Cmd::Join(n) => join(c, i, &n, None, &mut st, &shared, &wake),
            Cmd::JoinWith(n, key) => join(c, i, &n, Some(&key), &mut st, &shared, &wake),
        }
    }
}

fn join(c: &wlan::Client, i: &GUID, n: &Network, key: Option<&str>, st: &mut Wifi, shared: &Mutex<Wifi>, wake: &impl Fn()) {
    st.joining = Some(n.ssid.clone());
    st.failed = None;
    publish(shared, st, wake);
    let fresh = key.is_some() || n.saved.is_none();
    let mut code = 0;
    if fresh {
        code = c.save_profile(i, &profile_xml(n, key));
    }
    let profile = if fresh { &n.ssid } else { n.saved.as_ref().unwrap_or(&n.ssid) };
    if code == 0 {
        code = c.connect(i, profile);
    }
    let mut ok = false;
    let mut fell_back = None;
    if code == 0 {
        let t = Instant::now();
        while !ok && t.elapsed() < Duration::from_secs(15) {
            thread::sleep(Duration::from_millis(500));
            let on = c.networks(i).ok().and_then(|l| l.into_iter().find(|x| x.connected)).map(|x| x.ssid);
            ok = on.as_deref() == Some(&n.ssid);
            // Windows gave up on this one and went back to another.
            if !ok && on.is_some() && t.elapsed() > Duration::from_secs(3) {
                fell_back = on;
                break;
            }
        }
    }
    st.joining = None;
    if !ok {
        if fresh && n.saved.is_none() {
            // Don't leave a profile with a wrong password behind.
            c.forget(i, &n.ssid);
        }
        let why = match (code, key.is_some()) {
            (0, false) if fell_back.is_some() => "It didn't answer, so you're back on the last network.",
            (0, true) => "Couldn't connect. Check the password.",
            (0, false) => "Couldn't connect. The network may be out of range.",
            (_, true) => "Windows didn't accept that password.",
            _ => "Windows couldn't start the connection.",
        };
        st.failed = Some((n.ssid.clone(), why.into()));
    }
}

// ------------------------------------------------- Bluetooth and sound

fn device_worker(rx: mpsc::Receiver<DevCmd>, shared: Arc<Mutex<Devices>>, active: Arc<AtomicBool>, wake: impl Fn()) {
    // SAFETY: first COM initialisation on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut st = Devices::default();
    loop {
        // Sound first: it's quick, Bluetooth can take a second.
        st.outputs = audio::endpoints(eRender);
        st.inputs = audio::endpoints(eCapture);
        publish(&shared, &st, &wake);
        st.bluetooth = bluetooth::paired();
        st.ready = true;
        publish(&shared, &st, &wake);
        let wait = if active.load(Ordering::Relaxed) { 3000 } else { 20_000 };
        match rx.recv_timeout(Duration::from_millis(wait)) {
            Ok(DevCmd::Refresh) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(DevCmd::Use(id)) => audio::set_default(&id),
            Ok(DevCmd::Bluetooth(d)) => {
                st.busy = Some(d.id.clone());
                st.failed = None;
                publish(&shared, &st, &wake);
                let mut ok = audio::bluetooth_link(&d.name, !d.connected);
                let t = Instant::now();
                while ok && t.elapsed() < Duration::from_secs(12) {
                    thread::sleep(Duration::from_millis(500));
                    if bluetooth::connected(&d.id) != d.connected {
                        break;
                    }
                }
                ok = ok && bluetooth::connected(&d.id) != d.connected;
                st.busy = None;
                if !ok {
                    let why = if d.connected { "Couldn't disconnect." } else { "Couldn't connect. Is it on and nearby?" };
                    st.failed = Some((d.id, why.into()));
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

mod bluetooth {
    use super::{Device, HSTRING};
    use windows::{
        Devices::{
            Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice},
            Enumeration::{DeviceInformation, DeviceInformationKind},
        },
        Foundation::{IPropertyValue, IReference},
        core::Interface,
    };

    pub fn paired() -> Vec<Device> {
        let mut out: Vec<Device> = Vec::new();
        for le in [false, true] {
            let sel = if le { BluetoothLEDevice::GetDeviceSelectorFromPairingState(true) } else { BluetoothDevice::GetDeviceSelectorFromPairingState(true) };
            let Some(found) = sel.ok().and_then(|s| DeviceInformation::FindAllAsyncAqsFilter(&s).ok()).and_then(|o| o.join().ok()) else { continue };
            for info in found {
                let (Ok(id), Ok(name)) = (info.Id(), info.Name()) else { continue };
                let (id, name) = (id.to_string(), name.to_string());
                // Dual-mode devices show up on both lists.
                if name.is_empty() || out.iter().any(|d| d.name == name) {
                    continue;
                }
                let connected = connected(&id);
                let class = if le { None } else { class(&id) };
                out.push(Device {
                    glyph: glyph(class, &name),
                    audio: class == Some(4) || super::audio::bluetooth_known(&name),
                    battery: if connected { battery(&name) } else { None },
                    connected,
                    id,
                    name,
                });
            }
        }
        out.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        out
    }

    pub fn connected(id: &str) -> bool {
        let h = HSTRING::from(id);
        let s = if id.starts_with("BluetoothLE#") {
            BluetoothLEDevice::FromIdAsync(&h).and_then(|o| o.join()).and_then(|d| d.ConnectionStatus())
        } else {
            BluetoothDevice::FromIdAsync(&h).and_then(|o| o.join()).and_then(|d| d.ConnectionStatus())
        };
        s == Ok(BluetoothConnectionStatus::Connected)
    }

    /// Major device class: 1 computer, 2 phone, 4 audio/video, 5 peripheral, 7 wearable.
    fn class(id: &str) -> Option<i32> {
        BluetoothDevice::FromIdAsync(&HSTRING::from(id)).ok()?.join().ok()?.ClassOfDevice().ok()?.MajorClass().ok().map(|c| c.0)
    }

    fn glyph(class: Option<i32>, name: &str) -> &'static str {
        let n = name.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|w| n.contains(w));
        if has(&["buds", "headphone", "airpods", "earbuds", "headset", "wh-", "wf-", "ear"]) {
            "\u{E7F6}"
        } else if has(&["mouse", "mx master", "anywhere"]) {
            "\u{E962}"
        } else if has(&["keyboard", "keys"]) {
            "\u{E92E}"
        } else if has(&["controller", "gamepad", "dualsense"]) {
            "\u{E7FC}"
        } else if has(&["watch", "band"]) {
            "\u{E95E}"
        } else {
            match class {
                Some(1) => "\u{E7F8}",
                Some(2) => "\u{E8EA}",
                Some(4) => "\u{E7F5}",
                _ => "\u{E702}",
            }
        }
    }

    /// The charge Windows shows in its own Bluetooth settings.
    fn battery(name: &str) -> Option<u8> {
        const KEY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
        let aqs = HSTRING::from(format!("System.ItemNameDisplay:~~\"{}\"", name.replace('"', "")));
        let props = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(KEY)]);
        let found = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&aqs, &props, DeviceInformationKind::Device).ok()?.join().ok()?;
        found.into_iter().find_map(|d| {
            let v = d.Properties().ok()?.Lookup(&HSTRING::from(KEY)).ok()?;
            v.cast::<IPropertyValue>().ok().and_then(|p| p.GetUInt8().ok()).or_else(|| v.cast::<IReference<u8>>().ok()?.Value().ok())
        }).filter(|b| *b <= 100)
    }
}

mod audio {
    use super::*;
    use windows::Win32::{
        Foundation::PROPERTYKEY,
        Media::{
            Audio::{DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED, IDeviceTopology, IMMDevice, IPart},
            KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0},
        },
        System::Com::STGM_READ,
    };

    const NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
    const DESC: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 2 };
    const ADAPTER: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x026e516e_b814_414b_83cd_856d6fef4822), pid: 2 };
    const FORM: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 0 };

    fn enumerator() -> Option<IMMDeviceEnumerator> {
        // SAFETY: standard COM activation.
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.ok()
    }

    fn prop(d: &IMMDevice, key: &PROPERTYKEY) -> String {
        // SAFETY: read-only property store of a live device.
        unsafe { d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(key)) }.map(|v| v.to_string()).unwrap_or_default()
    }

    fn id(d: &IMMDevice) -> Option<String> {
        // SAFETY: the returned string is freed after copying.
        unsafe {
            let p = d.GetId().ok()?;
            let s = p.to_string().ok();
            windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const c_void));
            s
        }
    }

    fn devices(flow: EDataFlow, state: DEVICE_STATE) -> Vec<IMMDevice> {
        let Some(e) = enumerator() else { return Vec::new() };
        // SAFETY: index stays below the collection's count.
        unsafe {
            let Ok(c) = e.EnumAudioEndpoints(flow, state) else { return Vec::new() };
            (0..c.GetCount().unwrap_or(0)).filter_map(|i| c.Item(i).ok()).collect()
        }
    }

    pub fn endpoints(flow: EDataFlow) -> Vec<Endpoint> {
        // SAFETY: plain query.
        let current = enumerator().and_then(|e| unsafe { e.GetDefaultAudioEndpoint(flow, eConsole) }.ok()).and_then(|d| id(&d));
        let mut out: Vec<Endpoint> = devices(flow, DEVICE_STATE_ACTIVE)
            .into_iter()
            .filter_map(|d| {
                let id = id(&d)?;
                let glyph = match (flow == eCapture, prop(&d, &FORM).parse::<u32>().unwrap_or(0)) {
                    (true, 5 | 3) => "\u{E95B}",
                    (true, _) => "\u{E720}",
                    (_, 3 | 5) => "\u{E7F6}",
                    (_, 9) => "\u{E7F4}",
                    _ => "\u{E7F5}",
                };
                Some(Endpoint { current: current.as_deref() == Some(&id), name: prop(&d, &DESC), detail: prop(&d, &ADAPTER), glyph, id })
            })
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Makes a device the default for everything. Windows has no public call
    /// for this; its own sound settings use this interface too.
    pub fn set_default(id: &str) {
        const CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
        const POLICY: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
        /// IUnknown's three slots, then ten we don't use.
        const SET_DEFAULT: usize = 13;
        type SetDefault = unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> windows::core::HRESULT;
        let id = HSTRING::from(id);
        // SAFETY: the vtable layout has been stable since Windows 7; a failed
        // QueryInterface means the call is never made.
        unsafe {
            let Ok(u) = CoCreateInstance::<_, windows::core::IUnknown>(&CLIENT, None, CLSCTX_ALL) else { return };
            let mut p: *mut c_void = std::ptr::null_mut();
            if u.query(&POLICY, &mut p).is_err() || p.is_null() {
                return;
            }
            let owned = windows::core::IUnknown::from_raw(p);
            let vtbl = *(p as *const *const *const c_void);
            let f: SetDefault = std::mem::transmute(*vtbl.add(SET_DEFAULT));
            for role in 0..3 {
                let _ = f(p, PCWSTR(id.as_ptr()), role);
            }
            drop(owned);
        }
    }

    fn bluetooth_endpoints(name: &str) -> Vec<IMMDevice> {
        let state = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0);
        let mut all = devices(eRender, state);
        all.extend(devices(eCapture, state));
        all.retain(|d| prop(d, &NAME).contains(name));
        all
    }

    pub fn bluetooth_known(name: &str) -> bool {
        !bluetooth_endpoints(name).is_empty()
    }

    /// Connects or drops a Bluetooth audio device through its audio driver.
    pub fn bluetooth_link(name: &str, connect: bool) -> bool {
        const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
        let mut sent = false;
        for d in bluetooth_endpoints(name) {
            // SAFETY: COM calls on live objects; the property struct is a local.
            let done = unsafe {
                (|| -> windows::core::Result<()> {
                    let topo: IDeviceTopology = d.Activate(CLSCTX_ALL, None)?;
                    let part: IPart = topo.GetConnector(0)?.GetConnectedTo()?.cast()?;
                    let far = part.GetTopologyObject()?.GetDeviceId()?;
                    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                    let dev = e.GetDevice(PCWSTR(far.0));
                    windows::Win32::System::Com::CoTaskMemFree(Some(far.0 as *const c_void));
                    let ks: IKsControl = dev?.Activate(CLSCTX_ALL, None)?;
                    // KSPROPERTY_ONESHOT_RECONNECT = 0, _DISCONNECT = 1; flag 1 = get.
                    let p = KSIDENTIFIER { Anonymous: KSIDENTIFIER_0 { Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: u32::from(!connect), Flags: 1 } } };
                    let mut n = 0u32;
                    ks.KsProperty(&p, size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut n)
                })()
            };
            sent |= done.is_ok();
        }
        sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(ssid: &str, signal: u32, saved: bool, connected: bool) -> Network {
        Network { ssid: ssid.into(), signal, lock: Lock::Wpa2, saved: saved.then(|| ssid.into()), connected }
    }

    #[test]
    fn one_row_per_network_best_first() {
        let l = merge(vec![n("far", 20, false, false), n("home", 40, false, false), n("home", 80, true, true), n("near", 90, false, false), n("work", 35, true, false)]);
        assert_eq!(l.iter().map(|x| x.ssid.as_str()).collect::<Vec<_>>(), ["home", "work", "near", "far"]);
        assert!(l[0].connected && l[0].signal == 80 && l[0].saved.is_some());
    }

    #[test]
    fn profile_escapes_names_and_passwords() {
        let x = profile_xml(&n("A&B", 1, false, false), Some("p<w>\"d"));
        assert!(x.contains("<name>A&amp;B</name>") && x.contains("<hex>412642</hex>") && x.contains("p&lt;w&gt;&quot;d"));
    }

    #[test]
    #[ignore = "reads this PC's devices"]
    fn read_real() {
        // SAFETY: COM for this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let c = wlan::Client::open();
        let i = c.as_ref().and_then(|c| c.interface());
        let r = c.as_ref().zip(i.as_ref()).map(|(c, i)| c.networks(i));
        // Counts only: names say where this PC is.
        match r {
            Some(Ok(l)) => eprintln!("wifi: {} networks, connected {}, saved {}", l.len(), l.iter().filter(|n| n.connected).count(), l.iter().filter(|n| n.saved.is_some()).count()),
            Some(Err(wlan::Error::Location)) => eprintln!("wifi: needs location"),
            _ => eprintln!("wifi: none"),
        }
        eprintln!("online: {:?}", online().map(|o| o.1));
        let t = Instant::now();
        let b = bluetooth::paired();
        eprintln!("bluetooth: {} paired in {:?}: {:?}", b.len(), t.elapsed(), b.iter().map(|d| (d.connected, d.audio, d.battery)).collect::<Vec<_>>());
        eprintln!("out: {:?}\nin: {:?}", audio::endpoints(eRender), audio::endpoints(eCapture));
    }
}
