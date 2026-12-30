//! Reminders typed into the launcher ("remind me in 20 min to call"): kept on
//! disk, so a restart does not lose them.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Reminder {
    /// When it is due, in seconds since 1970.
    pub at: u64,
    pub text: String,
}

impl Reminder {
    pub fn due(&self) -> bool {
        self.at <= now()
    }
    pub fn left(&self) -> Duration {
        Duration::from_secs(self.at.saturating_sub(now()))
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Seconds since local midnight.
pub fn day_secs() -> u64 {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    t.wHour as u64 * 3600 + t.wMinute as u64 * 60 + t.wSecond as u64
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("reminders.json"))
}

/// The list, read from disk once: the island asks for it every frame.
static LIST: Mutex<Option<Vec<Reminder>>> = Mutex::new(None);

fn load() -> Vec<Reminder> {
    let mut list: Vec<Reminder> = path().and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    list.sort_by_key(|r| r.at);
    list
}

/// The reminders that are set, soonest first.
pub fn list() -> Vec<Reminder> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load).clone()
}

/// The soonest one, without copying the list.
pub fn next() -> Option<Reminder> {
    LIST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load).first().cloned()
}

pub fn add(secs: u64, text: &str) {
    change(|list| list.push(Reminder { at: now() + secs, text: text.to_owned() }));
}

pub fn remove(gone: &Reminder) {
    change(|list| {
        if let Some(i) = list.iter().position(|r| r == gone) {
            list.remove(i);
        }
    });
}

fn change(edit: impl FnOnce(&mut Vec<Reminder>)) {
    let mut lock = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let list = lock.get_or_insert_with(load);
    edit(list);
    list.sort_by_key(|r| r.at);
    save(list);
}

fn save(list: &[Reminder]) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(json) = serde_json::to_vec_pretty(list) {
        let _ = std::fs::write(p, json);
    }
}

/// What a typed reminder asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    /// Seconds from now.
    pub secs: u64,
    pub text: String,
}

/// "in 20 min", "at 5:30 PM", "tomorrow at 9:00 AM": when a wish comes due,
/// for the launcher to show before it is set.
pub fn when(secs: u64, day_secs: u64) -> String {
    let at = day_secs + secs;
    if secs < 3 * 3600 {
        return format!("in {}", span(secs));
    }
    let (h, m) = ((at / 3600) % 24, (at / 60) % 60);
    let clock = format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" });
    match at / 86_400 {
        0 => format!("at {clock}"),
        1 => format!("tomorrow at {clock}"),
        d => format!("in {d} days at {clock}"),
    }
}

/// "45 sec", "20 min", "1 h 30 min", "2 days".
pub fn span(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} sec"),
        60..3600 => format!("{} min", secs.div_ceil(60)),
        3600..86_400 => {
            let m = (secs / 60) % 60;
            if m == 0 { format!("{} h", secs / 3600) } else { format!("{} h {m} min", secs / 3600) }
        }
        _ => format!("{} days", secs / 86_400),
    }
}

/// Reads "remind me in 20 min to call", "remind me to call in 1h30m",
/// "remind me at 5pm to leave", "remind me tomorrow at 9 standup".
/// `day_secs` is the local time now, for the "at" forms.
pub fn parse(query: &str, day_secs: u64) -> Option<Wish> {
    let lower = query.trim().to_ascii_lowercase();
    let original = query.trim();
    let start = ["remind me ", "remind ", "reminder "].iter().find(|p| lower.starts_with(*p))?.len();
    // Words with where they sit, so the message keeps its capitals.
    let words: Vec<(&str, &str)> = lower[start..].split_whitespace().zip(original[start..].split_whitespace()).collect();
    for i in 0..words.len() {
        let tomorrow = words[i].0 == "tomorrow";
        let j = if tomorrow { i + 1 } else { i };
        let Some(&(word, _)) = words.get(j) else { continue };
        let low: Vec<&str> = words[j + 1..].iter().map(|w| w.0).collect();
        let found = match word {
            "in" | "after" if !tomorrow => duration(&low),
            "at" => clock(&low).map(|(t, used)| {
                let secs = match (tomorrow, t > day_secs) {
                    (true, _) => t + 86_400 - day_secs,
                    (false, true) => t - day_secs,
                    (false, false) => t + 86_400 - day_secs,
                };
                (secs, used)
            }),
            _ => None,
        };
        let Some((secs, used)) = found else { continue };
        if secs == 0 || secs > 366 * 86_400 {
            continue;
        }
        // What is left once the time is taken out is the message.
        let mut rest: Vec<&str> = words[..i].iter().chain(&words[j + 1 + used..]).map(|w| w.1).collect();
        while rest.first().is_some_and(|w| ["to", "that", "about"].iter().any(|s| w.eq_ignore_ascii_case(s))) {
            rest.remove(0);
        }
        let text = if rest.is_empty() { "Reminder".to_owned() } else { rest.join(" ") };
        return Some(Wish { secs, text });
    }
    None
}

