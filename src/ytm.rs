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
    C.get_or_init(|| {
        // The cache holds the sign-in cookies: keep it encrypted for this
        // Windows user, in Monet's folder (not the working directory).
        let builder = RustyPipe::builder();
        let builder = match cache_path() {
            Some(path) => builder.storage(Box::new(Protected { path })),
            None => builder.no_storage(),
        };
        builder.build().unwrap_or_else(|_| RustyPipe::new())
    })
}

fn cache_path() -> Option<std::path::PathBuf> {
    let dir = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join("Monet");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("ytm-cache.bin"))
}

/// rustypipe's cache, encrypted with DPAPI (only this Windows user on this
/// PC can read it back).
struct Protected {
    path: std::path::PathBuf,
}

impl rustypipe::cache::CacheStorage for Protected {
    fn write(&self, data: &str) {
        if let Some(enc) = dpapi(data.as_bytes(), true) {
            let _ = std::fs::write(&self.path, enc);
        }
    }

    fn read(&self) -> Option<String> {
        let enc = std::fs::read(&self.path).ok()?;
        String::from_utf8(dpapi(&enc, false)?).ok()
    }
}

pub(crate) fn dpapi(input: &[u8], protect: bool) -> Option<Vec<u8>> {
    use windows::Win32::{
        Foundation::{HLOCAL, LocalFree},
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData},
    };
    let blob_in = CRYPT_INTEGER_BLOB { cbData: input.len() as u32, pbData: input.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: the input blob borrows `input` for the call; the output is
    // allocated by Windows, copied, then freed with LocalFree.
    unsafe {
        let ok = if protect {
            CryptProtectData(&blob_in, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        } else {
            CryptUnprotectData(&blob_in, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
        };
        if ok.is_err() || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        Some(v)
    }
}

/// The user's YouTube Music library.
#[derive(Clone, Default)]
pub struct Library {
    pub liked: Vec<Track>,
    /// Playlist id, name, track count.
    pub playlists: Vec<(String, String, Option<u64>)>,
    pub history: Vec<Track>,
}

fn track(t: rustypipe::model::TrackItem) -> Track {
    Track { artist: t.artists.first().map(|a| a.name.clone()).unwrap_or_default(), title: t.name, id: t.id }
}

/// Signs in with a cookies.txt (Netscape format) the user exported.
pub fn import_cookies(text: &str) -> Result<(), String> {
    let rt = runtime().ok_or("No network runtime")?;
    rt.block_on(client().user_auth_set_cookie_txt(text)).map_err(|e| e.to_string())
}

pub fn sign_out() {
    if let Some(rt) = runtime() {
        let _ = rt.block_on(client().user_auth_remove_cookie());
    }
}

/// Liked songs, saved playlists and recent plays. `Err("signed out")` when
/// there is no sign-in.
pub fn library() -> Result<Library, String> {
    let rt = runtime().ok_or("No network runtime")?;
    let q = client().query();
    rt.block_on(async {
        let liked = tokio::time::timeout(TIMEOUT, q.music_liked_tracks()).await.map_err(|_| "Timed out".to_string())?;
        let liked = match liked {
            Ok(l) => l,
            Err(rustypipe::error::Error::Auth(_)) => return Err("signed out".to_string()),
            Err(e) => return Err(e.to_string()),
        };
        let mut lib = Library { liked: liked.tracks.items.into_iter().take(200).map(track).collect(), ..Default::default() };
        if let Ok(Ok(p)) = tokio::time::timeout(TIMEOUT, q.music_saved_playlists()).await {
            lib.playlists = p.items.into_iter().filter(|p| !p.is_podcast).map(|p| (p.id, p.name, p.track_count)).collect();
        }
        if let Ok(Ok(h)) = tokio::time::timeout(TIMEOUT, q.music_history()).await {
            let mut seen = std::collections::HashSet::new();
            lib.history = h.items.into_iter().map(|h| track(h.item)).filter(|t| seen.insert(t.id.clone())).take(60).collect();
        }
        Ok(lib)
    })
}

/// A playlist's tracks (the first 200).
pub fn playlist(id: &str) -> Vec<Track> {
    let Some(rt) = runtime() else { return Vec::new() };
    match rt.block_on(async { tokio::time::timeout(TIMEOUT, client().query().authenticated().music_playlist(id)).await }) {
        Ok(Ok(p)) => p.tracks.items.into_iter().take(200).map(track).collect(),
        _ => Vec::new(),
    }
}

/// The cookies file the "Get cookies.txt LOCALLY" extension saved most
/// recently in Downloads (within the last day).
pub fn find_cookie_file() -> Option<std::path::PathBuf> {
    let dir = crate::downloads::folder()?;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.ends_with(".txt") && n.contains("cookies")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| t.elapsed().map_or(false, |d| d < Duration::from_secs(86_400)))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p)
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

/// The lyrics YouTube Music shows for a track, and their credit line.
pub fn lyrics(id: &str) -> Option<(String, String)> {
    let query = client().query();
    runtime()?
        .block_on(async {
            tokio::time::timeout(TIMEOUT, async {
                let lyrics_id = query.music_details(id).await.ok()?.lyrics_id?;
                let lyrics = query.music_lyrics(lyrics_id).await.ok()?;
                Some((lyrics.body, lyrics.footer))
            })
            .await
        })
        .ok()
        .flatten()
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
pub fn ytdlp() -> Option<std::path::PathBuf> {
    if std::env::var_os("MONET_NO_HELPER").is_some() {
        return None; // for testing a PC without it
    }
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

/// A JavaScript runtime yt-dlp can use to solve YouTube's download-speed
/// challenge. Without one, some tracks fail with "403 Forbidden" at random.
fn js_runtime() -> Option<&'static str> {
    static RT: std::sync::OnceLock<Option<&'static str>> = std::sync::OnceLock::new();
    *RT.get_or_init(|| {
        let path = std::env::var_os("PATH")?;
        let dirs: Vec<std::path::PathBuf> = std::env::split_paths(&path).collect();
        ["deno", "node", "bun"].into_iter().find(|n| dirs.iter().any(|d| d.join(format!("{n}.exe")).exists()))
    })
}

fn play_log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-play.log")) {
        let _ = writeln!(f, "{msg}");
    }
}

