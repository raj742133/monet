//! The three surfaces: the dock (this is the main window), the dynamic island
//! and the notification panel (each its own always-on-top window).

use std::{
    sync::atomic::{AtomicBool, Ordering},
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, ViewportBuilder, ViewportCommand, ViewportId};

use crate::{
    apps::{self, Entry},
    media::{Cmd, Media},
    notifications::Notifications,
    shell,
    theme::{self, Palette},
};

pub const DOCK_H: f32 = 118.0;
/// Transparent, click-through room above the bar for its menus.
const MENU_ROOM: f32 = 300.0;
/// The island's fixed window: room for the largest expanded page.
const ISLAND_W: f32 = 560.0;
const ISLAND_H: f32 = 470.0;
pub const DOCK_MAX_W: f32 = 1100.0;
const ICON: f32 = 46.0;
const SLOT: f32 = 58.0;
const MAGNIFY: f32 = 0.55;
const STATUS_W: f32 = 204.0;
/// Room between the apps and the Downloads stack for the divider.
const DIVIDER_W: f32 = 17.0;
/// Width the bar may gain while icons magnify; the window reserves it.
const MAG_ROOM: f32 = 48.0;

type PaletteSlot = Arc<Mutex<Option<material_colors::color::Argb>>>;

/// The user's look: theme colour source, scheme style, light/dark and icon style.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub source: String,
    pub style: String,
    pub mode: String,
    pub icons: String,
}

impl Look {
    fn load() -> Self {
        let c = apps::load_config();
        Self { source: c.theme_source, style: c.theme_style, mode: c.theme_mode, icons: c.icon_style }
    }
    fn save(&self) {
        let mut c = apps::load_config();
        (c.theme_source, c.theme_style, c.theme_mode, c.icon_style) = (self.source.clone(), self.style.clone(), self.mode.clone(), self.icons.clone());
        apps::save_config(&c);
    }
}

pub struct App {
    pins: Vec<PathBuf>,
    entries: Vec<Entry>,
    last_refresh: Instant,
    icons: HashMap<PathBuf, Option<TextureHandle>>,
    palettes: (Palette, Palette),
    pending_palette: PaletteSlot,
    look: Look,
    wall_seed: Option<material_colors::color::Argb>,
    dark: bool,
    media: Media,
    library: crate::library::Library,
    claude: std::sync::Arc<std::sync::Mutex<crate::claude::Usage>>,
    claude_act: std::sync::Arc<std::sync::Mutex<crate::claude::Activity>>,
    /// Claude finished a run: session, seconds, when.
    claude_note: Option<(String, u64, Instant)>,
    claude_seen: u64,
    notes: Notifications,
    system: crate::system::System,
    live: crate::live::Live,
    panel_open: bool,
    panel_focused: bool,
    launcher: Launcher,
    panel_opened_at: Instant,
    island: Island,
    covers: (u64, Option<TextureHandle>),
    hide_taskbar: bool,
    last_raise: Instant,
    autoplay: Option<String>,
    config_autohide: String,
    /// One dock per monitor, in the order of `screens`.
    docks: Vec<Dock>,
    screens: Vec<shell::Screen>,
    /// The dock the previews or the Downloads stack belong to, its monitor and
    /// that monitor's pixels per point.
    popup_home: (usize, shell::Screen, f32),
    /// Live window previews over the dock: the app's exe and the icon's x (points).
    preview: Option<(PathBuf, f32)>,
    /// When the pointer was last over the icon or the previews.
    preview_seen: Instant,
    thumbs: crate::preview::Thumbs,
    /// Alt+Tab.
    switcher: crate::switcher::Switcher,
    /// Newest files in Downloads, for the dock's stack.
    downloads: Vec<crate::downloads::File>,
    downloads_read: Instant,
    /// The stack's grid: open, when, and whether it has had focus.
    stack_open: Option<(Instant, bool)>,
    /// The stack icon's x on screen (points).
    stack_x: f32,
    dl_watch: crate::downloads::Watch,
    /// Notifications dismissed here, hidden before Windows confirms.
    gone_notes: std::collections::HashSet<u32>,
    dl_polled: Instant,
    /// A download in progress, for the island.
    dl_now: Option<crate::downloads::Progress>,
    /// A download that just finished: name, file, when.
    dl_done: Option<(String, PathBuf, Instant)>,
    /// Keep-awake tile.
    awake: bool,
    /// Screen overlay to open once the shade has slid away.
    grab_pending: Option<(Grab, Instant)>,
    grab: Option<Overlay>,
    ocr_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    net: crate::net::Net,
    sheet: crate::sheets::Ui,
    /// Which page of the shade shows, to animate changes between them.
    shade_page: u8,
    /// Height the shade's content wants; the card fits it up to the screen.
    shade_h: f32,
    qs_expanded: bool,
    mix_apps: Vec<crate::mixer::App>,
    mix_read: Instant,
    panel_closed_at: Instant,
    corner_since: Option<Instant>,
    seen_notes: Option<std::collections::HashSet<u32>>,
    headsup: Option<(crate::notifications::Item, Instant)>,
    hud: Option<(u8, f32, Instant)>,
    /// The volume just asked for (level, muted), until Windows reports it back.
    vol_target: Option<(f32, bool, Instant)>,
    last_sys: Option<(f32, bool, Option<f32>, bool)>,
    started: Instant,
    usage: HashMap<String, u32>,
    clips: crate::clipboard::History,
    power_open: bool,
    settings_open: bool,
    /// Monet's settings window: the open page.
    settings_win: Option<u8>,
    /// Tries left to bring that window to the front (it was just asked for).
    settings_front: u8,
    board: crate::widgets::Board,
    tour: Option<crate::welcome::Tour>,
    island_autohide: bool,
    check_updates: bool,
    alt_tab: bool,
    update_skipped: String,
    island_x: f32,
    claude_activity: bool,
    island_theme: String,
    clock_style: String,
    clock_seconds: bool,
    clock_24h: bool,
    power_armed: Option<shell::Power>,
    tint: (u64, Option<Palette>),
    icon_loader: Option<crate::icons::Icons>,
}

#[derive(Default)]
struct Launcher {
    open: bool,
    opened_at: Option<Instant>,
    was_focused: bool,
    query: String,
    selected: usize,
    items: Vec<crate::launcher::AppItem>,
    scanned: bool,
    recent: Vec<(String, PathBuf, std::time::SystemTime)>,
    mode: crate::launcher::Mode,
    /// The window in front when the launcher opened (for snapping).
    prev_fg: Option<isize>,
    /// Read when the launcher opens, not every frame.
    snippets: Vec<(String, String)>,
    clips: Vec<(String, String)>,
    clips_at: Option<Instant>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Alert {
    TimerDone,
    CapsOn,
    CapsOff,
    Copied,
    Colour([u8; 3]),
    TextCopied(u16),
    NoText,
    Awake(bool),
    RecordFailed,
}

fn record_red(light: bool) -> Color32 {
    if light { Color32::from_rgb(0xD9, 0x30, 0x25) } else { Color32::from_rgb(0xFF, 0x45, 0x3A) }
}

/// What the screen overlay does: pick a colour or read text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grab {
    Pick,
    Text,
}

struct Overlay {
    kind: Grab,
    shot: crate::capture::Shot,
    tex: Option<TextureHandle>,
    opened: Instant,
}

struct Island {
    tab: crate::island::Tab,
    cal_offset: i32,
    timer: Option<crate::island::Timer>,
    /// The reminder that has come due, and since when it has been asking.
    ringing: Option<(crate::reminders::Reminder, Instant)>,
    /// The new release being announced, and since when.
    offer: Option<(String, Instant)>,
    tray: Vec<PathBuf>,
    alert: Option<(Alert, Instant)>,
    last_caps: bool,
    caps_seen: bool,
    wheel_at: Instant,
    expanded: bool,
    /// The search field has focus (read inside the island viewport).
    typing: bool,
    left_at: Option<Instant>,
    query: String,
    sent_query: String,
    results_open: bool,
    /// The Library view replaces "Up next" (0 liked, 1 playlists, 2 recent).
    lib_open: bool,
    lyrics_open: bool,
    lib_tab: u8,
    /// The pointer touched the top edge: the island takes clicks until the
    /// pointer leaves it. Otherwise clicks fall through to what is below
    /// (browser tabs).
    armed: bool,
    passthrough: bool,
    top_since: Option<Instant>,
    /// When the pointer started resting on the pill.
    over_since: Option<Instant>,
    /// Dragging the island: pointer x and the island's offset when it began.
    drag: Option<(f32, f32)>,
    /// The song last seen, and when it changed (the pill opens to show it).
    track: (String, Instant),
    /// The pointer resting on the pill itself, and whether it is opened up.
    peek_since: Option<Instant>,
    peek: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, hide_taskbar: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        let wake = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let look = Look::load();
        let wall_seed = theme::wallpaper_seed();
        let base = theme::palettes_styled(theme::seed_for(&look.source, wall_seed), &look.style);
        crate::iconstyle::set(&look.icons);
        let pending: PaletteSlot = Arc::new(Mutex::new(None));
        watch_wallpaper(pending.clone(), ctx.clone());
        crate::hook::start(ctx.clone());
        shell::start_pulse(wake.clone());
        crate::agenda::start(wake.clone());
        let dark = theme::is_dark_mode();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, if dark { &base.1 } else { &base.0 }, dark);
        Self {
            pins: {
                let mut c = apps::load_config();
                if apps::heal_pins(&mut c.pins) {
                    apps::save_config(&c);
                }
                c.pins
            },
            entries: Vec::new(),
            last_refresh: Instant::now() - Duration::from_secs(10),
            icons: HashMap::new(),
            palettes: base,
            pending_palette: pending,
            look,
            wall_seed,
            dark,
            media: Media::start(wake.clone()),
            library: crate::library::Library::start(wake.clone()),
            claude: crate::claude::start(wake.clone()),
            claude_act: crate::claude::start_activity(wake.clone()),
            claude_note: None,
            claude_seen: 0,
            system: crate::system::System::start(wake.clone()),
            net: crate::net::Net::start(wake.clone()),
            live: crate::live::Live::start(wake.clone()),
            notes: Notifications::start(wake),
            panel_open: std::env::var_os("MONET_PANEL").is_some(),
            panel_focused: false,
            launcher: Launcher::default(),
            panel_opened_at: Instant::now(),
            island: Island {
                tab: match std::env::var("MONET_TAB").as_deref() {
                    Ok("calendar") => crate::island::Tab::Calendar,
                    Ok("weather") => crate::island::Tab::Weather,
                    Ok("timer") => crate::island::Tab::Timer,
                    Ok("system") => crate::island::Tab::System,
                    Ok("tray") => crate::island::Tab::Tray,
                    _ => crate::island::Tab::Media,
                },
                cal_offset: 0,
                timer: None,
                ringing: None,
                offer: None,
                tray: load_tray(),
                alert: None,
                last_caps: false,
                caps_seen: false,
                wheel_at: Instant::now(),
                expanded: std::env::var_os("MONET_ISLAND").is_some(), typing: false, left_at: None, query: String::new(), sent_query: String::new(), results_open: false, lib_open: false, lyrics_open: false, lib_tab: 0, armed: false, passthrough: false, top_since: None, over_since: None, drag: None, track: (String::new(), Instant::now()), peek_since: None, peek: false },
            covers: (0, None),
            hide_taskbar,
            last_raise: Instant::now() - Duration::from_secs(10),
            autoplay: None,
            config_autohide: apps::load_config().autohide,
            preview: None,
            preview_seen: Instant::now(),
            thumbs: crate::preview::Thumbs::default(),
            switcher: Default::default(),
            downloads: crate::downloads::recent(12),
            downloads_read: Instant::now(),
            stack_open: None,
            stack_x: 0.0,
            docks: shell::screens().iter().map(|_| Dock { visible: true, ..Default::default() }).collect(),
            popup_home: (0, shell::screens()[0], 1.0),
            screens: shell::screens(),
            dl_watch: crate::downloads::Watch::default(),
            gone_notes: Default::default(),
            awake: false,
            grab_pending: None,
            grab: None,
            ocr_rx: None,
            sheet: Default::default(),
            shade_page: 0,
            shade_h: 0.0,
            qs_expanded: apps::load_config().qs_expanded,
            mix_apps: Vec::new(),
            mix_read: Instant::now(),
            dl_polled: Instant::now(),
            dl_now: None,
            dl_done: None,
            panel_closed_at: Instant::now() - Duration::from_secs(10),
            corner_since: None,
            seen_notes: None,
            headsup: None,
            hud: None,
            vol_target: None,
            last_sys: None,
            started: Instant::now(),
            usage: load_usage(),
            clips: crate::clipboard::History::start(),
            power_open: std::env::var_os("MONET_POWER").is_some(),
            settings_open: std::env::var_os("MONET_SETTINGS").is_some(),
            settings_win: std::env::var("MONET_SETTINGS_WIN").ok().map(|v| v.parse().unwrap_or(0)),
            settings_front: 20,
            island_autohide: apps::load_config().island_autohide,
            check_updates: apps::load_config().check_updates,
            alt_tab: apps::load_config().alt_tab,
            update_skipped: apps::load_config().update_skipped,
            island_x: apps::load_config().island_x,
            claude_activity: apps::load_config().claude_activity,
            island_theme: apps::load_config().island_theme,
            clock_style: apps::load_config().clock_style,
            clock_seconds: apps::load_config().clock_seconds,
            clock_24h: {
                let on = apps::load_config().clock_24h;
                TWELVE_HOUR.store(!on, Ordering::Relaxed);
                on
            },
            board: { let c = apps::load_config(); crate::widgets::Board::new(c.widgets, c.widget_pos) },
            tour: (!apps::load_config().welcomed || std::env::var_os("MONET_TOUR").is_some()).then(|| crate::welcome::Tour { page: std::env::var("MONET_TOUR").ok().and_then(|v| v.parse().ok()).unwrap_or(0) }),
            power_armed: None,
            tint: (u64::MAX, None),
            icon_loader: Some(crate::icons::Icons::start(ctx.clone())),
        }
    }

    fn pal(&self) -> Palette {
        if self.dark { self.palettes.1 } else { self.palettes.0 }
    }

    fn icon(&mut self, ctx: &egui::Context, exe: &PathBuf) -> Option<TextureHandle> {
        self.icons
            .entry(exe.clone())
            .or_insert_with(|| if exe.to_string_lossy().starts_with("shell:") { apps::shell_icon(exe) } else { apps::icon(exe) }.map(|img| crate::iconstyle::load(ctx, &exe.to_string_lossy(), img)))
            .clone()
    }
}

/// Re-reads the wallpaper's colours whenever the wallpaper file changes.
fn watch_wallpaper(slot: PaletteSlot, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut last: Option<String> = None;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let stamp = wallpaper_stamp();
            if stamp != last {
                last = stamp;
                if let Some(seed) = theme::wallpaper_seed()
                    && let Ok(mut s) = slot.lock()
                {
                    *s = Some(seed);
                }
                ctx.request_repaint();
            }
        }
    });
}

fn wallpaper_stamp() -> Option<String> {
    let dir = std::env::var_os("APPDATA")?;
    let file = std::path::Path::new(&dir).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
    Some(format!("{modified:?}"))
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        crate::record::finish();
        crate::hook::stop();
        crate::system::reset_display();
        if self.hide_taskbar {
            shell::restore_taskbar();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // Every frame: the window library rewrites the style whenever clicks
        // start or stop falling through, and a dock that can take focus gets
        // it when an app closes, then stays on top of the next one.
        shell::make_noactivate("Monet");
        shell::clean_window("Monet");
        self.dock(ui, 0);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Test hook: MONET_FRAMES logs, once a second, how often the shell
        // redraws and what asked for it.
        if std::env::var_os("MONET_FRAMES").is_some() {
            thread_local!(static SEEN: std::cell::RefCell<(HashMap<String, u32>, u32, Option<Instant>)> = std::cell::RefCell::default());
            let causes = ctx.repaint_causes();
            SEEN.with_borrow_mut(|(m, n, at)| {
                *n += 1;
                for c in causes {
                    *m.entry(c.to_string()).or_default() += 1;
                }
                if at.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(1) {
                    debug_log(&format!("frames={n} {m:?}"));
                    (*n, *at) = (0, Some(Instant::now()));
                    m.clear();
                }
            });
        }
        if let Some(seed) = self.pending_palette.lock().ok().and_then(|mut s| s.take()) {
            self.wall_seed = Some(seed);
            self.restyle();
        }
        let dark = match self.look.mode.as_str() {
            "dark" => true,
            "light" => false,
            _ => theme::is_dark_mode(),
        };
        self.dark = dark;
        theme::apply(ctx, &self.pal(), dark);
        match crate::record::take_done() {
            // A finished recording is offered the way a finished download is.
            Some(Ok(path)) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.dl_done = Some((name, path, Instant::now()));
                shell::chime();
            }
            Some(Err(e)) => {
                debug_log(&format!("screen recording: {e}"));
                self.island.alert = Some((Alert::RecordFailed, Instant::now()));
            }
            None => {}
        }
        if self.dl_polled.elapsed() > Duration::from_millis(900) {
            let (now, done) = self.dl_watch.tick();
            self.dl_now = now;
            if let Some((name, path)) = done.into_iter().last() {
                self.dl_done = Some((name, path, Instant::now()));
                self.downloads = crate::downloads::recent(12);
                shell::chime();
            }
            self.dl_polled = Instant::now();
        }
        if self.downloads_read.elapsed() > Duration::from_secs(3) {
            self.downloads = crate::downloads::recent(12);
            self.downloads_read = Instant::now();
        }
        if self.last_refresh.elapsed() > Duration::from_millis(800) {
            self.entries = apps::entries(&self.pins);
            self.last_refresh = Instant::now();
        }
        // The pulse thread wakes us for the pointer and window changes; while
        // something is open the pointer is followed everywhere.
        let open = self.panel_open || self.launcher.open || self.island.expanded || self.preview.is_some() || self.stack_open.is_some() || self.hud.is_some() || self.corner_since.is_some() || self.switcher.is_open();
        ctx.request_repaint_after(Duration::from_millis(if open { 60 } else { 500 }));

        if shell::knocked() {
            self.settings_win = Some(self.settings_win.unwrap_or(0));
            self.settings_front = 20;
        }
        if self.last_raise.elapsed() > Duration::from_secs(1) {
            shell::raise_all();
            shell::settle_widgets();
            if self.hide_taskbar {
                shell::keep_taskbar_hidden();
            }
            self.last_raise = Instant::now();
        }
        // Test hook: MONET_AUTOPLAY="query" searches YouTube Music and plays the first hit.
        if let Ok(q) = std::env::var("MONET_AUTOPLAY") {
            match self.autoplay.as_deref() {
                None => {
                    self.media.send(Cmd::Search(q));
                    self.autoplay = Some("searching".into());
                }
                Some("searching") => {
                    let res = self.media.search.lock().map(|s| s.results.clone()).unwrap_or_default();
                    if !res.is_empty() {
                        self.media.send(Cmd::Play(res, 0));
                        self.autoplay = Some("playing".into());
                    }
                }
                _ => {}
            }
        }
        if !self.launcher.scanned {
            // Scan the Start menu once and warm the icon cache in the background.
            self.launcher.items = crate::launcher::scan();
            self.launcher.scanned = true;
            if let Some(l) = self.icon_loader.as_mut() {
                for it in &self.launcher.items {
                    l.prefetch(&it.path);
                }
            }
        }
        let keys = crate::hook::take();
        if keys != 0 {
            debug_log(&format!("keys={keys} launcher_open={} panel_open={}", self.launcher.open, self.panel_open));
        }
        if keys & crate::hook::LAUNCHER != 0 {
            self.toggle_launcher();
        }
        if keys & crate::hook::PANEL != 0 {
            self.panel_closed_at = Instant::now() - Duration::from_secs(10);
            self.toggle_panel();
        }
        // Hot corner: the pointer resting in the top-right corner pulls the shade down.
        let (sw, _) = screen(ctx);
        let ppp = ctx.pixels_per_point().max(0.5);
        let (cx, cy) = shell::cursor();
        // Only the primary monitor's corner: others lie beyond it.
        if cx / ppp >= sw - 3.0 && cx / ppp <= sw && cy >= 0.0 && cy / ppp <= 3.0 {
            let since = *self.corner_since.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(150) && !self.panel_open {
                self.panel_closed_at = Instant::now() - Duration::from_secs(10);
                self.toggle_panel();
                // Fire once per visit: the pointer must leave the corner
                // before it can open the shade again.
                self.corner_since = Some(Instant::now() + Duration::from_secs(86_400));
            }
        } else {
            self.corner_since = None;
        }
        self.watch_notifications();
        self.alt_tabbing(ctx);
        self.volume_keys();
        self.watch_system();
        self.island(ctx);
        self.side_docks(ctx);
        self.previews(ctx);
        self.stack(ctx);
        self.grab_screen(ctx);
        let up = self.launcher.open && on_screen(ctx, "monet-launcher");
        // In on the expressive spring, out on a short fade.
        let enter = Id::new("launcher-enter");
        let shown = if self.launcher.open { crate::motion::spring(ctx, enter, if up { 1.0 } else { 0.0 }, crate::motion::DEFAULT) } else { crate::motion::spring(ctx, enter, 0.0, crate::motion::EFFECTS) };
        if self.launcher.open || shown > 0.02 {
            self.launcher(ctx, shown);
        }
        if let Some(l) = self.icon_loader.as_mut() {
            l.collect();
        }
        if self.settings_win.is_some() {
            self.settings_window(ctx);
        }
        if self.tour.is_some() {
            self.welcome(ctx);
        }
        self.widgets(ctx);
        let shade = ctx.animate_value_with_time(Id::new("shade_t"), if self.panel_open && on_screen(ctx, "monet-panel") { 1.0 } else { 0.0 }, 0.26);
        if self.panel_open || shade > 0.01 {
            self.panel(ctx, shade);
        }
    }
}

fn usage_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("usage.json"))
}

/// How often each launcher entry was opened (for the Frequent row).
fn load_usage() -> HashMap<String, u32> {
    usage_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_usage(u: &HashMap<String, u32>) {
    if let Some(p) = usage_path()
        && let Ok(t) = serde_json::to_string(u)
    {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, t);
    }
}

fn tray_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("Monet").join("tray.json"))
}

fn load_tray() -> Vec<PathBuf> {
    tray_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_tray(t: &[PathBuf]) {
    if let Some(p) = tray_path()
        && let Ok(s) = serde_json::to_string(t)
    {
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(p, s);
    }
}

pub(crate) fn debug_log(line: &str) {
    if std::env::var_os("MONET_DEBUG").is_some() || std::env::var_os("MONET_FRAMES").is_some() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-ui.log")) {
            let _ = writeln!(f, "{:?} {line}", std::time::SystemTime::now());
        }
    }
}

/// Moves and resizes a viewport only when its geometry changes: every such
/// command makes the window send events back, which would repaint forever.
/// New transient windows start hidden and are shown once their first frames
/// are painted: a transparent window shown earlier flashes white for a
/// moment before the first frame lands.
pub fn show_when_ready(ctx: &egui::Context) {
    let n = ctx.cumulative_pass_nr();
    let root = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    // Worked out before the closure: asking the context for anything while its
    // data is borrowed locks the shell up for good.
    let id = Id::new(("shown", ctx.viewport_id()));
    ctx.data_mut(|d| d.insert_temp(id, (root, n > 3)));
    if n < 3 {
        ctx.request_repaint();
    } else if n == 3 {
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        // One more pass, so whatever waits for the window starts moving.
        ctx.request_repaint();
    }
}

/// Whether a transient window is on screen yet. Entrances wait for this:
/// making the window takes longer than the animation, which would be over
/// before anyone saw it.
pub(crate) fn on_screen(ctx: &egui::Context, window: &str) -> bool {
    let root = ctx.cumulative_pass_nr_for(ViewportId::ROOT);
    ctx.data(|d| d.get_temp::<(u64, bool)>(Id::new(("shown", ViewportId::from_hash_of(window))))).is_some_and(|(at, shown)| shown && at + 2 >= root)
}

pub fn place(ctx: &egui::Context, key: &str, pos: Pos2, size: Option<Vec2>) {
    let id = Id::new(("place", key));
    let scale = (ctx.pixels_per_point() * 100.0) as i32;
    let new = (pos.x.round() as i32, pos.y.round() as i32, size.map(|s| (s.x.round() as i32, s.y.round() as i32)), scale);
    if ctx.data(|d| d.get_temp::<(i32, i32, Option<(i32, i32)>, i32)>(id)) != Some(new) {
        ctx.data_mut(|d| d.insert_temp(id, new));
        if let Some(s) = size {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(s));
        }
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos));
    }
}

/// The show-and-hide state of one monitor's dock.
#[derive(Default)]
struct Dock {
    visible: bool,
    hover: bool,
    linger: Option<Instant>,
    /// Whether the app in front reaches under the dock.
    covered: bool,
    clear_since: Option<Instant>,
    /// Whether clicks currently fall through its window.
    passthrough: bool,
    /// The icon the pointer rests on, and since when.
    rest: Option<(PathBuf, Instant)>,
}

/// Screen size in egui points (the shell reports physical pixels).
fn screen(ctx: &egui::Context) -> (f32, f32) {
    let (w, h) = shell::screen_size();
    let ppp = ctx.pixels_per_point().max(0.5);
    (w / ppp, h / ppp)
}

