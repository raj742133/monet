//! Material You widgets that live on the wallpaper, under every window: a
//! cookie clock, the weather, the month, the PC's vitals and what's playing.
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
    shade::{bold, icon, medium, mix, text},
    shell,
    theme::Palette,
};

/// Key, name, glyph and size in points.
pub const ALL: [(&str, &str, &str, Vec2); 5] = [
    ("clock", "Clock", "\u{E823}", Vec2::new(188.0, 188.0)),
    ("weather", "Weather", "\u{E706}", Vec2::new(188.0, 188.0)),
    ("calendar", "Calendar", "\u{E787}", Vec2::new(188.0, 188.0)),
    ("system", "Battery and PC", "\u{E950}", Vec2::new(188.0, 188.0)),
    ("music", "Music", "\u{E8D6}", Vec2::new(388.0, 112.0)),
];
const GAP: f32 = 12.0;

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
}

impl Data {
    /// What makes a repaint worth it. Percentages are rounded, so noise in the
    /// CPU reading doesn't count.
    fn same(&self, o: &Data) -> bool {
        self.palette.map(|p| (p.primary, p.surface)) == o.palette.map(|p| (p.primary, p.surface))
            && self.weather.as_ref().map(|w| (w.temp, w.code)) == o.weather.as_ref().map(|w| (w.temp, w.code))
            && (self.battery, self.charging, self.playing, self.active) == (o.battery, o.charging, o.playing, o.active)
            && self.song == o.song
            && self.cover.as_ref().map(|c| c.id()) == o.cover.as_ref().map(|c| c.id())
    }
}

pub struct Board {
    pub on: Vec<String>,
    data: Arc<Mutex<Data>>,
    pos: Arc<Mutex<HashMap<String, (f32, f32)>>>,
    sent: Arc<Mutex<Vec<Cmd>>>,
    settings: Arc<AtomicBool>,
}

