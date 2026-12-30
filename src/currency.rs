//! Currency conversion in the launcher ("100 usd to inr"). Rates come from
//! frankfurter.dev (free, no key); the request asks for the whole table, so it
//! says nothing about what was typed. Kept on disk for half a day.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const URL: &str = "https://api.frankfurter.dev/v2/rates?base=USD";
const FRESH: Duration = Duration::from_secs(12 * 3600);
/// What shows while the first rates are on their way.
pub const PENDING: &str = "Getting rates…";
const OFFLINE: &str = "Rates unavailable";

/// Units of each currency to one US dollar.
type Table = HashMap<String, f64>;

#[derive(Default)]
struct State {
    table: Table,
    fetched: Option<SystemTime>,
    loading: bool,
    failed: Option<Instant>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("rates.json"))
}

fn read(body: &[u8]) -> Table {
    #[derive(serde::Deserialize)]
    struct Row {
        quote: String,
        rate: f64,
    }
    let rows: Vec<Row> = serde_json::from_slice(body).unwrap_or_default();
    let mut table: Table = rows.into_iter().filter(|r| r.rate > 0.0).map(|r| (r.quote, r.rate)).collect();
    if !table.is_empty() {
        table.insert("USD".into(), 1.0);
    }
    table
}

fn cached() -> State {
    let mut state = State::default();
    if let Some(p) = path() {
        if let Ok(body) = std::fs::read(&p) {
            state.table = read(&body);
            state.fetched = std::fs::metadata(&p).and_then(|m| m.modified()).ok();
        }
    }
    state
}

fn download() -> Option<Vec<u8>> {
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(10)).user_agent("Monet").build().ok()?;
    Some(http.get(URL).send().ok()?.error_for_status().ok()?.bytes().ok()?.to_vec())
}

fn refresh() {
    std::thread::spawn(|| {
        let body = download();
        let table = body.as_deref().map(read).unwrap_or_default();
        let mut lock = STATE.lock().unwrap_or_else(|e| e.into_inner());
        let state = lock.get_or_insert_with(State::default);
        state.loading = false;
        if table.is_empty() {
            state.failed = Some(Instant::now());
            return;
        }
        state.table = table;
        state.fetched = Some(SystemTime::now());
        state.failed = None;
        if let (Some(p), Some(body)) = (path(), body) {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, body);
        }
    });
}

/// The answer to a currency question, if the query is one. Never blocks: the
/// first time it answers [`PENDING`] while the rates are fetched.
pub fn convert(query: &str) -> Option<String> {
    let (amount, from, to) = parse(query)?;
    let mut lock = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = lock.get_or_insert_with(cached);
    let stale = state.fetched.is_none_or(|t| t.elapsed().map_or(true, |age| age > FRESH));
    // After a failure, wait a minute before trying again.
    let resting = state.failed.is_some_and(|t| t.elapsed() < Duration::from_secs(60));
    if stale && !state.loading && !resting {
        state.loading = true;
        refresh();
    }
    match (state.table.get(from), state.table.get(to)) {
        (Some(a), Some(b)) => Some(format!("{} {to}", money(amount / a * b))),
        _ if state.loading => Some(PENDING.into()),
        _ => Some(OFFLINE.into()),
    }
}

/// True for an answer that is only a status, nothing worth copying.
pub fn is_status(value: &str) -> bool {
    value == PENDING || value == OFFLINE
}

/// "100 usd to inr", "$20 in euros", "usd to inr": amount, from, to.
fn parse(query: &str) -> Option<(f64, &'static str, &'static str)> {
    let s = query.trim().to_lowercase();
    let (left, to) = [" to ", " in ", " as "].iter().filter_map(|j| s.rsplit_once(j)).max_by_key(|(l, _)| l.len())?;
    let to = code(to.trim())?;
    let mut left = left.trim();
    // "$100" and "100$" both read.
    let mut sign = None;
    for (mark, currency) in [("$", "USD"), ("€", "EUR"), ("£", "GBP"), ("₹", "INR"), ("¥", "JPY")] {
        if let Some(rest) = left.strip_prefix(mark).or_else(|| left.strip_suffix(mark)) {
            left = rest.trim();
            sign = Some(currency);
            break;
        }
    }
    let split = left.find(|c: char| !(c.is_ascii_digit() || ".,".contains(c))).unwrap_or(left.len());
    let (number, name) = left.split_at(split);
    let amount = if number.is_empty() { 1.0 } else { number.replace(',', "").parse().ok()? };
    let from = match (name.trim(), sign) {
        ("", Some(currency)) => currency,
        (name, None) => code(name)?,
        _ => return None,
    };
    (from != to).then_some((amount, from, to))
}