fn pill(ui: &egui::Ui, rect: Rect, fill: Color32, radius: f32) {
    ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), fill);
}

impl App {
    /// A dock for every other monitor, each in its own window.
    fn side_docks(&mut self, ctx: &egui::Context) {
        let screens = shell::screens();
        if screens != self.screens {
            self.docks = screens.iter().map(|_| Dock { visible: true, ..Default::default() }).collect();
            self.screens = screens;
            self.preview = None;
            self.stack_open = None;
            self.popup_home = (0, self.screens[0], ctx.pixels_per_point());
        }
        let ppp = ctx.pixels_per_point().max(0.5);
        for k in 1..self.screens.len() {
            let at = self.screens[k];
            let builder = ViewportBuilder::default()
                .with_title(format!("Monet dock {k}"))
                .with_visible(false)
                .with_decorations(false)
                .with_transparent(std::env::var_os("MONET_OPAQUE").is_none())
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_inner_size([DOCK_MAX_W, DOCK_H])
                .with_position([at.left / ppp, (at.top + at.height) / ppp - DOCK_H - 4.0]);
            ctx.show_viewport_immediate(ViewportId::from_hash_of(("monet-dock", k)), builder, |vui, _| {
                let title = format!("Monet dock {k}");
                shell::make_noactivate(&title);
                shell::clean_window(&title);
                show_when_ready(vui.ctx());
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| self.dock(ui, k));
            });
        }
    }

    fn dock(&mut self, root: &mut egui::Ui, k: usize) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        let p = self.pal();
        let n = self.entries.len();
        // Slots: app drawer, the apps and the Downloads stack, then the status
        // pill (clock, radios, battery, notifications) that stands in for the
        // hidden taskbar's tray.
        let icons = n + 2;
        let Some(&at) = self.screens.get(k) else { return };
        let mut d = std::mem::take(&mut self.docks[k]);
        // The dock's windows share one egui memory: what animates or takes
        // clicks is named after the window.
        let vp = ctx.viewport_id();
        let mine = self.popup_home.0 == k;
        let ppp = ctx.pixels_per_point().max(0.5);
        // Everything below is measured from this monitor's top-left corner.
        let (sw, sh) = (at.width / ppp, at.height / ppp);
        let origin = Vec2::new(at.left / ppp, at.top / ppp);
        // Everything in the bar that is not an icon slot.
        let fixed = 10.0 + DIVIDER_W + 8.0 + STATUS_W + 8.0;
        // Many apps: shrink every slot so the row still fits the screen.
        let room = DOCK_MAX_W.min(sw - 16.0) - 12.0 - MAG_ROOM - fixed;
        let fit = (room / (SLOT * icons as f32)).min(1.0);
        let slot_w = SLOT * fit;
        let base = fixed + slot_w * icons as f32;
        let width = base + MAG_ROOM + 12.0;
        let bar_h = ICON + 22.0;

        // Where the bar sits on screen when shown (points).
        let reach = if d.hover { MAG_ROOM / 2.0 } else { 0.0 };
        let left = (sw - base) / 2.0 - reach;
        let right = (sw + base) / 2.0 + reach;
        let bottom = sh - 4.0 - 6.0;
        let top = bottom - bar_h;
        let (cx, cy) = shell::cursor();
        let (cx, cy) = ((cx - at.left) / ppp, (cy - at.top) / ppp);
        let shown = ctx.animate_value_with_time(Id::new(("dock_shown", vp)), if d.visible { 1.0 } else { 0.0 }, 0.22);
        let hovering = d.hover;
        let band = if hovering { ICON * MAGNIFY + 30.0 } else { 0.0 };
        let over = shown > 0.6 && cx >= left && cx <= right && cy >= top - band && cy <= sh;
        let at_edge = cy >= sh - 2.0 && cy <= sh && cx >= left - 60.0 && cx <= right + 60.0;
        // Closing the shade or the launcher leaves focus nowhere for a moment;
        // the dock must not pop up in that gap, so "clear" has to last.
        let under = (at.left + left * ppp, at.top + top * ppp, at.left + right * ppp, at.top + bottom * ppp);
        let front = if self.screens.len() > 1 {
            Some(shell::covered_on(&at, under.0, under.1, under.2, under.3))
        } else {
            shell::foreground_covers(under.0, under.1, under.2, under.3)
        };
        match front {
            Some(true) => {
                d.covered = true;
                d.clear_since = None;
            }
            Some(false) => {
                if d.clear_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(300) {
                    d.covered = false;
                }
            }
            None => d.clear_since = None,
        }
        let covered = d.covered;
        let popup = egui::Popup::is_any_open(ctx);
        let hands_on = over || at_edge || popup || mine && (self.preview.is_some() || self.stack_open.is_some());
        // The shade and the launcher open on the primary monitor.
        let busy = hands_on || k == 0 && self.launcher.open;
        if hands_on {
            d.linger = Some(Instant::now());
        }
        let linger = d.linger.is_some_and(|t| t.elapsed() < Duration::from_millis(700));
        d.visible = match self.config_autohide.as_str() {
            // The shade covers the right side down to the bottom: the dock
            // would sit on top of it.
            _ if self.panel_open && k == 0 => false,
            "never" => true,
            "always" => busy || linger,
            _ => !covered || busy || linger,
        };
        d.hover = over || popup;
        if std::env::var_os("MONET_DEBUG").is_some() {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("monet-dock.log")) {
                let _ = writeln!(f, "{:?} shown={shown:.2} visible={} covered={covered} over={over} edge={at_edge} cursor=({cx:.0},{cy:.0}) hook_calls={} ticks={} dock={k}", Instant::now(), d.visible, crate::hook::CALLS.load(std::sync::atomic::Ordering::Relaxed), crate::hook::TICKS.load(std::sync::atomic::Ordering::Relaxed));
            }
        }
        // Near the dock, follow the pointer every frame so the click-through
        // region is current when a click lands.
        if cy >= top - 140.0 && cy <= sh && cx >= left - 80.0 && cx <= right + 80.0 {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        // Clicks fall through the dock window except on the bar itself.
        let passthrough = !(over || popup);
        // The pointer can jump away without a repaint near the dock: keep
        // checking until clicks fall through again.
        if !passthrough {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if passthrough != d.passthrough {
            d.passthrough = passthrough;
            ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
        }

        let ease = shown * shown * (3.0 - 2.0 * shown);
        // The window stays put; the bar slides inside it (moving the window
        // every frame showed stale frames around the dock).
        let y = sh - DOCK_H - 4.0;
        let drop = ((1.0 - ease) * (DOCK_H + 10.0)).round();
        place(ctx, &format!("dock{k}"), Pos2::new((sw - width) / 2.0, y - MENU_ROOM) + origin, Some(Vec2::new(width, DOCK_H + MENU_ROOM)));

        let mut activate: Option<usize> = None;
        let mut preview_open: Option<(PathBuf, f32)> = None;
        let mut stack_toggle = false;
        let mut toggle_pin: Option<usize> = None;
        let mut bell = false;
        let mut drawer = false;
        let counts = self.notification_counts();
        {
            let ui = &mut *root;
            let area = ui.max_rect().translate(Vec2::new(0.0, drop));
            let pointer = if d.hover { ui.input(|i| i.pointer.hover_pos()) } else { None };
            // Magnified icons push their neighbours aside (as in macOS) and
            // the bar widens with them. Distances are taken from the resting
            // layout, so the growth does not feed back into itself.
            let start_x = area.center().x - base / 2.0 + 10.0;
            let gap_before = |i: usize| if i == icons - 1 { DIVIDER_W } else { 0.0 };
            let scales: Vec<f32> = (0..icons)
                .map(|i| {
                    let at = start_x + (i as f32 + 0.5) * slot_w + gap_before(i);
                    let near = pointer.map_or(0.0, |pt| (1.0 - ((pt.x - at).abs() / (slot_w * 2.2))).max(0.0));
                    crate::motion::spring(ctx, Id::new(("mag", vp, i)), 1.0 + MAGNIFY * near * near, crate::motion::FAST)
                })
                .collect();
            let widths: Vec<f32> = scales.iter().map(|s| slot_w * (1.0 + (s - 1.0) * 0.75)).collect();
            let grown = (widths.iter().sum::<f32>() - slot_w * icons as f32).clamp(0.0, MAG_ROOM);
            let bar = Rect::from_center_size(Pos2::new(area.center().x, area.bottom() - 6.0 - bar_h / 2.0), Vec2::new(base + grown, bar_h));
            // Soft shadow, then the bar.
            let shadow = egui::epaint::Shadow { offset: [0, 2], blur: 14, spread: 0, color: Color32::from_black_alpha(80) };
            ui.painter().add(shadow.as_shape(bar, CornerRadius::same(24)));
            pill(ui, bar, p.container, 24.0);
            ui.painter().rect_stroke(bar, CornerRadius::same(24), Stroke::new(1.0, p.outline_variant.gamma_multiply(0.6)), egui::StrokeKind::Inside);

            let mut x = bar.left() + 10.0;
            let centres: Vec<f32> = widths
                .iter()
                .enumerate()
                .map(|(i, w)| {
                    x += gap_before(i);
                    let c = x + w / 2.0;
                    x += w;
                    c
                })
                .collect();
            let split = centres[icons - 1] - widths[icons - 1] / 2.0 - DIVIDER_W / 2.0;
            ui.painter().line_segment(
                [Pos2::new(split, bar.top() + 19.0), Pos2::new(split, bar.bottom() - 19.0)],
                Stroke::new(1.5, p.outline_variant),
            );
            let status = Rect::from_min_max(Pos2::new(bar.right() - 8.0 - STATUS_W, bar.top() + 8.0), Pos2::new(bar.right() - 8.0, bar.bottom() - 8.0));
            let count = self.notes.state.lock().map(|s| s.items.len()).unwrap_or(0);
            if status_pill(ui, &p, status, &self.system, count, self.panel_open).clicked() {
                bell = true;
            }
            for i in 0..icons {
                let cx = centres[i];
                let scale = scales[i];
                if i == icons - 1 {
                    // The Downloads stack: the newest files fanned in a tile.
                    let size = ICON * scale * fit;
                    let rect = Rect::from_center_size(Pos2::new(cx, bar.bottom() - 12.0 - size / 2.0 - 2.0), Vec2::splat(size));
                    let resp = ui.interact(rect, Id::new(("stack", vp)), Sense::click());
                    let on = mine && self.stack_open.is_some();
                    let tile = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.94));
                    ui.painter().rect_filled(tile, CornerRadius::same((size * 0.3) as u8), if on { p.primary } else if resp.hovered() { p.secondary_container } else { p.container_high });
                    let files: Vec<PathBuf> = self.downloads.iter().take(3).map(|f| f.path.clone()).collect();
                    let mut drawn = 0;
                    for (k, f) in files.iter().enumerate().rev() {
                        if let Some(t) = self.icon(ctx, f) {
                            let off = Vec2::new((k as f32 - 1.0) * size * 0.13, -(k as f32) * size * 0.05);
                            let r = Rect::from_center_size(tile.center() + off + Vec2::new(0.0, size * 0.04), Vec2::splat(size * (0.5 - 0.05 * k as f32)));
                            ui.painter().image(t.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(1.0 - 0.25 * k as f32));
                            drawn += 1;
                        }
                    }
                    if drawn == 0 {
                        ui.painter().text(tile.center(), Align2::CENTER_CENTER, "\u{E896}", icon_font(size * 0.4), if on { p.on_primary } else { p.on_secondary_container });
                    }
                    // A small download arrow badge says what the stack is.
                    let badge = tile.right_bottom() - Vec2::new(size * 0.12, size * 0.12);
                    ui.painter().circle_filled(badge, size * 0.16, p.primary);
                    ui.painter().text(badge, Align2::CENTER_CENTER, "\u{E896}", icon_font(size * 0.17), p.on_primary);
                    if resp.clicked() {
                        stack_toggle = true;
                        self.stack_x = (sw - width) / 2.0 + rect.center().x;
                    }
                    tooltip(ui, &p, resp.id, rect, resp.hovered() && !on, "Downloads");
                    continue;
                }
                let size = ICON * scale * fit;
                let rect = Rect::from_center_size(Pos2::new(cx, bar.bottom() - 12.0 - size / 2.0 - 2.0), Vec2::splat(size));
                let id = Id::new(("slot", vp, i));
                let resp = ui.interact(rect, id, Sense::click());
                if i == 0 {
                    // App drawer first: a tonal squircle with a grid of dots.
                    let on = self.launcher.open;
                    let fill = if on {
                        p.primary
                    } else if resp.hovered() {
                        crate::shade::mix(p.primary_container, p.on_primary_container, 0.1)
                    } else {
                        p.primary_container
                    };
                    let ink = if on { p.on_primary } else { p.on_primary_container };
                    let press = if resp.is_pointer_button_down_on() { 0.88 } else { 0.94 };
                    let r = Rect::from_center_size(rect.center(), Vec2::splat(size * press));
                    ui.painter().rect_filled(r, CornerRadius::same((size * 0.3) as u8), fill);
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let at = r.center() + Vec2::new(dx as f32, dy as f32) * size * 0.165;
                            ui.painter().circle_filled(at, size * 0.048, ink);
                        }
                    }
                    if resp.clicked() {
                        drawer = true;
                    }
                    tooltip(ui, &p, resp.id, rect, resp.hovered(), "Apps  Win");
                    continue;
                }
                let e = i - 1;
                let exe = self.entries[e].exe.clone();
                let tex = self.icon(ctx, &exe);
                let entry = &self.entries[e];
                match tex {
                    Some(t) => {
                        let pressed = if resp.is_pointer_button_down_on() { size * 0.03 } else { 0.0 };
                        crate::iconstyle::paint(ui.painter(), rect.shrink(pressed), &t, &p);
                    }
                    None => {
                        ui.painter().rect_filled(rect, CornerRadius::same(14), p.primary_container);
                        let letter = entry.name.chars().find(|c| c.is_ascii_alphanumeric()).unwrap_or('•').to_ascii_uppercase().to_string();
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(size * 0.45), p.on_primary_container);
                    }
                }
                if !entry.windows.is_empty() {
                    // Running: a short pill, wider when several windows are open.
                    let w = if entry.windows.len() > 1 { 16.0 } else { 5.0 };
                    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(cx, bar.bottom() - 7.0), Vec2::new(w, 4.0)), CornerRadius::same(2), p.primary);
                }
                let key = entry.name.to_lowercase();
                if let Some(&c) = counts.get(&key) {
                    dot(ui, rect.right_top() + Vec2::new(-3.0, 5.0), c, &p);
                }
                if resp.clicked() {
                    activate = Some(e);
                }
                resp.context_menu(|ui| {
                    for w in entry.windows.iter().take(8) {
                        if ui.button(clip(&w.title, 40)).clicked() {
                            apps::focus_window(w.hwnd);
                            ui.close();
                        }
                    }
                    if !entry.windows.is_empty() {
                        ui.separator();
                    }
                    if let Some(w) = entry.windows.first() {
                        ui.menu_button("Snap window", |ui| {
                            use shell::Layout as L;
                            for (label, l) in [("Left half", L::Left), ("Right half", L::Right), ("Maximise", L::Maximize), ("Centre", L::Center), ("Left third", L::LeftThird), ("Centre third", L::CenterThird), ("Right third", L::RightThird), ("Top-left quarter", L::TopLeft), ("Top-right quarter", L::TopRight), ("Bottom-left quarter", L::BottomLeft), ("Bottom-right quarter", L::BottomRight)] {
                                if ui.button(label).clicked() {
                                    shell::snap(w.hwnd, l);
                                    apps::focus_window(w.hwnd);
                                    ui.close();
                                }
                            }
                        });
                    }
                    if ui.button("New window").clicked() {
                        apps::launch(&entry.exe);
                        ui.close();
                    }
                    if ui.button(if entry.pinned { "Unpin from dock" } else { "Pin to dock" }).clicked() {
                        toggle_pin = Some(e);
                        ui.close();
                    }
                });
                // Resting on a running app opens its window previews.
                let previewing = mine && self.preview.as_ref().is_some_and(|(x, _)| x == &entry.exe);
                if resp.hovered() && !entry.windows.is_empty() {
                    let screen_x = (sw - width) / 2.0 + rect.center().x;
                    match &d.rest {
                        Some((x, t)) if x == &entry.exe => {
                            if !previewing && (t.elapsed() > Duration::from_millis(450) || self.preview.is_some()) {
                                preview_open = Some((entry.exe.clone(), screen_x));
                            }
                        }
                        _ => d.rest = Some((entry.exe.clone(), Instant::now())),
                    }
                    ctx.request_repaint_after(Duration::from_millis(50));
                } else if d.rest.as_ref().is_some_and(|(x, _)| x == &entry.exe) && !resp.hovered() {
                    d.rest = None;
                }
                if resp.hovered() && previewing {
                    self.preview_seen = Instant::now();
                }
                let label = if entry.windows.len() > 1 { format!("{}  ·  {} windows", entry.name, entry.windows.len()) } else { entry.name.clone() };
                tooltip(ui, &p, resp.id, rect, resp.hovered() && !previewing && !(mine && self.preview.is_some()), &label);
            }
        }
        if stack_toggle {
            self.stack_open = if mine && self.stack_open.is_some() { None } else { Some((Instant::now(), false)) };
            self.popup_home = (k, at, ppp);
            self.downloads = crate::downloads::recent(12);
            self.preview = None;
        }
        // A context menu replaces the window previews.
        if egui::Popup::is_any_open(ctx) {
            self.preview = None;
            d.rest = None;
        } else if let Some(pv) = preview_open {
            if self.popup_home.0 != k {
                self.stack_open = None;
                self.popup_home = (k, at, ppp);
            }
            self.preview = Some(pv);
            self.preview_seen = Instant::now();
        }
        if let Some(i) = activate {
            self.preview = None;
            apps::activate(&self.entries[i]);
            self.last_refresh = Instant::now() - Duration::from_secs(10);
        }
        if let Some(i) = toggle_pin {
            let exe = self.entries[i].exe.clone();
            if self.entries[i].pinned {
                self.pins.retain(|p| p != &exe);
            } else {
                self.pins.push(exe);
            }
            self.save_pins();
        }
        if bell {
            self.toggle_panel();
        }
        if drawer {
            self.toggle_launcher();
        }
        self.docks[k] = d;
    }

    /// Rebuilds the palettes after the wallpaper or the look changed.
    fn restyle(&mut self) {
        self.palettes = theme::palettes_styled(theme::seed_for(&self.look.source, self.wall_seed), &self.look.style);
        crate::iconstyle::set(&self.look.icons);
    }

    fn save_pins(&mut self) {
        let mut config = apps::load_config();
        config.pins = self.pins.clone();
        apps::save_config(&config);
        self.last_refresh = Instant::now() - Duration::from_secs(10);
    }

    fn toggle_panel(&mut self) {
        // A click on the bell first takes focus from an open shade, which closes it;
        // don't reopen it on the same click.
        if !self.panel_open && self.panel_closed_at.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.panel_open = !self.panel_open;
        debug_log(&format!("toggle_panel -> {}", self.panel_open));
        self.panel_opened_at = Instant::now();
        self.panel_focused = false;
        if self.panel_open {
            self.launcher.open = false;
            self.power_open = false;
            self.power_armed = None;
            self.settings_open = false;
            self.sheet = Default::default();
        } else {
            self.panel_closed_at = Instant::now();
        }
    }

    /// Unread notifications per app, keyed by lower-case app name.
    fn notification_counts(&self) -> HashMap<String, usize> {
        let mut map = HashMap::new();
        if let Ok(s) = self.notes.state.lock() {
            for it in &s.items {
                *map.entry(it.app.to_lowercase()).or_insert(0) += 1;
            }
        }
        // Match by app name: "Google Chrome" notifies a dock entry named "chrome".
        let names: Vec<String> = self.entries.iter().map(|e| e.name.to_lowercase()).collect();
        let mut out = HashMap::new();
        for (app, c) in map {
            if app.chars().count() < 3 {
                continue;
            }
            for n in &names {
                if n.chars().count() < 3 {
                    continue;
                }
                if app.contains(n.as_str()) || n.contains(app.as_str()) {
                    *out.entry(n.clone()).or_insert(0) += c;
                }
            }
        }
        out
    }

    fn island(&mut self, ctx: &egui::Context) {
        use crate::island::{self as isl, Tab};
        // The launcher and the shade take over; the island steps back.
        if (self.launcher.open || self.panel_open) && self.island.expanded {
            self.island.expanded = false;
            self.island.results_open = false;
        }
        // Black unless asked otherwise, whatever the rest of the desktop wears.
        let light = match self.island_theme.as_str() {
            "light" => true,
            "system" => !self.dark,
            _ => false,
        };
        let p = if light { self.palettes.0 } else { self.palettes.1 };
        let tone = isl::Tone::of(&p);
        let (sw, _) = screen(ctx);
        let now = self.media.now.lock().map(|n| n.clone()).unwrap_or_default();
        let stats = self.live.stats();
        let weather = self.live.weather();
        let sys = self.system.state.lock().map(|s| *s).unwrap_or_default();
        // Timer end and Caps Lock become short live activities.
        if let Some(t) = self.island.timer
            && t.running()
            && t.remaining().is_zero()
        {
            self.island.timer = Some(isl::Timer { left: Duration::ZERO, running_since: None, ..t });
            self.island.alert = Some((Alert::TimerDone, Instant::now()));
            shell::chime();
        }
        if !self.island.caps_seen && self.live.ready() {
            self.island.last_caps = stats.caps;
            self.island.caps_seen = true;
        }
        if self.island.caps_seen && stats.caps != self.island.last_caps {
            {
                self.island.alert = Some((if stats.caps { Alert::CapsOn } else { Alert::CapsOff }, Instant::now()));
            }
            self.island.last_caps = stats.caps;
            self.island.caps_seen = true;
        }
        // A reminder that has come due chimes, then stays until it is answered.
        let next = crate::reminders::next();
        match &next {
            Some(r) if r.due() => {
                if self.island.ringing.as_ref().is_none_or(|(x, _)| x != r) {
                    self.island.ringing = Some((r.clone(), Instant::now()));
                    shell::chime();
                }
            }
            _ => self.island.ringing = None,
        }
        // Ten minutes unanswered and it gives up.
        if let Some((r, at)) = &self.island.ringing
            && at.elapsed() > Duration::from_secs(600)
        {
            crate::reminders::remove(r);
            self.island.ringing = None;
        }
        // A new release is announced for half a minute; Settings keeps the
        // button after that. A download stays up until it is done.
        if self.check_updates {
            crate::update::tick(self.started);
        }
        let news = crate::update::state();
        let news_of = match &news {
            crate::update::State::Available(r) | crate::update::State::Downloading(r, _) => Some(r.version.clone()),
            crate::update::State::Failed(_, Some(r)) => Some(r.version.clone()),
            crate::update::State::Installing => self.island.offer.as_ref().map(|o| o.0.clone()),
            _ => None,
        };
        match &news_of {
            Some(v) if *v != self.update_skipped => {
                if self.island.offer.as_ref().is_none_or(|o| o.0 != *v) {
                    self.island.offer = Some((v.clone(), Instant::now()));
                }
            }
            _ => self.island.offer = None,
        }
        let alert = self.island.alert.filter(|(a, at)| at.elapsed() < Duration::from_millis(if matches!(a, Alert::TimerDone | Alert::RecordFailed) { 6000 } else { 1400 })).map(|a| a.0);
        if alert.is_none() {
            self.island.alert = None;
        }
        let expanded = self.island.expanded;
        let hud = if expanded || self.panel_open { None } else { self.hud };
        let due = if expanded || hud.is_some() { None } else { self.island.ringing.as_ref().map(|r| r.0.clone()) };
        let heads = if expanded || hud.is_some() || due.is_some() { None } else { self.headsup.as_ref().map(|h| h.0.clone()) };
        let heads_icon = heads.as_ref().and_then(|it| self.app_icon(ctx, &it.app));
        // Once Update has been clicked, the card stays to say how it went.
        let busy = matches!(news, crate::update::State::Downloading(..) | crate::update::State::Installing | crate::update::State::Failed(_, Some(_)));
        let offer = if expanded || hud.is_some() || due.is_some() || heads.is_some() {
            None
        } else {
            self.island.offer.as_ref().filter(|o| busy || o.1.elapsed() < Duration::from_secs(30)).map(|o| o.0.clone())
        };
        if offer.is_some() {
            ctx.request_repaint_after(Duration::from_millis(if busy { 200 } else { 1000 }));
        }
        let timer = self.island.timer.filter(|t| t.running());
        let rec = crate::record::phase();
        if rec.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        // A reminder within the hour counts down in the pill. Music keeps the
        // pill until the last five minutes; before that it rides in a bubble.
        let soon = next.filter(|r| !r.due() && r.left() <= Duration::from_secs(3600));
        let counting = soon.clone().filter(|r| !now.active || r.left() <= Duration::from_secs(300));
        // Downloads: in progress, or just finished (for a few seconds).
        if self.dl_done.as_ref().is_some_and(|d| d.2.elapsed() > Duration::from_secs(6)) {
            self.dl_done = None;
        }
        let dl_done = self.dl_done.clone();
        let dl_now = if dl_done.is_some() { None } else { self.dl_now.clone() };
        let dl_icon = dl_done.as_ref().and_then(|d| self.icon(ctx, &d.1));
        let privacy = [(stats.cam_in_use, Color32::from_rgb(0x4C, 0xD9, 0x64)), (stats.mic_in_use, Color32::from_rgb(0xFF, 0x9F, 0x0A))];
        let dots = privacy.iter().filter(|d| d.0).count() as f32;
        // Claude Code activity (from its logs).
        let act = if self.claude_activity { self.claude_act.lock().map(|a| a.clone()).unwrap_or_default() } else { Default::default() };
        if let Some((proj, secs, n)) = act.finished.clone()
            && n != self.claude_seen
        {
            // The first reading after start-up only records what is already done.
            if self.claude_seen != 0 || self.started.elapsed() > Duration::from_secs(8) {
                self.claude_note = Some((proj, secs, Instant::now()));
                shell::chime();
            }
            self.claude_seen = n;
        }
        if self.claude_note.as_ref().is_some_and(|n| n.2.elapsed() > Duration::from_secs(9)) {
            self.claude_note = None;
        }
        let claude_note = self.claude_note.clone();
        // The pill follows the longest-running session; the rest are counted.
        let claude_sessions = act.running;
        let claude_run = claude_sessions.first().cloned();
        // Everything the island is busy with, in priority order: the first is
        // the main pill, up to two more ride beside it as round bubbles (as on
        // Apple's and OnePlus' islands).
        let mut acts: Vec<isl::Act> = Vec::new();
        // A recording leads (its stop button has to stay in reach), except for
        // the few seconds a finished file is offered.
        if dl_done.is_some() {
            acts.push(isl::Act::Download { chromium: true });
        }
        if rec.is_some() {
            acts.push(isl::Act::Record);
        }
        if let Some(d) = dl_now.as_ref() {
            acts.push(isl::Act::Download { chromium: d.chromium });
        }
        if claude_note.is_some() || claude_run.is_some() {
            acts.push(isl::Act::Claude);
        }
        if timer.is_some() {
            acts.push(isl::Act::Timer);
        }
        if counting.is_some() {
            acts.push(isl::Act::Reminder);
        }
        if now.active {
            acts.push(isl::Act::Media);
        }
        if soon.is_some() && counting.is_none() {
            acts.push(isl::Act::Reminder);
        }
        let transient = hud.is_some() || due.is_some() || heads.is_some() || offer.is_some() || alert.is_some();
        let bubbles: Vec<isl::Act> = if transient || expanded { Vec::new() } else { acts.iter().skip(1).take(2).copied().collect() };
        let mut bubble_click: Option<isl::Act> = None;
        let mut open_shade = false;
        let mut open_settings = false;
        let (mut drag_started, mut drag_moved, mut drag_stopped) = (false, false, false);
        // Compact by default. It opens a little while the pointer rests on it,
        // and for a moment when the song changes.
        if now.active && now.title != self.island.track.0 {
            self.island.track = (now.title.clone(), Instant::now());
        }
        let age = self.island.track.1.elapsed();
        let fresh = now.active && age < Duration::from_millis(3500);
        if fresh {
            ctx.request_repaint_after(Duration::from_millis(3500) - age);
        }
        let rest = self.island.peek_since.is_some_and(|s| s.elapsed() > Duration::from_millis(120));
        // A dragged pill keeps the size it was picked up at.
        let peek = if self.island.drag.is_some() { self.island.peek } else { rest };
        self.island.peek = peek;
        let (collapsed_w, collapsed_h) = if let Some((kind, ..)) = hud {
            // Volume and brightness grow into a slider; charging only shows.
            if kind == 2 { (232.0, 36.0) } else { (300.0, 48.0) }
        } else if due.is_some() {
            (340.0, 104.0)
        } else if heads.is_some() {
            (340.0, 62.0)
        } else if offer.is_some() {
            (340.0, 104.0)
        } else if let Some(a) = alert {
            (match a {
                Alert::CapsOn | Alert::CapsOff => 168.0,
                Alert::Colour(_) | Alert::Awake(_) => 176.0,
                Alert::TextCopied(_) => 222.0,
                _ => 200.0,
            }, 36.0)
        } else if dl_done.is_some() {
            (268.0, 44.0)
        } else if rec.is_some() {
            if peek { (140.0, 36.0) } else { (128.0, 32.0) }
        } else if dl_now.is_some() {
            if peek { (300.0, 40.0) } else { (124.0, 32.0) }
        } else if claude_note.is_some() {
            (256.0, 40.0)
        } else if claude_run.is_some() {
            if peek { (300.0, 36.0) } else { (if claude_sessions.len() > 1 { 136.0 } else { 112.0 }, 32.0) }
        } else if timer.is_some() {
            if peek { (168.0, 36.0) } else { (104.0, 32.0) }
        } else if counting.is_some() {
            if peek { (260.0, 36.0) } else { (104.0, 32.0) }
        } else if now.active {
            if peek || (fresh && self.island.drag.is_none()) { (272.0, 36.0) } else { (92.0, 32.0) }
        } else {
            (if weather.is_some() { 140.0 } else { 92.0 }, 32.0)
        };
        let collapsed_w = crate::motion::spring(ctx, Id::new("island_w"), collapsed_w + dots * 14.0, crate::motion::DEFAULT).max(60.0);
        let collapsed_h = crate::motion::spring(ctx, Id::new("island_h"), collapsed_h, crate::motion::DEFAULT).max(24.0);
        let results = self.island.results_open && self.island.tab == Tab::Media;
        // Our own player lists what plays next under the search field.
        let up_next = if self.island.tab == Tab::Media && now.own { now.up_next.len().min(3) } else { 0 };
        let lib_view = self.island.lib_open && self.island.tab == Tab::Media && !results;
        let lyrics_view = self.island.lyrics_open && self.island.tab == Tab::Media && !results && now.own;
        let claude_known = self.claude.lock().is_ok_and(|u| u.known);
        let (full_w, full_h) = (
            460.0,
            if results || lib_view || lyrics_view {
                440.0
            } else if up_next > 0 {
                236.0 + 30.0 + up_next as f32 * 44.0
            } else if self.island.tab == Tab::System {
                86.0 + isl::system_height(sys.battery.is_some(), claude_known, claude_sessions.len())
            } else {
                236.0
            },
        );
        let t = crate::motion::spring(ctx, Id::new("island_t"), if expanded { 1.0 } else { 0.0 }, crate::motion::DEFAULT).max(0.0);
        let ease = t.min(1.0);
        let w = collapsed_w + (full_w - collapsed_w) * t;
        let h = collapsed_h + (full_h - collapsed_h) * t;

        // The window never moves or resizes (that flickered); the pill grows,
        // hides and shows inside it.
        let (cx, cy) = {
            let (cx, cy) = shell::cursor();
            let ppp = ctx.pixels_per_point().max(0.5);
            (cx / ppp, cy / ppp)
        };
        // Dragged along the top it stays where the user put it, all the way into
        // either corner. `island_x` is the pill's centre from the screen centre;
        // bubbles sit on the side that faces the middle.
        let reserve = bubbles.len() as f32 * 38.0 + if bubbles.is_empty() { 0.0 } else { 4.0 };
        let left_side = self.island_x > 1.0;
        let min_c = 6.0 + w / 2.0 + if left_side { reserve } else { 0.0 };
        let max_c = sw - 6.0 - w / 2.0 - if left_side { 0.0 } else { reserve };
        let cx_pill = (sw / 2.0 + self.island_x).clamp(min_c, max_c.max(min_c));
        let win_x = (cx_pill - ISLAND_W / 2.0).clamp(0.0, (sw - ISLAND_W).max(0.0)).round();
        let win = Rect::from_min_size(Pos2::new(win_x, 0.0), Vec2::new(ISLAND_W, ISLAND_H));
        let pill = Rect::from_min_size(Pos2::new(cx_pill - w / 2.0, 6.0), Vec2::new(w, h));
        // Resting on the top edge for a moment (a quick flick up to a
        // browser tab does not count).
        let bubble_c: Vec<Pos2> = (0..bubbles.len()).map(|i| {
            let d = 22.0 + i as f32 * 38.0;
            Pos2::new(if left_side { pill.left() - d } else { pill.right() + d }, pill.center().y)
        }).collect();
        let on_bubble = bubble_c.iter().any(|b| (*b - Pos2::new(cx, cy)).length() < 21.0);
        // Peeking follows the pill alone: growing moves the bubbles, so letting
        // them open it would make it flicker.
        if pill.expand(3.0).contains(Pos2::new(cx, cy)) && !expanded {
            if self.island.peek_since.get_or_insert_with(Instant::now).elapsed() <= Duration::from_millis(120) {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        } else {
            self.island.peek_since = None;
        }
        let on_edge = cy <= 2.0 && cx >= pill.left() - 80.0 && cx <= pill.right() + 80.0;
        let since = if on_edge { *self.island.top_since.get_or_insert_with(Instant::now) } else { self.island.top_since = None; Instant::now() };
        let at_top = on_edge && since.elapsed() > Duration::from_millis(250);
        let over = pill.expand(6.0).contains(Pos2::new(cx, cy)) || on_bubble;
        // Resting on the pill for a moment also grabs it (a quick pass over a
        // browser tab does not), so a live pill can always be opened.
        let dwelled = if over { self.island.over_since.get_or_insert_with(Instant::now).elapsed() > Duration::from_millis(450) } else { self.island.over_since = None; false };
        if over && !dwelled {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let live = expanded || hud.is_some() || offer.is_some() || due.is_some() || soon.is_some() || heads.is_some() || alert.is_some() || dl_done.is_some() || dl_now.is_some() || rec.is_some() || timer.is_some() || now.playing || dots > 0.0 || claude_note.is_some() || claude_run.is_some();
        let file_drag = over && shell::left_button_down() && !self.island.armed;
        self.island.armed = at_top || (dwelled && live) || self.island.expanded || self.island.drag.is_some() || (self.island.armed && over);
        // Show for what is live now (music playing, a running timer, an
        // event); otherwise stay out of the way until the top edge is touched.
        let show = live || self.island.armed || file_drag || !self.island_autohide;
        let vis = crate::motion::spring(ctx, Id::new("island_vis"), if show { 1.0 } else { 0.0 }, crate::motion::DEFAULT).clamp(-0.1, 1.1);
        let lift = ((1.0 - vis) * (h + 14.0)).round();
        // A live pill rests semi-transparent so it stays out of the way, and turns solid under the pointer (the old rule faded it when hovered); idle it hides.
        // under it shows, and clicks go to the tab.
        let interactive = self.island.drag.is_some() || over && (self.island.armed || file_drag || heads.is_some() || live);
        let ghost = crate::motion::spring(ctx, Id::new("island_ghost"), if live && !over && !expanded && !self.island.armed && heads.is_none() && due.is_none() && offer.is_none() && hud.is_none() { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
        if pill.expand(60.0).contains(Pos2::new(cx, cy)) || on_bubble {
            ctx.request_repaint_after(Duration::from_millis(if live || self.island.armed { 16 } else { 50 }));
        }
        let passthrough = !interactive;
        if !passthrough {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let pass_changed = passthrough != self.island.passthrough;
        self.island.passthrough = passthrough;
        let local = pill.translate(Vec2::new(-win.left(), -lift));

        let mut send: Vec<Cmd> = Vec::new();
        let mut hovered = false;
        let mut toggle = false;
        let mut dropped: Vec<PathBuf> = Vec::new();
        let mut dragging = false;
        let mut open_file: Option<PathBuf> = None;
        let mut remove_file: Option<usize> = None;
        let mut clear_tray = false;
        let builder = ViewportBuilder::default()
            .with_title("Monet island")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_drag_and_drop(true)
            .with_inner_size(win.size())
            .with_position(win.min);
        let covers = &mut self.covers;
        let island = &mut self.island;
        let peak = self.live.peak();
        let mut icon_loader = self.icon_loader.take();
        let search = self.media.search.lock().map(|s| s.clone()).unwrap_or_default();
        let lib = if island.lib_open { self.library.snapshot() } else { Default::default() };
        let lyrics = if island.lyrics_open { self.media.lyrics.lock().map(|l| l.clone()).unwrap_or_default() } else { Default::default() };
        let claude = self.claude.lock().map(|u| *u).unwrap_or_default();
        let mut lib_send: Vec<crate::library::Cmd> = Vec::new();
        let mut hud_set: Option<f32> = None;
        let mut hud_mute = false;
        let mut hud_held = false;
        // Snooze (true) or done (false) on a ringing reminder.
        let mut answered: Option<bool> = None;
        // Update (true) or later (false) on the new-release card.
        let mut chose: Option<bool> = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-island"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet island");
            let ctx = &ctx;
            // Focus lives in this viewport's memory, not the dock's.
            island.typing = ctx.memory(|m| m.focused().is_some());
            place(ctx, "island", win.min, Some(win.size()));
            if pass_changed {
                ctx.send_viewport_cmd(ViewportCommand::MousePassthrough(passthrough));
            }
            if covers.0 != now.cover_id {
                covers.1 = now
                    .cover
                    .as_ref()
                    .and_then(|b| image::load_from_memory(b).ok())
                    .map(|im| {
                        let im = im.resize_to_fill(160, 160, image::imageops::FilterType::Triangle).to_rgba8();
                        ctx.load_texture("cover", egui::ColorImage::from_rgba_unmultiplied([160, 160], im.as_raw()), egui::TextureOptions::LINEAR)
                    });
                covers.0 = now.cover_id;
            }
            dragging = ctx.input(|i| !i.raw.hovered_files.is_empty());
            dropped = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                if vis <= 0.01 && !show {
                    return;
                }
                // A faded white pill turns grey over dark windows and loses
                // its text, so the light one fades less.
                ui.set_opacity(1.0 - if tone.light { 0.2 } else { 0.45 } * ghost);
                *ui.visuals_mut() = theme::visuals(&p, !tone.light);
                let r = local;
                ui.set_clip_rect(Rect::from_min_max(Pos2::ZERO, Pos2::new(ISLAND_W, ISLAND_H)));
                let round = (collapsed_h / 2.0).min(31.0);
                let radius = (round + (32.0 - round) * ease) as u8;
                ui.painter().rect_filled(r, CornerRadius::same(radius), tone.bg);
                let to_local = Vec2::new(-win.left(), -lift);
                for (i, act) in bubbles.iter().enumerate() {
                    let c = bubble_c[i] + to_local;
                    let resp = ui.interact(Rect::from_center_size(c, Vec2::splat(34.0)), Id::new(("island-bubble", i)), Sense::click());
                    ui.painter().circle_filled(c, 16.0 + if resp.hovered() { 1.5 } else { 0.0 }, tone.bg);
                    let t = ctx.input(|i| i.time) as f32;
                    match act {
                        isl::Act::Claude => {
                            let frac = claude_run.as_ref().and_then(|a| a.typical.map(|ty| a.elapsed as f32 / ty.max(1) as f32));
                            isl::logo_claude(ui.painter(), c, 8.5, 0.7 + 0.3 * (t * 3.0).sin());
                            match (frac, claude_note.is_some()) {
                                (_, true) => isl::arc(ui.painter(), c, 14.0, 1.0, 2.0, tone.green()),
                                (Some(f), _) => isl::arc(ui.painter(), c, 14.0, f, 2.0, Color32::from_rgb(0xD9, 0x77, 0x57)),
                                _ => isl::arc(ui.painter(), c, 14.0, 0.25, 2.0, Color32::from_rgb(0xD9, 0x77, 0x57)),
                            }
                        }
                        isl::Act::Download { chromium } => {
                            if *chromium {
                                isl::logo_chrome(ui.painter(), c, 8.0);
                            } else {
                                isl::logo_download(ui.painter(), c, 8.0, &p);
                            }
                            let spin = t * 4.0;
                            let pts: Vec<Pos2> = (0..16).map(|k| c + Vec2::angled(spin + k as f32 * 0.1) * 14.0).collect();
                            ui.painter().add(egui::Shape::line(pts, Stroke::new(2.0, p.primary)));
                        }
                        isl::Act::Record => {
                            ui.painter().circle_filled(c, 6.0, record_red(tone.light));
                            ui.painter().circle_stroke(c, 11.0, Stroke::new(1.5, record_red(tone.light)));
                        }
                        isl::Act::Timer => {
                            if let Some(tm) = timer {
                                isl::ring(ui.painter(), c, 13.5, 2.5, 1.0 - tm.progress(), p.primary, tone.grey(50));
                            }
                            ui.painter().text(c, Align2::CENTER_CENTER, "\u{E916}", crate::shade::icon(12.0), p.primary);
                        }
                        isl::Act::Reminder => {
                            if let Some(rm) = soon.as_ref() {
                                isl::ring(ui.painter(), c, 13.5, 2.5, rm.left().as_secs_f32() / 3600.0, p.primary, tone.grey(50));
                            }
                            ui.painter().text(c, Align2::CENTER_CENTER, "\u{EA8F}", crate::shade::icon(12.0), p.primary);
                        }
                        isl::Act::Media => {
                            match covers.1.as_ref() {
                                Some(tex) => {
                                    egui::Image::new(tex).corner_radius(11).paint_at(ui, Rect::from_center_size(c, Vec2::splat(22.0)));
                                }
                                None => {
                                    ui.painter().text(c, Align2::CENTER_CENTER, "\u{E8D6}", crate::shade::icon(14.0), p.primary);
                                }
                            }
                            if now.duration > 0.0 {
                                isl::arc(ui.painter(), c, 14.0, now.position_now() / now.duration, 2.0, p.primary);
                            }
                        }
                    }
                    if resp.clicked() {
                        bubble_click = Some(*act);
                    }
                }
                if !bubbles.is_empty() {
                    ctx.request_repaint_after(Duration::from_millis(33));
                }
                let bg = ui.interact(r, Id::new("island_bg"), Sense::click_and_drag());
                drag_started |= bg.drag_started();
                drag_moved |= bg.dragged();
                drag_stopped |= bg.drag_stopped();
                hovered = bg.hovered() || ui.rect_contains_pointer(r);
                if bg.clicked() && !island.expanded && due.is_none() && offer.is_none() {
                    if heads.is_some() {
                        open_shade = true
                    } else if let Some(d) = dl_done.as_ref().filter(|_| hud.is_none()) {
                        open_file = Some(d.1.clone());
                    } else if counting.is_some() && rec.is_none() && timer.is_none() && claude_run.is_none() && claude_note.is_none() && dl_now.is_none() && alert.is_none() {
                        bubble_click = Some(isl::Act::Reminder);
                    } else {
                        toggle = true
                    }
                }
                // Nothing spills out of a pill that is still changing size.
                if ease < 0.5 {
                    ui.set_clip_rect(r);
                }
                // Privacy dots ride on the right edge of every collapsed state.
                let mut right = r.right() - 14.0;
                if ease < 0.5 {
                    for (on, col) in privacy {
                        if on {
                            ui.painter().circle_filled(Pos2::new(right - 2.0, r.center().y), 4.0, col);
                            right -= 14.0;
                        }
                    }
                }
                let body = Rect::from_min_max(r.min, Pos2::new(right + 4.0, r.max.y));
                if ease >= 0.5 {
                    let inner = r.shrink2(Vec2::new(20.0, 16.0));
                    let track = Rect::from_min_size(inner.min - Vec2::new(0.0, 2.0), Vec2::new(inner.width() - 44.0, 36.0));
                    isl::tabs(ui, &p, track, &mut island.tab);
                    // Settings, in its own circle level with the tab track.
                    {
                        let g = Rect::from_center_size(Pos2::new(inner.right() - 18.0, track.center().y), Vec2::splat(36.0));
                        let resp = ui.interact(g, Id::new("isl-gear"), Sense::click());
                        ui.painter().circle_filled(g.center(), 18.0, if resp.hovered() { tone.grey(44) } else { tone.grey(22) });
                        ui.painter().text(g.center(), Align2::CENTER_CENTER, "\u{E713}", crate::shade::icon(14.0), if resp.hovered() { tone.ink() } else { tone.grey(175) });
                        if resp.clicked() {
                            open_settings = true;
                        }
                        resp.on_hover_text("Monet settings");
                    }
                    let content = Rect::from_min_max(Pos2::new(inner.left(), inner.top() + 46.0), inner.max);
                    // Wheel flips pages (not over the search results list).
                    let wheel = ui.input(|i| i.smooth_scroll_delta.y);
                    if hovered && wheel.abs() > 0.5 && !(island.tab == Tab::Media && (island.results_open || island.lib_open || island.lyrics_open)) && island.wheel_at.elapsed() > Duration::from_millis(220) {
                        let i = isl::TABS.iter().position(|t| t.0 == island.tab).unwrap_or(0) as i32;
                        let n = (i + if wheel < 0.0 { 1 } else { -1 }).clamp(0, isl::TABS.len() as i32 - 1);
                        island.tab = isl::TABS[n as usize].0;
                        island.wheel_at = Instant::now();
                    }
                    match island.tab {
                        Tab::Media => isl::media(ui, &p, content, &now, covers.1.as_ref(), &mut island.query, island.results_open, &search, &mut send, (&mut island.lib_open, &mut island.lib_tab, &lib, &mut lib_send), (&mut island.lyrics_open, &lyrics)),
                        Tab::Calendar => isl::calendar(ui, &p, content, &mut island.cal_offset),
                        Tab::Weather => isl::weather(ui, &p, content, weather.as_ref()),
                        Tab::Timer => isl::timer(ui, &p, content, &mut island.timer),
                        Tab::System => isl::system(ui, &p, content, &stats, sys.battery.map(|b| (b, sys.charging)), &claude, &claude_sessions),
                        Tab::Tray => {
                            let mut get = |_: &egui::Context, path: &PathBuf| icon_loader.as_mut().and_then(|l| l.get(path));
                            (open_file, remove_file, clear_tray) = isl::tray(ui, &p, content, &island.tray, &mut get, dragging);
                        }
                    }
                } else if let Some((kind @ (0 | 1), value, _)) = hud {
                    // Volume or brightness: a Material slider grown out of the pill.
                    let glyph = match kind {
                        0 if value == 0.0 => "\u{E74F}",
                        0 => "\u{E995}",
                        _ => "\u{E706}",
                    };
                    let knob = Rect::from_center_size(Pos2::new(r.left() + 26.0, r.center().y), Vec2::splat(34.0));
                    let icon = ui.interact(knob, Id::new("hud_icon"), if kind == 0 { Sense::click() } else { Sense::hover() });
                    hud_mute |= icon.clicked();
                    ui.painter().circle_filled(knob.center(), 17.0, if kind == 0 && icon.hovered() { p.primary.gamma_multiply(0.85) } else { p.primary });
                    ui.painter().text(knob.center(), Align2::CENTER_CENTER, glyph, icon_font(14.0), p.on_primary);
                    let (left, right) = (r.left() + 52.0, r.right() - 46.0);
                    let grab = ui.interact(Rect::from_min_max(Pos2::new(left - 6.0, r.top()), Pos2::new(right + 6.0, r.bottom())), Id::new("hud_slider"), Sense::click_and_drag());
                    hud_held |= grab.dragged() || grab.is_pointer_button_down_on();
                    if (grab.clicked() || grab.dragged())
                        && let Some(at) = grab.interact_pointer_pos()
                    {
                        hud_set = Some(((at.x - left) / (right - left).max(1.0)).clamp(0.0, 1.0));
                    }
                    // Dragging follows the pointer; keys glide to the new level.
                    let target = hud_set.unwrap_or(value);
                    let shown = if grab.dragged() { target } else { crate::motion::spring(ctx, Id::new(("hud", kind)), target, crate::motion::FAST).clamp(0.0, 1.0) };
                    let x = left + 3.0 + (right - left - 6.0) * shown;
                    let bar = |from: f32, to: f32, col: Color32, round: CornerRadius| {
                        if to - from > 1.0 {
                            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(from, r.center().y - 8.0), Pos2::new(to, r.center().y + 8.0)), round, col);
                        }
                    };
                    bar(left, x - 6.0, p.primary, CornerRadius { nw: 8, sw: 8, ne: 2, se: 2 });
                    bar(x + 6.0, right, tone.grey(56), CornerRadius { nw: 2, sw: 2, ne: 8, se: 8 });
                    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(x, r.center().y), Vec2::new(4.0, if hud_held { 30.0 } else { 26.0 })), CornerRadius::same(2), p.primary);
                    ui.painter().text(Pos2::new(r.right() - 14.0, r.center().y), Align2::RIGHT_CENTER, format!("{}", (target * 100.0).round() as i32), crate::shade::medium(13.0), tone.ink());
                } else if let Some((_, value, _)) = hud {
                    // Live activity: charging.
                    ui.painter().text(Pos2::new(r.left() + 20.0, r.center().y), Align2::CENTER_CENTER, "\u{EBB5}", icon_font(14.0), tone.green());
                    let shown = crate::motion::spring(ctx, Id::new("hud_charge"), value, crate::motion::DEFAULT).clamp(0.0, 1.0);
                    let track = Rect::from_min_max(Pos2::new(r.left() + 38.0, r.center().y - 2.5), Pos2::new(body.right() - 44.0, r.center().y + 2.5));
                    ui.painter().rect_filled(track, CornerRadius::same(3), tone.grey(60));
                    ui.painter().rect_filled(Rect::from_min_max(track.min, Pos2::new(track.left() + track.width() * shown, track.bottom())), CornerRadius::same(3), tone.green());
                    ui.painter().text(Pos2::new(body.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, format!("{}%", (value * 100.0).round() as i32), crate::shade::medium(12.5), tone.ink());
                } else if let Some(rm) = due.as_ref() {
                    let c = Pos2::new(r.left() + 32.0, r.top() + 32.0);
                    ui.painter().circle_filled(c, 18.0, p.primary);
                    ui.painter().text(c, Align2::CENTER_CENTER, "\u{EA8F}", icon_font(15.0), p.on_primary);
                    let late = crate::reminders::now().saturating_sub(rm.at);
                    let label = if late >= 60 { format!("Reminder \u{00B7} {} ago", crate::reminders::span(late)) } else { "Reminder".to_owned() };
                    let x = r.left() + 62.0;
                    crate::sheets::line(ui.painter(), Pos2::new(x, r.top() + 22.0), &label, crate::shade::text(11.0), tone.grey(170), r.right() - x - 18.0);
                    crate::sheets::line(ui.painter(), Pos2::new(x, r.top() + 41.0), &rm.text, crate::shade::medium(15.0), tone.ink(), r.right() - x - 18.0);
                    let done = Rect::from_min_size(Pos2::new(r.right() - 106.0, r.bottom() - 44.0), Vec2::new(92.0, 32.0));
                    let snooze = Rect::from_min_size(Pos2::new(done.left() - 146.0, done.top()), Vec2::new(138.0, 32.0));
                    for (rect, label, later) in [(snooze, "Snooze 10 min", true), (done, "Done", false)] {
                        let resp = ui.interact(rect, Id::new(("reminder", later)), Sense::click());
                        let (fill, ink) = if later { (tone.grey(if resp.hovered() { 56 } else { 40 }), tone.ink()) } else { (if resp.hovered() { p.primary.gamma_multiply(0.85) } else { p.primary }, p.on_primary) };
                        ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, crate::shade::medium(13.0), ink);
                        if resp.clicked() {
                            answered = Some(later);
                        }
                    }
                } else if let Some(version) = offer.as_ref() {
                    use crate::update::State;
                    let c = Pos2::new(r.left() + 32.0, r.top() + 32.0);
                    ui.painter().circle_filled(c, 18.0, p.primary);
                    ui.painter().text(c, Align2::CENTER_CENTER, "\u{E896}", icon_font(15.0), p.on_primary);
                    let x = r.left() + 62.0;
                    let title = format!("Monet {version}");
                    let under = match &news {
                        State::Downloading(_, done) => format!("Downloading\u{2026} {}%", (done * 100.0) as u32),
                        State::Installing => "Installing. Back in a moment.".to_owned(),
                        State::Failed(e, _) => e.clone(),
                        _ => "A new version is ready".to_owned(),
                    };
                    crate::sheets::line(ui.painter(), Pos2::new(x, r.top() + 22.0), &title, crate::shade::medium(15.0), tone.ink(), r.right() - x - 18.0);
                    crate::sheets::line(ui.painter(), Pos2::new(x, r.top() + 41.0), &under, crate::shade::text(11.5), tone.grey(170), r.right() - x - 18.0);
                    if let State::Downloading(_, done) = &news {
                        let track = Rect::from_min_max(Pos2::new(r.left() + 20.0, r.bottom() - 30.0), Pos2::new(r.right() - 20.0, r.bottom() - 24.0));
                        ui.painter().rect_filled(track, CornerRadius::same(3), tone.grey(60));
                        ui.painter().rect_filled(Rect::from_min_size(track.min, Vec2::new(track.width() * done, track.height())), CornerRadius::same(3), p.primary);
                    } else if !matches!(news, State::Installing) {
                        let go = Rect::from_min_size(Pos2::new(r.right() - 120.0, r.bottom() - 44.0), Vec2::new(106.0, 32.0));
                        let later = Rect::from_min_size(Pos2::new(go.left() - 92.0, go.top()), Vec2::new(84.0, 32.0));
                        let again = matches!(news, State::Failed(..));
                        for (rect, label, now_) in [(later, "Later", false), (go, if again { "Try again" } else { "Update" }, true)] {
                            let resp = ui.interact(rect, Id::new(("update-card", now_)), Sense::click());
                            let (fill, ink) = if now_ { (if resp.hovered() { p.primary.gamma_multiply(0.85) } else { p.primary }, p.on_primary) } else { (tone.grey(if resp.hovered() { 56 } else { 40 }), tone.ink()) };
                            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
                            ui.painter().text(rect.center(), Align2::CENTER_CENTER, label, crate::shade::medium(13.0), ink);
                            if resp.clicked() {
                                chose = Some(now_);
                            }
                        }
                    }
                } else if let Some(it) = heads.as_ref() {
                    // Heads-up notification.
                    let ic = Rect::from_center_size(Pos2::new(r.left() + 31.0, r.center().y), Vec2::splat(32.0));
                    match heads_icon.as_ref() {
                        Some(t) => {
                            ui.painter().image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            ui.painter().circle_filled(ic.center(), 16.0, p.primary);
                            ui.painter().text(ic.center(), Align2::CENTER_CENTER, "\u{EA8F}", icon_font(14.0), p.on_primary);
                        }
                    }
                    let x = ic.right() + 12.0;
                    let room = (body.right() - 18.0 - x).max(0.0);
                    let at = |dy: f32| Pos2::new(x, r.top() + dy);
                    crate::sheets::line(ui.painter(), at(16.0), &it.app, crate::shade::text(10.5), tone.grey(170), room);
                    crate::sheets::line(ui.painter(), at(31.0), &it.title, crate::shade::medium(13.0), tone.ink(), room);
                    crate::sheets::line(ui.painter(), at(47.0), &it.body.replace('\n', " "), crate::shade::text(11.0), tone.grey(150), room);
                } else if let Some(a) = alert {
                    let (glyph, label, col): (&str, String, Color32) = match a {
                        Alert::TimerDone => ("\u{E916}", "Focus session done".into(), p.primary),
                        Alert::CapsOn => ("\u{E765}", "Caps Lock on".into(), tone.ink()),
                        Alert::CapsOff => ("\u{E765}", "Caps Lock off".into(), tone.grey(150)),
                        Alert::Copied => ("\u{E8C8}", "Copied to clipboard".into(), tone.ink()),
                        Alert::Colour(c) => ("", format!("{} copied", crate::capture::hex(c)), tone.ink()),
                        Alert::TextCopied(n) => ("\u{E8E9}", if n == 1 { "Copied 1 line of text".into() } else { format!("Copied {n} lines of text") }, tone.ink()),
                        Alert::NoText => ("\u{E8E9}", "No text found there".into(), tone.grey(150)),
                        Alert::RecordFailed => ("\u{E783}", "Couldn't record".into(), tone.ink()),
                        Alert::Awake(on) => ("\u{E7F4}", if on { "Keep awake on".into() } else { "Keep awake off".into() }, if on { tone.ink() } else { tone.grey(150) }),
                    };
                    let c = Pos2::new(r.left() + 19.0, r.center().y);
                    if let Alert::Colour(rgb) = a {
                        ui.painter().circle_filled(c, 11.0, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
                        ui.painter().circle_stroke(c, 11.0, Stroke::new(1.5, tone.grey(90)));
                    } else {
                        ui.painter().circle_filled(c, 11.0, if a == Alert::TimerDone { p.primary } else { tone.grey(40) });
                    }
                    ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon_font(11.0), if a == Alert::TimerDone { p.on_primary } else { col });
                    ui.painter().text(Pos2::new(r.left() + 38.0, r.center().y), Align2::LEFT_CENTER, label, crate::shade::medium(12.5), col);
                } else if let Some((name, _, _)) = dl_done.as_ref() {
                    // Finished: the file's icon, its name, "Open".
                    let ic = Rect::from_center_size(Pos2::new(r.left() + 23.0, r.center().y), Vec2::splat(24.0));
                    match dl_icon.as_ref() {
                        Some(t) => {
                            ui.painter().image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            ui.painter().circle_filled(ic.center(), 12.0, p.primary);
                            ui.painter().text(ic.center(), Align2::CENTER_CENTER, "\u{E73E}", icon_font(11.0), p.on_primary);
                        }
                    }
                    let ours = dl_done.as_ref().is_some_and(|d| crate::record::folder().is_some_and(|f| d.1.starts_with(f)));
                    ui.painter().text(Pos2::new(r.left() + 42.0, r.center().y - 8.0), Align2::LEFT_CENTER, if ours { "Recording saved" } else { "Downloaded" }, crate::shade::text(10.5), p.primary);
                    crate::sheets::line(ui.painter(), Pos2::new(r.left() + 42.0, r.center().y + 8.0), name, crate::shade::medium(12.5), tone.ink(), (body.right() - 70.0 - r.left() - 42.0).max(0.0));
                    let chip = Rect::from_min_size(Pos2::new(body.right() - 60.0, r.center().y - 13.0), Vec2::new(52.0, 26.0));
                    ui.painter().rect_filled(chip, CornerRadius::same(13), p.primary);
                    ui.painter().text(chip.center(), Align2::CENTER_CENTER, "Open", crate::shade::medium(12.0), p.on_primary);
                } else if let Some(phase) = rec {
                    // Recording: a red dot, the time, and a button that stops it
                    // (or calls it off while it is still counting down).
                    use crate::record::Phase;
                    let red = record_red(tone.light);
                    let c = Pos2::new(r.left() + 17.0, r.center().y);
                    let label = match phase {
                        Phase::Counting(n) => {
                            ui.painter().circle_stroke(c, 5.0, Stroke::new(2.0, red));
                            format!("In {n}")
                        }
                        Phase::Recording(d) => {
                            let pulse = 0.65 + 0.35 * (ctx.input(|i| i.time) as f32 * 3.0).sin();
                            ui.painter().circle_filled(c, 5.5, red.gamma_multiply(pulse));
                            ctx.request_repaint_after(Duration::from_millis(33));
                            let s = d.as_secs();
                            if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
                        }
                        Phase::Saving => {
                            ui.painter().circle_filled(c, 5.5, tone.grey(150));
                            "Saving\u{2026}".into()
                        }
                    };
                    ui.painter().text(Pos2::new(c.x + 14.0, r.center().y), Align2::LEFT_CENTER, label, crate::shade::medium(12.5), tone.ink());
                    if phase != Phase::Saving {
                        let counting_down = matches!(phase, Phase::Counting(_));
                        let at = Pos2::new(body.right() - 12.0, r.center().y);
                        let resp = ui.interact(Rect::from_center_size(at, Vec2::splat(26.0)), Id::new("isl-rec-stop"), Sense::click());
                        let size = if resp.hovered() { 12.0 } else { 11.0 };
                        if counting_down {
                            ui.painter().circle_filled(at, size, tone.grey(44));
                            ui.painter().text(at, Align2::CENTER_CENTER, "\u{E711}", crate::shade::icon(10.0), tone.ink());
                        } else {
                            ui.painter().circle_filled(at, size, red);
                            ui.painter().rect_filled(Rect::from_center_size(at, Vec2::splat(8.0)), CornerRadius::same(2), Color32::WHITE);
                        }
                        if resp.clicked() {
                            crate::record::stop();
                        }
                        resp.on_hover_text(if counting_down { "Cancel" } else { "Stop recording" });
                    }
                } else if let Some(d) = dl_now.as_ref() {
                    // In progress: an indeterminate ring (browsers keep the total
                    // to themselves) and the size; the name and speed on hover.
                    let c = Pos2::new(r.left() + 17.0, r.center().y);
                    let spin = ctx.input(|i| i.time) as f32 * 4.0;
                    if d.chromium {
                        crate::island::logo_chrome(ui.painter(), c, 7.0);
                    } else {
                        crate::island::logo_download(ui.painter(), c, 7.0, &p);
                    }
                    ui.painter().circle_stroke(c, 10.5, Stroke::new(2.0, tone.grey(45)));
                    let pts: Vec<Pos2> = (0..20).map(|k| c + Vec2::angled(spin + k as f32 * 0.09) * 10.5).collect();
                    ui.painter().add(egui::Shape::line(pts, Stroke::new(2.0, p.primary)));
                    let mut stat = crate::downloads::size_text(d.size);
                    if peek && d.speed > 1000.0 {
                        stat = format!("{stat} · {}/s", crate::downloads::size_text(d.speed as u64));
                    }
                    if d.others > 0 {
                        stat = format!("+{} · {stat}", d.others);
                    }
                    let shown = ui.painter().text(Pos2::new(body.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, stat, crate::shade::text(11.0), p.primary);
                    if peek {
                        crate::sheets::line(ui.painter(), Pos2::new(c.x + 20.0, r.center().y), &d.name, crate::shade::medium(12.5), tone.ink(), (shown.left() - 10.0 - c.x - 20.0).max(0.0));
                    }
                    ctx.request_repaint_after(Duration::from_millis(33));
                } else if let Some((proj, secs, _)) = claude_note.as_ref() {
                    // Claude finished a run.
                    let c = Pos2::new(r.left() + 21.0, r.center().y);
                    crate::island::logo_claude(ui.painter(), c, 11.0, 1.0);
                    ui.painter().circle_filled(c + Vec2::new(8.0, 8.0), 6.0, Color32::from_rgb(0x3D, 0xA5, 0x5D));
                    ui.painter().text(c + Vec2::new(8.0, 8.0), Align2::CENTER_CENTER, "\u{E73E}", crate::shade::icon(7.0), Color32::WHITE);
                    ui.painter().text(Pos2::new(r.left() + 42.0, r.center().y - 8.0), Align2::LEFT_CENTER, "Claude finished", crate::shade::text(10.5), tone.clay());
                    let took = ui.painter().text(Pos2::new(body.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, crate::claude::duration(*secs), crate::shade::medium(12.5), tone.ink());
                    crate::sheets::line(ui.painter(), Pos2::new(r.left() + 42.0, r.center().y + 8.0), proj, crate::shade::medium(12.5), tone.ink(), (took.left() - 10.0 - r.left() - 42.0).max(0.0));
                } else if let Some(a) = claude_run.as_ref() {
                    // Claude is working: the time so far; the project and what
                    // is left on hover.
                    let c = Pos2::new(r.left() + 17.0, r.center().y);
                    let pulse = 0.55 + 0.45 * (ctx.input(|i| i.time) as f32 * 3.0).sin();
                    crate::island::logo_claude(ui.painter(), c, 9.0, pulse);
                    let left = a.typical.map(|t| t.saturating_sub(a.elapsed));
                    let right = match left {
                        Some(l) if l > 0 && peek => format!("{} · ~{} left", crate::claude::duration(a.elapsed), crate::claude::duration(l)),
                        Some(0) if peek => format!("{} · running long", crate::claude::duration(a.elapsed)),
                        _ => crate::claude::duration(a.elapsed),
                    };
                    let shown = ui.painter().text(Pos2::new(body.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, right, crate::shade::text(11.0), tone.clay());
                    let more = claude_sessions.len() - 1;
                    let mut room = shown.left() - 10.0;
                    if more > 0 {
                        let badge = Pos2::new(if peek { room - 10.0 } else { r.left() + 38.0 }, r.center().y);
                        ui.painter().circle_filled(badge, 8.5, Color32::from_rgb(0xD9, 0x77, 0x57));
                        let count = if peek { format!("+{more}") } else { (more + 1).to_string() };
                        ui.painter().text(badge, Align2::CENTER_CENTER, count, crate::shade::medium(10.0), Color32::WHITE);
                        room = badge.x - 14.0;
                    }
                    if peek {
                        crate::sheets::line(ui.painter(), Pos2::new(r.left() + 34.0, r.center().y), &a.name, crate::shade::medium(12.5), tone.ink(), (room - r.left() - 34.0).max(0.0));
                    }
                    ctx.request_repaint_after(Duration::from_millis(500));
                } else if let Some(tm) = timer {
                    let c = Pos2::new(r.left() + 17.0, r.center().y);
                    crate::island::ring(ui.painter(), c, 8.0, 2.5, 1.0 - tm.progress(), p.primary, tone.grey(55));
                    if peek {
                        ui.painter().text(Pos2::new(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, "Focus", crate::shade::medium(12.5), tone.ink());
                    }
                    ui.painter().text(Pos2::new(body.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, crate::island::mmss(tm.remaining()), crate::shade::bold(13.0), p.primary);
                    ctx.request_repaint_after(Duration::from_millis(250));
                } else if let Some(rm) = counting.as_ref() {
                    let c = Pos2::new(r.left() + 17.0, r.center().y);
                    crate::island::ring(ui.painter(), c, 8.0, 2.5, rm.left().as_secs_f32() / 3600.0, p.primary, tone.grey(55));
                    if peek {
                        crate::sheets::line(ui.painter(), Pos2::new(r.left() + 34.0, r.center().y), &rm.text, crate::shade::medium(12.5), tone.ink(), body.right() - r.left() - 94.0);
                    }
                    ui.painter().text(Pos2::new(body.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, crate::island::mmss(rm.left()), crate::shade::bold(13.0), p.primary);
                    ctx.request_repaint_after(Duration::from_millis(250));
                } else if now.active {
                    let art = Rect::from_center_size(Pos2::new(r.left() + 17.0, r.center().y), Vec2::splat(22.0));
                    match covers.1.as_ref() {
                        Some(t) => {
                            egui::Image::new(t).corner_radius(7).paint_at(ui, art);
                        }
                        None => {
                            ui.painter().text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", crate::shade::icon(13.0), p.primary);
                        }
                    }
                    // The title only once there is room for it.
                    let room = body.right() - 44.0 - art.right() - 9.0;
                    if room > 60.0 {
                        let txt = if now.artist.is_empty() { now.title.clone() } else { format!("{} · {}", now.title, now.artist) };
                        crate::sheets::line(ui.painter(), Pos2::new(art.right() + 9.0, r.center().y), &txt, crate::shade::text(12.0), tone.ink(), room);
                    }
                    crate::island::visualiser(ui, Pos2::new(body.right() - 13.0, r.center().y), peak, now.playing, p.primary);
                } else {
                    // Idle: clock, and the temperature when known.
                    match weather.as_ref() {
                        Some(wx) => {
                            ui.painter().text(Pos2::new(r.left() + 14.0, r.center().y), Align2::LEFT_CENTER, clock_text(), crate::shade::medium(13.0), tone.ink());
                            ui.painter().text(Pos2::new(body.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, format!("{}°", wx.temp), crate::shade::medium(13.0), tone.ink());
                            crate::island::weather_icon(ui.painter(), Pos2::new(body.right() - 39.0, r.center().y), 8.0, wx.code, &p);
                        }
                        None => {
                            ui.painter().text(Pos2::new(body.center().x, r.center().y), Align2::CENTER_CENTER, clock_text(), crate::shade::medium(13.0), tone.ink());
                        }
                    }
                }
            });
        });
        self.icon_loader = icon_loader;
        // egui keeps the last pointer position after the pointer leaves a
        // window, so judge hover by the real cursor.
        {
            let (cx, cy) = shell::cursor();
            let ppp = ctx.pixels_per_point().max(0.5);
            let (cx, cy) = (cx / ppp, cy / ppp);
            hovered = interactive && cx >= pill.left() - 4.0 && cx <= pill.right() + 4.0 && cy <= 6.0 + h + 6.0;
            if drag_started {
                self.island.drag = Some((cx, cx_pill - sw / 2.0));
            }
            let max = (sw / 2.0 - 6.0 - w / 2.0).max(0.0);
            if drag_moved && let Some((x0, off0)) = self.island.drag {
                self.island_x = (off0 + cx - x0).clamp(-max, max);
                hovered = true;
            }
            if (drag_stopped || !shell::left_button_down()) && self.island.drag.take().is_some() {
                // Snap into the corners and to the centre. A corner is stored as
                // the screen edge, so a pill of any width hugs it.
                if self.island_x.abs() > max - 48.0 {
                    self.island_x = (sw / 2.0).copysign(self.island_x);
                } else if self.island_x.abs() < 28.0 {
                    self.island_x = 0.0;
                }
                let mut c = apps::load_config();
                c.island_x = self.island_x;
                apps::save_config(&c);
            }
        }
        if dragging && !self.island.expanded {
            self.island.expanded = true;
            self.island.tab = Tab::Tray;
        }
        if dragging {
            self.island.tab = Tab::Tray;
            self.island.left_at = None;
        }
        if !dropped.is_empty() {
            for f in dropped {
                if !self.island.tray.contains(&f) {
                    self.island.tray.push(f);
                }
            }
            save_tray(&self.island.tray);
        }
        if let Some(f) = open_file {
            shell::open(&f.to_string_lossy());
        }
        if let Some(i) = remove_file {
            self.island.tray.remove(i);
            save_tray(&self.island.tray);
        }
        if clear_tray {
            self.island.tray.clear();
            save_tray(&self.island.tray);
        }
        // The level slider: apply what was dragged and keep it up while in use.
        if let Some((kind @ (0 | 1), value, _)) = self.hud {
            let mut value = value;
            if let Some(v) = hud_set {
                value = v;
                if kind == 0 {
                    self.vol_target = Some((v, false, Instant::now()));
                    self.system.send(crate::system::Cmd::Volume(v));
                } else {
                    self.system.send(crate::system::Cmd::Brightness(v));
                }
            }
            if hud_mute && kind == 0 {
                let st = self.system.state.lock().map(|s| *s).unwrap_or_default();
                let muted = !self.vol_target.filter(|t| t.2.elapsed() < Duration::from_millis(1500)).map_or(st.muted, |t| t.1);
                let level = self.vol_target.map_or(st.volume, |t| t.0);
                self.vol_target = Some((level, muted, Instant::now()));
                value = if muted { 0.0 } else { level };
                self.system.send(crate::system::Cmd::ToggleMute);
            }
            if let Some(hud) = self.hud.as_mut() {
                hud.1 = value;
                if hovered || hud_held || hud_set.is_some() || hud_mute {
                    hud.2 = Instant::now();
                }
            }
        }
        // Collapse once the pointer has been away a moment.
        if self.island.expanded {
            if hovered || dragging {
                self.island.left_at = None;
            } else {
                let at = *self.island.left_at.get_or_insert_with(Instant::now);
                if at.elapsed() > Duration::from_millis(1400) && !self.island.query_focused(ctx) && std::env::var_os("MONET_ISLAND").is_none() {
                    self.island.expanded = false;
                    self.island.results_open = false;
                    self.island.left_at = None;
                }
            }
        }
        match chose {
            Some(true) => crate::update::install(),
            Some(false) => {
                if let Some((v, _)) = self.island.offer.take() {
                    self.update_skipped = v.clone();
                    let mut c = apps::load_config();
                    c.update_skipped = v;
                    apps::save_config(&c);
                }
            }
            None => {}
        }
        if let Some(snooze) = answered
            && let Some((r, _)) = self.island.ringing.take()
        {
            crate::reminders::remove(&r);
            if snooze {
                crate::reminders::add(600, &r.text);
            }
        }
        // A counting reminder opens the launcher's list, where it can be
        // cancelled.
        if bubble_click == Some(isl::Act::Reminder) {
            bubble_click = None;
            if !self.launcher.open {
                self.toggle_launcher();
            }
            self.launcher.query = "remind".to_owned();
        }
        if toggle {
            self.island.expanded = true;
            // Open on what matters now.
            self.island.tab = if self.island.timer.is_some_and(|t| t.running()) { Tab::Timer } else if now.active { Tab::Media } else { self.island.tab };
        }
        if let Some(a) = bubble_click {
            self.island.expanded = true;
            self.island.tab = match a {
                isl::Act::Claude | isl::Act::Record => Tab::System,
                isl::Act::Timer | isl::Act::Reminder => Tab::Timer,
                isl::Act::Media => Tab::Media,
                isl::Act::Download { .. } => Tab::Tray,
            };
        }
        if open_settings {
            self.settings_win = Some(0);
            self.settings_front = 20;
        }
        if open_shade {
            self.headsup = None;
            self.panel_closed_at = Instant::now() - Duration::from_secs(10);
            if !self.panel_open {
                self.toggle_panel();
            }
        }
        for c in send {
            self.media.send(c);
        }
        for c in lib_send {
            self.library.send(c);
        }
        if self.island.query != self.island.sent_query {
            self.island.sent_query = self.island.query.clone();
            self.media.send(Cmd::Search(self.island.query.clone()));
            self.island.results_open = !self.island.query.trim().is_empty();
        }
    }

    /// Monet's own settings window (a normal, movable window).
    fn settings_window(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let (w, h) = (820.0, 580.0);
        let builder = ViewportBuilder::default()
            .with_title("Monet settings")
            .with_icon(app_icon())
            .with_visible(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([(sw - w) / 2.0, (sh - h) / 2.0]);
        let mut page = self.settings_win.unwrap_or(0);
        let mut look = self.look.clone();
        let mut close = false;
        let mut out = crate::settings::Out::default();
        let lib = self.library.snapshot();
        // Somewhere it was dragged to is none of the three, so no chip lights up.
        let corner = screen(ctx).0 / 2.0 - 1.0;
        let x = self.island_x;
        let place = if x >= corner { "right" } else if x <= -corner { "left" } else if x.abs() <= 1.0 { "centre" } else { "" };
        let vals = (self.config_autohide.clone(), self.island_autohide, self.claude_activity, place);
        let wall = self.wall_seed;
        let widgets = self.board.on.clone();
        let check_updates = self.check_updates;
        let alt_tab = self.alt_tab;
        let (island_theme, clock_style, clock_seconds, clock_24h) = (self.island_theme.clone(), self.clock_style.clone(), self.clock_seconds, self.clock_24h);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-settings"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            show_when_ready(&ctx);
            shell::title_colors("Monet settings", p.container_low, p.on_surface);
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let v = crate::settings::Values { alt_tab, check_updates, autohide: &vals.0, island_autohide: vals.1, island_place: vals.3, claude_activity: vals.2, island_theme: &island_theme, clock_style: &clock_style, clock_seconds, clock_24h, library: &lib, widgets: &widgets };
                out = crate::settings::show(ui, &p, &mut page, &mut look, wall, &v);
            });
        });
        self.settings_win = if close { None } else { Some(page) };
        if self.settings_front > 0 {
            self.settings_front -= 1;
            if shell::force_foreground("Monet settings") {
                self.settings_front = 0;
            }
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        if out.look_changed && look != self.look {
            self.look = look;
            self.look.save();
            self.restyle();
        }
        // Read only when something changes: this runs on every frame.
        let touched = out.autohide.is_some() || out.island_autohide.is_some() || out.claude_activity.is_some() || out.widgets.is_some() || out.tidy_widgets || out.island_place.is_some()
            || out.alt_tab.is_some() || out.check_updates.is_some() || out.island_theme.is_some() || out.clock_style.is_some() || out.clock_seconds.is_some() || out.clock_24h.is_some();
        let mut c = if touched { apps::load_config() } else { apps::Config::default() };
        let mut dirty = false;
        if let Some(a) = out.autohide {
            c.autohide = a.clone();
            self.config_autohide = a;
            dirty = true;
        }
        if let Some(a) = out.island_autohide {
            c.island_autohide = a;
            self.island_autohide = a;
            dirty = true;
        }
        if let Some(a) = out.alt_tab {
            // The keyboard helper rereads this within a few seconds.
            c.alt_tab = a;
            self.alt_tab = a;
            dirty = true;
        }
        if let Some(a) = out.check_updates {
            c.check_updates = a;
            self.check_updates = a;
            dirty = true;
        }
        if let Some(a) = out.claude_activity {
            c.claude_activity = a;
            self.claude_activity = a;
            dirty = true;
        }
        if let Some(a) = out.island_theme {
            c.island_theme = a.clone();
            self.island_theme = a;
            dirty = true;
        }
        if let Some(a) = out.clock_style {
            c.clock_style = a.clone();
            self.clock_style = a;
            dirty = true;
        }
        if let Some(a) = out.clock_seconds {
            c.clock_seconds = a;
            self.clock_seconds = a;
            dirty = true;
        }
        if let Some(a) = out.clock_24h {
            c.clock_24h = a;
            self.clock_24h = a;
            TWELVE_HOUR.store(!a, Ordering::Relaxed);
            dirty = true;
        }
        if let Some(w) = out.widgets {
            c.widgets = w.clone();
            self.board.on = w;
            dirty = true;
        }
        if out.tidy_widgets {
            c.widget_pos.clear();
            self.board.tidy();
            dirty = true;
        }
        if out.tour {
            self.tour = Some(crate::welcome::Tour { page: 0 });
            self.settings_win = None;
        }
        if let Some(place) = out.island_place.as_deref() {
            // A corner is stored as the screen edge.
            let half = screen(ctx).0 / 2.0;
            self.island_x = match place { "left" => -half, "right" => half, _ => 0.0 };
            c.island_x = self.island_x;
            dirty = true;
        }
        if dirty {
            apps::save_config(&c);
        }
        if out.windows_settings {
            shell::open("ms-settings:");
        }
        if out.unhide_apps {
            crate::launcher::unhide_all();
            self.launcher.items = crate::launcher::scan();
        }
        for cmd in out.lib {
            self.library.send(cmd);
        }
    }

    /// The widgets on the wallpaper.
    fn widgets(&mut self, ctx: &egui::Context) {
        for c in self.board.take_commands() {
            self.media.send(c);
        }
        if self.board.take_settings() {
            self.settings_win = Some(3);
            self.settings_front = 20;
        }
        // A click on the clock moves on to the next style.
        if self.board.take_next_clock() {
            let at = crate::widgets::CLOCKS.iter().position(|c| c.0 == self.clock_style).unwrap_or(0);
            self.clock_style = crate::widgets::CLOCKS[(at + 1) % crate::widgets::CLOCKS.len()].0.to_owned();
            let mut c = apps::load_config();
            c.clock_style = self.clock_style.clone();
            apps::save_config(&c);
        }
        if self.board.on.is_empty() {
            return;
        }
        let sys = self.system.state.lock().map(|s| (s.battery, s.charging)).unwrap_or_default();
        let stats = self.live.stats();
        let mut d = crate::widgets::Data {
            palette: Some(self.pal()),
            weather: self.live.weather(),
            battery: sys.0,
            charging: sys.1,
            cpu: stats.cpu,
            ram: stats.ram,
            cover: self.covers.1.clone(),
            clock_style: self.clock_style.clone(),
            clock_seconds: self.clock_seconds,
            clock_24h: self.clock_24h,
            next: up_next(),
            agenda: crate::agenda::revision(),
            ..Default::default()
        };
        if let Ok(n) = self.media.now.lock() {
            d.song = n.title.clone();
            d.artist = n.artist.clone();
            d.playing = n.playing;
            d.active = n.active;
            d.progress = if n.duration > 0.0 { n.position_now() / n.duration } else { 0.0 };
        }
        self.board.show(ctx, screen(ctx), d);
    }

    /// The first-run tour.
    fn welcome(&mut self, ctx: &egui::Context) {
        let Some(mut tour) = self.tour.take() else { return };
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let size = crate::welcome::SIZE;
        let at = Pos2::new((sw - size.x) / 2.0, (sh - size.y) / 2.0);
        let builder = ViewportBuilder::default()
            .with_title("Monet welcome")
            .with_icon(app_icon())
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_inner_size(size)
            .with_position(at);
        let mut look = self.look.clone();
        let wall = self.wall_seed;
        let v = crate::welcome::Values { widgets: !self.board.on.is_empty(), island_autohide: self.island_autohide };
        let mut out = crate::welcome::Out::default();
        crate::settings::logo(ctx);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-welcome"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet welcome");
            show_when_ready(&ctx);
            place(&ctx, "welcome", at, Some(size));
            let close = ctx.input(|i| i.viewport().close_requested());
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                out = crate::welcome::show(ui, &p, &mut tour, &mut look, wall, &v);
            });
            out.done |= close;
        });
        if out.look_changed && look != self.look {
            self.look = look;
            self.look.save();
            self.restyle();
        }
        if out.done || out.widgets.is_some() || out.island_autohide.is_some() {
            let mut c = apps::load_config();
            if let Some(on) = out.widgets {
                c.widgets = if on { apps::default_widgets() } else { Vec::new() };
                self.board.on = c.widgets.clone();
            }
            if let Some(on) = out.island_autohide {
                c.island_autohide = on;
                self.island_autohide = on;
            }
            c.welcomed |= out.done;
            apps::save_config(&c);
        }
        if !out.done {
            self.tour = Some(tour);
        }
    }

    fn toggle_launcher(&mut self) {
        if self.launcher.open {
            self.launcher.open = false;
            return;
        }
        // Rescan on every open: new installs show up, and Store apps arrive
        // once the background Start-menu query has finished.
        self.launcher.items = crate::launcher::scan();
        self.launcher.scanned = true;
        crate::launcher::refresh_store();
        self.launcher.recent = crate::launcher::recent_files();
        self.launcher.prev_fg = shell::foreground_app();
        self.launcher.snippets = crate::emoji::snippets::all();
        self.launcher.clips_at = None;
        self.launcher.open = true;
        self.launcher.opened_at = Some(Instant::now());
        self.launcher.was_focused = false;
        self.launcher.query.clear();
        self.launcher.selected = 0;
        self.launcher.mode = crate::launcher::Mode::All;
        self.panel_open = false;
    }

    /// The Downloads stack opened: a grid of the newest files above the dock.
    /// The colour picker and "copy text" overlay: a frozen screenshot over
    /// the whole screen with a loupe, or a region to drag.
    fn grab_screen(&mut self, ctx: &egui::Context) {
        // OCR results arrive from a worker thread.
        if let Some(rx) = &self.ocr_rx {
            match rx.try_recv() {
                Ok(r) => {
                    self.ocr_rx = None;
                    let text = r.unwrap_or_default();
                    let text = text.trim();
                    if text.is_empty() {
                        self.island.alert = Some((Alert::NoText, Instant::now()));
                    } else {
                        crate::clipboard::set_text(text);
                        self.island.alert = Some((Alert::TextCopied(text.lines().count().min(999) as u16), Instant::now()));
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(60)),
                Err(_) => self.ocr_rx = None,
            }
        }
        if let Some((kind, t)) = self.grab_pending {
            // Let the shade slide off the screen first.
            if t.elapsed() < Duration::from_millis(380) {
                ctx.request_repaint_after(Duration::from_millis(40));
                return;
            }
            self.grab_pending = None;
            if let Some(shot) = crate::capture::screen() {
                self.grab = Some(Overlay { kind, shot, tex: None, opened: Instant::now() });
            }
        }
        if self.grab.is_none() {
            return;
        }
        // The overlay is drawn within the main window's frame: keep that
        // ticking so the overlay sees every pointer move.
        ctx.request_repaint();
        let p = self.pal();
        let ov = self.grab.as_mut().unwrap();
        let ppp = ctx.pixels_per_point();
        let size = Vec2::new(ov.shot.w as f32 / ppp, ov.shot.h as f32 / ppp);
        if ov.tex.is_none() {
            let img = egui::ColorImage::from_rgba_unmultiplied([ov.shot.w, ov.shot.h], &ov.shot.rgba);
            ov.tex = Some(ctx.load_texture("monet-grab", img, egui::TextureOptions::NEAREST));
        }
        let tex = ov.tex.clone().unwrap();
        let kind = ov.kind;
        let opened = ov.opened;
        let mut done = false;
        let mut picked: Option<[u8; 3]> = None;
        let mut region: Option<Rect> = None;
        let shot = &ov.shot;
        let builder = ViewportBuilder::default()
            .with_title("Monet grab")
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size(size)
            .with_position([0.0, 0.0]);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-grab"), builder, |vui, _| {
            let vctx = vui.ctx().clone();
            shell::clean_window("Monet grab");
            if opened.elapsed() < Duration::from_millis(400) {
                shell::force_foreground("Monet grab");
                vctx.request_repaint();
            }
            let vppp = vctx.pixels_per_point();
            if vctx.input(|i| i.key_pressed(egui::Key::Escape) || i.viewport().close_requested() || i.pointer.secondary_clicked()) {
                done = true;
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show_inside(vui, |ui| {
                let full = Rect::from_min_size(Pos2::ZERO, size);
                ui.painter().image(tex.id(), full, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                let resp = ui.interact(full, Id::new("grab-area"), Sense::click_and_drag());
                vctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                let pointer = vctx.pointer_latest_pos();
                let hint = match kind {
                    Grab::Pick => "Click to copy a colour  \u{00B7}  Esc to cancel",
                    Grab::Text => "Drag over text to copy it  \u{00B7}  Esc to cancel",
                };
                match kind {
                    Grab::Pick => {
                        if let Some(pos) = pointer {
                            let (px, py) = ((pos.x * vppp) as i32, (pos.y * vppp) as i32);
                            // A 13x13 pixel loupe beside the cursor.
                            let cells = 13;
                            let cell = 10.0;
                            let side = cells as f32 * cell;
                            let mut at = pos + Vec2::new(24.0, 24.0);
                            if at.x + side > size.x - 8.0 {
                                at.x = pos.x - 24.0 - side;
                            }
                            if at.y + side + 44.0 > size.y - 8.0 {
                                at.y = pos.y - 24.0 - side - 44.0;
                            }
                            let lens = Rect::from_min_size(at, Vec2::splat(side));
                            let painter = ui.painter();
                            painter.rect_filled(lens.expand(5.0), CornerRadius::same(18), p.container_high);
                            for j in 0..cells {
                                for i in 0..cells {
                                    let c = shot.pixel(px + i - cells / 2, py + j - cells / 2).unwrap_or([0, 0, 0]);
                                    let r = Rect::from_min_size(at + Vec2::new(i as f32 * cell, j as f32 * cell), Vec2::splat(cell));
                                    let round = CornerRadius {
                                        nw: if i == 0 && j == 0 { 14 } else { 0 },
                                        ne: if i == cells - 1 && j == 0 { 14 } else { 0 },
                                        sw: if i == 0 && j == cells - 1 { 14 } else { 0 },
                                        se: if i == cells - 1 && j == cells - 1 { 14 } else { 0 },
                                    };
                                    painter.rect_filled(r, round, Color32::from_rgb(c[0], c[1], c[2]));
                                }
                            }
                            let mid = Rect::from_min_size(at + Vec2::splat((cells / 2) as f32 * cell), Vec2::splat(cell));
                            painter.rect_stroke(mid.expand(1.0), CornerRadius::same(2), Stroke::new(2.0, Color32::WHITE), egui::StrokeKind::Outside);
                            painter.rect_stroke(mid.expand(2.5), CornerRadius::same(3), Stroke::new(1.0, Color32::BLACK), egui::StrokeKind::Outside);
                            let c = shot.pixel(px, py).unwrap_or([0, 0, 0]);
                            let pill = Rect::from_min_size(Pos2::new(lens.left() - 5.0, lens.bottom() + 12.0), Vec2::new(side + 10.0, 34.0));
                            painter.rect_filled(pill, CornerRadius::same(17), p.container_high);
                            painter.circle_filled(Pos2::new(pill.left() + 18.0, pill.center().y), 9.0, Color32::from_rgb(c[0], c[1], c[2]));
                            painter.circle_stroke(Pos2::new(pill.left() + 18.0, pill.center().y), 9.0, Stroke::new(1.0, p.outline));
                            painter.text(Pos2::new(pill.left() + 34.0, pill.center().y), Align2::LEFT_CENTER, crate::capture::hex(c), crate::shade::medium(14.0), p.on_surface);
                            if resp.clicked() {
                                picked = Some(c);
                                done = true;
                            }
                            vctx.request_repaint();
                        }
                    }
                    Grab::Text => {
                        // egui forgets the press origin on release: keep the
                        // last selection to read on drag_stopped.
                        let key = Id::new("grab-sel");
                        let sel = match (resp.interact_pointer_pos().or(pointer), vctx.input(|i| i.pointer.press_origin())) {
                            (Some(a), Some(b)) if resp.dragged() => {
                                let r = Rect::from_two_pos(a, b);
                                vctx.data_mut(|d| d.insert_temp(key, r));
                                Some(r)
                            }
                            _ if resp.drag_stopped() => vctx.data_mut(|d| {
                                let r = d.get_temp::<Rect>(key);
                                d.remove::<Rect>(key);
                                r
                            }),
                            _ => None,
                        };
                        let dim = Color32::from_black_alpha(140);
                        ui.painter().rect_filled(full, CornerRadius::ZERO, dim);
                        match sel {
                            Some(r) => {
                                let painter = ui.painter();
                                // The selection shows the screen undimmed.
                                let uv = Rect::from_min_max(Pos2::new(r.left() / size.x, r.top() / size.y), Pos2::new(r.right() / size.x, r.bottom() / size.y));
                                painter.image(tex.id(), r, uv, Color32::WHITE);
                                painter.rect_stroke(r, CornerRadius::same(6), Stroke::new(2.0, p.primary), egui::StrokeKind::Outside);
                                if resp.drag_stopped() {
                                    region = Some(r);
                                    done = true;
                                }
                            }
                            None => {}
                        }
                        vctx.request_repaint();
                    }
                }
                // The hint pill near the top.
                let font = crate::shade::medium(13.5);
                let w = ui.painter().layout_no_wrap(hint.into(), font.clone(), p.on_surface).size().x + 36.0;
                let pill = Rect::from_center_size(Pos2::new(size.x / 2.0, 64.0), Vec2::new(w, 38.0));
                ui.painter().rect_filled(pill, CornerRadius::same(19), p.container_high);
                ui.painter().text(pill.center(), Align2::CENTER_CENTER, hint, font, p.on_surface);
            });
        });
        if let Some(c) = picked {
            crate::clipboard::set_text(&crate::capture::hex(c));
            self.island.alert = Some((Alert::Colour(c), Instant::now()));
        }
        if let Some(r) = region {
            let s = &self.grab.as_ref().unwrap().shot;
            let crop = s.crop((r.left() * ppp).max(0.0) as usize, (r.top() * ppp).max(0.0) as usize, (r.right() * ppp) as usize, (r.bottom() * ppp) as usize);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(crate::capture::ocr(&crop));
            });
            self.ocr_rx = Some(rx);
        }
        if done {
            self.grab = None;
        }
    }

    fn stack(&mut self, ctx: &egui::Context) {
        let Some((opened, mut focused)) = self.stack_open else { return };
        if self.panel_open || self.launcher.open {
            self.stack_open = None;
            return;
        }
        let p = self.pal();
        let (_, at, ppp) = self.popup_home;
        let (sw, sh) = (at.width / ppp, at.height / ppp);
        let origin = Vec2::new(at.left / ppp, at.top / ppp);
        let cols = 4usize;
        let rows = self.downloads.len().div_ceil(cols).clamp(1, 3);
        let (w, h) = (cols as f32 * 104.0 + 36.0, rows as f32 * 112.0 + 92.0);
        let x = (self.stack_x - w / 2.0).clamp(12.0, sw - w - 12.0);
        let y = sh - DOCK_H - h + 18.0;
        let builder = ViewportBuilder::default()
            .with_title("Monet downloads")
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position(Pos2::new(x, y) + origin);
        let files = self.downloads.clone();
        let mut icons: Vec<Option<TextureHandle>> = files.iter().map(|f| self.icon(ctx, &f.path)).collect();
        let mut close = false;
        let mut open: Option<PathBuf> = None;
        let mut reveal: Option<PathBuf> = None;
        let mut open_folder = false;
        let enter = crate::motion::spring(ctx, Id::new("stack-enter"), if on_screen(ctx, "monet-downloads") { 1.0 } else { 0.0 }, crate::motion::DEFAULT);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-downloads"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet downloads");
            show_when_ready(vui.ctx());
            place(&ctx, "downloads", Pos2::new(x, y) + origin, Some(Vec2::new(w, h)));
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            if ctx.input(|i| i.viewport().focused == Some(true)) {
                focused = true;
            } else if focused && !egui::Popup::is_any_open(&ctx) {
                close = true;
            } else if opened.elapsed() < Duration::from_millis(1000) {
                shell::force_foreground("Monet downloads");
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect().shrink(6.0);
                let r = Rect::from_min_max(r.min + Vec2::new(0.0, (1.0 - enter) * 16.0), r.max);
                for k in 1..=3 {
                    ui.painter().rect_filled(r.expand(k as f32 * 2.0), CornerRadius::same(28 + k * 2), Color32::from_black_alpha(14));
                }
                ui.painter().rect_filled(r, CornerRadius::same(28), p.container);
                ui.painter().text(r.left_top() + Vec2::new(24.0, 30.0), Align2::LEFT_CENTER, "Downloads", crate::shade::bold(18.0), p.on_surface);
                let btn = Rect::from_min_size(Pos2::new(r.right() - 126.0, r.top() + 12.0), Vec2::new(110.0, 36.0));
                let b = ui.interact(btn, Id::new("stack-folder"), Sense::click());
                ui.painter().rect_filled(btn, CornerRadius::same(18), if b.hovered() { p.primary } else { p.secondary_container });
                let ink = if b.hovered() { p.on_primary } else { p.on_secondary_container };
                ui.painter().text(btn.left_center() + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, "\u{E8DA}", icon_font(13.0), ink);
                ui.painter().text(btn.left_center() + Vec2::new(36.0, 0.0), Align2::LEFT_CENTER, "Open folder", crate::shade::medium(12.5), ink);
                if b.clicked() {
                    open_folder = true;
                }
                if files.is_empty() {
                    ui.painter().text(r.center() + Vec2::new(0.0, 20.0), Align2::CENTER_CENTER, "Nothing downloaded yet", crate::shade::text(14.0), p.on_variant);
                }
                for (k, f) in files.iter().take(cols * 3).enumerate() {
                    let cell = Rect::from_min_size(Pos2::new(r.left() + 12.0 + (k % cols) as f32 * 104.0, r.top() + 60.0 + (k / cols) as f32 * 112.0), Vec2::new(100.0, 106.0));
                    let id = Id::new(("stack-file", k));
                    let resp = ui.interact(cell, id, Sense::click());
                    let hover = crate::motion::spring(&ctx, id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                    if hover > 0.01 {
                        ui.painter().rect_filled(cell, CornerRadius::same(18), p.secondary_container.gamma_multiply(hover));
                    }
                    let ir = Rect::from_center_size(Pos2::new(cell.center().x, cell.top() + 34.0), Vec2::splat(44.0 + 4.0 * hover));
                    match icons.get_mut(k).and_then(|t| t.take()) {
                        Some(t) => {
                            ui.painter().image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            ui.painter().text(ir.center(), Align2::CENTER_CENTER, if f.size == 0 { "\u{E8B7}" } else { "\u{E8A5}" }, icon_font(30.0), p.on_variant);
                        }
                    }
                    ui.painter().text(Pos2::new(cell.center().x, cell.top() + 66.0), Align2::CENTER_TOP, clip(&f.name, 13), crate::shade::text(12.0), p.on_surface);
                    let age = ago(f.modified.elapsed().unwrap_or_default());
                    let sub = if f.size > 0 { format!("{} · {age}", crate::downloads::size_text(f.size)) } else { age };
                    ui.painter().text(Pos2::new(cell.center().x, cell.top() + 84.0), Align2::CENTER_TOP, clip(&sub, 18), crate::shade::text(10.5), p.on_variant);
                    if resp.clicked() {
                        open = Some(f.path.clone());
                    }
                    resp.on_hover_text(&f.name).context_menu(|ui| {
                        if ui.button("Open").clicked() {
                            open = Some(f.path.clone());
                            ui.close();
                        }
                        if ui.button("Show in folder").clicked() {
                            reveal = Some(f.path.clone());
                            ui.close();
                        }
                    });
                }
            });
        });
        if let Some(f) = open {
            shell::open(&f.to_string_lossy());
            close = true;
        }
        if let Some(f) = reveal {
            crate::downloads::reveal(&f);
            close = true;
        }
        if open_folder {
            if let Some(d) = crate::downloads::folder() {
                shell::open(&d.to_string_lossy());
            }
            close = true;
        }
        self.stack_open = if close { None } else { Some((opened, focused)) };
    }

    /// Live thumbnails of the hovered app's windows, above its dock icon.
    fn previews(&mut self, ctx: &egui::Context) {
        let (k, at, ppp) = self.popup_home;
        let gone = self.panel_open || self.launcher.open || !self.docks.get(k).is_some_and(|d| d.visible);
        let Some((exe, anchor)) = self.preview.clone().filter(|_| !gone) else {
            self.preview = None;
            self.thumbs.clear();
            return;
        };
        let Some(entry) = self.entries.iter().find(|e| e.exe == exe).cloned() else {
            self.preview = None;
            self.thumbs.clear();
            return;
        };
        if entry.windows.is_empty() {
            self.preview = None;
            self.thumbs.clear();
            return;
        }
        let p = self.pal();
        let (sw, sh) = (at.width / ppp, at.height / ppp);
        let origin = Vec2::new(at.left / ppp, at.top / ppp);
        // As many cards as fit the screen (at high scaling fewer do).
        let n = entry.windows.len().min(5).min((((sw - 38.0) / 242.0) as usize).max(1));
        let (card_w, thumb_h) = (232.0, 136.0);
        let (w, h) = (n as f32 * (card_w + 10.0) + 22.0, thumb_h + 70.0);
        let x = (anchor - w / 2.0).clamp(8.0, (sw - w - 8.0).max(8.0));
        let y = sh - DOCK_H - h + 14.0;
        // Close once the pointer has left both the icon and the previews for a moment.
        let (cx, cy) = shell::cursor();
        let (cx, cy) = ((cx - at.left) / ppp, (cy - at.top) / ppp);
        if cx >= x && cx <= x + w && cy >= y && cy <= y + h {
            self.preview_seen = Instant::now();
        }
        if self.preview_seen.elapsed() > Duration::from_millis(350) {
            self.preview = None;
            self.thumbs.clear();
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(33));
        let builder = ViewportBuilder::default()
            .with_title("Monet previews")
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position(Pos2::new(x, y) + origin);
        let mut focus: Option<isize> = None;
        let mut close_win: Option<isize> = None;
        let icon = self.icon(ctx, &exe);
        let mut items: Vec<(isize, [i32; 4], u8)> = Vec::new();
        let sizes: Vec<Option<(f32, f32)>> = entry.windows.iter().map(|win| self.thumbs.source_size(win.hwnd)).collect();
        let enter = crate::motion::spring(ctx, Id::new(("preview-enter", exe.to_string_lossy().to_string())), if on_screen(ctx, "monet-previews") { 1.0 } else { 0.0 }, crate::motion::FAST);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-previews"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet previews");
            show_when_ready(vui.ctx());
            shell::make_noactivate("Monet previews");
            place(&ctx, "previews", Pos2::new(x, y) + origin, Some(Vec2::new(w, h)));
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect().shrink(6.0);
                let r = Rect::from_min_max(r.min + Vec2::new(0.0, (1.0 - enter) * 12.0), r.max);
                for k in 1..=3 {
                    ui.painter().rect_filled(r.expand(k as f32 * 2.0), CornerRadius::same(28 + k * 2), Color32::from_black_alpha(14));
                }
                ui.painter().rect_filled(r, CornerRadius::same(28), p.container);
                for (k, win) in entry.windows.iter().take(n).enumerate() {
                    let card = Rect::from_min_size(Pos2::new(r.left() + 10.0 + k as f32 * (card_w + 10.0), r.top() + 10.0), Vec2::new(card_w, r.height() - 20.0));
                    let id = Id::new(("preview-card", win.hwnd));
                    let resp = ui.interact(card, id, Sense::click());
                    let hover = crate::motion::spring(&ctx, id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                    ui.painter().rect_filled(card, CornerRadius::same(20), crate::shade::mix(p.container, p.secondary_container, 0.35 + 0.65 * hover));
                    // Title row: app icon, window title, close.
                    let row_y = card.top() + 22.0;
                    if let Some(t) = &icon {
                        ui.painter().image(t.id(), Rect::from_center_size(Pos2::new(card.left() + 22.0, row_y), Vec2::splat(18.0)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    ui.painter().text(Pos2::new(card.left() + 38.0, row_y), Align2::LEFT_CENTER, clip(&win.title, 24), crate::shade::medium(12.5), p.on_surface);
                    let xr = Rect::from_center_size(Pos2::new(card.right() - 20.0, row_y), Vec2::splat(24.0));
                    let xresp = ui.interact(xr, id.with("x"), Sense::click());
                    if hover > 0.05 || xresp.hovered() {
                        ui.painter().circle_filled(xr.center(), 12.0, if xresp.hovered() { p.error } else { p.container_highest.gamma_multiply(hover) });
                        ui.painter().text(xr.center(), Align2::CENTER_CENTER, "\u{E711}", icon_font(10.0), if xresp.hovered() { Color32::WHITE } else { p.on_surface.gamma_multiply(hover) });
                    }
                    if xresp.clicked() {
                        close_win = Some(win.hwnd);
                    } else if resp.clicked() {
                        focus = Some(win.hwnd);
                    }
                    // The live image, fitted to the box, or the icon when minimized.
                    let bx = Rect::from_min_max(Pos2::new(card.left() + 10.0, card.top() + 40.0), Pos2::new(card.right() - 10.0, card.bottom() - 10.0));
                    if crate::preview::minimized(win.hwnd) {
                        ui.painter().rect_filled(bx, CornerRadius::same(12), p.container_highest.gamma_multiply(0.6));
                        if let Some(t) = &icon {
                            crate::iconstyle::paint(ui.painter(), Rect::from_center_size(bx.center() - Vec2::new(0.0, 8.0), Vec2::splat(44.0)), t, &p);
                        }
                        ui.painter().text(bx.center() + Vec2::new(0.0, 32.0), Align2::CENTER_CENTER, "Minimised", crate::shade::text(11.5), p.on_variant);
                        continue;
                    }
                    let (sw_, sh_) = sizes.get(k).copied().flatten().unwrap_or((16.0, 10.0));
                    let scale = (bx.width() / sw_).min(bx.height() / sh_);
                    let fit = Rect::from_center_size(bx.center(), Vec2::new(sw_ * scale, sh_ * scale));
                    let px = |v: f32| (v * ppp).round() as i32;
                    items.push((win.hwnd, [px(fit.left()), px(fit.top()), px(fit.right()), px(fit.bottom())], (255.0 * enter) as u8));
                }
            });
        });
        if let Some(dest) = crate::preview::own_window("Monet previews") {
            self.thumbs.sync(dest, &items);
        }
        if let Some(hwnd) = focus {
            apps::focus_window(hwnd);
            self.preview = None;
            self.thumbs.clear();
        }
        if let Some(hwnd) = close_win {
            crate::preview::close(hwnd);
            self.last_refresh = Instant::now() - Duration::from_secs(10);
        }
    }

    fn launcher(&mut self, ctx: &egui::Context, enter: f32) {
        let open = self.launcher.open;
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let (w, h) = (860.0, 640.0);
        let opened_at = self.launcher.opened_at.unwrap_or_else(Instant::now);
        let mut launch: Option<PathBuf> = None;
        let mut extra_run: Option<crate::launcher::Extra> = None;
        let mut pin: Option<PathBuf> = None;
        let mut hide_app: Option<String> = None;
        let mut uninstall = false;
        let mut close = false;
        let mut power = false;
        let mut open_style = false;
        // Fixed window; the card rises inside it.
        let y = (sh - h) / 2.0 - 40.0;
        let rise = ((1.0 - enter) * 40.0).round();
        let builder = ViewportBuilder::default()
            .with_title("Monet launcher")
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([(sw - w) / 2.0, y]);
        let items = self.launcher.items.clone();
        let usage = self.usage.clone();
        let recent = std::mem::take(&mut self.launcher.recent);
        let mut query = std::mem::take(&mut self.launcher.query);
        let mut selected = self.launcher.selected;
        let mut was_focused = self.launcher.was_focused;
        let mut icon_loader = self.icon_loader.take();
        let mut mode = self.launcher.mode;
        let wins: Vec<(isize, String, String, PathBuf)> = self.entries.iter().flat_map(|e| e.windows.iter().map(move |w| (w.hwnd, w.title.clone(), e.name.clone(), e.exe.clone()))).collect();
        // Clipboard history refreshes once a second while open.
        if self.launcher.clips_at.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            self.launcher.clips = self.clips.items().into_iter().map(|c| (c.text, ago(c.at.elapsed()))).collect();
            self.launcher.clips_at = Some(Instant::now());
        }
        let clips = std::mem::take(&mut self.launcher.clips);
        let snippets = std::mem::take(&mut self.launcher.snippets);
        let mut emoji_pick: Option<&'static str> = None;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-launcher"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet launcher");
            show_when_ready(vui.ctx());
            place(&ctx, "launcher", Pos2::new((sw - w) / 2.0, y), None);
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            let focused = ctx.input(|i| i.viewport().focused == Some(true));
            if focused {
                was_focused = true;
            } else if open && opened_at.elapsed() < Duration::from_millis(1500) {
                shell::force_foreground("Monet launcher");
            } else if was_focused && !egui::Popup::is_any_open(&ctx) {
                close = true;
            }
            // Tab moves between the views (All, Windows, Clipboard).
            let tabs = ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Tab));
            let back = ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab));
            if tabs || back {
                let modes = crate::launcher::MODES;
                let at = modes.iter().position(|m| m.0 == mode).unwrap_or(0);
                mode = modes[if back { (at + modes.len() - 1) % modes.len() } else { (at + 1) % modes.len() }].0;
                selected = 0;
            }
            // ":" jumps to the emoji picker.
            if mode == crate::launcher::Mode::All && query.starts_with(':') {
                mode = crate::launcher::Mode::Emoji;
                query = query.trim_start_matches(':').to_owned();
                selected = 0;
            }
            let emoji_mode = mode == crate::launcher::Mode::Emoji;
            let emojis = if emoji_mode { crate::emoji::search(&query) } else { Vec::new() };
            let list_mode = mode != crate::launcher::Mode::All && !emoji_mode;
            // With no query: frequent apps first, then everything A-Z.
            let mut sections: Vec<(&str, Vec<crate::launcher::AppItem>)> = Vec::new();
            if list_mode {
            } else if query.trim().is_empty() {
                let mut freq: Vec<&crate::launcher::AppItem> = items.iter().filter(|i| usage.get(&i.path.to_string_lossy().to_string()).copied().unwrap_or(0) > 0).collect();
                freq.sort_by_key(|i| std::cmp::Reverse(usage.get(&i.path.to_string_lossy().to_string()).copied().unwrap_or(0)));
                freq.truncate(6);
                if !freq.is_empty() {
                    sections.push(("Frequent", freq.into_iter().cloned().collect()));
                }
                let mut all = items.clone();
                all.sort_by(|a, b| a.lower.cmp(&b.lower));
                all.dedup_by(|a, b| a.lower == b.lower);
                sections.push(("All apps", all));
            } else {
                sections.push(("Results", crate::launcher::filter(&items, &query).into_iter().cloned().collect()));
            }
            sections.retain(|s| !s.1.is_empty());
            let extras = crate::launcher::suggestions(&query, mode, &crate::launcher::Sources { recent: &recent, windows: &wins, clips: &clips, snippets: &snippets });
            let flat: Vec<&crate::launcher::AppItem> = sections.iter().flat_map(|s| s.1.iter()).collect();
            let cols = 6usize;
            let count = flat.len();
            // The list can shrink without typing (a window closes, a clip
            // arrives): keep the selection on a real row.
            let rows = if emoji_mode { emojis.len() } else if list_mode { extras.len() } else { count.max(extras.len().min(1)) };
            selected = selected.min(rows.saturating_sub(1));
            let key = |k| ctx.input(|i| i.key_pressed(k));
            const ECOLS: usize = 10;
            if emoji_mode {
                let n = emojis.len();
                if key(egui::Key::ArrowRight) {
                    selected = (selected + 1).min(n.saturating_sub(1));
                }
                if key(egui::Key::ArrowLeft) {
                    selected = selected.saturating_sub(1);
                }
                if key(egui::Key::ArrowDown) {
                    selected = (selected + ECOLS).min(n.saturating_sub(1));
                }
                if key(egui::Key::ArrowUp) {
                    selected = selected.saturating_sub(ECOLS);
                }
                if key(egui::Key::Enter) {
                    emoji_pick = emojis.get(selected).copied();
                }
            } else if list_mode {
                // A plain list: up and down, Enter runs the row.
                if key(egui::Key::ArrowDown) {
                    selected = (selected + 1).min(extras.len().saturating_sub(1));
                }
                if key(egui::Key::ArrowUp) {
                    selected = selected.saturating_sub(1);
                }
                if key(egui::Key::Enter) {
                    extra_run = extras.get(selected).cloned();
                }
            } else if !emoji_mode && key(egui::Key::ArrowRight) {
                selected = (selected + 1).min(count.saturating_sub(1));
            }
            if !emoji_mode && !list_mode && key(egui::Key::ArrowLeft) {
                selected = selected.saturating_sub(1);
            }
            if !list_mode && !emoji_mode && key(egui::Key::ArrowDown) {
                selected = (selected + cols).min(count.saturating_sub(1));
            }
            if !list_mode && !emoji_mode && key(egui::Key::ArrowUp) {
                selected = selected.saturating_sub(cols);
            }
            if !list_mode && !emoji_mode && key(egui::Key::Enter) {
                // A sum wins over apps; with no app left, the first suggestion runs.
                match (extras.first(), flat.get(selected)) {
                    (Some(e @ (crate::launcher::Extra::Calc(..) | crate::launcher::Extra::Remind(..))), _) => extra_run = Some(e.clone()),
                    (_, Some(item)) => launch = Some(item.path.clone()),
                    // Enter never cancels a reminder; that takes a click.
                    (Some(crate::launcher::Extra::Pending(_)), None) => {}
                    (Some(e), None) => extra_run = Some(e.clone()),
                    (None, None) => {}
                }
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                // On the way out it only fades, and takes no more clicks.
                ui.set_opacity((enter * 1.4).clamp(0.0, 1.0));
                if !open {
                    ui.disable();
                    ui.set_opacity(enter.clamp(0.0, 1.0));
                }
                let r = ui.max_rect().shrink(8.0).translate(Vec2::new(0.0, rise));
                for k in 1..=3 {
                    ui.painter().rect_filled(r.expand(k as f32 * 2.0), CornerRadius::same(40 + k * 2), Color32::from_black_alpha(14));
                }
                ui.painter().rect_filled(r, CornerRadius::same(40), p.container_low);
                // Search bar: a full pill with the power button at its end.
                let field = Rect::from_min_size(r.min + Vec2::new(24.0, 24.0), Vec2::new(r.width() - 48.0, 60.0));
                ui.painter().rect_filled(field, CornerRadius::same(30), p.container_highest);
                ui.painter().text(field.left_center() + Vec2::new(30.0, 0.0), Align2::CENTER_CENTER, "\u{E721}", icon_font(18.0), p.on_variant);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(field.min + Vec2::new(54.0, 0.0), field.max - Vec2::new(70.0, 0.0))));
                let edit = child.add_sized(
                    Vec2::new(field.width() - 124.0, field.height()),
                    egui::TextEdit::singleline(&mut query).hint_text(match mode {
                        crate::launcher::Mode::All => "Search apps, files, settings, or type a sum",
                        crate::launcher::Mode::Windows => "Search open windows",
                        crate::launcher::Mode::Clipboard => "Search what you copied",
                        crate::launcher::Mode::Emoji => "Search emoji: heart, fire, thumbs up",
                    }).frame(egui::Frame::NONE).font(crate::shade::text(18.0)).vertical_align(egui::Align::Center),
                );
                edit.request_focus();
                if edit.changed() {
                    selected = 0;
                }
                if crate::shade::icon_button(ui, field.right_center() - Vec2::new(32.0, 0.0), 44.0, "\u{E7E8}", p.primary_container, p.on_primary_container, Id::new("launcher-power")).on_hover_text("Power").clicked() {
                    power = true;
                }
                // View chips: All, Windows, Clipboard (Tab cycles them).
                let mut cx = field.left() + 4.0;
                let chip_y = field.bottom() + 14.0;
                for (m, label, glyph) in crate::launcher::MODES {
                    let galley = ui.painter().layout_no_wrap(label.to_owned(), crate::shade::medium(13.5), p.on_surface);
                    let chip = Rect::from_min_size(Pos2::new(cx, chip_y), Vec2::new(galley.size().x + 56.0, 36.0));
                    cx = chip.right() + 8.0;
                    let id = Id::new(("launcher-mode", label));
                    let resp = ui.interact(chip, id, Sense::click());
                    let on = crate::motion::spring(&ctx, id.with("on"), if m == mode { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                    let hover = if resp.hovered() { 0.06 } else { 0.0 };
                    let fill = crate::shade::mix(crate::shade::mix(p.container_low, p.on_surface, hover), p.secondary_container, on);
                    ui.painter().rect_filled(chip, CornerRadius::same((18.0 - 6.0 * on) as u8), fill);
                    if on < 0.5 {
                        ui.painter().rect_stroke(chip, CornerRadius::same(18), egui::Stroke::new(1.0, p.outline_variant), egui::StrokeKind::Inside);
                    }
                    let fg = crate::shade::mix(p.on_variant, p.on_secondary_container, on);
                    ui.painter().text(Pos2::new(chip.left() + 24.0, chip.center().y), Align2::CENTER_CENTER, glyph.to_string(), icon_font(14.0), fg);
                    ui.painter().text(Pos2::new(chip.left() + 42.0, chip.center().y), Align2::LEFT_CENTER, label, crate::shade::medium(13.5), fg);
                    if resp.clicked() {
                        mode = m;
                        selected = 0;
                    }
                }
                ui.painter().text(Pos2::new(field.right() - 8.0, chip_y + 18.0), Align2::RIGHT_CENTER, "Tab to switch", crate::shade::text(12.0), p.on_variant.gamma_multiply(0.7));
                let grid = Rect::from_min_max(Pos2::new(r.left() + 20.0, chip_y + 44.0), Pos2::new(r.right() - 20.0, r.bottom() - 16.0));
                let mut g = ui.new_child(egui::UiBuilder::new().max_rect(grid));
                let cell = Vec2::new(grid.width() / cols as f32, 112.0);
                let scrolled = egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut g, |ui| {
                    if emoji_mode {
                        let cw = grid.width() / ECOLS as f32;
                        let rows = emojis.len().div_ceil(ECOLS);
                        let origin = ui.cursor().min;
                        ui.allocate_space(Vec2::new(grid.width(), rows as f32 * 72.0 + 30.0));
                        for (k, e) in emojis.iter().enumerate() {
                            let cell = Rect::from_min_size(origin + Vec2::new((k % ECOLS) as f32 * cw, (k / ECOLS) as f32 * 72.0), Vec2::new(cw, 72.0)).shrink(4.0);
                            if !cell.intersects(ui.clip_rect()) {
                                continue;
                            }
                            let id = Id::new(("emoji", k));
                            let resp = ui.interact(cell, id, Sense::click());
                            if resp.hovered() && ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                selected = k;
                            }
                            let sel = crate::motion::spring(&ctx, id.with("s"), if k == selected { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                            if sel > 0.01 {
                                ui.painter().rect_filled(cell, CornerRadius::same((20.0 - 6.0 * sel) as u8), p.secondary_container.gamma_multiply(sel));
                            }
                            if k == selected && ctx.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
                                ui.scroll_to_rect(cell, None);
                            }
                            let ink = crate::shade::mix(p.on_surface, p.on_secondary_container, sel);
                            ui.painter().text(cell.center(), Align2::CENTER_CENTER, *e, FontId::proportional(30.0 + 4.0 * sel), ink);
                            if resp.clicked() {
                                emoji_pick = Some(e);
                            }
                        }
                        if let Some(e) = emojis.get(selected) {
                            let name = crate::emoji::name(e);
                            // A footer strip over the grid's last row.
                            let strip = Rect::from_min_max(Pos2::new(grid.left() - 8.0, grid.bottom() - 34.0), Pos2::new(grid.right() + 8.0, grid.bottom() + 8.0));
                            ui.painter().rect_filled(strip, CornerRadius { nw: 0, ne: 0, sw: 32, se: 32 }, p.container_low);
                            ui.painter().text(Pos2::new(grid.left() + 12.0, grid.bottom() - 10.0), Align2::LEFT_BOTTOM, format!("{e}  {name}  \u{00B7}  Enter copies"), crate::shade::text(12.5), p.on_variant);
                        }
                        if emojis.is_empty() {
                            ui.add_space(40.0);
                            ui.vertical_centered(|ui| ui.label(egui::RichText::new("No emoji found").color(p.on_variant).size(15.0)));
                        }
                    }
                    // A sum or a new reminder answers first; other suggestions
                    // follow the apps.
                    let (first, rest): (Vec<_>, Vec<_>) = extras.iter().cloned().partition(|e| matches!(e, crate::launcher::Extra::Calc(..) | crate::launcher::Extra::Remind(..)));
                    if !first.is_empty() {
                        let top = matches!(first.first(), Some(crate::launcher::Extra::Remind(..))).then_some(0);
                        extra_rows(ui, &p, grid.width(), &first, &mut extra_run, &query, &mut icon_loader, top);
                    }
                    let mut index = 0usize;
                    for (title, list) in &sections {
                        let (head, _) = ui.allocate_exact_size(Vec2::new(grid.width(), 34.0), Sense::hover());
                        ui.painter().text(head.left_center() + Vec2::new(12.0, 2.0), Align2::LEFT_CENTER, *title, crate::shade::medium(14.0), p.primary);
                        let rows = list.len().div_ceil(cols);
                        let origin = ui.cursor().min;
                        ui.allocate_space(Vec2::new(grid.width(), rows as f32 * cell.y));
                        let view = ui.clip_rect();
                        for (k, item) in list.iter().enumerate() {
                            let i = index + k;
                            let rect = Rect::from_min_size(origin + Vec2::new((k % cols) as f32 * cell.x, (k / cols) as f32 * cell.y), cell).shrink(4.0);
                            if !rect.intersects(view) {
                                continue;
                            }
                            let id = Id::new(("app", title, k));
                            let resp = ui.interact(rect, id, Sense::click());
                            if resp.hovered() && ctx.input(|i| i.pointer.delta() != Vec2::ZERO) {
                                selected = i;
                            }
                            let sel = crate::motion::spring(&ctx, id.with("sel"), if i == selected { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                            let press = crate::motion::spring(&ctx, id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, crate::motion::FAST);
                            if sel > 0.01 {
                                ui.painter().rect_filled(rect, CornerRadius::same((28.0 - 8.0 * sel) as u8), p.secondary_container.gamma_multiply(sel));
                            }
                            if i == selected && ctx.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
                                ui.scroll_to_rect(rect, None);
                            }
                            let size = 52.0 * (1.0 + 0.08 * sel - 0.1 * press);
                            let irect = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 40.0), Vec2::splat(size));
                            match icon_loader.as_mut().and_then(|l| l.get(&item.path)) {
                                Some(t) => {
                                    crate::iconstyle::paint(ui.painter(), irect, &t, &p);
                                }
                                None => {
                                    ui.painter().rect_filled(irect, CornerRadius::same(16), p.container_high);
                                    // A letter only for apps that truly have no icon, not while it loads.
                                    let done = icon_loader.as_ref().is_some_and(|l| l.ready(&item.path));
                                    let letter = if done { item.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('•').to_uppercase().to_string() } else { String::new() };
                                    ui.painter().text(irect.center(), Align2::CENTER_CENTER, letter, crate::shade::medium(20.0), p.on_variant);
                                }
                            }
                            let color = if i == selected { p.on_secondary_container } else { p.on_surface };
                            ui.painter().text(Pos2::new(rect.center().x, rect.top() + 78.0), Align2::CENTER_TOP, clip(&item.name, 16), crate::shade::text(12.5), color);
                            if resp.clicked() {
                                launch = Some(item.path.clone());
                            }
                            resp.context_menu(|ui| {
                                if ui.button("Open").clicked() {
                                    launch = Some(item.path.clone());
                                    ui.close();
                                }
                                if ui.button("Pin to dock").clicked() {
                                    pin = Some(item.path.clone());
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Remove from app drawer").clicked() {
                                    hide_app = Some(item.name.clone());
                                    ui.close();
                                }
                                if ui.button("Uninstall…").clicked() {
                                    uninstall = true;
                                    ui.close();
                                }
                            });
                        }
                        index += list.len();
                        ui.add_space(6.0);
                    }
                    if !rest.is_empty() {
                        // With no app to open, Enter runs the first row: show it.
                        let target = if list_mode {
                            Some(selected)
                        } else if count == 0 && !matches!(extras.first(), Some(crate::launcher::Extra::Calc(..) | crate::launcher::Extra::Remind(..) | crate::launcher::Extra::Pending(_))) {
                            Some(0)
                        } else {
                            None
                        };
                        extra_rows(ui, &p, grid.width(), &rest, &mut extra_run, &query, &mut icon_loader, target);
                    }
                    if count == 0 && extras.is_empty() && !emoji_mode {
                        let (glyph, title, sub) = match mode {
                            crate::launcher::Mode::Emoji => ("", "", ""),
                            crate::launcher::Mode::All => ("\u{E721}", "No apps found", ""),
                            crate::launcher::Mode::Windows if query.is_empty() => ("\u{E737}", "No open windows", ""),
                            crate::launcher::Mode::Windows => ("\u{E737}", "No window matches", ""),
                            crate::launcher::Mode::Clipboard if query.is_empty() => ("\u{E77F}", "Nothing copied yet", "Text you copy shows up here. It stays in memory and is never saved."),
                            crate::launcher::Mode::Clipboard => ("\u{E77F}", "Nothing matches", ""),
                        };
                        ui.add_space(60.0);
                        ui.vertical_centered(|ui| {
                            ui.label(egui::RichText::new(glyph).font(icon_font(34.0)).color(p.primary));
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new(title).color(p.on_surface).size(16.0));
                            if !sub.is_empty() {
                                ui.add_space(4.0);
                                ui.label(egui::RichText::new(sub).color(p.on_variant).size(13.0));
                            }
                        });
                    }
                });
                // A row cut by the bottom edge fades out while there is more to scroll to.
                if scrolled.content_size.y - scrolled.inner_rect.height() - scrolled.state.offset().y > 1.0 {
                    let (x0, x1, y1) = (grid.left(), grid.right(), scrolled.inner_rect.bottom());
                    let mut mesh = egui::Mesh::default();
                    for (y, ink) in [(y1 - 44.0, Color32::TRANSPARENT), (y1, p.container_low)] {
                        mesh.colored_vertex(Pos2::new(x0, y), ink);
                        mesh.colored_vertex(Pos2::new(x1, y), ink);
                    }
                    mesh.add_triangle(0, 1, 2);
                    mesh.add_triangle(1, 3, 2);
                    ui.painter().add(mesh);
                }
            });
        });
        self.launcher.recent = recent;
        if let Some(e) = emoji_pick {
            crate::clipboard::set_text(e);
            self.island.alert = Some((Alert::Copied, Instant::now()));
            close = true;
        }
        if let Some(e) = extra_run {
            use crate::launcher::Extra;
            match e {
                Extra::Calc(_, v) => {
                    // "Getting rates" is not an answer worth copying.
                    if !crate::currency::is_status(&v) {
                        crate::clipboard::set_text(&v);
                        ctx.data_mut(|d| d.insert_temp(Id::new("calc-copied"), Instant::now()));
                    }
                }
                Extra::Remind(secs, text) => {
                    crate::reminders::add(secs, &text);
                    close = true;
                }
                Extra::Pending(Some(r)) => crate::reminders::remove(&r),
                Extra::Pending(None) => {}
                Extra::Setting(_, uri, _) => {
                    shell::open(uri);
                    close = true;
                }
                Extra::File(_, path) => {
                    shell::open(&path.to_string_lossy());
                    close = true;
                }
                Extra::Web(q) => {
                    shell::open(&crate::launcher::web_url(&q));
                    close = true;
                }
                Extra::Link(_, url, _) => {
                    shell::open(&url);
                    close = true;
                }
                Extra::Snippet(_, text) => {
                    crate::clipboard::set_text(&text);
                    self.island.alert = Some((Alert::Copied, Instant::now()));
                    close = true;
                }
                Extra::Window(hwnd, ..) => {
                    close = true;
                    apps::focus_window(hwnd);
                }
                Extra::Clip(text, _) => {
                    // Back on the clipboard, ready to paste where you were.
                    crate::clipboard::set_text(&text);
                    self.island.alert = Some((Alert::Copied, Instant::now()));
                    close = true;
                }
                Extra::Command(_, cmd, _) => {
                    use crate::launcher::Command as C;
                    close = true;
                    match cmd {
                        C::Lock => shell::lock(),
                        C::Power => power = true,
                        C::DarkMode => self.system.send(crate::system::Cmd::ToggleDark),
                        C::Dnd => self.system.send(crate::system::Cmd::ToggleDnd),
                        C::EyeComfort => self.system.send(crate::system::Cmd::ToggleEyeComfort),
                        C::Screenshot => shell::open("ms-screenclip:"),
                        C::Style => open_style = true,
                        C::Snap(l) => {
                            if let Some(h) = self.launcher.prev_fg {
                                shell::snap(h, l);
                                apps::focus_window(h);
                            }
                        }
                        C::MonetSettings => {
                            self.settings_win = Some(0);
                            self.settings_front = 20;
                        }
                        C::EditSnippets => {
                            if let Some(p) = crate::emoji::snippets::ensure_file() {
                                let _ = std::process::Command::new("notepad.exe").arg(p).spawn();
                            }
                        }
                        C::ClearClipboard => {
                            self.clips.clear();
                            close = false;
                        }
                    }
                }
            }
        }
        self.launcher.query = query;
        self.launcher.mode = mode;
        self.launcher.selected = selected;
        self.launcher.clips = clips;
        self.launcher.snippets = snippets;
        self.launcher.was_focused = was_focused;
        self.icon_loader = icon_loader;
        if let Some(path) = launch {
            *self.usage.entry(path.to_string_lossy().to_string()).or_insert(0) += 1;
            save_usage(&self.usage);
            shell::open(&path.to_string_lossy());
            close = true;
        }
        if let Some(name) = hide_app {
            crate::launcher::hide(&name);
            self.launcher.items = crate::launcher::scan();
        }
        if uninstall {
            // Windows' own Installed apps list does the uninstalling.
            shell::open("ms-settings:appsfeatures");
        }
        if let Some(exe) = pin.and_then(|p| if p.to_string_lossy().starts_with("shell:") { Some(p) } else { apps::lnk_target(&p) })
            && !self.pins.contains(&exe)
        {
            self.pins.push(exe);
            apps::heal_pins(&mut self.pins);
            self.save_pins();
        }
        if open_style {
            self.panel_closed_at = Instant::now() - Duration::from_secs(10);
            if !self.panel_open {
                self.toggle_panel();
            }
            self.settings_open = true;
        }
        if power {
            close = true;
            self.power_armed = None;
            self.power_open = true;
            self.panel_closed_at = Instant::now() - Duration::from_secs(10);
            if !self.panel_open {
                self.toggle_panel();
            }
            self.power_open = true;
        }
        if close && open {
            debug_log(&format!("launcher closed (was_focused={was_focused})"));
            self.launcher.open = false;
        }
    }

    fn panel(&mut self, ctx: &egui::Context, shade: f32) {
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let (w, h) = (440.0, sh - 24.0);
        let ease = 1.0 - (1.0 - shade).powi(3);
        // The window stays put, reaching the screen edge; the sheet slides
        // inside it. Moving the window every frame showed stale frames.
        let x = sw - w - 8.0;
        let slide = (1.0 - ease) * (w + 16.0);
        let snapshot = self.notes.state.lock().map(|s| s.clone()).unwrap_or_default();
        let now = self.media.now.lock().map(|n| n.clone()).unwrap_or_default();
        let mut close = false;
        let mut dismiss: Vec<u32> = Vec::new();
        let mut open_app: Option<String> = None;
        let mut clear = false;
        let mut send: Vec<Cmd> = Vec::new();
        let builder = ViewportBuilder::default()
            .with_title("Monet notifications")
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w + 8.0, h])
            .with_position([x, 12.0]);
        let opened_at = self.panel_opened_at;
        let panel_open = self.panel_open;
        self.net.set_active(panel_open);
        let mut panel_focused = self.panel_focused;
        // App icons for the notification groups, looked up in the Start menu.
        let mut groups: Vec<(String, Vec<crate::notifications::Item>)> = Vec::new();
        for it in snapshot.items.iter().filter(|it| !self.gone_notes.contains(&it.id)) {
            match groups.iter_mut().find(|g| g.0 == it.app) {
                Some(g) => g.1.push(it.clone()),
                None => groups.push((it.app.clone(), vec![it.clone()])),
            }
        }
        let icons: Vec<Option<TextureHandle>> = groups.iter().map(|g| self.app_icon(ctx, &g.0)).collect();
        let cover = self.covers.1.clone();
        let tint = self.media_tint(&now);
        let mut power_open = self.power_open;
        let mut settings_open = self.settings_open;
        let mut look = self.look.clone();
        let autohide = self.config_autohide.clone();
        let wall = self.wall_seed;
        let mut settings_out: Option<crate::shade::SettingsOut> = None;
        let mut power_armed = self.power_armed;
        let mut power_run: Option<shell::Power> = None;
        let sheet_open = self.sheet.open;
        let mixer_open = sheet_open == Some(crate::sheets::Sheet::Sound);
        let mut sheet = std::mem::take(&mut self.sheet);
        let mut sheet_out = crate::sheets::Out::default();
        let mut page = self.shade_page;
        let mut shade_h = self.shade_h;
        let mut qs_expanded = self.qs_expanded;
        if mixer_open && self.mix_read.elapsed() > Duration::from_millis(1500) && !ctx.input(|i| i.pointer.any_down()) {
            self.mix_apps = crate::mixer::apps();
            self.mix_read = Instant::now();
        }
        let mix_icons: Vec<Option<TextureHandle>> = if mixer_open { (0..self.mix_apps.len()).map(|i| self.mix_apps[i].exe.clone().and_then(|e| self.icon(ctx, &e))).collect() } else { Vec::new() };
        let mut mix_set: Option<(usize, f32)> = None;
        let mut mix_mute: Option<usize> = None;
        let mut shade_action: Option<&'static str> = None;
        let awake = self.awake;
        let claude = self.claude.lock().map(|u| *u).unwrap_or_default();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-panel"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window("Monet notifications");
            show_when_ready(vui.ctx());
            let ctx = &ctx;
            place(ctx, "shade", Pos2::new(x, 12.0), Some(Vec2::new(w + 8.0, h)));
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && sheet.open.is_some() {
                // Escape goes back a page first.
                sheet = Default::default();
            } else if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            // Click elsewhere closes it, as Android's shade does.
            let focused_now = ctx.input(|i| i.viewport().focused == Some(true));
            if focused_now {
                panel_focused = true;
            } else if panel_focused && opened_at.elapsed() > Duration::from_millis(400) {
                debug_log("shade lost focus -> close");
                close = true;
            } else if panel_open && opened_at.elapsed() < Duration::from_millis(1200) {
                shell::force_foreground("Monet notifications");
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let full = Rect::from_min_size(ui.max_rect().min + Vec2::new(slide.round(), 0.0), Vec2::new(w, ui.max_rect().height())).shrink(6.0);
                // The card is only as tall as what's in it, up to the screen.
                let goal = if shade_h > 0.0 { shade_h.min(full.height()) } else { full.height() };
                let card_id = Id::new("shade-h");
                if shade < 0.2 {
                    crate::motion::snap(ctx, card_id, goal);
                }
                let card_h = crate::motion::spring(ctx, card_id, goal, crate::motion::DEFAULT).min(full.height()).round();
                let r = Rect::from_min_size(full.min, Vec2::new(full.width(), card_h));
                // A click on the clear space under the card closes it too.
                if opened_at.elapsed() > Duration::from_millis(400) && ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|at| !full.intersect(r).contains(at))) {
                    close = true;
                }
                for k in 1..=3 {
                    ui.painter().rect_filled(r.expand(k as f32 * 2.0), CornerRadius::same(36 + k * 2), Color32::from_black_alpha(12));
                }
                ui.painter().rect_filled(r, CornerRadius::same(36), p.container_low);
                let pad = Vec2::new(20.0, 16.0);
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink2(pad)));
                inner.shrink_clip_rect(r);
                inner.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let st = self.system.state.lock().map(|s| *s).unwrap_or_default();
                    let (settings, power) = crate::shade::header(ui, &p, &st, &clock_text(), &date_text());
                    if settings {
                        settings_open = !settings_open;
                        power_open = false;
                    }
                    if power {
                        settings_open = false;
                        power_open = !power_open;
                        power_armed = None;
                    }
                    ui.add_space(12.0);
                    // What the card needs besides the page itself.
                    let chrome = pad.y * 2.0 + crate::shade::HEADER_H + 12.0;
                    // A new page slides in from the side while it fades up.
                    let now_page = if settings_open { 1 } else if power_open { 2 } else { sheet.open.map_or(0, |s| 3 + s as u8) };
                    let enter = Id::new("shade-page");
                    if now_page != page {
                        crate::motion::snap(ctx, enter, if now_page == 0 { -1.0 } else { 1.0 });
                        page = now_page;
                    }
                    let e = crate::motion::spring(ctx, enter, 0.0, crate::motion::DEFAULT);
                    ui.set_opacity(1.0 - e.abs().min(1.0));
                    let area = ui.available_rect_before_wrap().translate(Vec2::new((e * 36.0).round(), 0.0));
                    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(area));
                    if settings_open {
                        let o = crate::shade::settings_sheet(ui, &p, &mut look, &autohide, wall);
                        settings_out = Some(o);
                        shade_h = full.height();
                        return;
                    }
                    if power_open {
                        let (run, back) = crate::shade::power_sheet(ui, &p, &mut power_armed);
                        if back {
                            power_open = false;
                        }
                        if let Some(action) = run {
                            power_run = Some(action);
                        }
                        shade_h = chrome + ui.min_rect().height() + 8.0;
                        return;
                    }
                    if let Some(which) = sheet.open {
                        use crate::sheets::{self, Sheet};
                        sheet_out = match which {
                            Sheet::Wifi => sheets::wifi(ui, &p, &mut sheet, &self.net, &self.system, &st),
                            Sheet::Bluetooth => sheets::bluetooth(ui, &p, &self.net, &self.system, &st),
                            Sheet::Sound => sheets::sound(ui, &p, &self.net, &self.system, &st, &self.mix_apps, &mix_icons),
                        };
                        mix_set = sheet_out.mix_set;
                        mix_mute = sheet_out.mix_mute;
                        shade_h = full.height();
                        return;
                    }
                    // Everything under the header scrolls, so nothing can be
                    // pushed out of reach on a short screen.
                    let list_top = ui.cursor().min.y;
                    let list_x = (ui.max_rect().left() - 4.0, ui.max_rect().right() + 4.0);
                    let width = ui.available_width();
                    // The scroll bar sits in the card's padding, clear of the content.
                    let lane = ui.available_rect_before_wrap();
                    let lane = Rect::from_min_max(lane.min, Pos2::new(lane.right() + 11.0, lane.bottom()));
                    let ui = &mut ui.new_child(egui::UiBuilder::new().max_rect(lane));
                    let scrolled = egui::ScrollArea::vertical().id_salt("shade-scroll").auto_shrink([false, false]).show(ui, |ui| {
                        ui.set_max_width(width);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        shade_action = crate::shade::quick_settings(ui, &p, &self.system, &self.net, awake, &mut qs_expanded);
                        if now.active {
                            ui.add_space(8.0);
                            crate::shade::media_player(ui, &tint, &now, cover.as_ref(), &mut send);
                        }
                        if claude.known {
                            ui.add_space(10.0);
                            let (row, _) = ui.allocate_exact_size(Vec2::new(width, crate::island::COMPACT_CLAUDE), Sense::hover());
                            let ink = crate::island::CardInk { fill: p.container_high, ink: p.on_surface, sub: p.on_variant, track: p.container_highest };
                            crate::island::claude_card(ui, &p, row.min, width, &claude, &[], true, ink);
                        }
                        ui.add_space(12.0);
                        let (row, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
                        let title = ui.painter().text(row.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, "Notifications", crate::shade::bold(17.0), p.on_surface);
                        let count: usize = groups.iter().map(|g| g.1.len()).sum();
                        if count > 0 {
                            let n = ui.painter().layout_no_wrap(count.to_string(), crate::shade::medium(11.5), p.on_secondary_container);
                            let chip = Rect::from_min_size(Pos2::new(title.right() + 8.0, row.center().y - 10.0), Vec2::new((n.size().x + 14.0).max(22.0), 20.0));
                            ui.painter().rect_filled(chip, CornerRadius::same(10), p.secondary_container);
                            ui.painter().galley(chip.center() - n.size() / 2.0, n, p.on_secondary_container);
                        }
                        // One button only: anything beside it that leaves Monet
                        // gets hit by mistake.
                        if !groups.is_empty() {
                            let w = ui.painter().layout_no_wrap("Clear all".into(), crate::shade::medium(12.5), p.primary).size().x + 24.0;
                            let b = Rect::from_min_size(Pos2::new(row.right() - w, row.top() + 1.0), Vec2::new(w, 30.0));
                            let resp = ui.interact(b, Id::new("clear-all"), Sense::click());
                            let tint = if resp.is_pointer_button_down_on() { 0.18 } else if resp.hovered() { 0.1 } else { 0.0 };
                            ui.painter().rect_filled(b, CornerRadius::same(15), p.primary.gamma_multiply(tint));
                            ui.painter().text(b.center(), Align2::CENTER_CENTER, "Clear all", crate::shade::medium(12.5), p.primary);
                            clear |= resp.clicked();
                        }
                        ui.add_space(8.0);
                        if !snapshot.allowed {
                            ui.label(egui::RichText::new("Allow notification access: Windows Settings > Privacy > Notifications.").color(p.on_variant));
                            if ui.button("Open settings").clicked() {
                                shell::open("ms-settings:privacy-notifications");
                            }
                        } else if groups.is_empty() {
                            let (e, _) = ui.allocate_exact_size(Vec2::new(width, 96.0), Sense::hover());
                            let c = e.center() - Vec2::new(0.0, 14.0);
                            crate::widgets::cookie(ui.painter(), c, 28.0, 9, 0.09, 0.0, p.secondary_container);
                            ui.painter().text(c, Align2::CENTER_CENTER, "\u{E7E7}", icon_font(20.0), p.on_secondary_container);
                            ui.painter().text(e.center() + Vec2::new(0.0, 32.0), Align2::CENTER_CENTER, "You're all caught up", crate::shade::medium(13.0), p.on_variant);
                        }
                        for (g, (app, items)) in groups.iter().enumerate() {
                            notification_group(ui, ctx, &p, app, items, icons[g].as_ref(), &mut dismiss, &mut open_app);
                            ui.add_space(10.0);
                        }
                    });
                    // Never down to the taskbar; a long list scrolls instead.
                    shade_h = (chrome + scrolled.content_size.y).min(full.height() * 0.82);
                    // Cards scrolled out of view fade out instead of being cut.
                    let offset = scrolled.state.offset().y;
                    let below = scrolled.content_size.y - scrolled.inner_rect.height() - offset;
                    // A real gradient: stacked strips show as stripes.
                    let fade = |from: f32, to: f32| {
                        let mut mesh = egui::Mesh::default();
                        for (y, ink) in [(from, p.container_low), (to, Color32::TRANSPARENT)] {
                            mesh.colored_vertex(Pos2::new(list_x.0, y), ink);
                            mesh.colored_vertex(Pos2::new(list_x.1, y), ink);
                        }
                        mesh.add_triangle(0, 1, 2);
                        mesh.add_triangle(1, 3, 2);
                        ui.painter().add(mesh);
                    };
                    if offset > 1.0 {
                        fade(list_top, list_top + 18.0);
                    }
                    if below > 1.0 {
                        fade(scrolled.inner_rect.bottom(), scrolled.inner_rect.bottom() - 26.0);
                    }
                });
            });
        });
        self.power_open = power_open;
        self.power_armed = power_armed;
        self.shade_page = page;
        self.shade_h = shade_h;
        if qs_expanded != self.qs_expanded {
            self.qs_expanded = qs_expanded;
            let mut c = apps::load_config();
            c.qs_expanded = qs_expanded;
            apps::save_config(&c);
        }
        self.sheet = sheet;
        if sheet_out.back {
            self.sheet = Default::default();
        }
        if let Some(uri) = sheet_out.open {
            shell::open(uri);
            close = true;
        }
        if let Some((i, v)) = mix_set {
            if let Some(a) = self.mix_apps.get_mut(i) {
                a.set_volume(v);
                a.volume = v;
                a.muted = false;
            }
        }
        if let Some(i) = mix_mute {
            if let Some(a) = self.mix_apps.get_mut(i) {
                a.muted = !a.muted;
                a.set_mute(a.muted);
            }
        }
        match shade_action {
            Some("monet:awake") => {
                self.awake = !self.awake;
                shell::keep_awake(self.awake);
                self.island.alert = Some((Alert::Awake(self.awake), Instant::now()));
            }
            Some("monet:record") => {
                if crate::record::phase().is_some() {
                    crate::record::stop();
                } else {
                    // The panel gets out of the way during the countdown.
                    close = true;
                    let ctx = ctx.clone();
                    crate::record::start(move || ctx.request_repaint());
                }
            }
            Some("monet:pick") => {
                close = true;
                self.grab_pending = Some((Grab::Pick, Instant::now()));
            }
            Some("monet:text") => {
                close = true;
                self.grab_pending = Some((Grab::Text, Instant::now()));
            }
            Some("monet:wifi") => self.sheet.show(crate::sheets::Sheet::Wifi),
            Some("monet:bluetooth") => self.sheet.show(crate::sheets::Sheet::Bluetooth),
            Some("monet:clipboard") => {
                close = true;
                self.launcher.open = false;
                self.toggle_launcher();
                self.launcher.mode = crate::launcher::Mode::Clipboard;
            }
            Some("monet:sound") => {
                self.sheet.show(crate::sheets::Sheet::Sound);
                self.mix_apps = crate::mixer::apps();
                self.mix_read = Instant::now();
            }
            _ => {}
        }
        self.settings_open = settings_open;
        if let Some(o) = settings_out {
            if o.back {
                self.settings_open = false;
            }
            if o.windows_settings {
                shell::open("ms-settings:");
                close = true;
            }
            if o.all_settings {
                self.settings_win = Some(0);
                self.settings_front = 20;
                close = true;
            }
            if o.look_changed && look != self.look {
                self.look = look;
                self.look.save();
                self.restyle();
            }
            if let Some(a) = o.autohide {
                let mut c = apps::load_config();
                c.autohide = a.clone();
                apps::save_config(&c);
                self.config_autohide = a;
            }
        }
        if let Some(action) = power_run {
            close = true;
            self.power_open = false;
            // The file is only playable once it has been closed properly.
            crate::record::finish();
            shell::power(action);
        }
        for id in dismiss {
            self.gone_notes.insert(id);
            self.notes.dismiss(id);
        }
        if clear {
            // Hide them at once; the next poll of Windows is up to 2s away.
            let ids: Vec<u32> = snapshot.items.iter().map(|it| it.id).collect();
            self.gone_notes.extend(&ids);
            self.notes.clear(&ids);
        }
        for c in send {
            self.media.send(c);
        }
        if let Some(app) = open_app {
            if let Some(item) = self.find_app(&app) {
                shell::open(&item.path.to_string_lossy());
            }
            close = true;
        }
        self.panel_focused = panel_focused && !close;
        if close && self.panel_open {
            self.panel_open = false;
            self.panel_closed_at = Instant::now();
        }
    }

    /// Material You colours from the album art (Android tints its media player so).
    fn media_tint(&mut self, now: &crate::media::NowPlaying) -> Palette {
        if self.tint.0 != now.cover_id {
            self.tint = (now.cover_id, now.cover.as_ref().and_then(|b| theme::image_seed(b)).map(|seed| {
                let (light, dark) = theme::palettes(seed);
                if self.dark { dark } else { light }
            }));
        }
        self.tint.1.unwrap_or_else(|| self.pal())
    }

    /// The Start-menu entry whose name best matches an app's display name.
    fn find_app(&mut self, app: &str) -> Option<crate::launcher::AppItem> {
        if !self.launcher.scanned {
            self.launcher.items = crate::launcher::scan();
            self.launcher.scanned = true;
        }
        let a = app.to_lowercase();
        if a.chars().count() < 3 {
            return None;
        }
        let items = &self.launcher.items;
        items.iter().find(|i| i.lower == a).or_else(|| items.iter().find(|i| i.lower.starts_with(&a) || a.starts_with(&i.lower))).or_else(|| items.iter().find(|i| i.lower.contains(&a))).cloned()
    }

    fn app_icon(&mut self, ctx: &egui::Context, app: &str) -> Option<TextureHandle> {
        if let Some(item) = self.find_app(app) {
            return self.icon_loader.as_mut()?.get(&item.path);
        }
        // Store apps have no Start-menu shortcut: use a running window's program.
        let a = app.to_lowercase();
        let exe = self.entries.iter().find(|e| e.name.chars().count() >= 3 && (e.name.to_lowercase() == a || a.contains(&e.name.to_lowercase())))?.exe.clone();
        self.icon(ctx, &exe)
    }

    /// Volume, brightness and charger changes show as a live activity in the island.
    /// Volume keys, taken from Windows by the hook.
    /// Alt+Tab: Monet's own switcher.
    fn alt_tabbing(&mut self, ctx: &egui::Context) {
        if self.switcher.keys(&crate::hook::take_switch()) {
            // Everything else gets out of the way.
            self.launcher.open = false;
            self.preview = None;
            self.thumbs.clear();
            self.stack_open = None;
            if self.panel_open {
                self.toggle_panel();
            }
        }
        if !self.switcher.is_open() {
            return;
        }
        let mut icons = Vec::new();
        for exe in self.switcher.apps() {
            if let Some(t) = self.icon(ctx, &exe) {
                icons.push((exe, t));
            }
        }
        let p = self.pal();
        self.switcher.show(ctx, p, screen(ctx), &icons);
    }

    fn volume_keys(&mut self) {
        let (steps, mute) = crate::hook::take_volume();
        if steps == 0 && !mute {
            return;
        }
        let st = self.system.state.lock().map(|s| *s).unwrap_or_default();
        let (mut level, mut muted) = match self.vol_target {
            Some((v, m, at)) if at.elapsed() < Duration::from_millis(1500) => (v, m),
            _ => (st.volume, st.muted),
        };
        if mute {
            muted = !muted;
            self.system.send(crate::system::Cmd::ToggleMute);
        }
        if steps != 0 {
            // Windows' own step: 2 %.
            level = ((level * 50.0).round() + steps as f32).clamp(0.0, 50.0) / 50.0;
            muted = false;
            self.system.send(crate::system::Cmd::Volume(level));
        }
        self.vol_target = Some((level, muted, Instant::now()));
        self.hud = Some((0, if muted { 0.0 } else { level }, Instant::now()));
    }

    fn watch_system(&mut self) {
        let st = self.system.state.lock().map(|s| *s).unwrap_or_default();
        let now = (st.volume, st.muted, st.brightness, st.charging);
        // The worker's first reading is not a change the user made.
        if let Some(last) = self.last_sys
            && last != now
            && self.started.elapsed() > Duration::from_secs(4)
        {
            // While Monet is setting the volume, what it asked for is shown.
            let ours = self.vol_target.is_some_and(|t| t.2.elapsed() < Duration::from_millis(1500));
            if !ours && ((last.0 - now.0).abs() > 0.001 || last.1 != now.1) {
                self.hud = Some((0, if st.muted { 0.0 } else { st.volume }, Instant::now()));
            } else if last.2 != now.2 {
                self.hud = Some((1, st.brightness.unwrap_or(0.0), Instant::now()));
            } else if !last.3 && now.3 {
                self.hud = Some((2, f32::from(st.battery.unwrap_or(0)) / 100.0, Instant::now()));
            }
        }
        self.last_sys = Some(now);
        let keep = if self.hud.is_some_and(|h| h.0 == 2) { 3.0 } else { 1.6 };
        if self.hud.is_some_and(|h| h.2.elapsed().as_secs_f32() > keep) {
            self.hud = None;
        }
    }

    /// New notifications pop up in the island for a few seconds (heads-up).
    fn watch_notifications(&mut self) {
        let Ok(state) = self.notes.state.lock().map(|s| s.clone()) else { return };
        if !state.allowed {
            return;
        }
        let ids: std::collections::HashSet<u32> = state.items.iter().map(|i| i.id).collect();
        if let Some(seen) = &self.seen_notes
            && !self.panel_open
            && let Some(new) = state.items.iter().find(|i| !seen.contains(&i.id))
        {
            self.headsup = Some((new.clone(), Instant::now()));
        }
        self.seen_notes = Some(ids);
        if self.headsup.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(6)) {
            self.headsup = None;
        }
    }
}

