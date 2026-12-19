//! Claude usage from Claude Code's own logs (~/.claude/projects/**/*.jsonl):
//! tokens in the current 5-hour window, today and the last 7 days. Read on a
//! worker thread; each file is read once, then only what was appended.

use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Usage {
    /// Any data at all.
    pub known: bool,
    /// The 5-hour window: tokens, replies, and seconds until it resets.
    pub block_tokens: u64,
    pub block_replies: u32,
    pub block_left: Option<u64>,
    pub today_tokens: u64,
    pub week_tokens: u64,
    /// The heaviest past 5-hour window this week, for a sense of scale.
    pub week_peak_block: u64,
}

impl Usage {
    /// The current window against the week's heaviest one (0..1).
    pub fn block_share(&self) -> f32 {
        if self.week_peak_block == 0 { 0.0 } else { (self.block_tokens as f64 / self.week_peak_block as f64).min(1.0) as f32 }
    }
}

pub fn tokens(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}K", n as f64 / 1e3),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

pub fn start(wake: impl Fn() + Send + 'static) -> Arc<Mutex<Usage>> {
    let out = Arc::new(Mutex::new(Usage::default()));
    let o = out.clone();
    let _ = thread::Builder::new().name("monet-claude".into()).spawn(move || {
        let mut reader = Reader::default();
        loop {
            let u = reader.refresh();
            if let Ok(mut g) = o.lock()
                && *g != u
            {
                *g = u;
                drop(g);
                wake();
            }
            thread::sleep(Duration::from_secs(60));
        }
    });
    out
}

#[derive(Default)]
struct Reader {
    /// Bytes already read per file.
    offsets: HashMap<PathBuf, u64>,
    /// Message id -> (unix seconds, tokens). A reply is logged in pieces
    /// with the same id; the last piece has the final count.
    replies: HashMap<String, (u64, u64)>,
}

const WEEK: u64 = 7 * 86_400;
const BLOCK: u64 = 5 * 3_600;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl Reader {
    fn refresh(&mut self) -> Usage {
        let Some(home) = std::env::var_os("USERPROFILE") else { return Usage::default() };
        let root = PathBuf::from(home).join(".claude").join("projects");
        let since = SystemTime::now() - Duration::from_secs(WEEK);
        for dir in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            for f in std::fs::read_dir(dir.path()).into_iter().flatten().flatten() {
                let path = f.path();
                if path.extension().is_none_or(|e| e != "jsonl") {
                    continue;
                }
                let Ok(meta) = f.metadata() else { continue };
                if meta.modified().is_ok_and(|m| m < since) {
                    continue;
                }
                let done = self.offsets.get(&path).copied().unwrap_or(0);
                if meta.len() > done {
                    let read = self.read(&path, done);
                    self.offsets.insert(path, read);
                }
            }
        }
        let t = now();
        self.replies.retain(|_, (at, _)| *at + WEEK > t);
        summarize(self.replies.values().copied(), t)
    }

    /// Reads complete lines from `from`; returns how far it got.
    fn read(&mut self, path: &PathBuf, from: u64) -> u64 {
        let Ok(mut file) = File::open(path) else { return from };
        if file.seek(SeekFrom::Start(from)).is_err() {
            return from;
        }
        let mut pos = from;
        let mut r = BufReader::with_capacity(1 << 16, file);
        let mut line = Vec::new();
        loop {
            line.clear();
            match r.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if line.last() != Some(&b'\n') {
                        break; // still being written
                    }
                    pos += n as u64;
                    if let Some((id, at, tok)) = parse(&line) {
                        self.replies.insert(id, (at, tok));
                    }
                }
            }
        }
        pos
    }
}

/// An assistant reply's id, time and tokens (input, output and cache
/// writes; cache reads are cheap re-reads of context and are left out).
fn parse(line: &[u8]) -> Option<(String, u64, u64)> {
    // Cheap test first: most lines are not replies.
    let probe = &line[..line.len().min(400)];
    if !contains(line, b"\"usage\"") || !(contains(probe, b"\"type\":\"assistant\"") || contains(line, b"\"type\":\"assistant\"")) {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(line).ok()?;
    if v.get("type")?.as_str()? != "assistant" {
        return None;
    }
    let m = v.get("message")?;
    let u = m.get("usage")?;
    let n = |k: &str| u.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let tok = n("input_tokens") + n("output_tokens") + n("cache_creation_input_tokens");
    let id = m.get("id").and_then(|x| x.as_str()).map(str::to_owned).or_else(|| v.get("uuid")?.as_str().map(str::to_owned))?;
    let at = unix(v.get("timestamp")?.as_str()?)?;
    Some((id, at, tok))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// "2026-12-19T17:44:01.721Z" -> unix seconds (UTC).
fn unix(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, se) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days from civil (Howard Hinnant).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + mi * 60 + se).ok()
}

/// Windows as Claude counts them: one opens with the first reply
/// after the previous window ended, and lasts five hours.
fn summarize(items: impl Iterator<Item = (u64, u64)>, now: u64) -> Usage {
    let mut v: Vec<(u64, u64)> = items.collect();
    v.sort_unstable();
    let mut u = Usage { known: !v.is_empty(), ..Default::default() };
    let midnight = local_midnight(now);
    let mut block: Option<(u64, u64, u32)> = None; // start, tokens, replies
    let close = |b: (u64, u64, u32), u: &mut Usage| u.week_peak_block = u.week_peak_block.max(b.1);
    for (at, tok) in v {
        u.week_tokens += tok;
        if at >= midnight {
            u.today_tokens += tok;
        }
        match &mut block {
            Some((start, t, n)) if at < *start + BLOCK => {
                *t += tok;
                *n += 1;
            }
            _ => {
                if let Some(b) = block {
                    close(b, &mut u);
                }
                block = Some((at, tok, 1));
            }
        }
    }
    if let Some(b) = block {
        close(b, &mut u);
        if now < b.0 + BLOCK {
            u.block_tokens = b.1;
            u.block_replies = b.2;
            u.block_left = Some(b.0 + BLOCK - now);
        }
    }
    u
}

fn local_midnight(now: u64) -> u64 {
    // SAFETY: reads the local clock.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    now.saturating_sub(u64::from(t.wHour) * 3600 + u64::from(t.wMinute) * 60 + u64::from(t.wSecond))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamps_and_blocks() {
        assert_eq!(unix("1970-01-02T00:00:00.000Z"), Some(86_400));
        assert_eq!(unix("2026-12-19T17:44:01.721Z"), Some(1_797_702_241));
        let h = 3600;
        let base = 1_000 * 86_400;
        // Two windows: 10:20 and 10:50 in the first, 16:05 opens a second.
        let u = summarize([(base + 10 * h + 1200, 5), (base + 10 * h + 3000, 7), (base + 16 * h + 300, 11)].into_iter(), base + 17 * h);
        assert_eq!(u.block_tokens, 11);
        assert_eq!(u.block_replies, 1);
        assert_eq!(u.block_left, Some(4 * h + 300)); // 16:05 + 5 h - 17:00
        assert_eq!(u.week_peak_block, 12);
        assert_eq!(u.week_tokens, 23);
    }

    #[test]
    #[ignore = "reads this PC's Claude Code logs"]
    fn probe_logs() {
        let t = std::time::Instant::now();
        let mut r = Reader::default();
        let u = r.refresh();
        println!("{u:?} in {:?}", t.elapsed());
        let t = std::time::Instant::now();
        r.refresh();
        println!("second pass {:?}", t.elapsed());
    }
}
