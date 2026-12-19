//! Live data for the island: system load, privacy indicators (mic / camera in
//! use), lock keys, the output audio level and the weather. Sampled on
//! background threads; the UI reads snapshots.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub cpu: f32,
    pub ram: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub disk: f32,
    pub disk_free_gb: f32,
    pub uptime_h: f32,
    pub mic_in_use: bool,
    pub cam_in_use: bool,
    pub caps: bool,
}

#[derive(Clone, Default)]
pub struct Day {
    pub label: String,
    pub max: i32,
    pub min: i32,
    pub code: u32,
}

#[derive(Clone, Default)]
pub struct Weather {
    pub place: String,
    pub temp: i32,
    pub feels: i32,
    pub desc: String,
    pub humidity: u32,
    pub wind: u32,
    pub code: u32,
    pub days: Vec<Day>,
}

pub struct Live {
    pub stats: Arc<Mutex<Stats>>,
    pub weather: Arc<Mutex<Option<Weather>>>,
    peak: Arc<AtomicU32>,
}

impl Live {
    pub fn start(wake: impl Fn() + Send + Clone + 'static) -> Self {
        let stats = Arc::new(Mutex::new(Stats::default()));
        let weather = Arc::new(Mutex::new(None));
        let peak = Arc::new(AtomicU32::new(0));
        {
            let stats = stats.clone();
            let wake = wake.clone();
            thread::Builder::new()
                .name("monet-stats".into())
                .spawn(move || {
                    let mut cpu = CpuMeter::default();
                    let mut slow = Instant::now() - Duration::from_secs(60);
                    let mut s = Stats::default();
                    loop {
                        s.caps = caps_lock();
                        if slow.elapsed() > Duration::from_millis(1000) {
                            slow = Instant::now();
                            s.cpu = cpu.sample();
                            (s.ram, s.ram_used_gb, s.ram_total_gb) = memory();
                            (s.disk, s.disk_free_gb) = disk();
                            s.uptime_h = uptime_hours();
                            s.mic_in_use = in_use("microphone");
                            s.cam_in_use = in_use("webcam");
                        }
                        let changed = stats.lock().map(|mut cur| {
                            let changed = cur.caps != s.caps || cur.mic_in_use != s.mic_in_use || cur.cam_in_use != s.cam_in_use;
                            *cur = s;
                            changed
                        });
                        if changed.unwrap_or(false) {
                            wake();
                        }
                        thread::sleep(Duration::from_millis(150));
                    }
                })
                .ok();
        }
        {
            let weather = weather.clone();
            let wake = wake.clone();
            thread::Builder::new()
                .name("monet-weather".into())
                .spawn(move || {
                    loop {
                        let got = fetch_weather();
                        let ok = got.is_some();
                        if let Some(w) = got {
                            if let Ok(mut cur) = weather.lock() {
                                *cur = Some(w);
                            }
                            wake();
                        }
                        thread::sleep(Duration::from_secs(if ok { 30 * 60 } else { 120 }));
                    }
                })
                .ok();
        }
        {
            let peak = peak.clone();
            thread::Builder::new().name("monet-meter".into()).spawn(move || meter_loop(&peak)).ok();
        }
        Self { stats, weather, peak }
    }

    /// Whether the first sample has been taken.
    pub fn ready(&self) -> bool {
        self.stats.lock().is_ok_and(|s| s.ram_total_gb > 0.0)
    }

    pub fn stats(&self) -> Stats {
        self.stats.lock().map(|s| *s).unwrap_or_default()
    }

    pub fn weather(&self) -> Option<Weather> {
        self.weather.lock().ok().and_then(|w| w.clone())
    }

    /// Output audio peak, 0..1 (for the visualiser).
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.peak.load(Ordering::Relaxed))
    }
}

#[derive(Default)]
struct CpuMeter {
    last: Option<(u64, u64)>,
}

impl CpuMeter {
    fn sample(&mut self) -> f32 {
        use windows::Win32::{Foundation::FILETIME, System::Threading::GetSystemTimes};
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        // SAFETY: out-params are valid FILETIMEs.
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0.0;
        }
        let v = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
        let (idle, total) = (v(idle), v(kernel) + v(user));
        let out = match self.last {
            Some((i0, t0)) if total > t0 => 1.0 - (idle - i0) as f32 / (total - t0) as f32,
            _ => 0.0,
        };
        self.last = Some((idle, total));
        out.clamp(0.0, 1.0)
    }
}

fn memory() -> (f32, f32, f32) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: dwLength is set as the API requires.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return (0.0, 0.0, 0.0);
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total = m.ullTotalPhys as f32 / gb;
    let used = (m.ullTotalPhys - m.ullAvailPhys) as f32 / gb;
    (used / total.max(0.01), used, total)
}

