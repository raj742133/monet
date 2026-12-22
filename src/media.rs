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
    /// Our own player only: shuffle, repeat and the next tracks.
    pub own: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub up_next: Vec<Track>,
    /// Our own player only: the track's id and the sleep timer.
    pub id: String,
    pub sleep: Sleep,
}

/// When our player should stop by itself.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub enum Sleep {
    #[default]
    Off,
    /// The chosen number of minutes, and when they run out.
    In(u16, std::time::Instant),
    AfterSong,
}

impl Sleep {
    /// The next choice: 15, 30, 60 minutes, end of the song, off.
    pub fn next(self, now: std::time::Instant) -> Self {
        let minutes = |m: u16| Sleep::In(m, now + Duration::from_secs(m as u64 * 60));
        match self {
            Sleep::Off => minutes(15),
            Sleep::In(15, _) => minutes(30),
            Sleep::In(30, _) => minutes(60),
            Sleep::In(..) => Sleep::AfterSong,
            Sleep::AfterSong => Sleep::Off,
        }
    }
}

#[derive(Clone, Default)]
pub struct Lyrics {
    /// The track these belong to.
    pub id: String,
    pub busy: bool,
    pub text: String,
    pub source: String,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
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
    ToggleShuffle,
    CycleRepeat,
    CycleSleep,
    /// Fetch the lyrics of a track.
    Lyrics(String),
    /// Jump to the n-th track of "up next".
    PlayNext(usize),
}

pub struct Media {
    pub now: Arc<Mutex<NowPlaying>>,
    pub search: Arc<Mutex<Search>>,
    pub lyrics: Arc<Mutex<Lyrics>>,
    tx: mpsc::Sender<Cmd>,
}

impl Media {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let now = Arc::new(Mutex::new(NowPlaying::default()));
        let search = Arc::new(Mutex::new(Search::default()));
        let lyrics = Arc::new(Mutex::new(Lyrics::default()));
        let (tx, rx) = mpsc::channel();
        let (n, s, l) = (now.clone(), search.clone(), lyrics.clone());
        let _ = thread::Builder::new().name("monet-media".into()).spawn(move || worker(rx, n, s, l, wake));
        Self { now, search, lyrics, tx }
    }
    pub fn send(&self, cmd: Cmd) {
        let _ = self.tx.send(cmd);
    }
}

struct Own {
    player: MediaPlayer,
    queue: Vec<Track>,
    index: usize,
    shuffle: bool,
    repeat: Repeat,
    /// Track ids in the order they were queued, to undo a shuffle.
    order: Vec<String>,
    /// A radio was asked for the queue's current tail.
    radio_for: Option<String>,
}

