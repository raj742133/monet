//! Meetings from a calendar's private address (Google Calendar's "secret
//! address in iCal format", or any other .ics link). The address is a secret,
//! so it is kept encrypted for this Windows account and only ever sent to the
//! server it names.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Mutex, Once,
        atomic::{AtomicU64, Ordering},
        mpsc::{Sender, channel},
    },
    time::Duration,
};

/// How far ahead occurrences are worked out: enough to mark this month and next.
const AHEAD: u64 = 62 * 86_400;
const BEHIND: u64 = 31 * 86_400;

#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// Seconds since 1970, UTC.
    pub start: u64,
    pub end: u64,
    pub title: String,
    pub all_day: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Off,
    Loading,
    /// How many events are coming up.
    Ready(usize),
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Off);
static EVENTS: Mutex<Vec<Event>> = Mutex::new(Vec::new());
/// Bumped whenever the events change, so widgets know to repaint.
static REVISION: AtomicU64 = AtomicU64::new(0);
static POKE: Mutex<Option<Sender<()>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn state() -> State {
    lock(&STATE).clone()
}

pub fn revision() -> u64 {
    REVISION.load(Ordering::Relaxed)
}

/// The meeting that is on or coming next, and the all-day event for today.
pub fn next() -> (Option<Event>, Option<Event>) {
    let now = crate::reminders::now();
    let events = lock(&EVENTS);
    let timed = events.iter().find(|e| !e.all_day && e.end > now).cloned();
    let today = events.iter().find(|e| e.all_day && e.start <= now && e.end > now).cloned();
    (timed, today)
}

/// Titles by day of the given month, for the calendar widget.
pub fn month(year: i32, month: u32) -> Vec<(u32, String)> {
    // Asked on every repaint of the widget, so worked out once per reading.
    static LAST: Mutex<Option<(u64, i32, u32, Vec<(u32, String)>)>> = Mutex::new(None);
    let rev = revision();
    let mut last = lock(&LAST);
    if let Some((_, _, _, days)) = last.as_ref().filter(|l| (l.0, l.1, l.2) == (rev, year, month)) {
        return days.clone();
    }
    let events = lock(&EVENTS);
    let mut out = Vec::new();
    for e in events.iter() {
        let Some(first) = zone::local(e.start) else { continue };
        let last = zone::local(e.end.saturating_sub(1).max(e.start)).unwrap_or(first);
        let (mut day, stop) = (days_from_civil(first.y, first.mo, first.d), days_from_civil(last.y, last.mo, last.d));
        while day <= stop {
            let (y, m, d) = civil_from_days(day);
            if (y, m) == (year, month) {
                out.push((d, e.title.clone()));
            }
            day += 1;
        }
    }
    *last = Some((rev, year, month, out.clone()));
    out
}

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("calendar.bin"))
}

fn link() -> Option<String> {
    let sealed = std::fs::read(path()?).ok()?;
    String::from_utf8(crate::ytm::dpapi(&sealed, false)?).ok()
}

/// `webcal:` is the same file over HTTPS.
fn address(typed: &str) -> Option<String> {
    let t = typed.trim();
    let url = match t.strip_prefix("webcal://") {
        Some(rest) => format!("https://{rest}"),
        None => t.to_owned(),
    };
    (url.starts_with("https://") && url.len() > 12 && !url.contains(char::is_whitespace)).then_some(url)
}

/// Keeps the address and reads it. Returns false for something that isn't one.
pub fn connect(typed: &str) -> bool {
    let Some(url) = address(typed) else {
        *lock(&STATE) = State::Failed("That isn't a calendar address. It starts with https:// and ends in .ics".into());
        return false;
    };
    let saved = path().zip(crate::ytm::dpapi(url.as_bytes(), true)).is_some_and(|(p, sealed)| {
        let _ = p.parent().map(std::fs::create_dir_all);
        std::fs::write(p, sealed).is_ok()
    });
    if !saved {
        *lock(&STATE) = State::Failed("Couldn't save the address".into());
        return false;
    }
    set_events(Vec::new());
    *lock(&STATE) = State::Loading;
    refresh();
    true
}

pub fn disconnect() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
    set_events(Vec::new());
    *lock(&STATE) = State::Off;
}

pub fn refresh() {
    if let Some(tx) = lock(&POKE).as_ref() {
        let _ = tx.send(());
    }
}

