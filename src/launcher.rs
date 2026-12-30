//! The launcher: every shortcut in the Start Menu folders, searchable.

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct AppItem {
    pub name: String,
    pub lower: String,
    pub path: PathBuf,
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<AppItem>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let dir = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            // Admin consoles are not apps people launch from a drawer.
            if matches!(dir.as_str(), "administrative tools" | "windows tools" | "startup") {
                continue;
            }
            if depth < 4 {
                walk(&path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let lower = name.to_lowercase();
            const JUNK: [&str; 12] = ["uninstall", "readme", "license", "documentation", "help", "website", "release notes", "manual", "faq", "what's new", "changelog", "support"];
            const SYSTEM: [&str; 4] = ["administrative tools", "application verifier", "windows tools", "component services"];
            if JUNK.iter().any(|j| lower.contains(j)) || SYSTEM.iter().any(|j| lower.starts_with(j)) {
                continue;
            }
            out.push(AppItem { name, lower, path });
        }
    }
}

fn hidden_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("hidden_apps.txt"))
}

fn hidden() -> Vec<String> {
    hidden_path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| t.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect()).unwrap_or_default()
}

/// Keeps an app out of Monet's app drawer (the app itself stays installed).
pub fn hide(name: &str) {
    let mut h = hidden();
    let n = name.to_lowercase();
    if !h.contains(&n) {
        h.push(n);
    }
    if let Some(p) = hidden_path() {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, h.join("\n"));
    }
}

/// Brings every hidden app back; returns how many there were.
pub fn unhide_all() -> usize {
    let n = hidden().len();
    if let Some(p) = hidden_path() {
        let _ = std::fs::remove_file(p);
    }
    n
}

static STORE: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Reads every app Windows lists in Start, Store apps included (Claude, Terminal,
/// Photos...), which have no shortcut file to find. Runs in the background;
/// the next `scan` picks the result up.
pub fn refresh_store() {
    let _ = std::thread::Builder::new().name("monet-startapps".into()).spawn(|| {
        use std::os::windows::process::CommandExt;
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ForEach-Object { $_.Name + \"`t\" + $_.AppID }"])
            .creation_flags(0x0800_0000)
            .output();
        let Ok(out) = out else { return };
        let text = String::from_utf8_lossy(&out.stdout);
        let apps: Vec<(String, String)> = text
            .lines()
            .filter_map(|l| {
                let (name, id) = l.trim().split_once('\t')?;
                (!name.is_empty() && !id.is_empty()).then(|| (name.to_owned(), id.to_owned()))
            })
            .collect();
        if let Ok(mut s) = STORE.lock() {
            *s = apps;
        }
    });
}

fn junk(lower: &str) -> bool {
    const JUNK: [&str; 12] = ["uninstall", "readme", "license", "documentation", "help", "website", "release notes", "manual", "faq", "what's new", "changelog", "support"];
    JUNK.iter().any(|j| lower.contains(j))
}

pub fn scan() -> Vec<AppItem> {
    let mut out = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            walk(&Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"), 0, &mut out);
        }
    }
    // Apps Start knows that have no shortcut file in the folders above.
    let have: std::collections::HashSet<String> = out.iter().map(|a| a.lower.clone()).collect();
    if let Ok(store) = STORE.lock() {
        for (name, id) in store.iter() {
            let lower = name.to_lowercase();
            if have.contains(&lower) || junk(&lower) {
                continue;
            }
            out.push(AppItem { name: name.clone(), lower, path: PathBuf::from(format!("shell:AppsFolder\\{id}")) });
        }
    }
    let hidden = hidden();
    out.retain(|a| !hidden.contains(&a.lower));
    out.sort_by(|a, b| a.lower.cmp(&b.lower));
    out.dedup_by(|a, b| a.lower == b.lower);
    out
}

