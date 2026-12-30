//! Material You widgets that live on the wallpaper, under every window: a
//! cookie clock, the weather, the month, the PC's vitals, what's playing, a
//! line about today, a to-do list and a sticky note.
//!
//! Each widget is its own small window and a *deferred* viewport, so it paints
//! on its own schedule (about once a second at most) and never slows the dock.

use std::{
    collections::HashMap,
    f32::consts::TAU,
    sync::{Arc, Mutex, atomic::AtomicBool, atomic::Ordering},
    time::Duration,
};

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, Vec2, ViewportBuilder, ViewportId};

use crate::{
    live::{self, Weather},
    media::Cmd,
    notes::Pad,
    shade::{bold, icon, medium, mix, text},
    shell,
    theme::Palette,
};

/// Key, name, glyph and size in points.
pub const ALL: [(&str, &str, &str, Vec2); 8] = [
    ("glance", "At a Glance", "\u{E890}", Vec2::new(388.0, 56.0)),
    ("clock", "Clock", "\u{E823}", Vec2::new(188.0, 188.0)),
    ("weather", "Weather", "\u{E706}", Vec2::new(188.0, 188.0)),
    ("calendar", "Calendar", "\u{E787}", Vec2::new(188.0, 188.0)),
    ("system", "Battery and PC", "\u{E950}", Vec2::new(188.0, 188.0)),
    ("todo", "To-do", "\u{E9D5}", Vec2::new(188.0, 188.0)),
    ("note", "Sticky note", "\u{E70B}", Vec2::new(188.0, 188.0)),
    ("music", "Music", "\u{E8D6}", Vec2::new(388.0, 112.0)),
];
/// What is on the wallpaper before anyone chooses.
pub const DEFAULT_ON: [&str; 5] = ["clock", "weather", "calendar", "system", "music"];
const GAP: f32 = 12.0;

/// Clock styles: key and name.
pub const CLOCKS: [(&str, &str); 4] = [("cookie", "Cookie"), ("stack", "Stacked"), ("dial", "Dial"), ("words", "Words")];

pub fn title(key: &str) -> String {
    format!("Monet widget {key}")
}

/// Everything the widgets show, refreshed by the main loop.
#[derive(Clone, Default)]
pub struct Data {
    pub palette: Option<Palette>,
    pub weather: Option<Weather>,
    pub battery: Option<u8>,
    pub charging: bool,
    pub cpu: f32,
    pub ram: f32,
    pub song: String,
    pub artist: String,
    pub playing: bool,
    pub active: bool,
    pub progress: f32,
    pub cover: Option<TextureHandle>,
    pub clock_style: String,
    pub clock_seconds: bool,
    pub clock_24h: bool,
    /// The next thing on today's list: when, and what.
    pub next: Option<(String, String)>,
    /// Which reading of the calendar this is.
    pub agenda: u64,
}

impl Data {
    /// What makes a repaint worth it. Percentages are rounded, so noise in the
    /// CPU reading doesn't count.
    fn same(&self, o: &Data) -> bool {
        self.palette.map(|p| (p.primary, p.surface)) == o.palette.map(|p| (p.primary, p.surface))
            && self.weather.as_ref().map(|w| (w.temp, w.code)) == o.weather.as_ref().map(|w| (w.temp, w.code))
            && (self.battery, self.charging, self.playing, self.active) == (o.battery, o.charging, o.playing, o.active)
            && self.song == o.song
            && self.next == o.next
            && self.agenda == o.agenda
            && self.clock_style == o.clock_style
            && (self.clock_seconds, self.clock_24h) == (o.clock_seconds, o.clock_24h)
            && self.cover.as_ref().map(|c| c.id()) == o.cover.as_ref().map(|c| c.id())
    }
}

pub struct Board {
    pub on: Vec<String>,
    data: Arc<Mutex<Data>>,
    pos: Arc<Mutex<HashMap<String, (f32, f32)>>>,
    sent: Arc<Mutex<Vec<Cmd>>>,
    settings: Arc<AtomicBool>,
    next_clock: Arc<AtomicBool>,
    pad: Arc<Mutex<Pad>>,
}

impl Board {
    pub fn new(on: Vec<String>, pos: HashMap<String, (f32, f32)>) -> Self {
        Self { on, data: Default::default(), pos: Arc::new(Mutex::new(pos)), sent: Default::default(), settings: Default::default(), next_clock: Default::default(), pad: Arc::new(Mutex::new(Pad::load())) }
    }