impl Board {
    pub fn new(on: Vec<String>, pos: HashMap<String, (f32, f32)>) -> Self {
        Self { on, data: Default::default(), pos: Arc::new(Mutex::new(pos)), sent: Default::default(), settings: Default::default() }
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
            ctx.show_viewport_deferred(id, builder, move |ui, _| {
                let ctx = ui.ctx().clone();
                let name = title(key);
                shell::clean_window(&name);
                shell::make_noactivate(&name);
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
                        "clock" => clock(ui, &p, r),
                        "weather" => weather(ui, &p, r, d.weather.as_ref()),
                        "calendar" => calendar(ui, &p, r),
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
/// holes for the widgets that are off.
fn home(key: &str, on: &[String], (sw, _): (f32, f32)) -> Pos2 {
    let mut col = 0;
    let mut y = 28.0;
    let left = sw - 388.0 - 28.0;
    let shown: Vec<_> = ALL.iter().filter(|w| on.iter().any(|k| k == w.0)).collect();
    // An odd small widget sits against the screen's edge.
    let small = shown.iter().filter(|w| w.3.x < 200.0).count();
    for (i, (k, _, _, size)) in shown.iter().enumerate() {
        if size.x > 200.0 {
            if col == 1 {
                y += 188.0 + GAP;
            }
            if *k == key {
                return Pos2::new(left, y);
            }
            y += size.y + GAP;
            col = 0;
            continue;
        }
        let alone = small % 2 == 1 && i + 1 == small;
        if *k == key {
            return Pos2::new(if col == 1 || alone { left + 188.0 + GAP } else { left }, y);
        }
        if col == 1 {
            y += 188.0 + GAP;
        }
        col = 1 - col;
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

fn clock(ui: &egui::Ui, p: &Palette, r: Rect) {
    let c = r.center();
    let rad = r.width() / 2.0;
    let painter = ui.painter();
    cookie(painter, c, rad, 12, 0.035, 0.0, p.primary_container);
    let (h, m, s) = local_time();
    let (y, mo, d) = live::today();
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][live::weekday(y, mo, d) as usize % 7];
    // The date sits on whichever side the hands leave free.
    let (ha, ma) = ((h % 12.0 + m / 60.0) / 12.0 * TAU, (m + s / 60.0) / 60.0 * TAU);
    let clear = |side: f32| {
        let off = |a: f32| { let d = (a - side).rem_euclid(TAU); d.min(TAU - d) };
        off(ha).min(off(ma))
    };
    let side = [TAU / 2.0, 0.0, TAU / 4.0, TAU * 0.75].into_iter().fold(TAU / 2.0, |best, s| if clear(s) > clear(best) + 0.2 { s } else { best });
    painter.text(c + Vec2::angled(side - TAU / 4.0) * rad * 0.48, Align2::CENTER_CENTER, format!("{day} {d}"), medium(14.0), p.on_primary_container.gamma_multiply(0.75));
    hand(painter, c, ha, 0.0, rad * 0.42, 15.0, p.on_primary_container);
    hand(painter, c, ma, 0.0, rad * 0.66, 9.0, p.primary);
    painter.circle_filled(c, 3.0, p.primary_container);
    painter.circle_filled(c + Vec2::angled(s / 60.0 * TAU - TAU / 4.0) * rad * 0.82, 6.0, p.tertiary);
}

fn weather(ui: &egui::Ui, p: &Palette, r: Rect, w: Option<&Weather>) {
    // The icon's clouds are pale, so the shape is always a darker tone.
    let dark = p.surface.intensity() < 0.5;
    let (fill, ink) = if dark { (p.secondary_container, p.on_secondary_container) } else { (p.primary, p.on_primary) };
    let c = r.center();
    let painter = ui.painter();
    cookie(painter, c, r.width() / 2.0, 4, 0.07, TAU / 8.0, fill);
    let Some(w) = w else {
        painter.text(c, Align2::CENTER_CENTER, "Weather\nis on its way", medium(13.0), ink);
        return;
    };
    // Icon and temperature are centred as one group, however many digits there are.
    let temp = painter.layout_no_wrap(format!("{}°", w.temp), bold(38.0), ink);
    let (icon, gap) = (36.0, 14.0);
    let left = c.x - (icon + gap + temp.size().x) / 2.0;
    crate::island::weather_icon(painter, Pos2::new(left + icon / 2.0, c.y - 30.0), 27.0, w.code, p);
    painter.galley(Pos2::new(left + icon + gap, c.y - 28.0 - temp.size().y / 2.0), temp, ink);
    fit(painter, c + Vec2::new(0.0, 16.0), Align2::CENTER_CENTER, &w.desc, medium(14.0), ink, r.width() - 48.0);
    if let Some(d) = w.days.first() {
        painter.text(c + Vec2::new(0.0, 38.0), Align2::CENTER_CENTER, format!("{}° / {}°", d.max, d.min), text(13.0), ink.gamma_multiply(0.8));
    }
    fit(painter, c + Vec2::new(0.0, 58.0), Align2::CENTER_CENTER, &w.place, text(11.5), ink.gamma_multiply(0.65), 90.0);
}

fn calendar(ui: &egui::Ui, p: &Palette, r: Rect) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(32), p.container);
    let (y, m, today) = live::today();
    let month = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"][(m as usize + 11) % 12];
    painter.text(r.left_top() + Vec2::new(20.0, 23.0), Align2::LEFT_CENTER, month, bold(15.0), p.on_surface);
    let first = live::weekday(y, m, 1);
    let days = live::days_in_month(y, m);
    let rows = (first + days).div_ceil(7) as f32;
    let cw = (r.width() - 24.0) / 7.0;
    let top = r.top() + 58.0;
    let rh = (r.bottom() - 10.0 - top) / rows;
    for (k, l) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        painter.text(Pos2::new(r.left() + 12.0 + cw * (k as f32 + 0.5), r.top() + 46.0), Align2::CENTER_CENTER, *l, medium(10.0), p.primary);
    }
    for d in 1..=days {
        let k = first + d - 1;
        let c = Pos2::new(r.left() + 12.0 + cw * ((k % 7) as f32 + 0.5), top + rh * ((k / 7) as f32 + 0.5));
        if d == today {
            cookie(painter, c, 12.5, 8, 0.06, 0.0, p.primary);
        }
        let ink = if d == today {
            p.on_primary
        } else if d < today {
            p.on_variant.gamma_multiply(0.6)
        } else {
            p.on_surface
        };
        painter.text(c, Align2::CENTER_CENTER, d.to_string(), if d == today { bold(11.0) } else { text(11.0) }, ink);
    }
}

fn vitals(ui: &egui::Ui, p: &Palette, r: Rect, d: &Data) {
    let painter = ui.painter();
    painter.rect_filled(r, CornerRadius::same(32), p.container);
    let low = d.battery.is_some_and(|b| b <= 20) && !d.charging;
    let mut rows: Vec<(&str, &str, f32, Color32, Color32)> = Vec::new();
    if let Some(b) = d.battery {
        let (f, i) = if low { (p.error_container, p.on_error_container) } else { (p.primary, p.on_primary) };
        rows.push((if d.charging { "\u{E945}" } else { "\u{E83F}" }, "Battery", b as f32 / 100.0, f, i));
    }
    rows.push(("\u{E950}", "CPU", d.cpu, p.secondary_container, p.on_secondary_container));
    rows.push(("\u{E964}", "Memory", d.ram, p.tertiary_container, p.on_tertiary_container));
    let inner = r.shrink(12.0);
    let gap = 8.0;
    let h = (inner.height() - gap * (rows.len() - 1) as f32) / rows.len() as f32;
    for (k, (glyph, name, v, fill, ink)) in rows.into_iter().enumerate() {
        let v = v.clamp(0.0, 1.0);
        let row = Rect::from_min_size(inner.min + Vec2::new(0.0, k as f32 * (h + gap)), Vec2::new(inner.width(), h));
        let radius = CornerRadius::same(20);
        painter.rect_filled(row, radius, p.container_highest);
        // Clipping keeps the fill's left end round at any level.
        let edge = row.left() + row.width() * v;
        painter.with_clip_rect(Rect::from_min_max(row.min, Pos2::new(edge, row.bottom()))).rect_filled(row, radius, fill);
        // Text is drawn twice so it reads on both sides of the fill's edge.
        for (clip, ink) in [(Rect::from_min_max(row.min, Pos2::new(edge, row.bottom())), ink), (Rect::from_min_max(Pos2::new(edge, row.top()), row.max), p.on_surface)] {
            let q = painter.with_clip_rect(clip);
            q.text(row.left_center() + Vec2::new(22.0, 0.0), Align2::CENTER_CENTER, glyph, icon(15.0), ink);
            q.text(row.left_center() + Vec2::new(40.0, 0.0), Align2::LEFT_CENTER, name, medium(12.5), ink);
            q.text(row.right_center() - Vec2::new(16.0, 0.0), Align2::RIGHT_CENTER, format!("{:.0}%", v * 100.0), bold(13.0), ink);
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
    fit(ui.painter(), Pos2::new(x, r.top() + 34.0), Align2::LEFT_CENTER, song, bold(15.0), p.on_surface, w);
    fit(ui.painter(), Pos2::new(x, r.top() + 54.0), Align2::LEFT_CENTER, artist, text(12.5), p.on_variant, w);
    if !d.active {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_board_has_no_overlaps_or_holes() {
        let screen = (1536.0, 864.0);
        for mask in 1u32..32 {
            let on: Vec<String> = ALL.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, w)| w.0.to_owned()).collect();
            let rects: Vec<Rect> = ALL.iter().filter(|w| on.iter().any(|k| k == w.0)).map(|w| Rect::from_min_size(home(w.0, &on, screen), w.3)).collect();
            for (i, a) in rects.iter().enumerate() {
                assert!(a.right() <= screen.0 && a.bottom() <= screen.1, "{on:?}");
                for b in &rects[i + 1..] {
                    assert!(!a.shrink(1.0).intersects(b.shrink(1.0)), "{on:?} {a:?} {b:?}");
                }
            }
        }
    }
}