/// A group of notifications from one app: header, then swipeable cards.
fn notification_group(ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette, app: &str, items: &[crate::notifications::Item], icon: Option<&TextureHandle>, dismiss: &mut Vec<u32>, open_app: &mut Option<String>) {
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::hover());
    let ic = Rect::from_center_size(head.left_center() + Vec2::new(16.0, 0.0), Vec2::splat(20.0));
    match icon {
        Some(t) => {
            ui.painter().image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        }
        None => {
            ui.painter().circle_filled(ic.center(), 10.0, p.primary_container);
            let initial = app.chars().find(|c| c.is_alphanumeric()).unwrap_or('•').to_uppercase().to_string();
            ui.painter().text(ic.center(), Align2::CENTER_CENTER, initial, FontId::proportional(11.0), p.on_primary_container);
        }
    }
    let name = if items.len() > 1 { format!("{app}  ·  {}", items.len()) } else { app.to_owned() };
    ui.painter().text(head.left_center() + Vec2::new(34.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.5), p.on_variant);
    // Android 16's shade: the card under the finger peels away, its
    // neighbours lean along (magnetic), a fling or a long drag sends it off,
    // the gap closes and the cards below bump into place.
    let group = Id::new(("note-group", app));
    let now_t = ctx.input(|i| i.time);
    let held: Option<(usize, f32)> = ctx.data(|d| d.get_temp(group.with("held")));
    let bump_at: Option<f64> = ctx.data(|d| d.get_temp(group.with("bump")));
    let mut held_now: Option<(usize, f32)> = None;
    // A chatty app shows its two newest; the rest fold behind one chip.
    let unfolded: bool = ctx.data(|d| d.get_temp(group.with("open"))).unwrap_or(false);
    let shown = if unfolded || items.len() <= 3 { items.len() } else { 2 };
    for (k, it) in items.iter().take(shown).enumerate() {
        let first = k == 0;
        let last = k == shown - 1;
        let body = it.body.replace('\n', " ");
        let full_h = if body.is_empty() { 48.0 } else { 62.0 };
        let id = Id::new(("swipe", it.id));
        let leave: Option<(f32, f64)> = ctx.data(|d| d.get_temp(id.with("leave")));
        // Leaving: fly out (180 ms), then the gap closes (240 ms).
        let (fly, collapse) = match leave {
            Some((_, t0)) => {
                let e = (now_t - t0) as f32;
                ((e / 0.18).min(1.0), ((e - 0.14) / 0.24).clamp(0.0, 1.0))
            }
            None => (0.0, 0.0),
        };
        if leave.is_some() {
            ctx.request_repaint();
            if collapse >= 1.0 {
                dismiss.push(it.id);
                ctx.data_mut(|d| d.insert_temp(group.with("bump"), now_t));
            }
        }
        let ease_c = 1.0 - (1.0 - collapse).powi(3);
        let h = (full_h * (1.0 - ease_c)).max(0.0);
        let (slot, resp) = ui.allocate_exact_size(Vec2::new(width, h.max(0.5)), if leave.is_some() { Sense::hover() } else { Sense::click_and_drag() });
        let mut dx: f32 = ctx.data(|d| d.get_temp(id)).unwrap_or(0.0);
        if leave.is_none() {
            if resp.dragged() {
                dx += resp.drag_delta().x;
                held_now = Some((k, dx));
            } else if resp.drag_stopped() {
                let v = ctx.input(|i| i.pointer.velocity().x);
                if dx.abs() > width * 0.35 || (v.abs() > 900.0 && v.signum() == dx.signum()) {
                    ctx.data_mut(|d| d.insert_temp(id.with("leave"), (if dx == 0.0 { v.signum() } else { dx.signum() }, now_t)));
                } else {
                    dx = 0.0;
                }
            }
            ctx.data_mut(|d| d.insert_temp(id, dx));
        }
        // Neighbours of the held card lean a little the same way.
        let lean = match held {
            Some((hk, hdx)) if hk != k && (hk as i32 - k as i32).abs() == 1 && leave.is_none() => hdx * 0.12,
            _ => 0.0,
        };
        let target = match leave {
            Some((dir, _)) => dx + (dir * width * 1.1 - dx) * fly,
            None => dx + lean,
        };
        let shown_dx = if resp.dragged() || leave.is_some() { target } else { crate::motion::spring(ctx, id.with("x"), target, crate::motion::FAST) };
        // After a card leaves, the ones below settle with a short bounce.
        let bump = bump_at.map_or(0.0, |t0| {
            let e = (now_t - t0) as f32;
            if e < 0.6 {
                ctx.request_repaint();
                -5.0 * (-e * 7.0).exp() * (e * 22.0).cos()
            } else {
                0.0
            }
        });
        let rect = Rect::from_min_size(slot.min, Vec2::new(width, full_h)).translate(Vec2::new(shown_dx, bump * (k as f32 + 1.0).min(3.0) / 3.0));
        if h < 2.0 {
            continue;
        }
        let fade = (1.0 - shown_dx.abs() / width).clamp(0.0, 1.0) * (1.0 - ease_c);
        // Group corners: big at the ends, small between; a card peeling
        // away (or leaning) rounds all its corners.
        let peel = ((shown_dx.abs()) / 36.0).clamp(0.0, 1.0);
        let (big, small) = (22.0f32, 6.0f32);
        let c = |end: bool| (if end { big } else { small + (big - small) * peel }) as u8;
        let radius = CornerRadius { nw: c(first), ne: c(first), sw: c(last), se: c(last) };
        let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(Rect::from_min_max(Pos2::new(f32::NEG_INFINITY, slot.top()), Pos2::new(f32::INFINITY, slot.top() + h + 2.0))));
        painter.rect_filled(rect, radius, (if resp.hovered() || resp.dragged() { crate::shade::mix(p.container_high, p.on_surface, 0.06) } else { p.container_high }).gamma_multiply(fade));
        let x = rect.left() + 18.0;
        let titles = painter.with_clip_rect(painter.clip_rect().intersect(Rect::everything_left_of(rect.right() - 40.0)));
        titles.text(Pos2::new(x, rect.top() + if body.is_empty() { 15.0 } else { 11.0 }), Align2::LEFT_TOP, clip(&it.title, 36), FontId::proportional(14.0), p.on_surface.gamma_multiply(fade));
        if !body.is_empty() {
            painter.text(Pos2::new(x, rect.top() + 34.0), Align2::LEFT_TOP, clip(&body, 46), FontId::proportional(12.5), p.on_variant.gamma_multiply(fade));
        }
        let x_rect = Rect::from_center_size(rect.right_top() + Vec2::new(-22.0, 22.0), Vec2::splat(36.0));
        let xr = ui.interact(x_rect, Id::new(("dismiss", it.id)), Sense::click());
        if leave.is_none() {
            if xr.hovered() {
                painter.circle_filled(x_rect.center(), 13.0, p.primary_container);
            }
            let ink = if resp.hovered() || xr.hovered() { p.on_surface } else { p.on_variant.gamma_multiply(0.85) };
            painter.text(x_rect.center(), Align2::CENTER_CENTER, "\u{E711}", icon_font(10.0), ink.gamma_multiply(fade));
        }
        if xr.clicked() || resp.clicked() {
            debug_log(&format!("note click {} x={} card={} at {:?}", it.id, xr.clicked(), resp.clicked(), ctx.input(|i| i.pointer.interact_pos())));
        }
        if xr.clicked() && leave.is_none() {
            ctx.data_mut(|d| d.insert_temp(id.with("leave"), (1.0f32, now_t)));
        } else if resp.clicked() && leave.is_none() {
            *open_app = Some(app.to_owned());
        }
        if !last {
            ui.add_space(3.0 * (1.0 - ease_c));
        }
    }
    ctx.data_mut(|d| match held_now {
        Some(h) => {
            d.insert_temp(group.with("held"), h);
        }
        None => d.remove::<(usize, f32)>(group.with("held")),
    });
    if items.len() > 3 {
        let label = if unfolded { "Show less".to_owned() } else { format!("Show {} more", items.len() - shown) };
        let (strip, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
        let w = ui.painter().layout_no_wrap(label.clone(), crate::shade::medium(12.0), p.on_surface).size().x + 28.0;
        let chip = Rect::from_center_size(strip.center() + Vec2::new(0.0, 2.0), Vec2::new(w, 26.0));
        let resp = ui.interact(chip, group.with("more"), Sense::click());
        ui.painter().rect_filled(chip, CornerRadius::same(13), if resp.hovered() { crate::shade::mix(p.container_high, p.on_surface, 0.08) } else { p.container_high });
        ui.painter().text(chip.center(), Align2::CENTER_CENTER, label, crate::shade::medium(12.0), p.primary);
        if resp.clicked() {
            ctx.data_mut(|d| d.insert_temp(group.with("open"), !unfolded));
        }
    }
}


