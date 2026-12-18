//! Now playing for the island. Our own YouTube Music player takes priority;
//! otherwise the system's current media session (Spotify, a browser, ...).
//! One worker thread owns all WinRT objects.

use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

use windows::{
    Media::{
        Control::{GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status},
        Core::MediaSource,
        Playback::MediaPlayer,
    },
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize},
    core::HSTRING,
};

use crate::ytm::{self, Track};

#[derive(Clone, Default)]
pub struct NowPlaying {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub active: bool,
    /// Cover art bytes (JPEG) of a YouTube Music track.
    pub cover: Option<Arc<Vec<u8>>>,
    pub cover_id: u64,
    /// Playback position and length in seconds (0 when unknown), and when
    /// the position was read, so the UI can advance it smoothly.
    pub position: f32,
    pub duration: f32,
    pub read_at: Option<std::time::Instant>,
}

impl NowPlaying {
    /// Position now, advanced since it was read while playing.
    pub fn position_now(&self) -> f32 {
        let extra = if self.playing { self.read_at.map_or(0.0, |t| t.elapsed().as_secs_f32()) } else { 0.0 };
        (self.position + extra).min(self.duration.max(0.0))
    }
}

#[derive(Clone, Default)]
pub struct Search {
    pub query: String,
    pub busy: bool,
    pub results: Vec<Track>,
}

pub enum Cmd {
    PlayPause,
    Next,
    Prev,
    /// Seek to this fraction of the track.
    Seek(f32),
    Search(String),
    Play(Vec<Track>, usize),
}

pub struct Media {
    pub now: Arc<Mutex<NowPlaying>>,
    pub search: Arc<Mutex<Search>>,
    tx: mpsc::Sender<Cmd>,
}

impl Media {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let now = Arc::new(Mutex::new(NowPlaying::default()));
        let search = Arc::new(Mutex::new(Search::default()));
        let (tx, rx) = mpsc::channel();
        let (n, s) = (now.clone(), search.clone());
        let _ = thread::Builder::new().name("monet-media".into()).spawn(move || worker(rx, n, s, wake));
        Self { now, search, tx }
    }
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

struct Own {
    player: MediaPlayer,
    queue: Vec<Track>,
    index: usize,
}

fn open(own: &mut Own, now: &Mutex<NowPlaying>) -> bool {
    let Some(track) = own.queue.get(own.index).cloned() else { return false };
    let Some(file) = ytm::download(&track.id) else {
        if let Ok(mut n) = now.lock() {
            n.title = track.title;
            n.artist = "Couldn't load this track's audio".into();
            n.playing = false;
            n.active = true;
        }
        return false;
    };
    let Some(source) = windows::Storage::StorageFile::GetFileFromPathAsync(&HSTRING::from(file.to_string_lossy().as_ref()))
        .ok()
        .and_then(|o| o.join().ok())
        .and_then(|f| MediaSource::CreateFromStorageFile(&f).ok())
    else {
        return false;
    };
    let _ = own.player.SetAutoPlay(true);
    let r = own.player.SetSource(&source);
    if std::env::var_os("MONET_DEBUG").is_some() {
        let _ = std::fs::write(std::env::temp_dir().join("monet-open.log"), format!("setsource={r:?} file={}", file.display()));
    }
    let _ = own.player.Play();
    let cover = ytm::thumbnail(&track.id).map(Arc::new);
    if let Ok(mut n) = now.lock() {
        n.title = track.title;
        n.artist = track.artist;
        n.cover = cover;
        n.cover_id += 1;
        n.playing = true;
        n.active = true;
    }
    true
}