    /// Back to the default arrangement.
    pub fn tidy(&self) {
        self.pos.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Music buttons pressed on the widget since the last call.
    pub fn take_commands(&self) -> Vec<Cmd> {
        std::mem::take(&mut *self.sent.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Whether a widget was right-clicked (opens the Desktop settings).
    pub fn take_settings(&self) -> bool {
        self.settings.swap(false, Ordering::Relaxed)
    }

    /// Whether the clock was clicked (moves to the next style).
    pub fn take_next_clock(&self) -> bool {
        self.next_clock.swap(false, Ordering::Relaxed)
    }

    pub fn show(&self, ctx: &egui::Context, screen: (f32, f32), data: Data) {
        let changed = {
            let mut d = self.data.lock().unwrap_or_else(|e| e.into_inner());
            let changed = !d.same(&data);
            *d = data;
            changed
        };
        for (key, _, _, size) in ALL {
            if !self.on.iter().any(|k| k == key) {
                continue;
            }
            let id = ViewportId::from_hash_of(("monet-widget", key));
            let at = self.pos.lock().unwrap_or_else(|e| e.into_inner()).get(key).copied();
            let at = keep_in(at.map_or_else(|| home(key, &self.on, screen), |(x, y)| Pos2::new(x, y)), size, screen);
            let builder = ViewportBuilder::default()
                .with_title(title(key))
                .with_visible(false)
                .with_decorations(false)
                .with_transparent(true)
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(false)
                .with_inner_size(size)
                .with_position(at);
            let (data, pos, sent, settings) = (self.data.clone(), self.pos.clone(), self.sent.clone(), self.settings.clone());
            let next_clock = self.next_clock.clone();
            let pad = self.pad.clone();
            ctx.show_viewport_deferred(id, builder, move |ui, _| {
                let ctx = ui.ctx().clone();
                let name = title(key);
                shell::clean_window(&name);
                if !matches!(key, "todo" | "note") {
                    shell::make_noactivate(&name);
                }
                crate::ui::show_when_ready(&ctx);
                let d = data.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let Some(p) = d.palette else { return };
                egui::CentralPanel::default().frame(egui::Frame::NONE).show(ui, |ui| {
                    let r = Rect::from_min_size(ui.max_rect().min, size);
                    let resp = ui.interact(r, Id::new(("widget", key)), Sense::click_and_drag());
                    let at = drag(&ctx, key, &resp, at, size, screen, &pos);
                    crate::ui::place(&ctx, key, at, Some(size));
                    if resp.secondary_clicked() {
                        settings.store(true, Ordering::Relaxed);
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                    // Lifted while it is dragged, as Android does it.
                    let lift = crate::motion::spring(&ctx, Id::new(("widget-lift", key)), if resp.dragged() { 1.0 } else { 0.0 }, crate::motion::FAST);
                    let r = r.shrink(2.0 + 4.0 * lift.max(0.0));
                    match key {
                        "clock" => {
                            if resp.clicked() {
                                next_clock.store(true, Ordering::Relaxed);
                                ctx.request_repaint_of(ViewportId::ROOT);
                            }
                            clock(ui, &p, r, &d);
                        }
                        "weather" => weather(ui, &p, r, d.weather.as_ref()),
                        "calendar" => calendar(ui, &p, r),
                        "glance" => glance(ui, &p, r, &d),
                        "todo" => todo(ui, &p, r, &mut pad.lock().unwrap_or_else(|e| e.into_inner())),
                        "note" => note(ui, &p, r, &mut pad.lock().unwrap_or_else(|e| e.into_inner())),
                        "system" => vitals(ui, &p, r, &d),
                        _ => {
                            for c in music(ui, &p, r, &d) {
                                sent.lock().unwrap_or_else(|e| e.into_inner()).push(c);
                                ctx.request_repaint_of(ViewportId::ROOT);
                            }
                        }
                    }
                });
                // Nobody sees a widget under a maximised window: save the work.
                let ppp = ctx.pixels_per_point();
                let hidden = shell::foreground_covers(at.x * ppp, at.y * ppp, (at.x + size.x) * ppp, (at.y + size.y) * ppp) == Some(true);
                let every = match key {
                    _ if hidden => 3000,
                    "clock" => 1000,
                    "music" if d.playing => 1000,
                    "system" => 3000,
                    _ => 20_000,
                };
                ctx.request_repaint_after(Duration::from_millis(every));
            });
            if changed {
                ctx.request_repaint_of(id);
            }
        }
    }
}

fn keep_in(at: Pos2, size: Vec2, (sw, sh): (f32, f32)) -> Pos2 {
    Pos2::new(at.x.clamp(0.0, (sw - size.x).max(0.0)), at.y.clamp(0.0, (sh - size.y).max(0.0)))
}

/// The default spot: a two-column board in the top-right corner, without
/// holes for the widgets that are off. What doesn't fit under it starts a
/// second board to the left.
fn home(key: &str, on: &[String], (sw, sh): (f32, f32)) -> Pos2 {
    const SMALL: f32 = 188.0;
    const WIDE: f32 = 388.0;
    let shown: Vec<_> = ALL.iter().filter(|w| on.iter().any(|k| k == w.0)).collect();
    let small: Vec<&str> = shown.iter().filter(|w| w.3.x < 200.0).map(|w| w.0).collect();
    let (mut left, mut y, mut col) = (sw - WIDE - 28.0, 28.0, 0);
    for (k, _, _, size) in &shown {
        let wide = size.x > 200.0;
        if wide && col == 1 {
            y += SMALL + GAP;
            col = 0;
        }
        if col == 0 && y > 28.0 && y + size.y > sh - GAP {
            left -= WIDE + GAP;
            y = 28.0;
        }
        if *k == key {
            // An odd small widget sits against the screen's edge.
            let alone = small.len() % 2 == 1 && small.last() == Some(k);
            return Pos2::new(if col == 1 || alone { left + SMALL + GAP } else { left }, y);
        }
        if wide {
            y += size.y + GAP;
        } else {
            if col == 1 {
                y += SMALL + GAP;
            }
            col = 1 - col;
        }
    }
    Pos2::new(left, y)
}

/// Follows the pointer while dragged and saves the spot when let go.
fn drag(ctx: &egui::Context, key: &str, resp: &egui::Response, at: Pos2, size: Vec2, screen: (f32, f32), pos: &Mutex<HashMap<String, (f32, f32)>>) -> Pos2 {
    let grab = Id::new(("widget-grab", key));
    let ppp = ctx.pixels_per_point().max(0.5);
    let (cx, cy) = shell::cursor();
    let cur = Pos2::new(cx / ppp, cy / ppp);
    if resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.data_mut(|d| d.insert_temp(grab, cur - at));
    }
    let Some(off) = ctx.data(|d| d.get_temp::<Vec2>(grab)) else {
        return pos.lock().unwrap_or_else(|e| e.into_inner()).get(key).map_or(at, |(x, y)| keep_in(Pos2::new(*x, *y), size, screen));
    };
    // An 8 pt grid makes it easy to line widgets up.
    let to = cur - off;
    let to = keep_in(Pos2::new((to.x / 8.0).round() * 8.0, (to.y / 8.0).round() * 8.0), size, screen);
    pos.lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_owned(), (to.x, to.y));
    if shell::left_button_down() {
        ctx.request_repaint_after(Duration::from_millis(12));
    } else {
        ctx.data_mut(|d| d.remove::<Vec2>(grab));
        let mut c = crate::apps::load_config();
        c.widget_pos.insert(key.to_owned(), (to.x, to.y));
        crate::apps::save_config(&c);
    }
    to
}

// ---------------------------------------------------------------- shapes

/// The outline of an M3 "cookie": a circle with soft waves.
fn cookie_points(c: Pos2, r: f32, lobes: usize, depth: f32, rot: f32) -> Vec<(Pos2, Vec2)> {
    let n = 180;
    (0..n)
        .map(|k| {
            let a = k as f32 * TAU / n as f32;
            let rr = r * (1.0 - depth + depth * (a * lobes as f32).cos());
            (c + Vec2::angled(a + rot) * rr, Vec2::angled(a + rot))
        })
        .collect()
}

pub fn cookie(painter: &egui::Painter, c: Pos2, r: f32, lobes: usize, depth: f32, rot: f32, fill: Color32) {
    fan(painter, c, &cookie_points(c, r, lobes, depth, rot), fill, None);
}

/// A picture cut to the cookie shape.
pub fn cookie_image(painter: &egui::Painter, c: Pos2, r: f32, lobes: usize, depth: f32, rot: f32, tex: &TextureHandle) {
    fan(painter, c, &cookie_points(c, r, lobes, depth, rot), Color32::WHITE, Some((tex.id(), r)));
}

/// Fills a star-shaped outline from its centre, with a one-pixel soft edge.
fn fan(painter: &egui::Painter, c: Pos2, pts: &[(Pos2, Vec2)], fill: Color32, tex: Option<(egui::TextureId, f32)>) {
    let mut m = tex.map_or_else(Mesh::default, |(id, _)| Mesh::with_texture(id));
    let mut put = |m: &mut Mesh, at: Pos2, col: Color32| match tex {
        Some((_, r)) => m.vertices.push(egui::epaint::Vertex { pos: at, uv: Pos2::new(0.5, 0.5) + (at - c) / (2.0 * r + 1.0), color: col }),
        None => m.colored_vertex(at, col),
    };
    put(&mut m, c, fill);
    let e = 0.5 / painter.ctx().pixels_per_point().max(0.5);
    for (at, dir) in pts {
        put(&mut m, *at - *dir * e, fill);
        put(&mut m, *at + *dir * e, Color32::TRANSPARENT);
    }
    let n = pts.len() as u32;
    for k in 0..n {
        let (a, b) = (1 + 2 * k, 1 + 2 * ((k + 1) % n));
        m.add_triangle(0, a, b);
        m.add_triangle(a, a + 1, b);
        m.add_triangle(b, a + 1, b + 1);
    }
    painter.add(Shape::mesh(m));
}

/// One line of text, cut with "…" at the given width.
pub fn fit(painter: &egui::Painter, at: Pos2, anchor: Align2, s: &str, font: egui::FontId, col: Color32, width: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    let g = painter.layout_job(job);
    painter.galley(anchor.anchor_size(at, g.size()).min, g, col);
}

fn hand(painter: &egui::Painter, c: Pos2, a: f32, from: f32, to: f32, w: f32, col: Color32) {
    let d = Vec2::angled(a - TAU / 4.0);
    painter.line_segment([c + d * from, c + d * to], Stroke::new(w, col));
    painter.circle_filled(c + d * from, w / 2.0, col);
    painter.circle_filled(c + d * to, w / 2.0, col);
}

// ---------------------------------------------------------------- widgets

fn local_time() -> (f32, f32, f32) {
    // SAFETY: plain query returning a struct.
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wHour as f32, t.wMinute as f32, t.wSecond as f32)
}

fn clock(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    match d.clock_style.as_str() {
        "stack" => stacked(ui, p, r, d),
        "dial" => dial(ui, p, r, d),
        "words" => words(ui, p, r),
        _ => cookie_clock(ui, p, r, d.clock_seconds),
    }
}

/// "Wed 23".
fn day_text() -> String {
    let (y, mo, d) = live::today();
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][live::weekday(y, mo, d) as usize % 7];
    format!("{day} {d}")
}