fn disk() -> (f32, f32) {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::w};
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: out-params are valid u64s.
    if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), None, Some(&mut total), Some(&mut free)) }.is_err() || total == 0 {
        return (0.0, 0.0);
    }
    (1.0 - free as f32 / total as f32, free as f32 / 1024.0 / 1024.0 / 1024.0)
}

fn uptime_hours() -> f32 {
    // SAFETY: no arguments.
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() as f32 / 3_600_000.0 }
}

/// Caps Lock's toggle state. Key state is per input queue, so a background
/// thread joins the foreground window's queue for the read.
fn caps_lock() -> bool {
    use windows::Win32::{
        System::Threading::{AttachThreadInput, GetCurrentThreadId},
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, VK_CAPITAL},
            WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
        },
    };
    // SAFETY: attaches to the foreground thread only for the read, then detaches.
    unsafe {
        let fg = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let me = GetCurrentThreadId();
        let attached = fg != 0 && fg != me && AttachThreadInput(me, fg, true).as_bool();
        let on = GetKeyState(VK_CAPITAL.0 as i32) & 1 == 1;
        if attached {
            let _ = AttachThreadInput(me, fg, false);
        }
        on
    }
}

/// Whether any app is using the capability right now: Windows records each
/// use under CapabilityAccessManager, with LastUsedTimeStop 0 while in use.
pub fn in_use(capability: &str) -> bool {
    use windows::{
        Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW},
        core::{PCWSTR, PWSTR},
    };
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    // SAFETY: registry reads with owned buffers; every opened key is closed.
    unsafe fn check(root: HKEY, path: &str, depth: u32) -> bool {
        unsafe {
            let mut key = HKEY::default();
            let p = wide(path);
            if RegOpenKeyExW(root, PCWSTR(p.as_ptr()), None, KEY_READ, &mut key).is_err() {
                return false;
            }
            let mut found = false;
            let mut stop = 1u64;
            let mut size = 8u32;
            let name = wide("LastUsedTimeStop");
            let start = wide("LastUsedTimeStart");
            let mut begun = 0u64;
            let mut bsize = 8u32;
            if RegQueryValueExW(key, PCWSTR(name.as_ptr()), None, None, Some((&mut stop as *mut u64).cast()), Some(&mut size)).is_ok()
                && RegQueryValueExW(key, PCWSTR(start.as_ptr()), None, None, Some((&mut begun as *mut u64).cast()), Some(&mut bsize)).is_ok()
                && stop == 0
                && begun != 0
            {
                found = true;
            }
            if !found && depth > 0 {
                let mut i = 0;
                loop {
                    let mut buf = [0u16; 512];
                    let mut len = buf.len() as u32;
                    if RegEnumKeyExW(key, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                        break;
                    }
                    let sub = String::from_utf16_lossy(&buf[..len as usize]);
                    if check(key, &sub, depth - 1) {
                        found = true;
                        break;
                    }
                    i += 1;
                }
            }
            let _ = RegCloseKey(key);
            found
        }
    }
    let path = format!(r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\{capability}");
    // SAFETY: see check.
    unsafe { check(HKEY_CURRENT_USER, &path, 2) }
}

fn meter_loop(peak: &AtomicU32) {
    use windows::Win32::{
        Media::Audio::{Endpoints::IAudioMeterInformation, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    };
    // SAFETY: COM is initialised on this thread before use.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        loop {
            let meter: Option<IAudioMeterInformation> = (|| {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                dev.Activate(CLSCTX_ALL, None).ok()
            })();
            let Some(meter) = meter else {
                thread::sleep(Duration::from_secs(5));
                continue;
            };
            // Re-open the endpoint now and then: the default device can change.
            for _ in 0..600 {
                let v = meter.GetPeakValue().unwrap_or(0.0);
                peak.store(v.to_bits(), Ordering::Relaxed);
                thread::sleep(Duration::from_millis(33));
            }
        }
    }
}