/// The dock's status pill: Wi-Fi, volume, battery, clock and a notification
/// count, the tray the hidden taskbar used to show. Opens the shade.
fn status_pill(ui: &mut egui::Ui, p: &Palette, rect: Rect, sys: &crate::system::System, notes: usize, open: bool) -> egui::Response {
    let st = sys.state.lock().map(|s| *s).unwrap_or_default();
    let id = Id::new(("status-pill", ui.ctx().viewport_id()));
    let resp = ui.interact(rect, id, Sense::click());
    let ctx = ui.ctx().clone();
    let on = crate::motion::spring(&ctx, id.with("on"), if open { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
    let hover = crate::motion::spring(&ctx, id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
    let press = crate::motion::spring(&ctx, id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, crate::motion::FAST);
    let fill = crate::shade::mix(p.container_highest, p.primary, on);
    let ink = crate::shade::mix(p.on_surface, p.on_primary, on);
    let soft = crate::shade::mix(p.on_variant, p.on_primary, on);
    let shown = rect.shrink(press * 2.0);
    ui.painter().rect_filled(shown, CornerRadius::same((16.0 - press * 4.0) as u8), crate::shade::mix(fill, ink, 0.07 * hover));

    // Badge, radios, battery, then the time over the date; centred as one row.
    let y = shown.center().y;
    let painter = ui.painter();
    let time = painter.layout_no_wrap(clock_text(), crate::shade::bold(14.5), ink);
    let date = painter.layout_no_wrap(short_date(), crate::shade::medium(10.5), soft);
    let clock_w = time.size().x.max(date.size().x);
    let percent = st.battery.map(|b| painter.layout_no_wrap(format!("{b}%"), crate::shade::medium(11.5), ink));
    let badge_w = if notes > 0 { 18.0 + 12.0 } else { 0.0 };
    let battery_w = percent.as_ref().map_or(0.0, |g| 10.0 + 17.0 + 3.0 + g.size().x);
    let total = badge_w + 16.0 + 9.0 + 16.0 + battery_w + 14.0 + clock_w;
    let mut x = shown.center().x - total / 2.0;
    if notes > 0 {
        let at = Pos2::new(x + 9.0, y);
        painter.circle_filled(at, 9.0, crate::shade::mix(p.primary, p.on_primary, on));
        let n = if notes > 9 { "9+".to_owned() } else { notes.to_string() };
        painter.text(at, Align2::CENTER_CENTER, n, crate::shade::bold(10.0), crate::shade::mix(p.on_primary, p.primary, on));
        x += badge_w;
    }
    let wifi = if st.airplane { "\u{E709}" } else if st.wifi == Some(true) { "\u{E701}" } else { "\u{EB5E}" };
    let vol = if st.muted || st.volume == 0.0 { "\u{E74F}" } else if st.volume < 0.34 { "\u{E993}" } else if st.volume < 0.67 { "\u{E994}" } else { "\u{E995}" };
    painter.text(Pos2::new(x + 8.0, y), Align2::CENTER_CENTER, wifi, icon_font(15.0), ink);
    x += 16.0 + 9.0;
    painter.text(Pos2::new(x + 8.0, y), Align2::CENTER_CENTER, vol, icon_font(15.0), ink);
    x += 16.0;
    if let (Some(b), Some(g)) = (st.battery, percent) {
        // Segoe's battery glyphs come in tenths, plain then charging.
        let level = ((b as u32 + 5) / 10).min(10);
        let base = if st.charging { 0xEBAB } else { 0xEBA0 };
        let glyph = char::from_u32(base + level).unwrap_or('\u{EBAA}');
        let low = level <= 2 && !st.charging;
        x += 10.0;
        painter.text(Pos2::new(x + 8.5, y), Align2::CENTER_CENTER, glyph, icon_font(16.0), if low { crate::shade::mix(p.error, ink, on) } else { ink });
        x += 17.0 + 3.0;
        let size = g.size();
        painter.galley(Pos2::new(x, y - size.y / 2.0), g, ink);
        x += size.x;
    }
    x += 14.0;
    let (th, dh) = (time.size().y, date.size().y);
    let block = th + dh - 1.0;
    let time_w = time.size().x;
    let date_w = date.size().x;
    painter.galley(Pos2::new(x + clock_w - time_w, y - block / 2.0), time, ink);
    painter.galley(Pos2::new(x + clock_w - date_w, y - block / 2.0 + th - 1.0), date, soft);
    tooltip(ui, p, resp.id, rect, resp.hovered(), &format!("{}  ·  Win+N", date_text()));
    resp
}

/// A Material plain tooltip above the hovered dock item.
/// The launcher's non-app answers: a calculator card, then rows for settings,
/// recent files and web search.
#[allow(clippy::too_many_arguments)]
fn extra_rows(ui: &mut egui::Ui, p: &Palette, width: f32, extras: &[crate::launcher::Extra], run: &mut Option<crate::launcher::Extra>, query: &str, loader: &mut Option<crate::icons::Icons>, selected: Option<usize>) {
    use crate::launcher::Extra;
    let ctx = ui.ctx().clone();
    let mut last_kind = "";
    for (k, e) in extras.iter().enumerate() {
        if let Extra::Calc(expr, value) = e {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 128.0), Sense::hover());
            let card = rect.shrink2(Vec2::new(8.0, 6.0));
            let resp = ui.interact(card, Id::new("calc-card"), Sense::click());
            let hover = crate::motion::spring(&ctx, Id::new("calc-hover"), if resp.hovered() { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
            ui.painter().rect_filled(card, CornerRadius::same(28), crate::shade::mix(p.primary_container, p.primary, 0.08 * hover));
            ui.painter().text(card.left_top() + Vec2::new(30.0, 20.0), Align2::LEFT_TOP, expr, crate::shade::text(15.0), p.on_primary_container.gamma_multiply(0.75));
            let waiting = crate::currency::is_status(value);
            let (shown, size) = if waiting { (value.clone(), 24.0) } else { (format!("= {value}"), 40.0) };
            ui.painter().text(card.left_bottom() + Vec2::new(30.0, -14.0), Align2::LEFT_BOTTOM, shown, crate::shade::bold(size), p.on_primary_container);
            if waiting {
                // The rates arrive on a background thread.
                ctx.request_repaint_after(Duration::from_millis(250));
                if resp.clicked() {
                    *run = Some(e.clone());
                }
                continue;
            }
            let copied = ctx.data(|d| d.get_temp::<Instant>(Id::new("calc-copied"))).is_some_and(|t| t.elapsed() < Duration::from_millis(1600));
            let hint = if copied { "\u{E73E}  Copied" } else { "Enter to copy" };
            let chip = Rect::from_min_size(Pos2::new(card.right() - 150.0, card.center().y - 18.0), Vec2::new(126.0, 36.0));
            ui.painter().rect_filled(chip, CornerRadius::same(18), if copied { p.primary } else { p.surface.gamma_multiply(0.35) });
            let fg = if copied { p.on_primary } else { p.on_primary_container };
            if copied {
                ui.painter().text(chip.center() - Vec2::new(28.0, 0.0), Align2::CENTER_CENTER, "\u{E73E}", icon_font(14.0), fg);
                ui.painter().text(chip.center() + Vec2::new(10.0, 0.0), Align2::CENTER_CENTER, "Copied", crate::shade::medium(13.0), fg);
                ctx.request_repaint_after(Duration::from_millis(200));
            } else {
                ui.painter().text(chip.center(), Align2::CENTER_CENTER, hint, crate::shade::medium(13.0), fg);
            }
            if resp.clicked() {
                *run = Some(e.clone());
            }
            continue;
        }
        let (kind, title, sub, glyph) = match e {
            Extra::Window(_, t, app, _) => ("Open windows", t.clone(), app.clone(), '\u{E737}'),
            Extra::Clip(t, age) => ("Clipboard", t.split_whitespace().collect::<Vec<_>>().join(" "), format!("Copied {age} \u{00B7} Enter to copy again"), '\u{E77F}'),
            Extra::Command(t, _, g) => ("Commands", t.to_string(), "Monet".to_owned(), *g),
            Extra::Setting(t, _, g) => ("Settings", t.to_string(), "Windows Settings".to_owned(), *g),
            Extra::File(n, _) => ("Recent files", n.clone(), "Opened recently".to_owned(), if n.contains('.') { '\u{E8A5}' } else { '\u{E8B7}' }),
            Extra::Snippet(k, t) => ("Snippets", t.split_whitespace().collect::<Vec<_>>().join(" "), format!(";{k}  \u{00B7}  Enter to copy"), '\u{E70F}'),
            Extra::Link(t, url, g) => ("Quicklinks", t.clone(), url.split('/').nth(2).unwrap_or("").to_owned(), *g),
            Extra::Web(q) => ("Web", format!("Search the web for \u{201C}{q}\u{201D}"), "Google".to_owned(), '\u{E774}'),
            Extra::Remind(secs, text) => {
                let when = crate::reminders::when(*secs, crate::reminders::day_secs());
                let mut when = when.chars();
                let when: String = when.next().into_iter().flat_map(char::to_uppercase).chain(when).collect();
                ("Reminder", format!("Remind: {text}"), format!("{when}  \u{00B7}  Enter to set"), '\u{EA8F}')
            }
            Extra::Pending(Some(r)) => ("Reminders", r.text.clone(), format!("Due in {}  \u{00B7}  Click to cancel", crate::reminders::span(r.left().as_secs())), '\u{E916}'),
            Extra::Pending(None) => ("Reminders", "Set a reminder".to_owned(), "Try: remind me in 20 min to call".to_owned(), '\u{EA8F}'),
            Extra::Calc(..) => unreachable!(),
        };
        if kind != last_kind {
            let (head, _) = ui.allocate_exact_size(Vec2::new(width, 34.0), Sense::hover());
            ui.painter().text(head.left_center() + Vec2::new(12.0, 2.0), Align2::LEFT_CENTER, kind, crate::shade::medium(14.0), p.primary);
            last_kind = kind;
        }
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 58.0), Sense::hover());
        let row = rect.shrink2(Vec2::new(8.0, 3.0));
        let id = Id::new(("extra", k, query));
        let resp = ui.interact(row, id, Sense::click());
        let picked = selected == Some(k);
        if picked && ctx.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
            ui.scroll_to_rect(row, None);
        }
        // The keyboard pick is the strong highlight; the pointer only hints.
        let hover = crate::motion::spring(&ctx, id.with("h"), if picked { 1.0 } else if resp.hovered() { 0.45 } else { 0.0 }, crate::motion::EFFECTS);
        ui.painter().rect_filled(row, CornerRadius::same(18), crate::shade::mix(p.container, p.secondary_container, hover));
        let dot = Pos2::new(row.left() + 30.0, row.center().y);
        let icon = match e {
            Extra::Window(_, _, _, exe) => loader.as_mut().and_then(|l| l.get(exe)),
            _ => None,
        };
        match icon {
            Some(t) => crate::iconstyle::paint(ui.painter(), Rect::from_center_size(dot, Vec2::splat(36.0)), &t, p),
            None => {
                ui.painter().circle_filled(dot, 18.0, crate::shade::mix(p.secondary_container, p.on_secondary_container, 0.1 + 0.08 * hover));
                ui.painter().text(dot, Align2::CENTER_CENTER, glyph.to_string(), icon_font(16.0), p.on_secondary_container);
            }
        }
        ui.painter().text(Pos2::new(row.left() + 62.0, row.center().y - 9.0), Align2::LEFT_CENTER, clip(&title, 70), crate::shade::medium(14.5), p.on_surface);
        ui.painter().text(Pos2::new(row.left() + 62.0, row.center().y + 11.0), Align2::LEFT_CENTER, sub, crate::shade::text(12.0), p.on_variant);
        let end = match e {
            Extra::Clip(..) | Extra::Snippet(..) => "\u{E8C8}",
            Extra::Window(..) => "\u{E8A7}",
            Extra::Command(..) => "\u{E768}",
            Extra::Remind(..) => "\u{E710}",
            Extra::Pending(Some(_)) => "\u{E711}",
            Extra::Pending(None) => "",
            _ => "\u{E8A7}",
        };
        ui.painter().text(Pos2::new(row.right() - 22.0, row.center().y), Align2::CENTER_CENTER, end, icon_font(13.0), p.on_variant.gamma_multiply(0.5 + 0.5 * hover));
        if resp.clicked() {
            *run = Some(e.clone());
        }
    }
    ui.add_space(6.0);
}