/// Items matching the query, best first: prefix matches before substring matches.
pub fn filter<'a>(items: &'a [AppItem], query: &str) -> Vec<&'a AppItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.iter().collect();
    }
    let mut hits: Vec<(u8, &AppItem)> = items
        .iter()
        .filter_map(|i| {
            if i.lower.starts_with(&q) {
                Some((0, i))
            } else if i.lower.split_whitespace().any(|w| w.starts_with(&q)) {
                Some((1, i))
            } else if i.lower.contains(&q) {
                Some((2, i))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by_key(|(rank, i)| (*rank, i.lower.clone()));
    hits.into_iter().map(|(_, i)| i).collect()
}

/// What the launcher offers besides apps for a typed query.
#[derive(Clone, Debug, PartialEq)]
pub enum Extra {
    /// The expression and its value.
    Calc(String, String),
    /// Title, `ms-settings:` page, Segoe glyph.
    Setting(&'static str, &'static str, char),
    /// Display name and the shortcut in the Recent folder.
    File(String, PathBuf),
    /// Web search for the query.
    Web(String),
    /// A quicklink: title, address, Segoe glyph.
    Link(String, String, char),
    /// A text snippet: key and the text it expands to.
    Snippet(String, String),
    /// An open window: handle, title, app name, the app's exe (for its icon).
    Window(isize, String, String, PathBuf),
    /// Copied text from the clipboard history, and how long ago.
    Clip(String, String),
    /// A Monet command: title, what it does, Segoe glyph.
    Command(&'static str, Command, char),
    /// A reminder about to be set: seconds from now and what it says.
    Remind(u64, String),
    /// A reminder already set; `None` is the line that says how to set one.
    Pending(Option<crate::reminders::Reminder>),
}

/// What the launcher can do besides opening things.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Lock,
    Power,
    DarkMode,
    Dnd,
    EyeComfort,
    Screenshot,
    Style,
    ClearClipboard,
    EditSnippets,
    MonetSettings,
    /// Snap the window that was in front when the launcher opened.
    Snap(crate::shell::Layout),
}

/// Launcher views, as filter chips under the search bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    All,
    Windows,
    Clipboard,
    Emoji,
}

pub const MODES: [(Mode, &str, char); 4] = [(Mode::All, "All", '\u{E71D}'), (Mode::Windows, "Windows", '\u{E737}'), (Mode::Clipboard, "Clipboard", '\u{E77F}'), (Mode::Emoji, "Emoji", '\u{E76E}')];

use crate::shell::Layout as L;

const COMMANDS: [(&str, &str, Command, char); 26] = [
    ("monet settings preferences options theme dock island", "Monet settings", Command::MonetSettings, '\u{E713}'),
    ("snap window left half", "Snap window: left half", Command::Snap(L::Left), '\u{E7F4}'),
    ("snap window right half", "Snap window: right half", Command::Snap(L::Right), '\u{E7F4}'),
    ("snap window maximize maximise full", "Snap window: maximise", Command::Snap(L::Maximize), '\u{E740}'),
    ("snap window center centre middle", "Snap window: centre", Command::Snap(L::Center), '\u{E7F4}'),
    ("snap window top half", "Snap window: top half", Command::Snap(L::Top), '\u{E7F4}'),
    ("snap window bottom half", "Snap window: bottom half", Command::Snap(L::Bottom), '\u{E7F4}'),
    ("snap window top left quarter", "Snap window: top-left quarter", Command::Snap(L::TopLeft), '\u{E7F4}'),
    ("snap window top right quarter", "Snap window: top-right quarter", Command::Snap(L::TopRight), '\u{E7F4}'),
    ("snap window bottom left quarter", "Snap window: bottom-left quarter", Command::Snap(L::BottomLeft), '\u{E7F4}'),
    ("snap window bottom right quarter", "Snap window: bottom-right quarter", Command::Snap(L::BottomRight), '\u{E7F4}'),
    ("snap window left third", "Snap window: left third", Command::Snap(L::LeftThird), '\u{E7F4}'),
    ("snap window center centre middle third", "Snap window: centre third", Command::Snap(L::CenterThird), '\u{E7F4}'),
    ("snap window right third", "Snap window: right third", Command::Snap(L::RightThird), '\u{E7F4}'),
    ("snap window left two thirds", "Snap window: left two thirds", Command::Snap(L::LeftTwoThirds), '\u{E7F4}'),
    ("snap window right two thirds", "Snap window: right two thirds", Command::Snap(L::RightTwoThirds), '\u{E7F4}'),
    ("snippets edit text expand", "Edit snippets", Command::EditSnippets, '\u{E70F}'),
    ("lock screen", "Lock", Command::Lock, '\u{E72E}'),
    ("shut down shutdown power off restart reboot sleep sign out log off", "Power options", Command::Power, '\u{E7E8}'),
    ("dark mode light mode theme", "Switch dark mode", Command::DarkMode, '\u{E793}'),
    ("do not disturb dnd silence quiet focus", "Do not disturb", Command::Dnd, '\u{E7ED}'),
    ("eye comfort night light warm", "Eye comfort", Command::EyeComfort, '\u{E708}'),
    ("screenshot snip screen capture", "Screenshot", Command::Screenshot, '\u{E722}'),
    ("wallpaper style colour color theme icons monet", "Wallpaper & style", Command::Style, '\u{E790}'),
    ("clear clipboard history", "Clear clipboard history", Command::ClearClipboard, '\u{E74D}'),
    ("lock pc computer", "Lock", Command::Lock, '\u{E72E}'),
];

/// Data the launcher searches besides apps.
pub struct Sources<'a> {
    pub recent: &'a [(String, PathBuf, std::time::SystemTime)],
    /// Handle, title, app name, exe.
    pub windows: &'a [(isize, String, String, PathBuf)],
    /// Text and age label, newest first.
    pub clips: &'a [(String, String)],
    /// Snippet key and text.
    pub snippets: &'a [(String, String)],
}