fn set_events(events: Vec<Event>) {
    let mut now = lock(&EVENTS);
    if *now != events {
        *now = events;
        REVISION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Reads the calendar now, every ten minutes, and whenever asked.
pub fn start(wake: impl Fn() + Send + 'static) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let (tx, rx) = channel();
        *lock(&POKE) = Some(tx);
        std::thread::spawn(move || {
            loop {
                let mut wait = 600;
                if let Some(url) = link() {
                    if *lock(&STATE) == State::Off {
                        *lock(&STATE) = State::Loading;
                    }
                    let got = fetch(&url);
                    // Disconnected or changed while it was on its way: drop it.
                    if link().as_deref() == Some(url.as_str()) {
                        match got {
                            Ok(events) => {
                                let now = crate::reminders::now();
                                *lock(&STATE) = State::Ready(events.iter().filter(|e| e.end > now).count());
                                set_events(events);
                            }
                            // What was read before stays on screen.
                            Err(e) => {
                                *lock(&STATE) = State::Failed(e);
                                wait = 60;
                            }
                        }
                        wake();
                    }
                }
                let _ = rx.recv_timeout(Duration::from_secs(wait));
                while rx.try_recv().is_ok() {}
            }
        });
    });
}

/// Errors never carry the address: it must not end up on screen or in a log.
fn fetch(url: &str) -> Result<Vec<Event>, String> {
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(30)).user_agent("Monet").build().map_err(|_| "No network".to_string())?;
    let resp = http.get(url).send().map_err(|_| "Couldn't reach the calendar. Check the connection.".to_string())?;
    if !resp.status().is_success() {
        return Err(format!("The calendar said no ({}). Copy the secret address again.", resp.status().as_u16()));
    }
    let body = resp.text().map_err(|_| "The download stopped halfway".to_string())?;
    if !body.contains("BEGIN:VCALENDAR") {
        return Err("That address isn't a calendar file. Use the one ending in .ics".into());
    }
    let now = crate::reminders::now();
    Ok(events(&body, now.saturating_sub(BEHIND), now + AHEAD, &zone::unix))
}

// ---- time zones

/// A wall-clock time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wall {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
}

mod zone {
    use super::Wall;
    use windows::{Globalization::Calendar, core::HSTRING};

    fn calendar(tz: Option<&str>) -> Option<Calendar> {
        let c = Calendar::new().ok()?;
        c.ChangeCalendarSystem(&HSTRING::from("GregorianCalendar")).ok()?;
        c.ChangeClock(&HSTRING::from("24HourClock")).ok()?;
        if let Some(tz) = tz {
            // An unknown name leaves the PC's own zone, which is the best guess.
            let _ = c.ChangeTimeZone(&HSTRING::from(tz));
        }
        Some(c)
    }

    /// 100 ns ticks from 1601 to 1970.
    const EPOCH: i64 = 116_444_736_000_000_000;

    /// When a wall-clock time in a zone (`None`: this PC's) happens.
    pub fn unix(w: Wall, tz: Option<&str>) -> Option<u64> {
        let c = calendar(tz)?;
        c.SetYear(w.y).ok()?;
        c.SetMonth(w.mo as i32).ok()?;
        c.SetDay(w.d as i32).ok()?;
        c.SetPeriod(1).ok()?;
        c.SetHour(w.h as i32).ok()?;
        c.SetMinute(w.mi as i32).ok()?;
        c.SetSecond(0).ok()?;
        c.SetNanosecond(0).ok()?;
        let t = c.GetDateTime().ok()?.UniversalTime;
        u64::try_from((t - EPOCH) / 10_000_000).ok()
    }

    /// The reading of this PC's clock at a moment.
    pub fn local(unix: u64) -> Option<Wall> {
        let c = calendar(None)?;
        c.SetDateTime(windows::Foundation::DateTime { UniversalTime: unix as i64 * 10_000_000 + EPOCH }).ok()?;
        Some(Wall {
            y: c.Year().ok()?,
            mo: c.Month().ok()? as u32,
            d: c.Day().ok()? as u32,
            h: c.Hour().ok()? as u32,
            mi: c.Minute().ok()? as u32,
        })
    }
}

// ---- civil dates (Howard Hinnant's algorithms)

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    ((yoe + era * 400 + i64::from(m <= 2)) as i32, m, d)
}

/// 0 is Sunday.
fn weekday(day: i64) -> u32 {
    (day + 4).rem_euclid(7) as u32
}

// ---- the file