/// "now", "2 min ago", "1 h ago".
fn ago(d: Duration) -> String {
    match d.as_secs() {
        0..60 => "just now".to_owned(),
        s @ 60..3600 => format!("{} min ago", s / 60),
        s @ 3600..172_800 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}

fn tooltip(ui: &egui::Ui, p: &Palette, id: Id, anchor: Rect, show: bool, text: &str) {
    // No tooltips over an open menu.
    let show = show && !egui::Popup::is_any_open(ui.ctx());
    let t = ui.ctx().animate_bool_with_time(id.with("tip"), show, 0.12);
    if t <= 0.0 {
        return;
    }
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.0), p.surface);
    let size = galley.size() + Vec2::new(20.0, 10.0);
    let mut rect = Rect::from_center_size(Pos2::new(anchor.center().x, anchor.top() - 8.0 - size.y / 2.0 + (1.0 - t) * 4.0), size);
    // Keep it inside the window: the dock window ends at the bar's edges.
    let bounds = ui.ctx().content_rect().shrink(4.0);
    if rect.right() > bounds.right() {
        rect = rect.translate(Vec2::new(bounds.right() - rect.right(), 0.0));
    }
    if rect.left() < bounds.left() {
        rect = rect.translate(Vec2::new(bounds.left() - rect.left(), 0.0));
    }
    let painter = ui.painter().clone().with_layer_id(egui::LayerId::new(egui::Order::Tooltip, Id::new("dock_tips")));
    painter.rect_filled(rect, CornerRadius::same(8), p.on_surface.gamma_multiply(0.92 * t));
    painter.galley(rect.center() - galley.size() / 2.0, galley, p.surface.gamma_multiply(t));
}