/// Big digits, hours over minutes, as on a Pixel lock screen.
/// "09" on a 24-hour clock, "9" on a 12-hour one.
pub fn hour_text(h: u32, twenty_four: bool) -> String {
    if twenty_four { format!("{h:02}") } else { ((h + 11) % 12 + 1).to_string() }
}

fn stacked(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(48), p.primary_container);
    let (h, m, s) = local_time();
    let (h, m, s) = (h as u32, m as u32, s as u32);
    let hour = hour_text(h, d.clock_24h);
    let x = r.center().x;
    let unit = r.height() / 180.0;
    painter.text(Pos2::new(x, r.top() + 48.0 * unit), Align2::CENTER_CENTER, hour, bold(70.0 * unit), p.on_primary_container);
    painter.text(Pos2::new(x, r.top() + 112.0 * unit), Align2::CENTER_CENTER, format!("{m:02}"), bold(70.0 * unit), p.primary);
    let line = if d.clock_seconds { format!("{}  \u{2022}  {s:02}", day_text()) } else { day_text() };
    painter.text(Pos2::new(x, r.bottom() - 22.0 * unit), Align2::CENTER_CENTER, line, medium(13.0), p.on_primary_container.gamma_multiply(0.75));
}

/// A plain round face with minute ticks and the four quarters numbered.
fn dial(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    let painter = ui.painter();
    let c = r.center();
    let rad = r.width() / 2.0;
    painter.circle_filled(c, rad, p.container);
    for i in 0..60 {
        let a = i as f32 / 60.0 * TAU - TAU / 4.0;
        let big = i % 5 == 0;
        // The quarters carry numbers instead.
        if i % 15 == 0 {
            continue;
        }
        let dir = Vec2::angled(a);
        let (len, width, col) = if big { (8.0, 2.5, p.on_surface) } else { (3.0, 1.0, p.outline) };
        painter.line_segment([c + dir * (rad - 8.0 - len), c + dir * (rad - 8.0)], Stroke::new(width, col));
    }
    for (i, n) in ["12", "3", "6", "9"].into_iter().enumerate() {
        let at = c + Vec2::angled(i as f32 * TAU / 4.0 - TAU / 4.0) * (rad - 18.0);
        painter.text(at, Align2::CENTER_CENTER, n, bold(15.0), p.on_surface);
    }
    let (h, m, s) = local_time();
    let (ha, ma) = ((h % 12.0 + m / 60.0) / 12.0 * TAU, (m + s / 60.0) / 60.0 * TAU);
    // The date moves up when a hand would cross it.
    let low = [ha, ma].iter().any(|a| (a - TAU / 2.0).abs() < TAU / 12.0);
    let date_y = if low { -rad * 0.34 } else { rad * 0.34 };
    painter.text(c + Vec2::new(0.0, date_y), Align2::CENTER_CENTER, day_text(), medium(12.0), p.on_variant);
    hand(painter, c, ha, 0.0, rad * 0.46, 7.0, p.on_surface);
    hand(painter, c, ma, 0.0, rad * 0.68, 4.5, p.primary);
    if d.clock_seconds {
        hand(painter, c, s / 60.0 * TAU, -rad * 0.14, rad * 0.74, 1.6, p.tertiary);
    }
    painter.circle_filled(c, 5.0, if d.clock_seconds { p.tertiary } else { p.primary });
    painter.circle_filled(c, 2.0, p.container);
}