/// The ISO code for a currency's code or everyday name.
fn code(name: &str) -> Option<&'static str> {
    const CODES: [&str; 44] = [
        "USD", "EUR", "GBP", "INR", "JPY", "CNY", "AUD", "CAD", "CHF", "SGD", "HKD", "NZD", "AED", "SAR", "QAR", "KWD", "BDT", "NPR", "PKR", "LKR", "THB", "MYR", "IDR", "PHP", "VND", "KRW", "TWD", "ZAR", "BRL", "MXN", "ARS", "RUB", "TRY", "SEK", "NOK", "DKK", "PLN", "CZK", "HUF", "ILS", "EGP", "NGN", "KES", "RON",
    ];
    Some(match name {
        "$" | "dollar" | "dollars" => "USD",
        "€" | "euro" | "euros" => "EUR",
        "£" | "pound" | "pounds" | "sterling" => "GBP",
        "₹" | "rs" | "rupee" | "rupees" => "INR",
        "¥" | "yen" => "JPY",
        "yuan" | "rmb" => "CNY",
        "won" => "KRW",
        "franc" | "francs" => "CHF",
        "dirham" | "dirhams" => "AED",
        "riyal" | "riyals" => "SAR",
        "taka" => "BDT",
        "baht" => "THB",
        _ => CODES.into_iter().find(|c| c.eq_ignore_ascii_case(name))?,
    })
}

/// "9,280.50"; small amounts keep four significant figures.
fn money(v: f64) -> String {
    if v != 0.0 && v.abs() < 1.0 {
        let places = (3 - v.abs().log10().floor() as i32).clamp(2, 10) as usize;
        return format!("{v:.places$}");
    }
    let s = format!("{v:.2}");
    let (whole, part) = s.split_once('.').unwrap_or((s.as_str(), ""));
    let digits = whole.trim_start_matches('-');
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if whole.starts_with('-') { "-" } else { "" };
    if part == "00" { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{part}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_currency_questions() {
        assert_eq!(parse("100 usd to inr"), Some((100.0, "USD", "INR")));
        assert_eq!(parse("$1,500 in rupees"), Some((1500.0, "USD", "INR")));
        assert_eq!(parse("20€ to usd"), Some((20.0, "EUR", "USD")));
        assert_eq!(parse("usd to inr"), Some((1.0, "USD", "INR")));
        assert_eq!(parse("10 pounds as taka"), Some((10.0, "GBP", "BDT")));
        for q in ["10 km to mi", "how to cook", "100 usd", "5 usd to usd", "made in usd"] {
            assert_eq!(parse(q), None, "{q}");
        }
    }

    #[test]
    fn reads_the_rate_table_and_formats() {
        let table = read(br#"[{"date":"2026-12-22","base":"USD","quote":"INR","rate":92.48}]"#);
        assert_eq!(table.get("INR"), Some(&92.48));
        assert_eq!(table.get("USD"), Some(&1.0));
        assert!(read(b"<html>").is_empty());
        assert_eq!(money(9248.0), "9,248");
        assert_eq!(money(1234567.5), "1,234,567.50");
        assert_eq!(money(0.0107815), "0.01078");
    }

    /// Needs the network.
    #[test]
    #[ignore]
    fn fetches_real_rates() {
        let table = read(&download().expect("no answer"));
        for c in ["INR", "EUR", "GBP", "JPY", "BDT", "AED"] {
            assert!(table.contains_key(c), "{c} missing");
        }
    }
}