impl App {
}

impl Island {
    fn query_focused(&self, _ctx: &egui::Context) -> bool {
        self.typing && !self.query.is_empty()
    }
}

/// The Segoe icon font Windows ships (registered by `theme::install_fonts`).
pub(crate) fn icon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("icons".into()))
}

pub(crate) fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn date_text() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: plain query returning a struct.
    let t = unsafe { GetLocalTime() };
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    format!("{}, {} {}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, MONTHS[(t.wMonth as usize + 11) % 12])
}

/// "Wed 23", under the time in the dock.
fn short_date() -> String {
    let full = date_text();
    let mut words = full.split(|c: char| c == ',' || c == ' ').filter(|w| !w.is_empty());
    let day: String = words.next().unwrap_or_default().chars().take(3).collect();
    format!("{day} {}", words.next().unwrap_or_default())
}

/// Set from the config: Monet writes "9:05" instead of "21:05".
static TWELVE_HOUR: AtomicBool = AtomicBool::new(false);

/// "21:05" (or "9:05 pm"), for snippets.
pub fn clock_now() -> String {
    let (h, _) = hour_minute();
    let half = if !TWELVE_HOUR.load(Ordering::Relaxed) { "" } else if h < 12 { " am" } else { " pm" };
    clock_text() + half
}