fn worker(rx: mpsc::Receiver<Cmd>, now: Arc<Mutex<NowPlaying>>, search: Arc<Mutex<Search>>, wake: impl Fn() + Send + Sync + 'static) {
    // SAFETY: first COM initialisation on this thread.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let manager = Manager::RequestAsync().ok().and_then(|o| o.join().ok());
    let mut own: Option<Own> = None;
    let wake = Arc::new(wake);
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    loop {
        match rx.recv_timeout(Duration::from_millis(600)) {
            Ok(Cmd::Search(q)) => {
                if let Ok(mut s) = search.lock() {
                    s.query = q.clone();
                    s.busy = true;
                }
                wake();
                // Typing supersedes this search: only the newest query runs to the end.
                thread::sleep(Duration::from_millis(300));
                let mut latest = q;
                while let Ok(c) = rx.try_recv() {
                    if let Cmd::Search(q2) = c {
                        latest = q2;
                    }
                }
                let found = ytm::search(&latest);
                if let Ok(mut s) = search.lock() {
                    s.query = latest;
                    s.results = found;
                    s.busy = false;
                }
                wake();
            }
            Ok(Cmd::Play(queue, index)) => {
                let player = own.take().map(|o| o.player).or_else(|| MediaPlayer::new().ok());
                if let Some(player) = player {
                    if let Ok(m) = player.CommandManager() {
                        let _ = m.SetIsEnabled(false);
                    }
                    let flag = ended.clone();
                    let w = wake.clone();
                    let _ = player.MediaEnded(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                        flag.store(true, std::sync::atomic::Ordering::Release);
                        w();
                        Ok(())
                    }));
                    let _ = player.MediaFailed(&windows::Foundation::TypedEventHandler::new(move |_, args: windows::core::Ref<'_, windows::Media::Playback::MediaPlayerFailedEventArgs>| {
                        if let Some(a) = args.as_ref() {
                            let _ = std::fs::write(std::env::temp_dir().join("monet-fail.log"), format!("{:?} {}", a.Error().ok(), a.ErrorMessage().map(|s| s.to_string()).unwrap_or_default()));
                        }
                        Ok(())
                    }));
                    let mut o = Own { player, queue, index };
                    if open(&mut o, &now) {
                        own = Some(o);
                    }
                }
                wake();
            }
            Ok(Cmd::PlayPause) => {
                if let Some(o) = &own {
                    let playing = o.player.PlaybackSession().and_then(|s| s.PlaybackState()).map(|s| s.0 == 3).unwrap_or(false);
                    let _ = if playing { o.player.Pause() } else { o.player.Play() };
                } else if let Some(s) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
                    let _ = s.TryTogglePlayPauseAsync();
                }
            }
            Ok(Cmd::Next) => {
                if let Some(o) = &mut own {
                    if o.index + 1 < o.queue.len() {
                        o.index += 1;
                        open(o, &now);
                    }
                } else if let Some(s) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
                    let _ = s.TrySkipNextAsync();
                }
            }
            Ok(Cmd::Prev) => {
                if let Some(o) = &mut own {
                    o.index = o.index.saturating_sub(1);
                    open(o, &now);
                } else if let Some(s) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
                    let _ = s.TrySkipPreviousAsync();
                }
            }
            Ok(Cmd::Seek(f)) => {
                if let Some(o) = &own {
                    if let Ok(ps) = o.player.PlaybackSession() {
                        let dur = ps.NaturalDuration().map(|t| t.Duration).unwrap_or(0);
                        let _ = ps.SetPosition(windows::Foundation::TimeSpan { Duration: (dur as f64 * f.clamp(0.0, 1.0) as f64) as i64 });
                    }
                } else if let Some(s) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok())
                    && let Ok(tl) = s.GetTimelineProperties()
                {
                    let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    let _ = s.TryChangePlaybackPositionAsync((end as f64 * f.clamp(0.0, 1.0) as f64) as i64);
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if ended.swap(false, std::sync::atomic::Ordering::AcqRel)
            && let Some(o) = &mut own
            && o.index + 1 < o.queue.len()
        {
            o.index += 1;
            open(o, &now);
        }
        // Publish state.
        if let Some(o) = &own {
            let playing = o.player.PlaybackSession().and_then(|s| s.PlaybackState()).map(|s| s.0 == 3).unwrap_or(false);
            if std::env::var_os("MONET_DEBUG").is_some() {
                let st = o.player.PlaybackSession().and_then(|s| s.PlaybackState()).map(|s| s.0);
                let pos = o.player.PlaybackSession().and_then(|s| s.Position()).map(|t| t.Duration / 10_000_000);
                let dur = o.player.PlaybackSession().and_then(|s| s.NaturalDuration()).map(|t| t.Duration / 10_000_000);
                use std::io::Write;
                if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-media.log")) {
                    let _ = writeln!(f, "state={st:?} pos_s={pos:?} dur_s={dur:?} idx={}", o.index);
                }
            }
            let ps = o.player.PlaybackSession().ok();
            let pos = ps.as_ref().and_then(|s| s.Position().ok()).map_or(0.0, |t| t.Duration as f32 / 1e7);
            let dur = ps.as_ref().and_then(|s| s.NaturalDuration().ok()).map_or(0.0, |t| t.Duration as f32 / 1e7);
            if let Ok(mut n) = now.lock() {
                n.playing = playing;
                n.active = true;
                n.position = pos;
                n.duration = dur;
                n.read_at = Some(std::time::Instant::now());
            }
        } else if let Some(session) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
            let props = session.TryGetMediaPropertiesAsync().ok().and_then(|o| o.join().ok());
            let playing = session.GetPlaybackInfo().and_then(|i| i.PlaybackStatus()).map(|s| s == Status::Playing).unwrap_or(false);
            let title = props.as_ref().and_then(|p| p.Title().ok()).map(|t| t.to_string()).unwrap_or_default();
            let (pos, dur) = session
                .GetTimelineProperties()
                .map(|tl| (tl.Position().map_or(0.0, |t| t.Duration as f32 / 1e7), tl.EndTime().map_or(0.0, |t| t.Duration as f32 / 1e7)))
                .unwrap_or((0.0, 0.0));
            // Another app's cover art, read once per track.
            let new_track = now.lock().map(|n| n.title != title).unwrap_or(false);
            let cover = if new_track { props.as_ref().and_then(read_thumbnail) } else { None };
            if let Ok(mut n) = now.lock() {
                if new_track {
                    n.cover = cover.map(Arc::new);
                    n.cover_id += 1;
                }
                n.title = title;
                n.artist = props.as_ref().and_then(|p| p.Artist().ok()).map(|t| t.to_string()).unwrap_or_default();
                n.playing = playing;
                n.active = !n.title.is_empty();
                n.position = pos;
                n.duration = dur;
                n.read_at = Some(std::time::Instant::now());
            }
        } else if let Ok(mut n) = now.lock() {
            n.active = false;
            n.playing = false;
        }
        wake();
    }
}

/// The cover image another app published with its media session.
fn read_thumbnail(props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    use windows::Storage::Streams::{DataReader, InputStreamOptions};
    let stream = props.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8 << 20 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let _ = reader.SetInputStreamOptions(InputStreamOptions::ReadAhead);
    reader.LoadAsync(size).ok()?.join().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}