/// The time to the nearest five minutes, one phrase per line.
fn in_words(h: u32, m: u32) -> Vec<&'static str> {
    const HOURS: [&str; 12] = ["twelve", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven"];
    let five = (m + 2) / 5 * 5;
    // Past the half hour it counts towards the next one.
    let hour = HOURS[((h + u32::from(five > 30)) % 12) as usize];
    let gap = match five.min(60 - five) {
        0 => return vec![hour, "o'clock"],
        5 => "five",
        10 => "ten",
        15 => "quarter",
        20 => "twenty",
        25 => "twenty-five",
        _ => "half",
    };
    vec![gap, if five > 30 { "to" } else { "past" }, hour]
}

fn words(ui: &egui::Ui, p: &Palette, r: Rect) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(36), p.tertiary_container);
    let (h, m, _) = local_time();
    let lines = in_words(h as u32, m as u32);
    let (left, width) = (r.left() + 20.0, r.width() - 32.0);
    let top = r.center().y - 12.0 - (lines.len() as f32 - 1.0) * 16.0;
    for (i, line) in lines.iter().enumerate() {
        // The hour is the word that matters.
        let hour = i == if lines.len() == 2 { 0 } else { 2 };
        let col = if hour { p.on_tertiary_container } else { p.on_tertiary_container.gamma_multiply(0.68) };
        fit(painter, Pos2::new(left, top + i as f32 * 32.0), Align2::LEFT_CENTER, line, if hour { bold(29.0) } else { medium(27.0) }, col, width);
    }
    fit(painter, Pos2::new(left, r.bottom() - 22.0), Align2::LEFT_CENTER, &day_text(), medium(13.0), p.on_tertiary_container.gamma_multiply(0.75), width);
}