/// Everything the launcher lists for a query in a view (apps aside).
pub fn suggestions(query: &str, mode: Mode, src: &Sources) -> Vec<Extra> {
    let q = query.trim().to_lowercase();
    match mode {
        Mode::Windows => src
            .windows
            .iter()
            .filter(|w| q.is_empty() || w.1.to_lowercase().contains(&q) || w.2.to_lowercase().contains(&q))
            .map(|w| Extra::Window(w.0, w.1.clone(), w.2.clone(), w.3.clone()))
            .collect(),
        Mode::Emoji => Vec::new(),
        Mode::Clipboard => src.clips.iter().filter(|c| q.is_empty() || c.0.to_lowercase().contains(&q)).map(|c| Extra::Clip(c.0.clone(), c.1.clone())).collect(),
        Mode::All => {
            if q.is_empty() {
                return Vec::new();
            }
            if let Some(wish) = crate::reminders::parse(query, crate::reminders::day_secs()) {
                return vec![Extra::Remind(wish.secs, wish.text)];
            }
            // "remind" alone lists what is set.
            if q.starts_with("remind") {
                let mut out: Vec<Extra> = crate::reminders::list().into_iter().map(|r| Extra::Pending(Some(r))).collect();
                out.push(Extra::Pending(None));
                return out;
            }
            // ";key" lists snippets.
            if let Some(key) = q.strip_prefix(';') {
                return src.snippets.iter().filter(|s| s.0.to_lowercase().starts_with(key)).map(|s| Extra::Snippet(s.0.clone(), s.1.clone())).collect();
            }
            let mut out = extras(query, src.recent);
            if matches!(out.first(), Some(Extra::Calc(..))) {
                return out;
            }
            // Open windows and commands go after the calculator, before settings.
            let mut head: Vec<Extra> = src
                .windows
                .iter()
                .filter(|w| w.1.to_lowercase().contains(&q) || w.2.to_lowercase().contains(&q))
                .take(4)
                .map(|w| Extra::Window(w.0, w.1.clone(), w.2.clone(), w.3.clone()))
                .collect();
            if q.chars().count() >= 2 {
                let mut seen = Vec::new();
                for (keys, title, cmd, glyph) in COMMANDS {
                    let hit = title.to_lowercase().starts_with(&q) || words_match(&q, keys);
                    // "snap" lists every layout; other words, the best two.
                    let cap = if "snap window".starts_with(&q) || q.starts_with("snap") { 16 } else { 2 };
                    if hit && !seen.contains(&cmd) && seen.len() < cap {
                        seen.push(cmd);
                        head.push(Extra::Command(title, cmd, glyph));
                    }
                }
                let clips = src.clips.iter().filter(|c| q.chars().count() >= 3 && c.0.to_lowercase().contains(&q)).take(2);
                let tail: Vec<Extra> = clips.map(|c| Extra::Clip(c.0.clone(), c.1.clone())).collect();
                let web = out.pop();
                out.extend(tail);
                out.extend(web);
            }
            head.extend(out);
            head
        }
    }
}