fn hour_minute() -> (u16, u16) {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: plain query returning a struct.
    let t = unsafe { GetLocalTime() };
    (t.wHour, t.wMinute)
}

/// What At a Glance shows after the weather: the reminder or meeting that
/// comes first, as long as it is today or tomorrow. A day-long event fills
/// in when there is neither.
fn up_next() -> Option<(String, String)> {
    let now = crate::reminders::now();
    let (meeting, all_day) = crate::agenda::next();
    let reminder = crate::reminders::next().map(|r| (r.at, r.text));
    let first = [reminder, meeting.map(|e| (e.start, e.title))].into_iter().flatten().min_by_key(|(at, _)| *at);
    let day = crate::reminders::day_secs();
    match first.filter(|(at, _)| day + at.saturating_sub(now) < 2 * 86_400) {
        Some((at, title)) => {
            let left = at.saturating_sub(now);
            let when = if left == 0 { "Now".to_owned() } else { crate::reminders::when(left, day) };
            Some((capitalised(&when), title))
        }
        None => all_day.map(|e| ("Today".to_owned(), e.title)),
    }
}

/// "in 20 min" reads as a label once it starts with a capital.
fn capitalised(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn clock_text() -> String {
    let (h, m) = hour_minute();
    format!("{}:{m:02}", crate::widgets::hour_text(h.into(), !TWELVE_HOUR.load(Ordering::Relaxed)))
}

/// Android-style badge dot with the count.
fn dot(ui: &egui::Ui, at: Pos2, count: usize, p: &Palette) {
    let r = if count > 9 { 9.0 } else { 8.0 };
    ui.painter().circle_filled(at, r + 1.5, p.container);
    ui.painter().circle_filled(at, r, p.primary);
    ui.painter().text(at, Align2::CENTER_CENTER, if count > 9 { "9+".to_owned() } else { count.to_string() }, FontId::proportional(10.0), p.on_primary);
}




/// Monet's icon as the window/taskbar icon.
pub fn app_icon() -> std::sync::Arc<egui::IconData> {
    // Decoded once: the windows that carry it ask for it on every frame.
    static ICON: std::sync::LazyLock<std::sync::Arc<egui::IconData>> = std::sync::LazyLock::new(|| {
        let img = image::load_from_memory(include_bytes!("../assets/monet.png")).map(|i| i.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8());
        std::sync::Arc::new(img.map_or_else(|_| egui::IconData::default(), |i| egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() }))
    });
    ICON.clone()
}
