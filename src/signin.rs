//! Google sign-in for the YouTube Music library without any cookie export:
//! a real browser window opens at music.youtube.com with a throw-away
//! profile; the user signs in there; Monet reads that profile's session
//! cookies over the browser's local debugging port, imports them (encrypted
//! at rest, see `ytm`), then closes the window and deletes the profile.
//! Monet never sees the password.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::{Child, Command},
    time::{Duration, Instant},
};

fn browser() -> Option<PathBuf> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let local = std::env::var("LOCALAPPDATA").unwrap_or_default();
    [
        format!(r"{pf}\Google\Chrome\Application\chrome.exe"),
        format!(r"{pf86}\Google\Chrome\Application\chrome.exe"),
        format!(r"{local}\Google\Chrome\Application\chrome.exe"),
        format!(r"{pf86}\Microsoft\Edge\Application\msedge.exe"),
        format!(r"{pf}\Microsoft\Edge\Application\msedge.exe"),
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

fn free_port() -> Option<u16> {
    TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok().map(|a| a.port())
}

/// GET a path from the browser's debugging port, body only.
fn http_get(port: u16, path: &str) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&format!("127.0.0.1:{port}").parse().ok()?, Duration::from_millis(800)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n").ok()?;
    // The browser may keep the connection open: read headers, then exactly
    // Content-Length bytes.
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
    let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length:"))?.trim().parse().ok()?;
    while buf.len() < end + len {
        let n = s.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8(buf[end..].to_vec()).ok()
}

/// The session's Google and YouTube cookies as a Netscape cookies.txt, or
/// None while the user has not signed in yet.
fn cookies_txt(ws: &mut tungstenite::WebSocket<TcpStream>, id: &mut u32) -> Option<String> {
    *id += 1;
    ws.send(tungstenite::Message::text(format!("{{\"id\":{id},\"method\":\"Storage.getCookies\"}}"))).ok()?;
    let reply = loop {
        let m = ws.read().ok()?;
        if let tungstenite::Message::Text(t) = m {
            let v: serde_json::Value = serde_json::from_str(&t).ok()?;
            if v.get("id").and_then(|i| i.as_u64()) == Some(u64::from(*id)) {
                break v;
            }
        }
    };
    let list = reply.pointer("/result/cookies")?.as_array()?;
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    let (mut sapisid, mut count) = (false, 0);
    for c in list {
        let s = |k: &str| c.get(k).and_then(|x| x.as_str()).unwrap_or("");
        let domain = s("domain");
        if !(domain.ends_with("youtube.com") || domain.ends_with("google.com")) {
            continue;
        }
        // The YouTube-side session is set last, after the redirect back to
        // music.youtube.com; importing before it exists is "not logged in".
        if s("name") == "SAPISID" && domain.ends_with("youtube.com") {
            sapisid = true;
        }
        let secure = c.get("secure").and_then(|x| x.as_bool()).unwrap_or(false);
        let expires = c.get("expires").and_then(|x| x.as_f64()).filter(|e| *e > 0.0).unwrap_or(0.0) as u64;
        out.push_str(&format!("{domain}\t{}\t{}\t{}\t{expires}\t{}\t{}\n", if domain.starts_with('.') { "TRUE" } else { "FALSE" }, s("path"), if secure { "TRUE" } else { "FALSE" }, s("name"), s("value")));
        count += 1;
    }
    log(&format!("cookies: {count} google/youtube, SAPISID={sapisid}"));
    (sapisid && count > 3).then_some(out)
}

struct Cleanup {
    child: Child,
    dir: PathBuf,
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // The browser needs a moment to let go of its files.
        for _ in 0..10 {
            if std::fs::remove_dir_all(&self.dir).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
}

/// A line in %TEMP%\monet-signin.log, to find out why a sign-in failed.
pub fn log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-signin.log")) {
        let _ = writeln!(f, "{} {msg}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    }
}

/// Opens the sign-in window and waits (up to 10 minutes) for the user.
pub fn run() -> Result<(), String> {
    let exe = browser().ok_or("No Chrome or Edge found to sign in with.")?;
    let port = free_port().ok_or("No free local port.")?;
    let dir = std::env::temp_dir().join(format!("monet-signin-{}", std::process::id()));
    let child = Command::new(exe)
        .arg(format!("--user-data-dir={}", dir.display()))
        .arg(format!("--remote-debugging-port={port}"))
        .args(["--no-first-run", "--no-default-browser-check", "--new-window", "https://music.youtube.com"])
        .spawn()
        .map_err(|e| format!("Couldn't open the browser: {e}"))?;
    let mut guard = Cleanup { child, dir };
    // Wait for the debugging endpoint.
    let started = Instant::now();
    log("browser started");
    let ws_url = loop {
        if let Some(body) = http_get(port, "/json/version")
            && let Ok(v) = serde_json::from_str::<serde_json::Value>(&body)
            && let Some(u) = v.get("webSocketDebuggerUrl").and_then(|u| u.as_str())
        {
            break u.to_owned();
        }
        if started.elapsed() > Duration::from_secs(25) {
            return Err("The browser didn't start in time.".into());
        }
        std::thread::sleep(Duration::from_millis(400));
    };
    let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(6)));
    let (mut ws, _) = tungstenite::client(ws_url.as_str(), stream).map_err(|e| format!("Couldn't talk to the browser: {e}"))?;
    let mut id = 0;
    let waited = Instant::now();
    loop {
        if guard.child.try_wait().ok().flatten().is_some() {
            return Err("The sign-in window was closed before signing in.".into());
        }
        if let Some(text) = cookies_txt(&mut ws, &mut id) {
            let r = crate::ytm::import_cookies(&text);
            log(&format!("import: {r:?}"));
            if r.is_ok() {
                drop(ws);
                drop(guard);
                return r;
            }
            // Not accepted yet (the session may still be settling): keep
            // the window open and try again with fresher cookies.
        }
        if waited.elapsed() > Duration::from_secs(600) {
            return Err("Timed out waiting for sign-in.".into());
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}
