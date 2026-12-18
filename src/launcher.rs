//! The launcher: every shortcut in the Start Menu folders, searchable.

use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct AppItem {
    pub name: String,
    pub lower: String,
    pub path: PathBuf,
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<AppItem>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let dir = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            // Admin consoles are not apps people launch from a drawer.
            if matches!(dir.as_str(), "administrative tools" | "windows tools" | "startup") {
                continue;
            }
            if depth < 4 {
                walk(&path, depth + 1, out);
            }
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
            let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let lower = name.to_lowercase();
            const JUNK: [&str; 12] = ["uninstall", "readme", "license", "documentation", "help", "website", "release notes", "manual", "faq", "what's new", "changelog", "support"];
            const SYSTEM: [&str; 4] = ["administrative tools", "application verifier", "windows tools", "component services"];
            if JUNK.iter().any(|j| lower.contains(j)) || SYSTEM.iter().any(|j| lower.starts_with(j)) {
                continue;
            }
            out.push(AppItem { name, lower, path });
        }
    }
}

pub fn scan() -> Vec<AppItem> {
    let mut out = Vec::new();
    for var in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(var) {
            walk(&Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs"), 0, &mut out);
        }
    }
    out.sort_by(|a, b| a.lower.cmp(&b.lower));
    out.dedup_by(|a, b| a.lower == b.lower);
    out
}

/// Items matching the query, best first: prefix matches before substring matches.
pub fn filter<'a>(items: &'a [AppItem], query: &str) -> Vec<&'a AppItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return items.iter().collect();
    }
    let mut hits: Vec<(u8, &AppItem)> = items
        .iter()
        .filter_map(|i| {
            if i.lower.starts_with(&q) {
                Some((0, i))
            } else if i.lower.split_whitespace().any(|w| w.starts_with(&q)) {
                Some((1, i))
            } else if i.lower.contains(&q) {
                Some((2, i))
            } else {
                None
            }
        })
        .collect();
    hits.sort_by_key(|(rank, i)| (*rank, i.lower.clone()));
    hits.into_iter().map(|(_, i)| i).collect()
}