/// One `NAME;PARAM=x:value` line.
struct Line<'a> {
    name: &'a str,
    params: &'a str,
    value: &'a str,
}

fn split(line: &str) -> Option<Line<'_>> {
    // A quoted parameter may hold a colon.
    let mut quoted = false;
    let colon = line.char_indices().find(|&(_, c)| {
        quoted ^= c == '"';
        c == ':' && !quoted
    })?;
    let (head, value) = (&line[..colon.0], &line[colon.0 + 1..]);
    let (name, params) = head.split_once(';').unwrap_or((head, ""));
    Some(Line { name, params, value })
}

/// Long lines are folded onto the next with a leading space.
fn unfold(ics: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for raw in ics.split('\n') {
        let raw = raw.trim_end_matches('\r');
        match (raw.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(more), Some(last)) => last.push_str(more),
            _ => lines.push(raw.to_owned()),
        }
    }
    lines
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push(' '),
            Some(c) => out.push(c),
            None => {}
        }
    }
    out.trim().to_owned()
}

#[derive(Clone, Debug)]
struct Stamp {
    wall: Wall,
    /// `None`: this PC's zone.
    tz: Option<String>,
    date: bool,
}

fn stamp(params: &str, value: &str) -> Option<Stamp> {
    let v = value.trim();
    let num = |r: std::ops::Range<usize>| v.get(r)?.parse::<u32>().ok();
    let (y, mo, d) = (num(0..4)? as i32, num(4..6)?, num(6..8)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let date = v.len() == 8;
    let (h, mi) = if date { (0, 0) } else { (num(9..11)?, num(11..13)?) };
    let tz = if v.ends_with('Z') {
        Some("Etc/UTC".to_owned())
    } else {
        params.split(';').find_map(|p| p.strip_prefix("TZID=")).map(|z| z.trim_matches('"').to_owned())
    };
    Some(Stamp { wall: Wall { y, mo, d, h, mi }, tz, date })
}

/// "PT1H30M", "P1D", "P2W", in seconds.
fn duration(s: &str) -> u64 {
    let (mut total, mut n) = (0u64, 0u64);
    for c in s.chars() {
        match c {
            '0'..='9' => n = n.saturating_mul(10).saturating_add(c as u64 - '0' as u64),
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let each = match c {
                    'W' => 604_800,
                    'D' => 86_400,
                    'H' => 3600,
                    'M' => 60,
                    _ => 1,
                };
                total = total.saturating_add(n.saturating_mul(each));
                n = 0;
            }
            _ => {}
        }
    }
    total
}

#[derive(Debug, Default)]
struct Raw {
    uid: String,
    title: String,
    start: Option<Stamp>,
    end: Option<Stamp>,
    length: Option<u64>,
    rule: Option<String>,
    skip: Vec<Stamp>,
    instead_of: Option<Stamp>,
    cancelled: bool,
}

fn parse(ics: &str) -> Vec<Raw> {
    let mut out = Vec::new();
    let mut open: Option<Raw> = None;
    // Alarms sit inside events and have their own fields.
    let mut inner = 0;
    for line in unfold(ics) {
        let Some(l) = split(&line) else { continue };
        match (l.name, l.value) {
            ("BEGIN", "VEVENT") => open = Some(Raw::default()),
            ("BEGIN", _) if open.is_some() => inner += 1,
            ("END", "VEVENT") => out.extend(open.take()),
            ("END", _) if inner > 0 => inner -= 1,
            _ => {
                let Some(e) = open.as_mut().filter(|_| inner == 0) else { continue };
                match l.name {
                    "UID" => e.uid = l.value.to_owned(),
                    "SUMMARY" => e.title = unescape(l.value),
                    "DTSTART" => e.start = stamp(l.params, l.value),
                    "DTEND" => e.end = stamp(l.params, l.value),
                    "DURATION" => e.length = Some(duration(l.value)),
                    "RRULE" => e.rule = Some(l.value.to_owned()),
                    "EXDATE" => e.skip.extend(l.value.split(',').filter_map(|v| stamp(l.params, v))),
                    "RECURRENCE-ID" => e.instead_of = stamp(l.params, l.value),
                    "STATUS" => e.cancelled = l.value.eq_ignore_ascii_case("CANCELLED"),
                    _ => {}
                }
            }
        }
    }
    out
}

// ---- repeats