fn cookie_clock(ui: &egui::Ui, p: &Palette, r: Rect, seconds: bool) {
    let c = r.center();
    let rad = r.width() / 2.0;
    let painter = ui.painter();
    cookie(painter, c, rad, 12, 0.035, 0.0, p.primary_container);
    // Hour marks, the quarters a little stronger.
    for i in 0..12 {
        let at = c + Vec2::angled(i as f32 / 12.0 * TAU) * rad * 0.80;
        let (size, strength) = if i % 3 == 0 { (2.6, 0.6) } else { (1.6, 0.35) };
        painter.circle_filled(at, size, p.on_primary_container.gamma_multiply(strength));
    }
    let (h, m, s) = local_time();
    // The date sits low, and moves only when a hand is in the way.
    let (ha, ma) = ((h % 12.0 + m / 60.0) / 12.0 * TAU, (m + s / 60.0) / 60.0 * TAU);
    let clear = |side: f32| {
        let off = |a: f32| { let d = (a - side).rem_euclid(TAU); d.min(TAU - d) };
        off(ha).min(off(ma))
    };
    let side = [TAU / 2.0, 0.0, TAU / 4.0, TAU * 0.75].into_iter().find(|s| clear(*s) > TAU / 9.0).unwrap_or(TAU / 2.0);
    let date = painter.layout_no_wrap(day_text(), medium(12.0), p.on_primary_container);
    let chip = Rect::from_center_size(c + Vec2::angled(side - TAU / 4.0) * rad * 0.46, date.size() + Vec2::new(18.0, 7.0));
    painter.rect_filled(chip, CornerRadius::same(12), mix(p.primary_container, p.on_primary_container, 0.13));
    painter.galley(chip.center() - date.size() / 2.0, date, p.on_primary_container);
    hand(painter, c, ha, 0.0, rad * 0.44, 11.0, p.on_primary_container);
    hand(painter, c, ma, 0.0, rad * 0.68, 7.0, p.primary);
    painter.circle_filled(c, 7.0, p.primary);
    painter.circle_filled(c, 2.5, p.primary_container);
    if seconds {
        painter.circle_filled(c + Vec2::angled(s / 60.0 * TAU - TAU / 4.0) * rad * 0.80, 5.5, p.tertiary);
    }
}

/// Temperature and sky up top, the words below, the place last.
fn weather(ui: &egui::Ui, p: &Palette, r: Rect, w: Option<&Weather>) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(44), p.tertiary_container);
    let ink = p.on_tertiary_container;
    let sky = Pos2::new(r.right() - 48.0, r.top() + 50.0);
    cookie(painter, sky, 33.0, 8, 0.07, 0.0, mix(p.tertiary_container, ink, 0.11));
    let left = r.left() + 20.0;
    let width = r.width() - 36.0;
    let Some(w) = w else {
        painter.text(sky, Align2::CENTER_CENTER, "\u{E753}", icon(26.0), ink);
        fit(painter, Pos2::new(left, r.bottom() - 52.0), Align2::LEFT_CENTER, "Weather", bold(18.0), ink, width);
        fit(painter, Pos2::new(left, r.bottom() - 30.0), Align2::LEFT_CENTER, "is on its way", text(13.0), ink, width);
        return;
    };
    crate::island::weather_icon(painter, sky, 29.0, w.code, p);
    // A long reading ("-12°") drops a size rather than run into the sky.
    let mut temp = painter.layout_no_wrap(format!("{}°", w.temp), bold(50.0), ink);
    if temp.size().x > 78.0 {
        temp = painter.layout_no_wrap(format!("{}°", w.temp), bold(38.0), ink);
    }
    painter.galley(Pos2::new(left, sky.y - temp.size().y / 2.0), temp, ink);
    fit(painter, Pos2::new(left, r.top() + 104.0), Align2::LEFT_CENTER, &w.desc, medium(15.0), ink, width);
    if let Some(d) = w.days.first() {
        painter.text(Pos2::new(left, r.top() + 125.0), Align2::LEFT_CENTER, format!("H {}°   L {}°", d.max, d.min), text(13.0), ink.gamma_multiply(0.85));
    }
    painter.text(Pos2::new(left, r.bottom() - 24.0), Align2::LEFT_CENTER, "\u{E707}", icon(12.0), ink);
    fit(painter, Pos2::new(left + 16.0, r.bottom() - 24.0), Align2::LEFT_CENTER, &w.place, medium(12.5), ink, width - 16.0);
}

fn calendar(ui: &egui::Ui, p: &Palette, r: Rect) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(36), p.container);
    let (y, m, today) = live::today();
    let month = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(m as usize + 11) % 12];
    painter.text(r.left_top() + Vec2::new(18.0, 23.0), Align2::LEFT_CENTER, month, bold(17.0), p.on_surface);
    painter.text(Pos2::new(r.right() - 18.0, r.top() + 23.0), Align2::RIGHT_CENTER, y.to_string(), medium(12.0), p.on_variant);
    let first = live::weekday(y, m, 1);
    let days = live::days_in_month(y, m);
    let rows = (first + days).div_ceil(7) as f32;
    let cw = (r.width() - 20.0) / 7.0;
    let top = r.top() + 56.0;
    let rh = (r.bottom() - 10.0 - top) / rows;
    let marked = crate::agenda::month(y, m);
    for (k, l) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        let ink = if k == 0 || k == 6 { p.primary } else { p.on_variant };
        painter.text(Pos2::new(r.left() + 10.0 + cw * (k as f32 + 0.5), r.top() + 47.0), Align2::CENTER_CENTER, *l, medium(10.5), ink);
    }
    for d in 1..=days {
        let k = first + d - 1;
        let c = Pos2::new(r.left() + 10.0 + cw * ((k % 7) as f32 + 0.5), top + rh * ((k / 7) as f32 + 0.5));
        if d == today {
            cookie(painter, c, (rh * 0.62).clamp(11.0, 13.0), 8, 0.06, 0.0, p.primary);
        }
        let ink = if d == today {
            p.on_primary
        } else if d < today {
            p.on_variant.gamma_multiply(0.75)
        } else {
            p.on_surface
        };
        painter.text(c, Align2::CENTER_CENTER, d.to_string(), if d == today { bold(12.0) } else { medium(12.0) }, ink);
        // A dot for a day with something on it; hovering names it.
        let titles: Vec<&str> = marked.iter().filter(|e| e.0 == d).map(|e| e.1.as_str()).collect();
        if !titles.is_empty() {
            painter.circle_filled(c + Vec2::new(0.0, (rh * 0.5).min(9.5)), 1.6, if d == today { p.on_primary } else if d < today { p.outline } else { p.tertiary });
            let cell = Rect::from_center_size(c, Vec2::new(cw, rh));
            let shown = titles.iter().take(5).copied().collect::<Vec<_>>().join("\n");
            let more = titles.len().saturating_sub(5);
            let tip = if more > 0 { format!("{shown}\n+{more} more") } else { shown };
            // Sense::hover leaves drags to the card underneath.
            ui.interact(cell, Id::new(("cal-day", d)), Sense::hover()).on_hover_text(tip);
        }
    }
}