impl Own {
    /// Where to go after the current track, honouring repeat.
    fn next_index(&self) -> Option<usize> {
        if self.index + 1 < self.queue.len() {
            Some(self.index + 1)
        } else if self.repeat == Repeat::All && !self.queue.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// Shuffles what is still to play (the played part stays put).
    fn shuffle_rest(&mut self) {
        let start = (self.index + 1).min(self.queue.len());
        let rest = &mut self.queue[start..];
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(7, |d| d.as_nanos() as u64) | 1;
        for i in (1..rest.len()).rev() {
            // xorshift: plenty for a playlist.
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            rest.swap(i, (seed % (i as u64 + 1)) as usize);
        }
    }

    fn unshuffle_rest(&mut self) {
        let start = (self.index + 1).min(self.queue.len());
        let order = &self.order;
        self.queue[start..].sort_by_key(|t| order.iter().position(|id| id == &t.id).unwrap_or(usize::MAX));
    }
}

/// Opens the current track; when its audio can't be fetched, moves on to the
/// next one (up to three) so playback does not just stop.
fn open_skipping(own: &mut Own, now: &Mutex<NowPlaying>) -> bool {
    for _ in 0..3 {
        if open(own, now) {
            return true;
        }
        match own.next_index() {
            Some(i) if i != own.index => own.index = i,
            _ => break,
        }
    }
    false
}

fn open(own: &mut Own, now: &Mutex<NowPlaying>) -> bool {
    let Some(track) = own.queue.get(own.index).cloned() else { return false };
    // Fetching the audio takes a few seconds: say so instead of looking idle.
    if let Ok(mut n) = now.lock() {
        n.title = track.title.clone();
        n.artist = "Loading…".into();
        n.active = true;
    }
    let Some(file) = ytm::download(&track.id) else {
        if let Ok(mut n) = now.lock() {
            n.title = track.title;
            n.artist = if crate::helper::present() {
                "Couldn't load this track's audio".into()
            } else {
                "Get the music helper in Settings, Music".into()
            };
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

fn worker(rx: mpsc::Receiver<Cmd>, now: Arc<Mutex<NowPlaying>>, search: Arc<Mutex<Search>>, lyrics: Arc<Mutex<Lyrics>>, wake: impl Fn() + Send + Sync + 'static) {
    // Radio fetches run on their own thread and report back here.
    let (radio_tx, radio_rx) = mpsc::channel::<(String, Vec<Track>)>();
    // SAFETY: first COM initialisation on this thread.
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let manager = Manager::RequestAsync().ok().and_then(|o| o.join().ok());
    let mut own: Option<Own> = None;
    let wake = Arc::new(wake);
    let mut last_key = None;
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    // A command read ahead while collapsing a burst of "next" presses.
    let mut stash: Option<Cmd> = None;
    let mut sleep = Sleep::Off;
    loop {
        let msg = match stash.take() {
            Some(c) => Ok(c),
            None => rx.recv_timeout(Duration::from_millis(600)),
        };
        match msg {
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
                    let order = queue.iter().map(|t| t.id.clone()).collect();
                    let (shuffle, repeat) = own.as_ref().map_or((false, Repeat::Off), |o| (o.shuffle, o.repeat));
                    let mut o = Own { player, queue, index, shuffle, repeat, order, radio_for: None };
                    if o.shuffle {
                        o.shuffle_rest();
                    }
                    // Kept even when the audio failed, so next/previous still work.
                    open_skipping(&mut o, &now);
                    own = Some(o);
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
            Ok(Cmd::ToggleShuffle) => {
                if let Some(o) = &mut own {
                    o.shuffle = !o.shuffle;
                    if o.shuffle { o.shuffle_rest() } else { o.unshuffle_rest() }
                }
            }
            Ok(Cmd::CycleSleep) => sleep = sleep.next(std::time::Instant::now()),
            Ok(Cmd::Lyrics(id)) => {
                let asked = lyrics.lock().is_ok_and(|mut l| {
                    let new = l.id != id;
                    if new {
                        *l = Lyrics { id: id.clone(), busy: true, ..Default::default() };
                    }
                    new
                });
                if asked {
                    let (lyrics, wake) = (lyrics.clone(), wake.clone());
                    let _ = thread::Builder::new().name("monet-lyrics".into()).spawn(move || {
                        let found = ytm::lyrics(&id);
                        if let Ok(mut l) = lyrics.lock()
                            && l.id == id
                        {
                            l.busy = false;
                            (l.text, l.source) = found.unwrap_or_default();
                        }
                        wake();
                    });
                }
            }
            Ok(Cmd::CycleRepeat) => {
                if let Some(o) = &mut own {
                    o.repeat = match o.repeat {
                        Repeat::Off => Repeat::All,
                        Repeat::All => Repeat::One,
                        Repeat::One => Repeat::Off,
                    };
                }
            }
            Ok(Cmd::PlayNext(n)) => {
                if let Some(o) = &mut own
                    && o.index + 1 + n < o.queue.len()
                {
                    o.index += 1 + n;
                    open_skipping(o, &now);
                }
            }
            Ok(Cmd::Next) => {
                if let Some(o) = &mut own {
                    // Pressing next several times quickly skips that many tracks
                    // instead of downloading each one in turn.
                    let mut presses = 1;
                    while let Ok(c) = rx.try_recv() {
                        if matches!(c, Cmd::Next) {
                            presses += 1;
                        } else {
                            stash = Some(c);
                            break;
                        }
                    }
                    let mut moved = false;
                    for _ in 0..presses {
                        if let Some(i) = o.next_index() {
                            o.index = i;
                            moved = true;
                        }
                    }
                    if moved {
                        open_skipping(o, &now);
                    }
                } else if let Some(s) = manager.as_ref().and_then(|m| m.GetCurrentSession().ok()) {
                    let _ = s.TrySkipNextAsync();
                }
            }
            Ok(Cmd::Prev) => {
                if let Some(o) = &mut own {
                    // Past the first seconds, "previous" restarts the track.
                    let pos = o.player.PlaybackSession().and_then(|s| s.Position()).map_or(0, |t| t.Duration);
                    if pos > 3 * 10_000_000 {
                        if let Ok(ps) = o.player.PlaybackSession() {
                            let _ = ps.SetPosition(windows::Foundation::TimeSpan { Duration: 0 });
                        }
                    } else {
                        o.index = o.index.saturating_sub(1);
                        if !open(o, &now) {
                            // Nothing playable before it: stay on the failed track.
                        }
                    }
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
        {
            if sleep == Sleep::AfterSong {
                sleep = Sleep::Off;
            } else if o.repeat == Repeat::One {
                open(o, &now);
            } else if let Some(i) = o.next_index() {
                o.index = i;
                open_skipping(o, &now);
            }
        }
        // Autoplay: near the end of the queue, fetch a radio for the
        // current track and keep the music going.
        if let Some(o) = &mut own
            && o.repeat == Repeat::Off
            && o.index + 2 >= o.queue.len()
            && let Some(cur) = o.queue.get(o.index)
            && o.radio_for.as_deref() != Some(cur.id.as_str())
        {
            o.radio_for = Some(cur.id.clone());
            let (id, tx) = (cur.id.clone(), radio_tx.clone());
            let _ = thread::Builder::new().name("monet-radio".into()).spawn(move || {
                let _ = tx.send((id.clone(), ytm::radio(&id)));
            });
        }
        while let Ok((_, tracks)) = radio_rx.try_recv() {
            if let Some(o) = &mut own {
                let mut fresh: Vec<Track> = tracks.into_iter().filter(|t| !o.queue.iter().any(|q| q.id == t.id)).collect();
                o.order.extend(fresh.iter().map(|t| t.id.clone()));
                let start = o.queue.len();
                o.queue.append(&mut fresh);
                if o.shuffle && o.queue.len() > start {
                    // Mix the new tracks in with the rest still to play.
                    o.shuffle_rest();
                }
            }
        }
        if let Sleep::In(_, until) = sleep
            && std::time::Instant::now() >= until
        {
            sleep = Sleep::Off;
            if let Some(o) = &own {
                let _ = o.player.Pause();
            }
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
                n.own = true;
                n.id = o.queue.get(o.index).map(|t| t.id.clone()).unwrap_or_default();
                n.sleep = sleep;
                n.shuffle = o.shuffle;
                n.repeat = o.repeat;
                n.up_next = o.queue.iter().skip(o.index + 1).take(5).cloned().collect();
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
                n.own = false;
                n.id.clear();
                n.up_next.clear();
                n.position = pos;
                n.duration = dur;
                n.read_at = Some(std::time::Instant::now());
            }
        } else if let Ok(mut n) = now.lock() {
            n.active = false;
            n.playing = false;
        }
        // The interface moves a playing song along by itself; wake it only
        // for something new.
        let key = now.lock().map(|n| (n.title.clone(), n.artist.clone(), n.playing, n.active, n.cover_id, n.shuffle, n.repeat, n.up_next.len(), n.duration as i32, if n.playing { 0 } else { n.position as i32 }, matches!(n.sleep, Sleep::AfterSong), matches!(n.sleep, Sleep::In(..)))).ok();
        if key != last_key {
            last_key = key;
            wake();
        }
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

#[cfg(test)]
mod tests {
    use super::Sleep;

    #[test]
    fn sleep_timer_cycles_back_to_off() {
        let now = std::time::Instant::now();
        let mut s = Sleep::Off;
        let mut minutes = Vec::new();
        for _ in 0..3 {
            s = s.next(now);
            if let Sleep::In(m, until) = s {
                assert_eq!((until - now).as_secs(), m as u64 * 60);
                minutes.push(m);
            }
        }
        assert_eq!(minutes, [15, 30, 60]);
        assert_eq!(s.next(now), Sleep::AfterSong);
        assert_eq!(s.next(now).next(now), Sleep::Off);
    }
}
