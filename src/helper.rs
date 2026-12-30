//! The music helper: yt-dlp, a separate free program Monet uses to fetch audio.
//! It isn't bundled; the Music settings page fetches it from its official
//! GitHub release when asked and checks it against the published checksum.
use std::path::PathBuf;
use std::sync::Mutex;

const BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";

#[derive(Clone, PartialEq)]
pub enum State {
    Idle,
    Working,
    Failed(String),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or(State::Idle)
}

fn set(s: State) {
    if let Ok(mut g) = STATE.lock() {
        *g = s;
    }
}

/// Is the helper there? Looks at the disk at most every two seconds.
pub fn present() -> bool {
    static SEEN: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
    let Ok(mut g) = SEEN.lock() else { return false };
    match *g {
        Some((at, v)) if at.elapsed().as_secs() < 2 => v,
        _ => {
            let v = crate::ytm::ytdlp().is_some();
            *g = Some((std::time::Instant::now(), v));
            v
        }
    }
}

/// Fetches the helper in the background. Only ever started by a click.
pub fn install() {
    if state() == State::Working {
        return;
    }
    set(State::Working);
    std::thread::spawn(|| match fetch() {
        Ok(_) => set(State::Idle),
        Err(e) => set(State::Failed(e)),
    });
}

fn fetch() -> Result<PathBuf, String> {
    let offline = |_| "Couldn't reach GitHub. Check your connection and try again.".to_string();
    let http = reqwest::blocking::Client::builder()
        .user_agent("Monet")
        .connect_timeout(std::time::Duration::from_secs(15))
        .timeout(std::time::Duration::from_secs(600))
        .build()
        .map_err(offline)?;
    let get = |name: &str| http.get(format!("{BASE}/{name}")).send().and_then(|r| r.error_for_status()).map_err(offline);
    let sums = get("SHA2-256SUMS")?.text().map_err(offline)?;
    let want = expected(&sums, "yt-dlp.exe").ok_or("The release has no checksum for the helper.")?;
    let bytes = get("yt-dlp.exe")?.bytes().map_err(offline)?;
    if sha256(&bytes).as_deref() != Some(want.as_str()) {
        return Err("The file didn't match its published checksum, so it was thrown away.".into());
    }
    let dir = PathBuf::from(std::env::var_os("APPDATA").ok_or("No AppData folder.")?).join("Monet");
    let _ = std::fs::create_dir_all(&dir);
    let (part, done) = (dir.join("yt-dlp.part"), dir.join("yt-dlp.exe"));
    std::fs::write(&part, &bytes).and_then(|_| std::fs::rename(&part, &done)).map_err(|e| format!("Couldn't save it: {e}"))?;
    Ok(done)
}

/// The checksum listed for exactly `name` in a SHA2-256SUMS file.
fn expected(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let mut it = l.split_whitespace();
        let (sum, file) = (it.next()?, it.next()?);
        (file.trim_start_matches('*') == name && sum.len() == 64).then(|| sum.to_ascii_lowercase())
    })
}

pub(crate) fn sha256(data: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut out = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) }.is_ok().then(|| out.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn checksums() {
        assert_eq!(super::sha256(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let s = format!("{}  yt-dlp\n{}  yt-dlp.exe\n", "a".repeat(64), "B".repeat(64));
        assert_eq!(super::expected(&s, "yt-dlp.exe").unwrap(), "b".repeat(64));
        assert!(super::expected(&s, "other").is_none());
    }
}