/// Three meters drawn like the panel's sliders, so nothing looks pressable.
fn vitals(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(36), p.container);
    let low = d.battery.is_some_and(|b| b <= 20) && !d.charging;
    let mut rows: Vec<(&str, &str, f32, Color32)> = Vec::new();
    if let Some(b) = d.battery {
        let glyph = if d.charging { "\u{E945}" } else { "\u{E83F}" };
        rows.push((glyph, "Battery", b as f32 / 100.0, if low { p.error } else { p.primary }));
    }
    rows.push(("\u{E950}", "CPU", d.cpu, p.secondary));
    rows.push(("\u{E964}", "Memory", d.ram, p.tertiary));
    let (block, gap) = (34.0, 20.0);
    let (x0, x1) = (r.left() + 18.0, r.right() - 18.0);
    let top = r.center().y - (rows.len() as f32 * (block + gap) - gap) / 2.0;
    for (k, (glyph, name, v, col)) in rows.into_iter().enumerate() {
        let v = v.clamp(0.0, 1.0);
        let y = top + k as f32 * (block + gap);
        painter.text(Pos2::new(x0 + 8.0, y + 9.0), Align2::CENTER_CENTER, glyph, icon(14.0), col);
        painter.text(Pos2::new(x0 + 23.0, y + 9.0), Align2::LEFT_CENTER, name, medium(12.5), p.on_variant);
        painter.text(Pos2::new(x1, y + 9.0), Align2::RIGHT_CENTER, format!("{:.0}%", v * 100.0), bold(16.0), p.on_surface);
        let bar = |a: f32, b: f32| Rect::from_min_max(Pos2::new(a, y + 25.0), Pos2::new(b, y + 33.0));
        let at = x0 + ((x1 - x0) * v).max(8.0);
        painter.rect_filled(bar(x0, at), CornerRadius::same(4), col);
        if at + 12.0 < x1 {
            painter.rect_filled(bar(at + 4.0, x1), CornerRadius::same(4), p.container_highest);
            painter.circle_filled(Pos2::new(x1 - 4.0, y + 29.0), 2.0, col);
        }
    }
}

fn music(ui: &mut egui::Ui, p: &Palette, r: Rect, d: &Data) -> Vec<Cmd> {
    let mut out = Vec::new();
    ui.painter().rect_filled(r, CornerRadius::same(36), p.container);
    let art = Pos2::new(r.left() + 56.0, r.center().y);
    match d.cover.as_ref().filter(|_| d.active) {
        Some(t) => cookie_image(ui.painter(), art, 42.0, 9, 0.04, 0.0, t),
        None => {
            cookie(ui.painter(), art, 42.0, 9, 0.04, 0.0, p.primary_container);
            ui.painter().text(art, Align2::CENTER_CENTER, "\u{E8D6}", icon(26.0), p.on_primary_container);
        }
    }
    let x = r.left() + 114.0;
    let buttons = if d.active { 120.0 } else { 0.0 };
    let w = r.right() - 16.0 - buttons - x;
    let (song, artist) = if d.active { (d.song.as_str(), d.artist.as_str()) } else { ("Nothing playing", "Search for a song in the island") };
    let top = r.top() + 34.0;
    fit(ui.painter(), Pos2::new(x, top), Align2::LEFT_CENTER, song, bold(15.0), p.on_surface, w);
    fit(ui.painter(), Pos2::new(x, top + 20.0), Align2::LEFT_CENTER, artist, text(12.5), p.on_variant, w);
    if !d.active {
        // The progress wave at rest, so the card keeps its shape when music starts.
        let y = r.top() + 80.0;
        let pts: Vec<Pos2> = (0..=((w - 12.0) / 2.0) as usize).map(|k| x + k as f32 * 2.0).map(|px| Pos2::new(px, y + (px * 0.32).sin() * 2.5)).collect();
        ui.painter().add(Shape::line(pts, Stroke::new(3.0, p.outline_variant)));
        return out;
    }
    // The wavy progress line of Material 3 Expressive.
    let (a, b, y) = (x, x + w - 8.0, r.top() + 78.0);
    let at = a + (b - a) * d.progress.clamp(0.0, 1.0);
    let amp = if d.playing { 2.5 } else { 0.0 };
    let pts: Vec<Pos2> = (0..=((at - a) / 2.0) as usize).map(|k| a + k as f32 * 2.0).map(|px| Pos2::new(px, y + (px * 0.32).sin() * amp)).collect();
    if pts.len() > 1 {
        ui.painter().add(Shape::line(pts, Stroke::new(3.5, p.primary)));
    }
    if at + 6.0 < b {
        ui.painter().line_segment([Pos2::new(at + 6.0, y), Pos2::new(b, y)], Stroke::new(3.5, p.container_highest));
    }
    let play = Rect::from_center_size(Pos2::new(r.right() - 92.0, r.center().y), Vec2::splat(56.0));
    let resp = ui.interact(play, Id::new("wm-play"), Sense::click());
    let round = crate::motion::spring(ui.ctx(), Id::new("wm-round"), if d.playing { 18.0 } else { 28.0 }, crate::motion::FAST).clamp(0.0, 28.0);
    ui.painter().rect_filled(play, CornerRadius::same(round as u8), if resp.hovered() { mix(p.primary, p.on_primary, 0.1) } else { p.primary });
    ui.painter().text(play.center(), Align2::CENTER_CENTER, if d.playing { "\u{E769}" } else { "\u{E768}" }, icon(20.0), p.on_primary);
    if resp.clicked() {
        out.push(Cmd::PlayPause);
    }
    if crate::shade::icon_button(ui, Pos2::new(r.right() - 38.0, r.center().y), 40.0, "\u{E893}", p.secondary_container, p.on_secondary_container, Id::new("wm-next")).clicked() {
        out.push(Cmd::Next);
    }
    out
}