const SETTINGS: [(&str, &str, &str, char); 18] = [
    ("wifi wi-fi wireless network internet", "Wi-Fi", "ms-settings:network-wifi", '\u{E701}'),
    ("bluetooth devices pair headphones", "Bluetooth & devices", "ms-settings:bluetooth", '\u{E702}'),
    ("display brightness resolution screen monitor scale", "Display", "ms-settings:display", '\u{E7F4}'),
    ("sound audio volume speaker microphone", "Sound", "ms-settings:sound", '\u{E767}'),
    ("battery power sleep energy", "Power & battery", "ms-settings:powersleep", '\u{E83F}'),
    ("notifications alerts focus", "Notifications", "ms-settings:notifications", '\u{EA8F}'),
    ("update windows update upgrade", "Windows Update", "ms-settings:windowsupdate", '\u{E895}'),
    ("apps installed uninstall programs", "Installed apps", "ms-settings:appsfeatures", '\u{E71D}'),
    ("storage disk space cleanup drive", "Storage", "ms-settings:storagesense", '\u{EDA2}'),
    ("wallpaper background personalization", "Background", "ms-settings:personalization-background", '\u{E771}'),
    ("night light warm eye", "Night light", "ms-settings:nightlight", '\u{E708}'),
    ("privacy camera permissions location", "Privacy & security", "ms-settings:privacy", '\u{E72E}'),
    ("mouse touchpad trackpad cursor", "Mouse & touchpad", "ms-settings:devices-touchpad", '\u{E962}'),
    ("keyboard language input region", "Language & region", "ms-settings:regionlanguage", '\u{E765}'),
    ("vpn proxy", "VPN", "ms-settings:network-vpn", '\u{E705}'),
    ("date time clock timezone", "Date & time", "ms-settings:dateandtime", '\u{E823}'),
    ("hotspot mobile tethering", "Mobile hotspot", "ms-settings:network-mobilehotspot", '\u{E704}'),
    ("accounts sign-in password user", "Accounts", "ms-settings:accounts", '\u{E77B}'),
];

/// Recently opened files, newest first (the shortcuts Windows keeps in Recent).
pub fn recent_files() -> Vec<(String, PathBuf, std::time::SystemTime)> {
    let Some(base) = std::env::var_os("APPDATA") else { return Vec::new() };
    let Ok(read) = std::fs::read_dir(Path::new(&base).join(r"Microsoft\Windows\Recent")) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf, std::time::SystemTime)> = read
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                return None;
            }
            let name = path.file_stem()?.to_string_lossy().into_owned();
            let time = e.metadata().ok()?.modified().ok()?;
            Some((name, path, time))
        })
        .collect();
    out.sort_by(|a, b| b.2.cmp(&a.2));
    out.truncate(400);
    out
}

/// Calculator, settings, recent files and web search for a query.
pub fn extras(query: &str, recent: &[(String, PathBuf, std::time::SystemTime)]) -> Vec<Extra> {
    let q = query.trim();
    let mut out = Vec::new();
    if q.is_empty() {
        return out;
    }
    if let Some(link) = quicklink(q) {
        out.push(link);
        return out;
    }
    if let Some(url) = as_address(q) {
        out.push(Extra::Link(format!("Open {q}"), url, '\u{E71B}'));
    }
    if let Some(v) = convert(q) {
        out.push(Extra::Calc(q.to_owned(), v));
        return out;
    }
    if let Some(v) = crate::currency::convert(q) {
        out.push(Extra::Calc(q.to_owned(), v));
        return out;
    }
    if let Some(v) = calc(q) {
        out.push(Extra::Calc(q.to_owned(), format_number(v)));
        return out;
    }
    let lower = q.to_lowercase();
    if lower.chars().count() >= 2 {
        for (keys, title, uri, glyph) in SETTINGS {
            let hit = title.to_lowercase().starts_with(&lower) || words_match(&lower, keys);
            if hit && out.len() < 3 {
                out.push(Extra::Setting(title, uri, glyph));
            }
        }
        let mut files = 0;
        for (name, path, _) in recent {
            if files < 4 && name.to_lowercase().contains(&lower) {
                out.push(Extra::File(name.clone(), path.clone()));
                files += 1;
            }
        }
    }
    out.push(Extra::Web(q.to_owned()));
    out
}