/// Current weather and three days from wttr.in (located by IP; no key, no
/// personal data sent).
fn fetch_weather() -> Option<Weather> {
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(10)).user_agent("curl/8").build().ok()?;
    let v: serde_json::Value = http.get("https://wttr.in/?format=j1").send().ok()?.error_for_status().ok()?.json().ok()?;
    let cur = v.get("current_condition")?.get(0)?;
    let s = |x: &serde_json::Value, k: &str| x.get(k).and_then(|v| v.as_str()).unwrap_or("").to_owned();
    let n = |x: &serde_json::Value, k: &str| s(x, k).parse::<i32>().unwrap_or(0);
    let place = v.get("nearest_area").and_then(|a| a.get(0)).and_then(|a| a.get("areaName")).and_then(|a| a.get(0)).map(|a| s(a, "value")).unwrap_or_default();
    let desc = cur.get("weatherDesc").and_then(|d| d.get(0)).map(|d| s(d, "value")).unwrap_or_default();
    let days = v
        .get("weather")
        .and_then(|w| w.as_array())
        .map(|list| {
            list.iter()
                .enumerate()
                .map(|(i, d)| Day {
                    label: match i {
                        0 => "Today".into(),
                        1 => "Tomorrow".into(),
                        _ => weekday_of(&s(d, "date")),
                    },
                    max: n(d, "maxtempC"),
                    min: n(d, "mintempC"),
                    code: d.get("hourly").and_then(|h| h.get(4)).map(|h| known_code(n(h, "weatherCode") as u32, &h.get("weatherDesc").and_then(|d| d.get(0)).map(|d| s(d, "value")).unwrap_or_default())).unwrap_or(113),
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Weather {
        place,
        temp: n(cur, "temp_C"),
        feels: n(cur, "FeelsLikeC"),
        desc: desc.trim().to_owned(),
        humidity: n(cur, "humidity") as u32,
        wind: n(cur, "windspeedKmph") as u32,
        code: known_code(n(cur, "weatherCode") as u32, &desc),
        days,
    })
}

/// wttr.in sometimes sends codes outside its documented list (149 for
/// "Smoky haze"); read those from the description instead of guessing rain.
fn known_code(code: u32, desc: &str) -> u32 {
    const KNOWN: [u32; 48] = [
        113, 116, 119, 122, 143, 176, 179, 182, 185, 200, 227, 230, 248, 260, 263, 266, 281, 284, 293, 296, 299, 302, 305, 308, 311, 314, 317, 320, 323, 326, 329, 332, 335, 338, 350, 353, 356, 359,
        362, 365, 368, 371, 374, 377, 386, 389, 392, 395,
    ];
    if KNOWN.contains(&code) {
        return code;
    }
    let d = desc.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|k| d.contains(k));
    if has(&["thunder", "storm"]) {
        200
    } else if has(&["snow", "sleet", "ice", "blizzard"]) {
        338
    } else if has(&["rain", "drizzle", "shower"]) {
        296
    } else if has(&["haze", "smoke", "smoky", "mist", "fog", "dust", "sand"]) {
        143
    } else if has(&["partly"]) {
        116
    } else if has(&["sun", "clear"]) {
        113
    } else {
        119
    }
}

/// "2026-12-20" -> "Sun".
fn weekday_of(date: &str) -> String {
    let mut it = date.split('-').filter_map(|x| x.parse::<i32>().ok());
    let (Some(y), Some(m), Some(d)) = (it.next(), it.next(), it.next()) else { return String::new() };
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][weekday(y, m as u32, d as u32) as usize].to_owned()
}

/// Day of the week, 0 = Sunday (Sakamoto's method).
pub fn weekday(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32) % 7) as u32
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Today's (year, month, day).
pub fn today() -> (i32, u32, u32) {
    // SAFETY: no arguments.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (i32::from(t.wYear), u32::from(t.wMonth), u32::from(t.wDay))
}

/// A Segoe Fluent weather glyph for a WWO weather code (what wttr.in reports).
pub fn weather_glyph(code: u32) -> &'static str {
    match code {
        113 => "\u{E706}",                                    // sunny
        116 => "\u{E9C0}",                                    // partly cloudy
        119 | 122 => "\u{E753}",                              // cloudy
        // Segoe's fog glyph (three bars) reads as a menu icon: use a cloud.
        143 | 248 | 260 => "\u{E753}",                        // fog, haze
        200 | 386 | 389 | 392 | 395 => "\u{E9C6}",            // thunder
        179 | 227 | 230 | 323..=338 | 368 | 371 => "\u{E9C8}", // snow
        _ => "\u{E9C4}",                                      // rain
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn odd_weather_codes() {
        assert_eq!(super::known_code(149, "Smoky haze"), 143);
        assert_eq!(super::known_code(296, "Light rain"), 296);
        assert_eq!(super::known_code(999, ""), 119);
    }

    #[test]
    fn calendar_math() {
        assert_eq!(super::weekday(2026, 12, 18), 5); // Friday
        assert_eq!(super::days_in_month(2028, 2), 29);
    }

    #[test]
    #[ignore = "probe: reads this machine"]
    fn probe() {
        let mut c = super::CpuMeter::default();
        c.sample();
        std::thread::sleep(std::time::Duration::from_millis(300));
        println!("cpu {} mem {:?} disk {:?} mic {} cam {}", c.sample(), super::memory(), super::disk(), super::in_use("microphone"), super::in_use("webcam"));
        println!("weather {:?}", super::fetch_weather().map(|w| (w.place, w.temp, w.desc, w.days.len())));
    }
}