/// "Wed, 23 Dec · 24° · in 20 min  Call home", like a Pixel's home screen.
fn glance(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), p.container);
    let y = r.center().y;
    let (yy, mo, dd) = live::today();
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][live::weekday(yy, mo, dd) as usize % 7];
    let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(mo as usize + 11) % 12];
    let dot = |x: f32| {
        painter.circle_filled(Pos2::new(x, y), 2.0, p.outline);
    };
    let mut x = r.left() + 20.0;
    x = painter.text(Pos2::new(x, y), Align2::LEFT_CENTER, format!("{day}, {dd} {month}"), bold(16.0), p.on_surface).right();
    if let Some(w) = &d.weather {
        dot(x + 10.0);
        crate::island::weather_icon(painter, Pos2::new(x + 30.0, y), 11.0, w.code, p);
        x = painter.text(Pos2::new(x + 44.0, y), Align2::LEFT_CENTER, format!("{}°", w.temp), medium(15.0), p.on_surface).right();
    }
    let end = r.right() - 18.0;
    let rest = match (&d.next, &d.weather) {
        (Some((when, what)), _) => {
            dot(x + 10.0);
            let at = painter.text(Pos2::new(x + 20.0, y), Align2::LEFT_CENTER, when, bold(13.5), p.primary).right();
            x = at + 6.0;
            Some(what.as_str())
        }
        (None, Some(w)) => {
            dot(x + 10.0);
            x += 20.0;
            Some(w.desc.as_str())
        }
        _ => None,
    };
    if let Some(rest) = rest
        && end - x > 24.0
    {
        fit(painter, Pos2::new(x, y), Align2::LEFT_CENTER, rest, medium(13.5), p.on_variant, end - x);
    }
}

/// A frameless field that takes its colours from the card it sits on.
fn field<'a>(value: &'a mut String, hint: &str, ink: Color32) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(value)
        .frame(egui::Frame::NONE)
        .font(text(13.0))
        .text_color(ink)
        .hint_text(egui::RichText::new(hint).color(ink.gamma_multiply(0.7)))
}