/// Quicklink prefixes: "gh rust egui" searches GitHub, and so on.
pub const QUICKLINKS: [(&str, &str, &str, char); 7] = [
    ("gh", "GitHub", "https://github.com/search?type=repositories&q=", '\u{E943}'),
    ("yt", "YouTube", "https://www.youtube.com/results?search_query=", '\u{E714}'),
    ("ytm", "YouTube Music", "https://music.youtube.com/search?q=", '\u{E8D6}'),
    ("wiki", "Wikipedia", "https://en.wikipedia.org/w/index.php?search=", '\u{E82D}'),
    ("maps", "Google Maps", "https://www.google.com/maps/search/", '\u{E707}'),
    ("npm", "npm", "https://www.npmjs.com/search?q=", '\u{E7B8}'),
    ("crates", "crates.io", "https://crates.io/search?q=", '\u{E7B8}'),
];

fn quicklink(q: &str) -> Option<Extra> {
    let (head, rest) = q.split_once(' ')?;
    let rest = rest.trim();
    let (_, name, base, glyph) = QUICKLINKS.iter().find(|l| l.0.eq_ignore_ascii_case(head))?;
    if rest.is_empty() {
        return None;
    }
    Some(Extra::Link(format!("Search {name} for \u{201C}{rest}\u{201D}"), format!("{base}{}", encode(rest)), *glyph))
}

/// "github.com/x" or "https://..." as an address to open.
fn as_address(q: &str) -> Option<String> {
    if q.contains(' ') || q.contains('\\') {
        return None;
    }
    let lower = q.to_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Some(q.to_owned());
    }
    let host = lower.split('/').next()?;
    let tld = host.rsplit('.').next()?;
    // File names look like hosts too: "notes.md", "setup.exe".
    const FILES: [&str; 20] = ["txt", "md", "rs", "py", "js", "ts", "exe", "pdf", "png", "jpg", "doc", "docx", "zip", "json", "toml", "lnk", "mp4", "mp3", "ps1", "apk"];
    if FILES.contains(&tld) && !q.contains('/') {
        return None;
    }
    (host.contains('.') && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()) && !host.starts_with('.')).then(|| format!("https://{q}"))
}

fn encode(q: &str) -> String {
    let mut s = String::new();
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => s.push(b as char),
            b' ' => s.push('+'),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

/// Every typed word starts one of the key words: "snap left th" matches
/// "snap window left third".
fn words_match(q: &str, keys: &str) -> bool {
    let words: Vec<&str> = q.split_whitespace().collect();
    !words.is_empty() && words.iter().all(|w| keys.split(' ').any(|k| k.starts_with(w)))
}

/// A Google search address for the query.
pub fn web_url(q: &str) -> String {
    let mut s = String::from("https://www.google.com/search?q=");
    for b in q.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => s.push(b as char),
            b' ' => s.push('+'),
            _ => s.push_str(&format!("%{b:02X}")),
        }
    }
    s
}

fn format_number(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.10}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

