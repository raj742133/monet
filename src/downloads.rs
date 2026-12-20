//! The Downloads folder: newest files for the dock's stack, and files still
//! being written (browser partials) for the island's live progress.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug)]
pub struct File {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}

/// The user's Downloads folder (wherever they moved it).
pub fn folder() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
    // SAFETY: the returned string is freed with CoTaskMemFree.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// Extensions browsers use while a download is in progress.
const PARTIAL: [&str; 4] = ["crdownload", "part", "partial", "download"];

fn is_partial(p: &Path) -> bool {
    p.extension().is_some_and(|e| PARTIAL.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

fn list(dir: &Path) -> Vec<File> {
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    read.flatten()
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_string_lossy().into_owned();
            if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") || name.starts_with("~$") {
                return None;
            }
            let meta = e.metadata().ok()?;
            let modified = meta.modified().ok()?;
            Some(File { name, path, size: if meta.is_file() { meta.len() } else { 0 }, modified })
        })
        .collect()
}

/// Newest finished downloads first.
pub fn recent(n: usize) -> Vec<File> {
    let Some(dir) = folder() else { return Vec::new() };
    let mut v: Vec<File> = list(&dir).into_iter().filter(|f| !is_partial(&f.path) && !f.name.ends_with(".tmp")).collect();
    v.sort_by(|a, b| b.modified.cmp(&a.modified));
    v.truncate(n);
    v
}

/// Partial files written to in the last few seconds: downloads in progress.
pub fn active() -> Vec<File> {
    let Some(dir) = folder() else { return Vec::new() };
    let now = SystemTime::now();
    list(&dir)
        .into_iter()
        .filter(|f| is_partial(&f.path) && now.duration_since(f.modified).unwrap_or_default() < Duration::from_secs(8))
        .collect()
}

/// The name a partial will have when done: "a.zip.crdownload" -> "a.zip".
/// Chrome's "Unconfirmed 1234.crdownload" stays as it is.
pub fn final_name(partial: &str) -> String {
    let p = Path::new(partial);
    if is_partial(p) { p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default() } else { partial.to_owned() }
}

/// "3.4 MB".
pub fn size_text(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b:.0} B")
    }
}

/// Opens Explorer with the file selected.
pub fn reveal(path: &Path) {
    use std::os::windows::process::CommandExt;
    let mut arg = std::ffi::OsString::from("/select,");
    arg.push(path.as_os_str());
    let _ = std::process::Command::new("explorer.exe").raw_arg(arg).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(final_name("song.mp3.crdownload"), "song.mp3");
        assert_eq!(final_name("movie.mkv.part"), "movie.mkv");
        assert_eq!(final_name("a.zip"), "a.zip");
        assert_eq!(size_text(3_400_000), "3.4 MB");
    }

    #[test]
    #[ignore = "probe: reads this machine"]
    fn probe() {
        println!("{:?}", folder());
        for f in recent(5) {
            println!("{} {}", f.name, size_text(f.size));
        }
    }
}

/// A download in progress, as the island shows it.
#[derive(Clone, Debug)]
pub struct Progress {
    pub name: String,
    pub size: u64,
    /// Bytes per second, smoothed.
    pub speed: f64,
    /// How many more are running alongside this one.
    pub others: usize,
    /// A Chrome/Chromium partial (`.crdownload`).
    pub chromium: bool,
}

/// Follows partial files in Downloads between polls.
#[derive(Default)]
pub struct Watch {
    seen: std::collections::HashMap<PathBuf, (u64, std::time::Instant, f64)>,
}

impl Watch {
    /// Polls the folder: what is downloading now, and what just finished
    /// (its final name and path).
    pub fn tick(&mut self) -> (Option<Progress>, Vec<(String, PathBuf)>) {
        let now = std::time::Instant::now();
        let active = active();
        let mut done = Vec::new();
        // Partials that vanished: done if their final file is there.
        let gone: Vec<PathBuf> = self.seen.keys().filter(|p| !p.exists()).cloned().collect();
        for p in gone {
            let last_size = self.seen.remove(&p).map_or(0, |e| e.0);
            let raw = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let name = final_name(&raw);
            let target = p.with_file_name(&name);
            if target.exists() && target != p {
                done.push((name, target));
            } else if let Some(f) = recent(1).into_iter().find(|f| {
                // Only Chrome's unnamed partials, and only a file at least as
                // big as the partial was: a cancelled download is not "done".
                raw.starts_with("Unconfirmed") && f.size >= last_size && f.modified.elapsed().unwrap_or_default() < Duration::from_secs(15)
            }) {
                // Chrome's "Unconfirmed 123.crdownload" gets its real name at the end.
                done.push((f.name, f.path));
            }
        }
        let mut best: Option<Progress> = None;
        for f in &active {
            let entry = self.seen.entry(f.path.clone()).or_insert((f.size, now, 0.0));
            let dt = now.duration_since(entry.1).as_secs_f64();
            if dt > 0.4 {
                let rate = f.size.saturating_sub(entry.0) as f64 / dt;
                entry.2 = if entry.2 == 0.0 { rate } else { entry.2 * 0.6 + rate * 0.4 };
                entry.0 = f.size;
                entry.1 = now;
            }
            if best.as_ref().is_none_or(|b| f.size > b.size) {
                best = Some(Progress { name: final_name(&f.name), size: f.size, speed: entry.2, others: 0, chromium: f.name.to_lowercase().ends_with(".crdownload") });
            }
        }
        if let Some(b) = best.as_mut() {
            b.others = active.len().saturating_sub(1);
        }
        (best, done)
    }
}
