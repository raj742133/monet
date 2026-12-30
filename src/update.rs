//! New releases: asks GitHub whether there is one, and installs it on a click.

use std::io::Read;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const LATEST: &str = "https://api.github.com/repos/raj742133/monet/releases/latest";
/// Only a file published under this address is ever downloaded.
const DOWNLOADS: &str = "https://github.com/raj742133/monet/releases/download/";
const ASSET: &str = "Monet-Setup.exe";

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    url: String,
    sha256: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Not asked yet.
    Unknown,
    Checking,
    Current,
    Available(Release),
    /// How much of the installer has arrived, 0 to 1.
    Downloading(Release, f32),
    /// The installer is running; Monet is about to be closed by it.
    Installing,
    /// The release is kept, so it can be tried again.
    Failed(String, Option<Release>),
}

static STATE: Mutex<State> = Mutex::new(State::Unknown);
static ASKED: Mutex<Option<Instant>> = Mutex::new(None);

pub fn state() -> State {
    STATE.lock().map(|s| s.clone()).unwrap_or(State::Unknown)
}

fn set(s: State) {
    if let Ok(mut st) = STATE.lock() {
        *st = s;
    }
}

/// Called often; asks shortly after start-up and then twice a day.
pub fn tick(started: Instant) {
    if started.elapsed() < Duration::from_secs(20) {
        return;
    }
    let due = ASKED.lock().is_ok_and(|a| a.is_none_or(|t| t.elapsed() > Duration::from_secs(12 * 3600)));
    if due {
        check();
    }
}

/// Asks GitHub in the background.
pub fn check() {
    if matches!(state(), State::Checking | State::Downloading(..) | State::Installing) {
        return;
    }
    if let Ok(mut a) = ASKED.lock() {
        *a = Some(Instant::now());
    }
    // For trying the notice out without publishing anything.
    if let Ok(version) = std::env::var("MONET_FAKE_UPDATE") {
        set(State::Available(Release { version, url: format!("{DOWNLOADS}none/{ASSET}"), sha256: String::new(), size: 0 }));
        return;
    }
    let before = state();
    set(State::Checking);
    // A check that fails doesn't forget a release already found.
    std::thread::spawn(move || {
        set(ask().unwrap_or_else(|e| match before {
            State::Available(r) => State::Available(r),
            _ => State::Failed(e, None),
        }))
    });
}

fn client(timeout: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent("Monet")
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(timeout))
        .build()
        .map_err(offline)
}

fn offline<E>(_: E) -> String {
    "Couldn't reach GitHub. Try again.".to_string()
}

fn ask() -> Result<State, String> {
    let json = client(20)?.get(LATEST).send().and_then(|r| r.error_for_status()).and_then(|r| r.text()).map_err(offline)?;
    let release = parse(&json).ok_or("The latest release has no installer Monet can check.")?;
    Ok(if newer(&release.version, env!("CARGO_PKG_VERSION")) { State::Available(release) } else { State::Current })
}

/// The installer in GitHub's description of a release. One without a
/// published checksum is left alone.
fn parse(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let version = v["tag_name"].as_str()?.trim_start_matches('v').to_owned();
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"].as_str() == Some(ASSET))?;
    let url = asset["browser_download_url"].as_str()?.to_owned();
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?.to_ascii_lowercase();
    let size = asset["size"].as_u64()?;
    (url.starts_with(DOWNLOADS) && sha256.len() == 64).then_some(Release { version, url, sha256, size })
}

fn parts(v: &str) -> Option<[u32; 3]> {
    let mut it = v.split('.').map(|p| p.parse::<u32>().ok());
    let out = [it.next()??, it.next()??, it.next()??];
    it.next().is_none().then_some(out)
}

fn newer(theirs: &str, ours: &str) -> bool {
    matches!((parts(theirs), parts(ours)), (Some(a), Some(b)) if a > b)
}

/// Downloads the installer, checks it and runs it. Only ever started by a click.
pub fn install() {
    let release = match state() {
        State::Available(r) | State::Failed(_, Some(r)) => r,
        _ => return,
    };
    set(State::Downloading(release.clone(), 0.0));
    std::thread::spawn(move || match fetch(&release).and_then(run) {
        Ok(()) => set(State::Installing),
        Err(e) => set(State::Failed(e, Some(release))),
    });
}

fn fetch(release: &Release) -> Result<PathBuf, String> {
    let mut reply = client(600)?.get(&release.url).send().and_then(|r| r.error_for_status()).map_err(offline)?;
    let mut bytes = Vec::with_capacity(release.size.min(64 << 20) as usize);
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let n = reply.read(&mut chunk).map_err(offline)?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
        set(State::Downloading(release.clone(), (bytes.len() as f32 / release.size.max(1) as f32).min(1.0)));
    }
    if crate::helper::sha256(&bytes).as_deref() != Some(release.sha256.as_str()) {
        return Err("Download failed its check. Try again.".into());
    }
    let dir = PathBuf::from(std::env::var_os("APPDATA").ok_or("No AppData folder.")?).join("Monet").join("update");
    let save = |e| format!("Couldn't save it: {e}");
    std::fs::create_dir_all(&dir).map_err(save)?;
    let path = dir.join(ASSET);
    std::fs::write(&path, &bytes).map_err(save)?;
    Ok(path)
}

/// Starts the installer quietly. It closes Monet and opens the new one.
fn run(setup: PathBuf) -> Result<(), String> {
    if std::env::var_os("MONET_DRYRUN").is_some() {
        return Ok(());
    }
    std::process::Command::new(setup)
        .args(["/VERYSILENT", "/NORESTART", "/SUPPRESSMSGBOXES", "/relaunch=1"])
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't start the installer: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(url: &str, digest: &str) -> String {
        format!(r#"{{"tag_name":"v0.4.0","assets":[{{"name":"notes.txt"}},{{"name":"Monet-Setup.exe","size":12,"digest":{digest},"browser_download_url":"{url}"}}]}}"#)
    }

    #[test]
    fn reads_a_release() {
        let sum = "a".repeat(64);
        let url = format!("{DOWNLOADS}v0.4.0/{ASSET}");
        let r = parse(&reply(&url, &format!("\"sha256:{sum}\""))).unwrap();
        assert_eq!((r.version.as_str(), r.sha256.as_str(), r.size), ("0.4.0", sum.as_str(), 12));
    }

    #[test]
    fn refuses_what_it_cannot_check() {
        let url = format!("{DOWNLOADS}v0.4.0/{ASSET}");
        assert_eq!(parse(&reply(&url, "null")), None);
        let digest = format!("\"sha256:{}\"", "a".repeat(64));
        assert_eq!(parse(&reply("https://example.com/Monet-Setup.exe", &digest)), None);
    }

    #[test]
    fn compares_versions_by_number() {
        assert!(newer("0.10.0", "0.9.9"));
        assert!(!newer("0.3.1", "0.3.1"));
        assert!(!newer("0.3.0", "0.3.1"));
        assert!(!newer("nightly", "0.3.1"));
    }

    /// Asks the real GitHub; run by hand.
    #[test]
    #[ignore]
    fn reads_the_real_release() {
        assert!(!matches!(ask().unwrap(), State::Unknown));
    }
}