struct Rule {
    freq: String,
    interval: i64,
    count: Option<u32>,
    until: Option<Stamp>,
    /// (which one in the month, weekday)
    by_day: Vec<(i32, u32)>,
    by_month_day: Vec<i32>,
    by_month: Vec<u32>,
    by_pos: Vec<i32>,
    week_start: u32,
}

fn day_name(s: &str) -> Option<u32> {
    ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|d| *d == s).map(|i| i as u32)
}

fn rule(s: &str, tz: Option<&str>) -> Rule {
    let mut r = Rule { freq: String::new(), interval: 1, count: None, until: None, by_day: vec![], by_month_day: vec![], by_month: vec![], by_pos: vec![], week_start: 1 };
    for part in s.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        let numbers = || v.split(',').filter_map(|n| n.parse::<i32>().ok()).collect::<Vec<_>>();
        match k {
            "FREQ" => r.freq = v.to_owned(),
            "INTERVAL" => r.interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => r.count = v.parse().ok(),
            "UNTIL" => {
                let params = tz.map(|t| format!("TZID={t}")).unwrap_or_default();
                r.until = stamp(&params, v);
            }
            "BYDAY" => {
                r.by_day = v
                    .split(',')
                    .filter_map(|d| {
                        let at = d.len().checked_sub(2)?;
                        let name = day_name(d.get(at..)?)?;
                        Some((d.get(..at)?.trim_start_matches('+').parse().unwrap_or(0), name))
                    })
                    .collect();
            }
            "BYMONTHDAY" => r.by_month_day = numbers(),
            "BYMONTH" => r.by_month = numbers().into_iter().map(|n| n as u32).collect(),
            "BYSETPOS" => r.by_pos = numbers(),
            "WKST" => r.week_start = day_name(v).unwrap_or(1),
            _ => {}
        }
    }
    r
}

fn month_length(y: i32, m: u32) -> u32 {
    let next = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
    (next - days_from_civil(y, m, 1)) as u32
}

/// The days of one month that a monthly or yearly rule lands on.
fn days_in(r: &Rule, y: i32, m: u32, first_day: u32) -> Vec<u32> {
    let len = month_length(y, m);
    let mut days: Vec<u32> = (1..=len)
        .filter(|&d| {
            let by_date = r.by_month_day.is_empty() || r.by_month_day.iter().any(|&n| n == d as i32 || n < 0 && len as i32 + n + 1 == d as i32);
            let by_weekday = r.by_day.is_empty() || {
                let wd = weekday(days_from_civil(y, m, d));
                let from_start = ((d - 1) / 7 + 1) as i32;
                let from_end = -(((len - d) / 7 + 1) as i32);
                r.by_day.iter().any(|&(n, w)| w == wd && (n == 0 || n == from_start || n == from_end))
            };
            if r.by_day.is_empty() && r.by_month_day.is_empty() { d == first_day } else { by_date && by_weekday }
        })
        .collect();
    if !r.by_pos.is_empty() {
        let n = days.len() as i32;
        days = r.by_pos.iter().filter_map(|&p| usize::try_from(if p > 0 { p - 1 } else { n + p }).ok().and_then(|i| days.get(i).copied())).collect();
        days.sort_unstable();
    }
    days
}

fn lands_on(r: &Rule, day: i64, first: i64) -> bool {
    let (y, m, d) = civil_from_days(day);
    let (fy, fm, fd) = civil_from_days(first);
    let in_months = r.by_month.is_empty() || r.by_month.contains(&m);
    let in_weekdays = |w: u32| r.by_day.iter().any(|&(_, x)| x == w);
    match r.freq.as_str() {
        "DAILY" => (day - first) % r.interval == 0 && in_months && (r.by_day.is_empty() || in_weekdays(weekday(day))),
        "WEEKLY" => {
            let week = |x: i64| (x - i64::from((weekday(x) + 7 - r.week_start) % 7)) / 7;
            let on = if r.by_day.is_empty() { weekday(day) == weekday(first) } else { in_weekdays(weekday(day)) };
            (week(day) - week(first)) % r.interval == 0 && on && in_months
        }
        "MONTHLY" => {
            let months = i64::from(y - fy) * 12 + i64::from(m) - i64::from(fm);
            months % r.interval == 0 && in_months && days_in(r, y, m, fd).contains(&d)
        }
        "YEARLY" => {
            let month = if r.by_month.is_empty() { m == fm } else { r.by_month.contains(&m) };
            i64::from(y - fy) % r.interval == 0 && month && days_in(r, y, m, fd).contains(&d)
        }
        _ => false,
    }
}