/// "20 min", "1h30m", "2 hours 15 minutes", "an hour": seconds, and how many
/// words it took.
fn duration(words: &[&str]) -> Option<(u64, usize)> {
    let mut total = 0.0;
    let mut used = 0;
    let mut i = 0;
    while i < words.len() {
        let word = words[i];
        if word == "and" && used > 0 {
            i += 1;
            continue;
        }
        // Either "20 min" as two words, or "1h30m" as one.
        let count = match word {
            "a" | "an" | "one" => Some(1.0),
            _ => word.parse::<f64>().ok(),
        };
        if let Some(n) = count {
            let Some(size) = words.get(i + 1).and_then(|u| unit(u)) else { break };
            total += n * size;
            i += 2;
        } else {
            let mut rest = word;
            let mut part = 0.0;
            while !rest.is_empty() {
                let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
                let letters = rest[digits..].find(|c: char| c.is_ascii_digit()).map_or(rest.len(), |k| digits + k);
                let (Ok(n), Some(size)) = (rest[..digits].parse::<f64>(), unit(&rest[digits..letters])) else {
                    part = 0.0;
                    break;
                };
                part += n * size;
                rest = &rest[letters..];
            }
            if part == 0.0 {
                break;
            }
            total += part;
            i += 1;
        }
        used = i;
    }
    (used > 0).then_some((total.round() as u64, used))
}

fn unit(word: &str) -> Option<f64> {
    Some(match word.trim_end_matches([',', '.']) {
        "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "m" | "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
        "d" | "day" | "days" => 86_400.0,
        _ => return None,
    })
}

/// "5pm", "5:30 pm", "17:30", "9", "noon": seconds after midnight, and how
/// many words it took. A bare hour from 1 to 7 means the afternoon.
fn clock(words: &[&str]) -> Option<(u64, usize)> {
    let first = *words.first()?;
    if first == "noon" {
        return Some((12 * 3600, 1));
    }
    if first == "midnight" {
        return Some((0, 1));
    }
    let digits = first.find(|c: char| !(c.is_ascii_digit() || c == ':')).unwrap_or(first.len());
    let (time, mut half) = first.split_at(digits);
    let mut used = 1;
    if half.is_empty() && words.get(1).is_some_and(|w| matches!(*w, "am" | "pm" | "a.m." | "p.m.")) {
        half = words[1];
        used = 2;
    }
    let pm = match half {
        "" => None,
        "am" | "a.m." => Some(false),
        "pm" | "p.m." => Some(true),
        _ => return None,
    };
    let (h, m) = time.split_once(':').unwrap_or((time, "0"));
    let (mut h, m): (u64, u64) = (h.parse().ok()?, m.parse().ok()?);
    if m > 59 || h > 23 || (pm.is_some() && !(1..=12).contains(&h)) {
        return None;
    }
    match pm {
        Some(true) => h = h % 12 + 12,
        Some(false) => h %= 12,
        None if !time.contains(':') && (1..=7).contains(&h) => h += 12,
        None => {}
    }
    Some((h * 3600 + m * 60, used))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEN_AM: u64 = 10 * 3600;

    fn wish(q: &str) -> Option<(u64, String)> {
        parse(q, TEN_AM).map(|w| (w.secs, w.text))
    }

    #[test]
    fn reads_reminders() {
        assert_eq!(wish("remind me in 20 min to call"), Some((1200, "call".into())));
        assert_eq!(wish("Remind me to call Asha in 1h30m"), Some((5400, "call Asha".into())));
        assert_eq!(wish("remind me in 2 hours and 15 minutes about Lunch"), Some((8100, "Lunch".into())));
        assert_eq!(wish("remind in an hour"), Some((3600, "Reminder".into())));
        assert_eq!(wish("remind me in 45s stretch"), Some((45, "stretch".into())));
        assert_eq!(wish("remind me at 5pm to leave"), Some((7 * 3600, "leave".into())));
        assert_eq!(wish("remind me at 5 to leave"), Some((7 * 3600, "leave".into())));
        assert_eq!(wish("remind me at 10:30 standup"), Some((1800, "standup".into())));
        assert_eq!(wish("remind me at 9 am water"), Some((23 * 3600, "water".into())));
        assert_eq!(wish("remind me tomorrow at 9:00 to send it"), Some((23 * 3600, "send it".into())));
        assert_eq!(wish("remind me to check in at work in 5 min"), Some((300, "check in at work".into())));
    }

    #[test]
    fn leaves_the_rest_alone() {
        for q in ["remind me", "remind me to call", "remind me in soon", "reminders", "20 min", "remind me at 25:00 x", "remind me in 0 min"] {
            assert_eq!(wish(q), None, "{q}");
        }
    }

    #[test]
    fn says_when() {
        assert_eq!(when(1200, TEN_AM), "in 20 min");
        assert_eq!(when(7 * 3600, TEN_AM), "at 5:00 PM");
        assert_eq!(when(23 * 3600, TEN_AM), "tomorrow at 9:00 AM");
        assert_eq!(span(5400), "1 h 30 min");
    }
}