/// Unit conversions: "10 km to mi", "72f in c", "1.5 gb as mb".
pub fn convert(src: &str) -> Option<String> {
    let s = src.trim().to_lowercase();
    // The last joining word, so "5 in in cm" reads as inches.
    let (left, to) = [" to ", " in ", " as "].iter().filter_map(|j| s.rsplit_once(j)).max_by_key(|(l, _)| l.len())?;
    let left = left.trim();
    let split = left.find(|c: char| !(c.is_ascii_digit() || ".,-".contains(c)))?;
    let value: f64 = left[..split].replace(',', "").parse().ok()?;
    let (from_kind, _, from_size) = unit(left[split..].trim())?;
    let (to_kind, symbol, to_size) = unit(to.trim())?;
    if from_kind != to_kind {
        return None;
    }
    let result = if from_kind == Kind::Temperature {
        // `size` marks the scale here: 0 Celsius, 1 Fahrenheit, 2 Kelvin.
        let celsius = match from_size as u8 {
            1 => (value - 32.0) / 1.8,
            2 => value - 273.15,
            _ => value,
        };
        match to_size as u8 {
            1 => celsius * 1.8 + 32.0,
            2 => celsius + 273.15,
            _ => celsius,
        }
    } else {
        value * from_size / to_size
    };
    if !result.is_finite() {
        return None;
    }
    // About six significant figures.
    let places = if result == 0.0 { 0 } else { (5 - result.abs().log10().floor() as i32).clamp(0, 10) as usize };
    let mut n = format!("{result:.places$}");
    if n.contains('.') {
        n = n.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    Some(format!("{n} {symbol}"))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Length,
    Mass,
    Data,
    Volume,
    Speed,
    Time,
    Temperature,
}

/// A unit's kind, short name and size in the kind's base unit.
fn unit(name: &str) -> Option<(Kind, &'static str, f64)> {
    use Kind::*;
    Some(match name {
        "mm" => (Length, "mm", 0.001),
        "cm" => (Length, "cm", 0.01),
        "m" | "meter" | "meters" | "metre" | "metres" => (Length, "m", 1.0),
        "km" | "kms" => (Length, "km", 1000.0),
        "in" | "inch" | "inches" => (Length, "in", 0.0254),
        "ft" | "foot" | "feet" => (Length, "ft", 0.3048),
        "yd" | "yard" | "yards" => (Length, "yd", 0.9144),
        "mi" | "mile" | "miles" => (Length, "mi", 1609.344),
        "mg" => (Mass, "mg", 0.001),
        "g" | "gram" | "grams" => (Mass, "g", 1.0),
        "kg" | "kgs" | "kilo" | "kilos" => (Mass, "kg", 1000.0),
        "lb" | "lbs" | "pound" | "pounds" => (Mass, "lb", 453.59237),
        "oz" | "ounce" | "ounces" => (Mass, "oz", 28.349523125),
        "b" | "byte" | "bytes" => (Data, "B", 1.0),
        "kb" => (Data, "KB", 1024.0),
        "mb" => (Data, "MB", 1048576.0),
        "gb" => (Data, "GB", 1073741824.0),
        "tb" => (Data, "TB", 1099511627776.0),
        "ml" => (Volume, "ml", 1.0),
        "l" | "liter" | "liters" | "litre" | "litres" => (Volume, "L", 1000.0),
        "gal" | "gallon" | "gallons" => (Volume, "gal", 3785.411784),
        "cup" | "cups" => (Volume, "cups", 236.5882365),
        "tbsp" => (Volume, "tbsp", 14.78676478125),
        "tsp" => (Volume, "tsp", 4.92892159375),
        "m/s" => (Speed, "m/s", 1.0),
        "km/h" | "kmh" | "kph" => (Speed, "km/h", 1.0 / 3.6),
        "mph" => (Speed, "mph", 0.44704),
        "kn" | "knot" | "knots" => (Speed, "kn", 0.514444444),
        "s" | "sec" | "secs" | "seconds" => (Time, "s", 1.0),
        "min" | "mins" | "minutes" => (Time, "min", 60.0),
        "h" | "hr" | "hrs" | "hour" | "hours" => (Time, "h", 3600.0),
        "d" | "day" | "days" => (Time, "days", 86400.0),
        "wk" | "week" | "weeks" => (Time, "weeks", 604800.0),
        "c" | "°c" | "celsius" => (Temperature, "°C", 0.0),
        "f" | "°f" | "fahrenheit" => (Temperature, "°F", 1.0),
        "k" | "kelvin" => (Temperature, "K", 2.0),
        _ => return None,
    })
}

/// Evaluates arithmetic: + - * / % ^, parentheses, decimals, unary minus,
/// x as times. Only for input that is clearly a sum, not a single number.
pub fn calc(src: &str) -> Option<f64> {
    let raw: Vec<char> = src.to_lowercase().replace('π', "pi").chars().filter(|c| !c.is_whitespace() && *c != ',').collect();
    // "3 x 4" multiplies; the x in "exp" is a letter.
    let s: Vec<char> = raw
        .iter()
        .enumerate()
        .map(|(i, &c)| match c {
            '×' => '*',
            '÷' => '/',
            'x' if i > 0 && (raw[i - 1].is_ascii_digit() || raw[i - 1] == ')') => '*',
            c => c,
        })
        .collect();
    if s.is_empty() || !s.iter().all(|c| c.is_ascii_alphanumeric() || "+-*/%^().".contains(*c)) {
        return None;
    }
    // Words must all be known functions or constants ("chrome" is an app).
    let text: String = s.iter().collect();
    let words: Vec<&str> = text.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| !w.is_empty()).collect();
    if !words.iter().all(|w| FUNCS.contains(w) || CONSTS.contains(w)) {
        return None;
    }
    let has_func = words.iter().any(|w| FUNCS.contains(w));
    if !has_func && (!s.iter().skip(1).any(|c| "+-*/%^".contains(*c)) || !s.iter().any(|c| c.is_ascii_digit() || c.is_ascii_alphabetic())) {
        return None;
    }
    let mut p = Calc { s, i: 0 };
    let v = p.sum()?;
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

const FUNCS: [&str; 9] = ["sqrt", "sin", "cos", "tan", "log", "ln", "abs", "round", "exp"];
const CONSTS: [&str; 2] = ["pi", "e"];

struct Calc {
    s: Vec<char>,
    i: usize,
}

impl Calc {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }
    fn sum(&mut self) -> Option<f64> {
        let mut v = self.product()?;
        while let Some(c @ ('+' | '-')) = self.peek() {
            self.i += 1;
            let r = self.product()?;
            v = if c == '+' { v + r } else { v - r };
        }
        Some(v)
    }
    fn product(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c @ ('*' | '/' | '%')) = self.peek() {
            self.i += 1;
            let r = self.power()?;
            v = match c {
                '*' => v * r,
                '/' => v / r,
                _ => v % r,
            };
        }
        Some(v)
    }
    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let e = self.power()?;
            return Some(base.powf(e));
        }
        Some(base)
    }
    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            '(' => {
                self.i += 1;
                let v = self.sum()?;
                (self.peek() == Some(')')).then(|| self.i += 1)?;
                Some(v)
            }
            c if c.is_ascii_alphabetic() => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_alphabetic()) {
                    self.i += 1;
                }
                let word: String = self.s[start..self.i].iter().collect();
                match word.as_str() {
                    "pi" => Some(std::f64::consts::PI),
                    "e" => Some(std::f64::consts::E),
                    f => {
                        // A function takes a bracketed argument (degrees for trig).
                        (self.peek() == Some('(')).then_some(())?;
                        let x = self.unary()?;
                        Some(match f {
                            "sqrt" => x.sqrt(),
                            "sin" => x.to_radians().sin(),
                            "cos" => x.to_radians().cos(),
                            "tan" => x.to_radians().tan(),
                            "log" => x.log10(),
                            "ln" => x.ln(),
                            "abs" => x.abs(),
                            "round" => x.round(),
                            "exp" => x.exp(),
                            _ => return None,
                        })
                    }
                }
            }
            _ => {
                let start = self.i;
                while self.peek().is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.i += 1;
                }
                self.s[start..self.i].iter().collect::<String>().parse().ok()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn converts_units() {
        let c = super::convert;
        assert_eq!(c("10 km to mi").as_deref(), Some("6.21371 mi"));
        assert_eq!(c("72f in c").as_deref(), Some("22.2222 °C"));
        assert_eq!(c("100 c to f").as_deref(), Some("212 °F"));
        assert_eq!(c("1.5 gb as mb").as_deref(), Some("1536 MB"));
        assert_eq!(c("5 in in cm").as_deref(), Some("12.7 cm"));
        assert_eq!(c("90 min to hours").as_deref(), Some("1.5 h"));
        assert_eq!(c("10 km to kg"), None);
        assert_eq!(c("sign in to chrome"), None);
    }

    use super::*;

    #[test]
    fn calculator() {
        assert_eq!(calc("2+3*4"), Some(14.0));
        assert_eq!(calc("(2+3)*4"), Some(20.0));
        assert_eq!(calc("2^10"), Some(1024.0));
        assert_eq!(calc("-3+5"), Some(2.0));
        assert_eq!(calc("1,000 x 3"), Some(3000.0));
        assert_eq!(calc("10/4"), Some(2.5));
        assert_eq!(calc("42"), None);
        assert_eq!(calc("chrome"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("2+"), None);
        assert_eq!(calc("20 + sqrt(16)"), Some(24.0));
        assert_eq!(calc("sqrt(16)"), Some(4.0));
        assert_eq!(calc("2*pi").map(|v| (v * 100.0).round()), Some(628.0));
        assert_eq!(calc("sin(90)"), Some(1.0));
        assert_eq!(calc("abs(-3)*2"), Some(6.0));
        assert_eq!(calc("sqrt(-1)"), None);
        assert_eq!(calc("exp"), None);
        assert_eq!(calc("explorer"), None);
        assert_eq!(format_number(0.1 + 0.2), "0.3");
        assert_eq!(web_url("rust egui & co"), "https://www.google.com/search?q=rust+egui+%26+co");
    }

    #[test]
    fn multi_word_commands() {
        let src = Sources { recent: &[], windows: &[], clips: &[], snippets: &[] };
        let r = suggestions("snap left third", Mode::All, &src);
        assert!(matches!(r[0], Extra::Command(_, Command::Snap(crate::shell::Layout::LeftThird), _)), "{r:?}");
        let r = suggestions("snap right h", Mode::All, &src);
        assert!(matches!(r[0], Extra::Command(_, Command::Snap(crate::shell::Layout::Right), _)), "{r:?}");
    }

    #[test]
    fn quicklinks() {
        assert_eq!(extras("gh egui dock", &[]), vec![Extra::Link("Search GitHub for \u{201C}egui dock\u{201D}".into(), "https://github.com/search?type=repositories&q=egui+dock".into(), '\u{E943}')]);
        assert!(matches!(&extras("github.com/emilk/egui", &[])[0], Extra::Link(_, u, _) if u == "https://github.com/emilk/egui"));
        assert!(!matches!(extras("readme.md", &[]).first(), Some(Extra::Link(..))));
        assert!(matches!(extras("example.com", &[]).first(), Some(Extra::Link(..))));
        assert!(!matches!(extras("1.5", &[]).first(), Some(Extra::Link(..))));
        assert!(!matches!(extras("gh", &[]).first(), Some(Extra::Link(..))));
    }

    #[test]
    fn views() {
        let wins = vec![(1isize, "Inbox - Mail".to_owned(), "Outlook".to_owned(), PathBuf::from("o.exe"))];
        let clips = vec![("hello world".to_owned(), "now".to_owned())];
        let snips = vec![("shrug".to_owned(), "¯\\_(ツ)_/¯".to_owned())];
        let src = Sources { recent: &[], windows: &wins, clips: &clips, snippets: &snips };
        assert!(matches!(&suggestions(";sh", Mode::All, &src)[0], Extra::Snippet(k, _) if k == "shrug"));
        assert!(matches!(suggestions("", Mode::Windows, &src)[0], Extra::Window(1, ..)));
        assert!(matches!(suggestions("hello", Mode::Clipboard, &src)[0], Extra::Clip(..)));
        assert!(suggestions("", Mode::All, &src).is_empty());
        let all = suggestions("outl", Mode::All, &src);
        assert!(matches!(all[0], Extra::Window(..)));
        let lock = suggestions("lock", Mode::All, &src);
        assert!(lock.iter().filter(|e| matches!(e, Extra::Command(_, Command::Lock, _))).count() == 1);
        let hel = suggestions("hello", Mode::All, &src);
        assert!(matches!(hel[hel.len() - 2], Extra::Clip(..)) && matches!(hel.last(), Some(Extra::Web(_))));
    }

    #[test]
    fn settings_match() {
        let e = extras("blue", &[]);
        assert!(matches!(e[0], Extra::Setting("Bluetooth & devices", _, _)));
        assert!(matches!(e.last(), Some(Extra::Web(_))));
        assert!(matches!(extras("12*12", &[])[0], Extra::Calc(_, ref v) if v == "144"));
    }
}
