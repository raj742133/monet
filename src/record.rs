//! Screen recording, as Android's: a short countdown, then the whole primary
//! screen (with the pointer) and whatever the PC is playing, into an MP4 in
//! Videos\Monet. Windows' own Media Foundation does the encoding.

use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Graphics::Gdi::*,
        Media::{Audio::*, MediaFoundation::*},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::{CURSOR_SHOWING, CURSORINFO, DI_NORMAL, DrawIconEx, GetCursorInfo, GetIconInfo, ICONINFO},
    },
    core::{GUID, HSTRING},
};

const FPS: u32 = 30;
const RATE: u32 = 48_000;
/// Stereo, 16 bits.
const BLOCK: usize = 4;
/// Time to close the panel and get ready.
pub const COUNTDOWN: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Seconds left before the first frame.
    Counting(u64),
    Recording(Duration),
    Saving,
}

struct Session {
    begins: Instant,
    saving: bool,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Option<Result<PathBuf, String>>> = Mutex::new(None);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

pub fn phase() -> Option<Phase> {
    let s = SESSION.lock().ok()?;
    let s = s.as_ref()?;
    let now = Instant::now();
    Some(if s.saving {
        Phase::Saving
    } else if now < s.begins {
        Phase::Counting((s.begins - now).as_secs_f32().ceil() as u64)
    } else {
        Phase::Recording(now - s.begins)
    })
}

/// A finished recording (or why there isn't one), once.
pub fn take_done() -> Option<Result<PathBuf, String>> {
    DONE.lock().ok()?.take()
}

/// Where recordings are kept.
pub fn folder() -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    // SAFETY: the returned string is copied, then freed as documented.
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok()?;
        let dir = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0.cast()));
        dir.map(|d| d.join("Monet"))
    }
}

fn file_name() -> String {
    // SAFETY: a plain clock read.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("Screen {:04}-{:02}-{:02} {:02}.{:02}.{:02}.mp4", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

/// Starts the countdown. Does nothing while a recording is running.
pub fn start(wake: impl Fn() + Send + 'static) {
    let Some(dir) = folder() else {
        if let Ok(mut d) = DONE.lock() {
            *d = Some(Err("No Videos folder".into()));
        }
        return;
    };
    begin(dir.join(file_name()), COUNTDOWN, wake);
}

fn begin(path: PathBuf, delay: Duration, wake: impl Fn() + Send + 'static) {
    let Ok(mut session) = SESSION.lock() else { return };
    if session.is_some() {
        return;
    }
    let begins = Instant::now() + delay;
    *session = Some(Session { begins, saving: false });
    STOP.store(false, Ordering::SeqCst);
    let handle = std::thread::spawn(move || {
        let result = record(&path, begins);
        if let Ok(mut s) = SESSION.lock() {
            *s = None;
        }
        // Ok(false): stopped during the countdown, nothing to report.
        if !matches!(result, Ok(false))
            && let Ok(mut d) = DONE.lock()
        {
            *d = Some(result.map(|_| path));
        }
        wake();
    });
    if let Ok(mut t) = THREAD.lock() {
        *t = Some(handle);
    }
}

/// Asks the recording to end; the file is written in the background.
pub fn stop() {
    STOP.store(true, Ordering::SeqCst);
}

/// Stops and waits for the file, for when Monet is about to exit: an MP4 that
/// was never finished can't be played.
pub fn finish() {
    stop();
    if let Some(t) = THREAD.lock().ok().and_then(|mut t| t.take()) {
        let _ = t.join();
    }
}

/// Ok(true) once a file has been written.
fn record(path: &Path, begins: Instant) -> Result<bool, String> {
    // SAFETY: COM and Media Foundation are set up and torn down on this
    // thread; every object is dropped before they are.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let out = MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| e.message()).and_then(|()| {
            let out = write(path, begins);
            let _ = MFShutdown();
            out
        });
        if com {
            CoUninitialize();
        }
        out
    }
}

/// A frame the screen is copied into, with its pixels readable.
struct Canvas {
    screen: HDC,
    mem: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    w: i32,
    h: i32,
}