/// The list, a box to tick on each line, and a field to add to it.
fn todo(ui: &mut egui::Ui, p: &Palette, r: Rect, pad: &mut Pad) {
    ui.painter().rect_filled(r, CornerRadius::same(36), p.container);
    ui.painter().text(r.left_top() + Vec2::new(20.0, 25.0), Align2::LEFT_CENTER, "To-do", bold(16.0), p.on_surface);
    let mut changed = false;
    let finished = pad.todos.len() - pad.open();
    let corner = Pos2::new(r.right() - 20.0, r.top() + 25.0);
    if finished > 0 {
        let hit = Rect::from_min_max(corner + Vec2::new(-44.0, -12.0), corner + Vec2::new(4.0, 12.0));
        let resp = ui.interact(hit, Id::new("todo-clear"), Sense::click()).on_hover_text("Remove the ticked tasks");
        let ink = if resp.hovered() { p.on_surface } else { p.primary };
        ui.painter().text(corner, Align2::RIGHT_CENTER, "Clear", medium(12.5), ink);
        if resp.clicked() {
            pad.todos.retain(|t| !t.done);
            changed = true;
        }
    } else if pad.open() > 0 {
        ui.painter().text(corner, Align2::RIGHT_CENTER, format!("{} left", pad.open()), medium(12.0), p.on_variant);
    }

    let entry = Rect::from_min_max(Pos2::new(r.left() + 12.0, r.bottom() - 44.0), Pos2::new(r.right() - 12.0, r.bottom() - 12.0));
    let list = Rect::from_min_max(Pos2::new(r.left() + 10.0, r.top() + 44.0), Pos2::new(r.right() - 10.0, entry.top() - 4.0));
    if pad.todos.is_empty() {
        ui.painter().text(list.center(), Align2::CENTER_CENTER, "Nothing to do", text(13.0), p.on_variant);
    }
    let mut remove = None;
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(list));
    egui::ScrollArea::vertical().id_salt("todo-list").auto_shrink([false, false]).show(&mut inner, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for (i, t) in pad.todos.iter_mut().enumerate() {
            let (row, resp) = ui.allocate_exact_size(Vec2::new(list.width(), 27.0), Sense::click());
            let over = ui.rect_contains_pointer(row);
            if over {
                ui.painter().rect_filled(row, CornerRadius::same(10), p.container_high);
            }
            let c = Pos2::new(row.left() + 14.0, row.center().y);
            if t.done {
                ui.painter().circle_filled(c, 8.0, p.primary);
                ui.painter().text(c, Align2::CENTER_CENTER, "\u{E73E}", icon(10.0), p.on_primary);
            } else {
                ui.painter().circle_stroke(c, 7.0, Stroke::new(1.6, p.outline));
            }
            let x = row.left() + 29.0;
            let width = row.right() - x - if over { 26.0 } else { 6.0 };
            let ink = if t.done { p.on_variant } else { p.on_surface };
            let mut job = egui::text::LayoutJob::single_section(
                t.text.clone(),
                egui::TextFormat { font_id: text(13.0), color: ink, strikethrough: if t.done { Stroke::new(1.0, ink) } else { Stroke::NONE }, ..Default::default() },
            );
            job.wrap = egui::text::TextWrapping::truncate_at_width(width);
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(Pos2::new(x, row.center().y - galley.size().y / 2.0), galley, ink);
            let mut ticked = resp.clicked();
            if over {
                let cross = Rect::from_center_size(Pos2::new(row.right() - 13.0, row.center().y), Vec2::splat(22.0));
                let gone = ui.interact(cross, Id::new(("todo-x", i)), Sense::click());
                ui.painter().text(cross.center(), Align2::CENTER_CENTER, "\u{E711}", icon(10.0), if gone.hovered() { p.error } else { p.on_variant });
                if gone.clicked() {
                    remove = Some(i);
                    ticked = false;
                }
            }
            if ticked {
                t.done = !t.done;
                changed = true;
            }
        }
    });
    if let Some(i) = remove {
        pad.todos.remove(i);
        changed = true;
    }

    ui.painter().rect_filled(entry, CornerRadius::same(16), p.container_highest);
    let id = Id::new("todo-new");
    let mut typed: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let resp = ui.put(entry.shrink2(Vec2::new(12.0, 6.0)), field(&mut typed, "Add a task", p.on_surface).id(id));
    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        if pad.add(&typed) {
            typed.clear();
            changed = true;
        }
        resp.request_focus();
    }
    ui.data_mut(|d| d.insert_temp(id, typed));
    if changed {
        pad.save();
    }
}

/// A square of paper to type on.
fn note(ui: &mut egui::Ui, p: &Palette, r: Rect, pad: &mut Pad) {
    ui.painter().rect_filled(r, CornerRadius::same(36), p.secondary_container);
    let ink = p.on_secondary_container;
    ui.painter().text(r.left_top() + Vec2::new(20.0, 25.0), Align2::LEFT_CENTER, "Note", bold(16.0), ink);
    let page = Rect::from_min_max(Pos2::new(r.left() + 16.0, r.top() + 42.0), Pos2::new(r.right() - 14.0, r.bottom() - 16.0));
    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(page));
    egui::ScrollArea::vertical().id_salt("note-page").auto_shrink([false, false]).show(&mut inner, |ui| {
        let edit = egui::TextEdit::multiline(&mut pad.note)
            .frame(egui::Frame::NONE)
            .font(text(14.0))
            .text_color(ink)
            .hint_text(egui::RichText::new("Jot something down").color(ink.gamma_multiply(0.7)))
            .desired_width(f32::INFINITY)
            .min_size(page.size());
        if ui.add(edit).changed() {
            pad.save();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn twelve_hour_clocks() {
        for (h, long, short) in [(0, "00", "12"), (9, "09", "9"), (12, "12", "12"), (21, "21", "9")] {
            assert_eq!(hour_text(h, true), long);
            assert_eq!(hour_text(h, false), short);
        }
    }

    #[test]
    fn the_time_in_words() {
        assert_eq!(in_words(15, 0), ["three", "o'clock"]);
        assert_eq!(in_words(15, 2), ["three", "o'clock"]);
        assert_eq!(in_words(15, 19), ["twenty", "past", "three"]);
        assert_eq!(in_words(3, 30), ["half", "past", "three"]);
        assert_eq!(in_words(12, 44), ["quarter", "to", "one"]);
        assert_eq!(in_words(23, 58), ["twelve", "o'clock"]);
        assert_eq!(in_words(0, 33), ["twenty-five", "to", "one"]);
    }

    #[test]
    fn default_board_has_no_overlaps_or_holes() {
        let screen = (1536.0, 864.0);
        for mask in 1u32..(1 << ALL.len()) {
            let on: Vec<String> = ALL.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, w)| w.0.to_owned()).collect();
            let rects: Vec<Rect> = ALL.iter().filter(|w| on.iter().any(|k| k == w.0)).map(|w| Rect::from_min_size(home(w.0, &on, screen), w.3)).collect();
            for (i, a) in rects.iter().enumerate() {
                assert!(a.left() >= 0.0 && a.right() <= screen.0 && a.bottom() <= screen.1, "{on:?}");
                for b in &rects[i + 1..] {
                    assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{on:?} {a:?} {b:?}");
                }
            }
        }
    }
}