fn download_with_ytdlp(id: &str, dir: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::os::windows::process::CommandExt;
    let exe = ytdlp()?;
    let out = dir.join(format!("{id}.webm"));
    // Up to three tries: a 403 or a dropped connection is often gone on the
    // next one. Later tries ask for any audio format.
    for attempt in 0..3 {
        let _ = std::fs::remove_file(&out);
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(["-f", if attempt == 0 { "251[filesize<30M]/250[filesize<30M]/249/250/251/bestaudio[ext=webm]" } else { "bestaudio[ext=webm]/251/bestaudio" }, "--no-playlist", "--no-progress", "--quiet", "--http-chunk-size", "10M", "--retries", "3", "--socket-timeout", "20", "-o"])
            .arg(&out)
            .arg(format!("https://music.youtube.com/watch?v={id}"))
            .creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        if let Some(rt) = js_runtime() {
            cmd.args(["--js-runtimes", rt]);
        }
        match cmd.output() {
            Ok(o) if o.status.success() && out.metadata().is_ok_and(|m| m.len() > 10_000) => return Some(out),
            Ok(o) => {
                let err = String::from_utf8_lossy(&o.stderr);
                play_log(&format!("yt-dlp {id} attempt {attempt}: {}", err.lines().rev().find(|l| l.contains("ERROR")).unwrap_or("failed").trim()));
            }
            Err(e) => play_log(&format!("yt-dlp {id}: couldn't run: {e}")),
        }
        std::thread::sleep(Duration::from_millis(800));
    }
    None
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

    #[test]
    #[ignore = "network: asks YouTube Music for lyrics"]
    fn probe_lyrics() {
        let songs = super::search("Imagine John Lennon");
        let found = songs.iter().take(3).find_map(|t| super::lyrics(&t.id));
        let (text, source) = found.expect("no lyrics for any of the first three hits");
        println!("{} lines, {source}", text.lines().count());
        assert!(text.lines().count() > 5);
    }
}