impl Canvas {
    fn new(w: i32, h: i32) -> Option<Self> {
        // SAFETY: released in Drop; `bits` lives as long as the bitmap.
        unsafe {
            let screen = GetDC(None);
            let mem = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bmp) = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
                let _ = DeleteDC(mem);
                ReleaseDC(None, screen);
                return None;
            };
            let old = SelectObject(mem, bmp.into());
            Some(Self { screen, mem, bmp, old, bits: bits.cast_const().cast(), w, h })
        }
    }

    /// The screen as it is now, pointer included. None while Windows hides the
    /// desktop (lock screen, permission prompts).
    fn grab(&self) -> Option<&[u8]> {
        // SAFETY: both DCs are ours; the icon bitmaps GetIconInfo makes are
        // deleted; the slice covers exactly the DIB section.
        unsafe {
            BitBlt(self.mem, 0, 0, self.w, self.h, Some(self.screen), 0, 0, SRCCOPY).ok()?;
            let mut cursor = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
            if GetCursorInfo(&mut cursor).is_ok() && cursor.flags == CURSOR_SHOWING {
                let mut icon = ICONINFO::default();
                if GetIconInfo(cursor.hCursor.into(), &mut icon).is_ok() {
                    let at = cursor.ptScreenPos;
                    let _ = DrawIconEx(self.mem, at.x - icon.xHotspot as i32, at.y - icon.yHotspot as i32, cursor.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                    let _ = DeleteObject(icon.hbmMask.into());
                    let _ = DeleteObject(icon.hbmColor.into());
                }
            }
            let _ = GdiFlush();
            Some(std::slice::from_raw_parts(self.bits, (self.w * self.h * 4) as usize))
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: created in `new`.
        unsafe {
            SelectObject(self.mem, self.old);
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
            ReleaseDC(None, self.screen);
        }
    }
}

/// What the speakers are playing.
struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
}

impl Loopback {
    fn open() -> Option<Self> {
        // SAFETY: COM calls with a correctly sized format.
        unsafe {
            let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
            let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
            let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).ok()?;
            let format = WAVEFORMATEX { wFormatTag: 1, nChannels: 2, nSamplesPerSec: RATE, nAvgBytesPerSec: RATE * BLOCK as u32, nBlockAlign: BLOCK as u16, wBitsPerSample: 16, cbSize: 0 };
            // Windows converts whatever the device runs at into this.
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None).ok()?;
            let capture: IAudioCaptureClient = client.GetService().ok()?;
            client.Start().ok()?;
            Some(Self { client, capture })
        }
    }

    /// Everything captured since the last call.
    fn read(&self, out: &mut Vec<u8>) {
        // SAFETY: each buffer is copied before it is released.
        unsafe {
            while self.capture.GetNextPacketSize().is_ok_and(|n| n > 0) {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                if self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).is_err() {
                    break;
                }
                let len = frames as usize * BLOCK;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    out.resize(out.len() + len, 0);
                } else {
                    out.extend_from_slice(std::slice::from_raw_parts(data, len));
                }
                let _ = self.capture.ReleaseBuffer(frames);
            }
        }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        // SAFETY: stops the stream we started.
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

/// A media type from (attribute, value) lists.
unsafe fn media_type(major: GUID, sub: GUID, ints: &[(GUID, u32)], pairs: &[(GUID, u32, u32)]) -> windows::core::Result<IMFMediaType> {
    // SAFETY: setting attributes on a new media type.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &major)?;
        t.SetGUID(&MF_MT_SUBTYPE, &sub)?;
        for (k, v) in ints {
            t.SetUINT32(k, *v)?;
        }
        for (k, a, b) in pairs {
            t.SetUINT64(k, (*a as u64) << 32 | *b as u64)?;
        }
        Ok(t)
    }
}

/// Times are in Media Foundation's 100 ns units.
unsafe fn sample(data: &[u8], at: i64, len: i64) -> windows::core::Result<IMFSample> {
    // SAFETY: the buffer is made with room for `data`.
    unsafe {
        let buf = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut ptr = std::ptr::null_mut();
        buf.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), ptr, data.len());
        buf.Unlock()?;
        buf.SetCurrentLength(data.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buf)?;
        s.SetSampleTime(at)?;
        s.SetSampleDuration(len)?;
        Ok(s)
    }
}

unsafe fn write(path: &Path, begins: Instant) -> Result<bool, String> {
    let (w, h) = crate::shell::screen_size();
    // H.264 wants even sides.
    let (w, h) = (w as i32 & !1, h as i32 & !1);
    let canvas = Canvas::new(w, h).ok_or("Couldn't read the screen")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't make the folder: {e}"))?;
    }
    let audio = Loopback::open();
    // SAFETY: Media Foundation is running; all types outlive their use.
    let out = unsafe { encode(path, &canvas, audio.as_ref(), begins) };
    if !matches!(out, Ok(true)) {
        let _ = std::fs::remove_file(path);
    }
    out
}

