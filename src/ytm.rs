//! YouTube Music through the Innertube API (`rustypipe`): search and AAC
//! stream URLs, which Windows plays without codec packs (WebM/Opus it cannot).
//! All calls block; run them off the UI thread.

use std::{sync::OnceLock, time::Duration};

use rustypipe::{client::{ClientType, RustyPipe}, model::AudioFormat, param::StreamFilter};
use tokio::runtime::{Builder, Runtime};

const TIMEOUT: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
}

fn runtime() -> Option<&'static Runtime> {
    static RT: OnceLock<Option<Runtime>> = OnceLock::new();
    RT.get_or_init(|| Builder::new_multi_thread().worker_threads(2).enable_all().build().ok()).as_ref()
}

fn client() -> &'static RustyPipe {
    static C: OnceLock<RustyPipe> = OnceLock::new();
    C.get_or_init(RustyPipe::new)
}

pub fn search(query: &str) -> Vec<Track> {
    let query = query.trim();
    let Some(rt) = runtime().filter(|_| !query.is_empty()) else {
        return Vec::new();
    };
    match rt.block_on(async { tokio::time::timeout(TIMEOUT, client().query().music_search_tracks(query)).await }) {
        Ok(Ok(found)) => found
            .items
            .items
            .into_iter()
            .take(20)
            .map(|t| Track { artist: t.artists.first().map(|a| a.name.clone()).unwrap_or_default(), title: t.name, id: t.id })
            .collect(),
        _ => Vec::new(),
    }
}

/// A YouTube Music radio (the "up next" mix) for a track, the track itself
/// left out.
pub fn radio(id: &str) -> Vec<Track> {
    let Some(rt) = runtime() else { return Vec::new() };
    match rt.block_on(async { tokio::time::timeout(TIMEOUT, client().query().music_radio_track(id)).await }) {
        Ok(Ok(found)) => found
            .items
            .into_iter()
            .filter(|t| t.id != id)
            .take(25)
            .map(|t| Track { artist: t.artists.first().map(|a| a.name.clone()).unwrap_or_default(), title: t.name, id: t.id })
            .collect(),
        _ => Vec::new(),
    }
}

/// The audio stream's URL and the user agent of the client that obtained it
/// (googlevideo answers 403 to any other).
pub fn stream(id: &str) -> Option<(String, String)> {
    let filter = StreamFilter::new().audio_formats(&[AudioFormat::M4a]);
    let player = runtime()?
        .block_on(async {
            // The iOS client's URLs need no deobfuscation or PO token; the
            // others fail on YouTube's current player script.
            tokio::time::timeout(TIMEOUT, client().query().player_from_clients(id, &[ClientType::Ios, ClientType::Desktop])).await
        })
        .ok()?
        .ok()?;
    let url = player.select_audio_stream(&filter)?.url.clone();
    let ua = client().query().user_agent(player.client_type).into_owned();
    Some((url, ua))
}

pub fn thumbnail(id: &str) -> Option<Vec<u8>> {
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(6)).build().ok()?;
    let r = http.get(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")).send().ok()?.error_for_status().ok()?;
    let bytes = r.bytes().ok()?.to_vec();
    // hqdefault is 4:3 with the 16:9 frame letterboxed; album art is the
    // square in its middle.
    let img = image::load_from_memory(&bytes).ok()?;
    let (w, h) = (img.width(), img.height());
    let side = (h * 3 / 4).min(w);
    let square = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let mut out = std::io::Cursor::new(Vec::new());
    square.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Downloads the track's audio to the cache folder (media foundation rejects
/// the raw stream URLs) and returns the file. Cached tracks are reused.
pub fn download(id: &str) -> Option<std::path::PathBuf> {
    let dir = std::env::temp_dir().join("monet-cache");
    std::fs::create_dir_all(&dir).ok()?;
    let path = dir.join(format!("{id}.webm"));
    if path.metadata().is_ok_and(|m| m.len() > 10_000) {
        return Some(path);
    }
    // YouTube's player script changes faster than the native extractor can
    // follow; yt-dlp, when present, is the reliable way to the audio.
    if let Some(file) = download_with_ytdlp(id, &dir) {
        return Some(file);
    }
    let (url, ua) = stream(id)?;
    let http = reqwest::blocking::Client::builder().timeout(Duration::from_secs(120)).user_agent(ua).build().ok()?;
    // googlevideo serves these clients in ranged chunks only.
    let mut bytes: Vec<u8> = Vec::new();
    let mut total: Option<usize> = None;
    const CHUNK: usize = 10 << 20;
    loop {
        let start = bytes.len();
        let r = http.get(&url).header("Range", format!("bytes={start}-{}", start + CHUNK - 1)).send().ok()?;
        if !r.status().is_success() {
            return None;
        }
        if total.is_none() {
            total = r.headers().get("content-range").and_then(|v| v.to_str().ok()).and_then(|v| v.rsplit('/').next()).and_then(|v| v.parse().ok()).or_else(|| url.split("clen=").nth(1).and_then(|v| v.split('&').next()).and_then(|v| v.parse().ok()));
        }
        let part = r.bytes().ok()?;
        if part.is_empty() {
            break;
        }
        bytes.extend_from_slice(&part);
        if total.is_some_and(|t| bytes.len() >= t) || part.len() < CHUNK && total.is_none() {
            break;
        }
    }
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, &bytes).ok()?;
    std::fs::rename(&tmp, &path).ok()?;
    Some(path)
}