/// Every occurrence that overlaps `from..to`, earliest first. `at` turns a
/// wall-clock time in a zone into seconds since 1970.
fn events(ics: &str, from: u64, to: u64, at: &dyn Fn(Wall, Option<&str>) -> Option<u64>) -> Vec<Event> {
    let raw = parse(ics);
    let when = |s: &Stamp| at(s.wall, s.tz.as_deref());
    // Instances that were moved or cancelled on their own.
    let replaced: HashSet<(&str, u64)> = raw.iter().filter_map(|e| Some((e.uid.as_str(), when(e.instead_of.as_ref()?)?))).collect();
    let mut out = Vec::new();
    for e in &raw {
        let Some(start) = &e.start else { continue };
        let Some(first_at) = when(start) else { continue };
        if e.cancelled {
            continue;
        }
        let length = match (&e.end, e.length) {
            (Some(end), _) => when(end).map_or(0, |t| t.saturating_sub(first_at)),
            (None, Some(n)) => n,
            (None, None) if start.date => 86_400,
            (None, None) => 0,
        };
        let title = if e.title.is_empty() { "Busy".to_owned() } else { e.title.clone() };
        let mut push = |t: u64| {
            if t < to && t.saturating_add(length.max(1)) > from {
                out.push(Event { start: t, end: t.saturating_add(length), title: title.clone(), all_day: start.date });
            }
        };
        let Some(text) = e.rule.as_deref().filter(|_| e.instead_of.is_none()) else {
            push(first_at);
            continue;
        };
        let r = rule(text, start.tz.as_deref());
        // A date-only UNTIL takes in the whole of that day.
        let until = r.until.as_ref().and_then(|u| when(u).map(|t| if u.date { t + 86_399 } else { t }));
        let skip: HashSet<u64> = e.skip.iter().filter_map(when).collect();
        let first = days_from_civil(start.wall.y, start.wall.mo, start.wall.d);
        // Without a COUNT nothing before the window matters.
        let begin = if r.count.is_some() { first } else { first.max((from.saturating_sub(length) / 86_400) as i64 - 2) };
        let last = (to / 86_400) as i64 + 1;
        let mut seen = 0;
        for day in begin..=last.min(first + 366 * 60) {
            // The start itself is always the first occurrence.
            if day != first && !lands_on(&r, day, first) {
                continue;
            }
            let (y, mo, d) = civil_from_days(day);
            let Some(t) = at(Wall { y, mo, d, ..start.wall }, start.tz.as_deref()) else { continue };
            seen += 1;
            if r.count.is_some_and(|c| seen > c) || until.is_some_and(|u| t > u) {
                break;
            }
            if !skip.contains(&t) && !replaced.contains(&(e.uid.as_str(), t)) {
                push(t);
            }
        }
    }
    out.sort_by_key(|e| e.start);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UTC, plus a fixed +05:30 for the one zone the tests name.
    fn at(w: Wall, tz: Option<&str>) -> Option<u64> {
        let t = days_from_civil(w.y, w.mo, w.d) * 86_400 + i64::from(w.h) * 3600 + i64::from(w.mi) * 60;
        let offset = if tz == Some("Asia/Kolkata") { 19_800 } else { 0 };
        u64::try_from(t - offset).ok()
    }

    fn day(y: i32, m: u32, d: u32) -> u64 {
        days_from_civil(y, m, d) as u64 * 86_400
    }

    fn run(body: &str, from: (i32, u32, u32), to: (i32, u32, u32)) -> Vec<(String, (i32, u32, u32), u64)> {
        let ics = format!("BEGIN:VCALENDAR\r\n{body}END:VCALENDAR\r\n");
        events(&ics, day(from.0, from.1, from.2), day(to.0, to.1, to.2), &at)
            .into_iter()
            .map(|e| (e.title, civil_from_days((e.start / 86_400) as i64), e.start % 86_400))
            .collect()
    }

    fn days(v: &[(String, (i32, u32, u32), u64)]) -> Vec<u32> {
        v.iter().map(|e| e.1.2).collect()
    }

    #[test]
    fn civil_dates_round_trip() {
        for z in [-1, 0, 365, 11_016, 20_810, 47_482] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(weekday(days_from_civil(2026, 12, 23)), 3); // a Wednesday
    }

    #[test]
    fn zones_folding_and_alarms() {
        let got = run(
            "BEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Stand\r\n up\\, daily\r\nDTSTART;TZID=Asia/Kolkata:20261223T100000\r\n\
             DTEND;TZID=Asia/Kolkata:20261223T101500\r\nBEGIN:VALARM\r\nSUMMARY:not this\r\nEND:VALARM\r\nEND:VEVENT\r\n",
            (2026, 12, 1),
            (2027, 1, 1),
        );
        assert_eq!(got, [("Standup, daily".to_owned(), (2026, 12, 23), 4 * 3600 + 30 * 60)]);
    }

    #[test]
    fn weekly_with_a_skipped_and_a_moved_instance() {
        let got = run(
            "BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Sync\r\nDTSTART:20261201T090000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,TH\r\n\
             EXDATE:20261208T090000Z\r\nEND:VEVENT\r\n\
             BEGIN:VEVENT\r\nUID:w\r\nSUMMARY:Sync moved\r\nRECURRENCE-ID:20261210T090000Z\r\nDTSTART:20261211T150000Z\r\nEND:VEVENT\r\n",
            (2026, 12, 7),
            (2026, 12, 18),
        );
        assert_eq!(days(&got), [11, 15, 17]);
        assert_eq!(got[0].0, "Sync moved");
    }

    #[test]
    fn counts_end_dates_and_every_other() {
        let count = run("BEGIN:VEVENT\r\nDTSTART:20261201T090000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\nEND:VEVENT\r\n", (2026, 12, 1), (2027, 1, 1));
        assert_eq!(days(&count), [1, 2, 3]);
        let until = run("BEGIN:VEVENT\r\nDTSTART:20261201T090000Z\r\nRRULE:FREQ=DAILY;INTERVAL=2;UNTIL=20261205T090000Z\r\nEND:VEVENT\r\n", (2026, 12, 1), (2027, 1, 1));
        assert_eq!(days(&until), [1, 3, 5]);
        let fortnight = run("BEGIN:VEVENT\r\nDTSTART:20261201T090000Z\r\nRRULE:FREQ=WEEKLY;INTERVAL=2\r\nEND:VEVENT\r\n", (2026, 12, 1), (2027, 1, 1));
        assert_eq!(days(&fortnight), [1, 15, 29]);
        assert_eq!(fortnight[0].0, "Busy");
    }

    #[test]
    fn monthly_and_yearly() {
        let second = run("BEGIN:VEVENT\r\nDTSTART:20260113T090000Z\r\nRRULE:FREQ=MONTHLY;BYDAY=2TU\r\nEND:VEVENT\r\n", (2026, 12, 1), (2027, 1, 1));
        assert_eq!(days(&second), [8]);
        let last_weekday = run(
            "BEGIN:VEVENT\r\nDTSTART:20260130T090000Z\r\nRRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1\r\nEND:VEVENT\r\n",
            (2026, 12, 1),
            (2027, 1, 1),
        );
        assert_eq!(days(&last_weekday), [31]);
        let birthday = run("BEGIN:VEVENT\r\nDTSTART;VALUE=DATE:19901224\r\nRRULE:FREQ=YEARLY\r\nEND:VEVENT\r\n", (2026, 12, 1), (2027, 1, 1));
        assert_eq!(days(&birthday), [24]);
    }

    #[test]
    fn only_secure_addresses() {
        assert_eq!(address(" webcal://x.example/a.ics "), Some("https://x.example/a.ics".to_owned()));
        assert_eq!(address("http://x.example/a.ics"), None);
        assert_eq!(address("my calendar"), None);
    }

    #[test]
    #[ignore = "asks Windows for time zones"]
    fn windows_knows_the_zones() {
        let w = Wall { y: 2026, mo: 7, d: 1, h: 12, mi: 0 };
        assert_eq!(zone::unix(w, Some("Etc/UTC")), at(w, None));
        assert_eq!(zone::unix(w, Some("Asia/Kolkata")), at(w, Some("Asia/Kolkata")));
        // Daylight saving: New York is four hours behind in July, five in January.
        assert_eq!(zone::unix(w, Some("America/New_York")), at(w, None).map(|t| t + 4 * 3600));
        let jan = Wall { mo: 1, ..w };
        assert_eq!(zone::unix(jan, Some("America/New_York")), at(jan, None).map(|t| t + 5 * 3600));
        let now = zone::unix(w, None).unwrap();
        assert_eq!(zone::local(now), Some(w));
    }
}