unsafe fn encode(path: &Path, canvas: &Canvas, audio: Option<&Loopback>, begins: Instant) -> Result<bool, String> {
    let fail = |e: windows::core::Error| format!("Recording failed: {}", e.message());
    let (w, h) = (canvas.w as u32, canvas.h as u32);
    // About 8 Mbit/s at 1080p, in proportion for other screens.
    let bitrate = (w as u64 * h as u64 * 4).clamp(2_000_000, 24_000_000) as u32;
    let progressive = MFVideoInterlace_Progressive.0 as u32;
    // SAFETY: the caller has started Media Foundation.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 1).map_err(fail)?;
        let attrs = attrs.ok_or("Recording failed")?;
        attrs.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(fail)?;
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &attrs).map_err(fail)?;

        let shape = [(MF_MT_FRAME_SIZE, w, h), (MF_MT_FRAME_RATE, FPS, 1), (MF_MT_PIXEL_ASPECT_RATIO, 1, 1)];
        let video_out = media_type(MFMediaType_Video, MFVideoFormat_H264, &[(MF_MT_AVG_BITRATE, bitrate), (MF_MT_INTERLACE_MODE, progressive)], &shape).map_err(fail)?;
        let video = writer.AddStream(&video_out).map_err(fail)?;
        // A positive stride: the first row in memory is the top one.
        let video_in = media_type(MFMediaType_Video, MFVideoFormat_RGB32, &[(MF_MT_INTERLACE_MODE, progressive), (MF_MT_DEFAULT_STRIDE, w * 4)], &shape).map_err(fail)?;
        writer.SetInputMediaType(video, &video_in, None).map_err(fail)?;

        // Sound is a bonus: record without it rather than not at all.
        let audio = audio.and_then(|a| {
            let common = [(MF_MT_AUDIO_BITS_PER_SAMPLE, 16), (MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE), (MF_MT_AUDIO_NUM_CHANNELS, 2)];
            let out = media_type(MFMediaType_Audio, MFAudioFormat_AAC, &[common.as_slice(), &[(MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 20_000)]].concat(), &[]).ok()?;
            let input = media_type(MFMediaType_Audio, MFAudioFormat_PCM, &[common.as_slice(), &[(MF_MT_AUDIO_BLOCK_ALIGNMENT, BLOCK as u32), (MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * BLOCK as u32)]].concat(), &[]).ok()?;
            let stream = writer.AddStream(&out).ok()?;
            writer.SetInputMediaType(stream, &input, None).ok()?;
            Some((a, stream))
        });
        writer.BeginWriting().map_err(fail)?;

        // Everything is ready: the countdown is what's left of it.
        while Instant::now() < begins && !STOP.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
        }
        if STOP.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let mut pcm = Vec::new();
        if let Some((a, _)) = audio {
            // Sound from before the first frame isn't part of the clip.
            a.read(&mut pcm);
        }

        let start = Instant::now();
        let step = Duration::from_secs(1) / FPS;
        let mut next = start;
        let mut last = -1i64;
        let mut frames = 0u32;
        // Sound samples written so far.
        let mut heard = 0u64;
        loop {
            let stopping = STOP.load(Ordering::SeqCst);
            let at = (start.elapsed().as_nanos() / 100) as i64;
            if at > last
                && let Some(px) = canvas.grab()
            {
                let s = sample(px, at, step.as_nanos() as i64 / 100).map_err(fail)?;
                writer.WriteSample(video, &s).map_err(fail)?;
                last = at;
                frames += 1;
            }
            if let Some((a, stream)) = audio {
                pcm.clear();
                a.read(&mut pcm);
                // Windows sends nothing while nothing plays; fill the gap so
                // sound stays in step with the picture.
                let have = heard + (pcm.len() / BLOCK) as u64;
                let due = (start.elapsed().as_secs_f64() * RATE as f64) as u64;
                let slack = if stopping { 0 } else { RATE as u64 / 8 };
                let gap = due.saturating_sub(have + slack);
                if gap > 0 {
                    pcm.resize(pcm.len() + gap as usize * BLOCK, 0);
                }
                let n = (pcm.len() / BLOCK) as u64;
                if n > 0 {
                    let time = |frames: u64| (frames * 10_000_000 / RATE as u64) as i64;
                    let s = sample(&pcm, time(heard), time(heard + n) - time(heard)).map_err(fail)?;
                    writer.WriteSample(stream, &s).map_err(fail)?;
                    heard += n;
                }
            }
            if stopping {
                break;
            }
            next += step;
            match next.checked_duration_since(Instant::now()) {
                Some(wait) => std::thread::sleep(wait),
                // Behind: skip the missed frames rather than rushing them.
                None => next = Instant::now(),
            }
        }
        if let Ok(mut s) = SESSION.lock()
            && let Some(s) = s.as_mut()
        {
            s.saving = true;
        }
        if frames == 0 {
            return Err("The screen couldn't be captured".into());
        }
        writer.Finalize().map_err(fail)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// There is one recorder; the tests take turns.
    static ONE: Mutex<()> = Mutex::new(());

    #[test]
    #[ignore = "records the real screen"]
    fn records_a_short_clip() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::var_os("MONET_TEST_CLIP").map_or_else(|| std::env::temp_dir().join("monet-test-clip.mp4"), PathBuf::from);
        // As the app is: the screen at its real size.
        // SAFETY: a process-wide setting, before anything is drawn.
        unsafe {
            use windows::Win32::UI::HiDpi::*;
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        begin(path.clone(), Duration::from_secs(1), || {});
        std::thread::sleep(Duration::from_millis(3000));
        assert!(matches!(phase(), Some(Phase::Recording(_))));
        finish();
        assert_eq!(take_done(), Some(Ok(path.clone())));
        assert!(phase().is_none());
        let size = std::fs::metadata(&path).unwrap().len();
        println!("{} bytes", size);
        assert!(size > 10_000);
        // SAFETY: reading our own file back.
        unsafe { read_back(&path) };
        if std::env::var_os("MONET_TEST_CLIP").is_none() {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Decodes the clip: it has sound, and its picture is the screen, the
    /// right way up.
    unsafe fn read_back(path: &Path) {
        // SAFETY: COM and Media Foundation for this thread; buffers are only
        // read while locked.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).unwrap();
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1).unwrap();
            let attrs = attrs.unwrap();
            attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).unwrap();
            let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), &attrs).unwrap();
            let video = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
            println!("sound track: {}", reader.GetNativeMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, 0).is_ok());
            let rgb = media_type(MFMediaType_Video, MFVideoFormat_RGB32, &[], &[]).unwrap();
            reader.SetCurrentMediaType(video, None, &rgb).unwrap();
            let now = reader.GetCurrentMediaType(video).unwrap();
            let size = now.GetUINT64(&MF_MT_FRAME_SIZE).unwrap();
            let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
            let stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(w as i32 * 4, |s| s as i32);
            let mut frame = None;
            while frame.is_none() {
                let mut flags = 0;
                reader.ReadSample(video, 0, None, Some(&mut flags), None, Some(&mut frame)).unwrap();
                assert_eq!(flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32, 0, "no picture in the clip");
            }
            let buf = frame.unwrap().ConvertToContiguousBuffer().unwrap();
            let (mut ptr, mut len) = (std::ptr::null_mut(), 0u32);
            buf.Lock(&mut ptr, None, Some(&mut len)).unwrap();
            let data = std::slice::from_raw_parts(ptr, len as usize).to_vec();
            buf.Unlock().unwrap();

            let canvas = Canvas::new(w as i32, h as i32).unwrap();
            let screen = canvas.grab().unwrap();
            let row = stride.unsigned_abs() as usize;
            // Mean difference per byte, sampling the picture, with the decoded
            // rows taken as they come or in reverse.
            let off = |flip: bool| {
                let (mut sum, mut n) = (0u64, 0u64);
                for y in (0..h).step_by(7) {
                    let at = if (stride < 0) != flip { h - 1 - y } else { y };
                    for x in (0..w).step_by(7) {
                        for c in 0..3 {
                            sum += data[at * row + x * 4 + c].abs_diff(screen[(y * w + x) * 4 + c]) as u64;
                            n += 1;
                        }
                    }
                }
                sum as f64 / n as f64
            };
            println!("{w}x{h}, difference upright {:.1}, flipped {:.1}", off(false), off(true));
            assert!(off(false) < off(true));
            let (mut count, mut last) = (1, 0);
            loop {
                let (mut flags, mut at, mut s) = (0, 0, None);
                reader.ReadSample(video, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s)).unwrap();
                if s.is_some() {
                    last = at;
                }
                count += s.is_some() as u32;
                if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                    break;
                }
            }
            let fps = (count - 1) as f64 / (last as f64 / 1e7);
            println!("{count} frames, {fps:.1} fps");
            // What GDI manages; well under this would stutter.
            assert!(fps > 20.0, "only {fps:.1} fps");
            let _ = MFShutdown();
        }
    }

    #[test]
    fn stopping_in_the_countdown_records_nothing() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let path = std::env::temp_dir().join("monet-never.mp4");
        begin(path.clone(), Duration::from_secs(30), || {});
        assert!(matches!(phase(), Some(Phase::Counting(29..=30))));
        finish();
        assert!(phase().is_none() && take_done().is_none() && !path.exists());
    }
}