#[cfg(test)]
mod live {
    #[test]
    #[ignore = "network"]
    fn download_works() {
        let (url, ua) = super::stream("4D7u5KF7SP8").expect("url");
        let http = reqwest::blocking::Client::builder().user_agent(ua.clone()).build().unwrap();
        let r = http.get(&url).header("Range", "bytes=0-").send().expect("send");
        eprintln!("status {} len {:?} ctype {:?}", r.status(), r.content_length(), r.headers().get("content-type"));
        eprintln!("ua={ua}");
        let clen: usize = url.split("clen=").nth(1).and_then(|v| v.split('&').next()).and_then(|v| v.parse().ok()).unwrap_or(0);
        eprintln!("clen={clen}");
        for (a, b) in [(0usize, 1048575usize), (1048576, 2097151), (0, 2097151), (0, clen.max(1) - 1), (1000, 5000), (2000000, clen.max(1) - 1)] {
            let r = http.get(&url).header("Range", format!("bytes={a}-{b}")).send().unwrap();
            eprintln!("RANGE {a}-{b}: {}", r.status());
        }
        let r2 = http.get(&url).header("Range", "bytes=0-1048575").send().unwrap();
        eprintln!("chunk status {}", r2.status());
        let p = super::download("4D7u5KF7SP8");
        eprintln!("download -> {p:?}");
    }
}

#[cfg(test)]
mod clients {
    use rustypipe::client::ClientType;
    #[test]
    #[ignore = "network"]
    fn which_clients_give_playable_urls() {
        for ct in [ClientType::Tv, ClientType::Mobile, ClientType::Android, ClientType::Ios, ClientType::Desktop, ClientType::DesktopMusic] {
            let rt = super::runtime().unwrap();
            let res = rt.block_on(async { super::client().query().player_from_client("4D7u5KF7SP8", ct).await });
            match res {
                Ok(p) => {
                    let f = rustypipe::param::StreamFilter::new().audio_formats(&[rustypipe::model::AudioFormat::M4a]);
                    let Some(a) = p.select_audio_stream(&f) else { eprintln!("{ct:?}: no m4a"); continue };
                    let ua = super::client().query().user_agent(ct).into_owned();
                    let http = reqwest::blocking::Client::builder().user_agent(ua).build().unwrap();
                    let r = http.get(&a.url).header("Range", "bytes=0-1023").send();
                    eprintln!("{ct:?}: {:?}", r.map(|r| r.status().as_u16()));
                }
                Err(e) => eprintln!("{ct:?}: player error {e}"),
            }
        }
    }
}


/// `yt-dlp.exe` next to Monet, in `%APPDATA%\Monet`, or on the PATH.
fn ytdlp() -> Option<std::path::PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("yt-dlp.exe"));
    }
    if let Some(app) = std::env::var_os("APPDATA") {
        candidates.push(std::path::Path::new(&app).join("Monet").join("yt-dlp.exe"));
    }
    candidates.into_iter().find(|p| p.exists()).or_else(|| {
        std::env::var_os("PATH")?.to_str()?.split(';').map(|d| std::path::Path::new(d).join("yt-dlp.exe")).find(|p| p.exists())
    })
}

fn download_with_ytdlp(id: &str, dir: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::os::windows::process::CommandExt;
    let exe = ytdlp()?;
    let out = dir.join(format!("{id}.webm"));
    let status = std::process::Command::new(exe)
        .args(["-f", "251/250/bestaudio[ext=webm]", "--no-playlist", "--no-progress", "--quiet", "-o"])
        .arg(&out)
        .arg(format!("https://music.youtube.com/watch?v={id}"))
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .ok()?;
    (status.success() && out.metadata().is_ok_and(|m| m.len() > 10_000)).then_some(out)
}

#[cfg(test)]
mod radio_tests {
    #[test]
    #[ignore = "network: asks YouTube Music for a radio"]
    fn probe_radio() {
        let r = super::radio("4D7u5KF7SP8");
        println!("{} tracks: {:?}", r.len(), r.iter().take(3).map(|t| &t.title).collect::<Vec<_>>());
        assert!(r.len() > 5);
    }
}
