//! Icon loading off the UI thread: shell icon extraction can take tens of
//! milliseconds per file, which would stall the launcher's first frame.

use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
};

use eframe::egui::{self, ColorImage, TextureHandle};

pub struct Icons {
    tx: mpsc::Sender<PathBuf>,
    done: Arc<Mutex<Vec<(PathBuf, Option<ColorImage>)>>>,
    pending: HashSet<PathBuf>,
    loaded: HashMap<PathBuf, Option<TextureHandle>>,
}

impl Icons {
    pub fn start(ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let done: Arc<Mutex<Vec<(PathBuf, Option<ColorImage>)>>> = Arc::default();
        let out = done.clone();
        std::thread::spawn(move || {
            // SAFETY: COM for the shell-link calls, on this thread only.
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            for path in rx {
                let is_lnk = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
                let img = if path.to_string_lossy().starts_with("shell:") { crate::apps::shell_icon(&path) } else if is_lnk { crate::apps::lnk_icon(&path).or_else(|| crate::apps::icon(&path)) } else { crate::apps::icon(&path) };
                if let Ok(mut d) = out.lock() {
                    d.push((path, img));
                }
                ctx.request_repaint();
            }
        });
        Self { tx, done, pending: HashSet::new(), loaded: HashMap::new() }
    }

    /// Asks for an icon ahead of time.
    pub fn prefetch(&mut self, path: &std::path::Path) {
        if !self.loaded.contains_key(path) && self.pending.insert(path.to_path_buf()) {
            let _ = self.tx.send(path.to_path_buf());
        }
    }

    /// The icon if it is ready; otherwise starts loading it and returns None.
    pub fn get(&mut self, ctx: &egui::Context, path: &std::path::Path) -> Option<TextureHandle> {
        self.collect(ctx);
        if let Some(t) = self.loaded.get(path) {
            return t.clone();
        }
        self.prefetch(path);
        None
    }

    /// Whether loading this icon has finished (it may have no icon).
    pub fn ready(&self, path: &std::path::Path) -> bool {
        self.loaded.contains_key(path)
    }

    fn collect(&mut self, ctx: &egui::Context) {
        let batch = self.done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default();
        for (path, img) in batch {
            self.pending.remove(&path);
            let tex = img.map(|i| crate::iconstyle::load(ctx, &path.to_string_lossy(), i));
            self.loaded.insert(path, tex);
        }
    }
}
