//! The island's expanded pages (media, calendar, weather, focus timer,
//! system, file tray), its live-activity pieces, and hand-drawn vector icons
//! for what Segoe has no glyph for (weather).

use std::{
    f32::consts::{PI, TAU},
    path::PathBuf,
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, Vec2};


use crate::{
    live::{self, Stats, Weather},
    media::{Cmd, NowPlaying, Search},
    motion::{self, spring},
    shade::{bold, icon, medium, mix, text},
    theme::Palette,
};

/// The island is black by default and can be light. Every neutral in it comes
/// from here, picked from the palette it was handed, so both read the same way.
#[derive(Clone, Copy)]
pub struct Tone {
    pub light: bool,
    pub bg: Color32,
}

impl Tone {
    pub fn of(p: &Palette) -> Self {
        let s = p.surface;
        let light = s.r() as u32 + s.g() as u32 + s.b() as u32 > 384;
        Tone { light, bg: if light { s } else { Color32::BLACK } }
    }

    /// `v` is the grey used on black (0 is the background, 255 the strongest
    /// ink); on a light island it mirrors into a shade of the surface.
    pub fn grey(self, v: u8) -> Color32 {
        if !self.light {
            return Color32::from_gray(v);
        }
        // Fills (the low values) stay gentler than text does.
        let f = v as f32 / 255.0 * if v < 100 { 0.65 } else { 1.0 };
        let k = |c: u8| (c as f32 * (1.0 - f * 0.93)) as u8;
        Color32::from_rgb(k(self.bg.r()), k(self.bg.g()), k(self.bg.b()))
    }

    pub fn ink(self) -> Color32 {
        self.grey(255)
    }

    pub fn sub(self) -> Color32 {
        self.grey(160)
    }

    pub fn dim(self) -> Color32 {
        self.grey(38)
    }

    /// Claude's orange, as text.
    pub fn clay(self) -> Color32 {
        if self.light { Color32::from_rgb(0xA8, 0x4A, 0x2A) } else { Color32::from_rgb(0xE8, 0x9A, 0x7C) }
    }

    pub fn green(self) -> Color32 {
        if self.light { Color32::from_rgb(0x1E, 0x7D, 0x3C) } else { Color32::from_rgb(0x8B, 0xE0, 0x8A) }
    }

    pub fn warn(self) -> Color32 {
        if self.light { Color32::from_rgb(0xC0, 0x2B, 0x20) } else { Color32::from_rgb(0xFF, 0x8A, 0x80) }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Media,
    Calendar,
    Weather,
    Timer,
    System,
    Tray,
}

pub const TABS: [(Tab, &str, &str); 6] = [
    (Tab::Media, "\u{E8D6}", "Music"),
    (Tab::Calendar, "\u{E787}", "Calendar"),
    (Tab::Weather, "\u{E753}", "Weather"),
    (Tab::Timer, "\u{E916}", "Focus"),
    (Tab::System, "\u{E950}", "System"),
    (Tab::Tray, "\u{E8B7}", "Tray"),
];

/// A focus timer: counts down `total`, pausable.
#[derive(Clone, Copy)]
pub struct Timer {
    pub total: Duration,
    pub left: Duration,
    pub running_since: Option<Instant>,
}

impl Timer {
    pub fn new(mins: u64) -> Self {
        let total = Duration::from_secs(mins * 60);
        Self { total, left: total, running_since: None }
    }
    pub fn remaining(&self) -> Duration {
        match self.running_since {
            Some(at) => self.left.saturating_sub(at.elapsed()),
            None => self.left,
        }
    }
    pub fn running(&self) -> bool {
        self.running_since.is_some()
    }
    pub fn toggle(&mut self) {
        match self.running_since.take() {
            Some(at) => self.left = self.left.saturating_sub(at.elapsed()),
            None if !self.left.is_zero() => self.running_since = Some(Instant::now()),
            None => {}
        }
    }
    pub fn progress(&self) -> f32 {
        1.0 - self.remaining().as_secs_f32() / self.total.as_secs_f32().max(1.0)
    }
}

pub fn mmss(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n.saturating_sub(1)).collect::<String>()) }
}

/// The tab row: a segmented track of icons; the selected one widens into a
/// labelled pill.
pub fn tabs(ui: &mut egui::Ui, p: &Palette, r: Rect, tab: &mut Tab) {
    let tone = Tone::of(p);
    let ctx = ui.ctx().clone();
    let (pad, gap, extra) = (3.0, 2.0, 62.0);
    // The chips share the whole track, so it reads as one control.
    let rest = (r.width() - 2.0 * pad - extra - gap * (TABS.len() - 1) as f32) / TABS.len() as f32;
    ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), tone.grey(22));
    let mut x = r.left() + pad;
    for (i, (t, glyph, label)) in TABS.iter().enumerate() {
        let on = spring(&ctx, Id::new(("tabw", *t as u8)), if *t == *tab { 1.0 } else { 0.0 }, motion::DEFAULT);
        let w = rest + extra * on;
        let rect = Rect::from_min_size(Pos2::new(x, r.top() + pad), Vec2::new(w, r.height() - 2.0 * pad));
        x += w + gap;
        let resp = ui.interact(rect, Id::new(("tab", i)), Sense::click());
        let fill = mix(if resp.hovered() { tone.grey(44) } else { tone.grey(22) }, p.primary, on);
        ui.painter().rect_filled(rect, CornerRadius::same((rect.height() / 2.0) as u8), fill);
        let ink = mix(tone.grey(175), p.on_primary, on);
        // The icon and its name sit centred in the pill as one.
        let name = ui.painter().layout_no_wrap((*label).to_owned(), medium(12.5), ink);
        let slide = ((name.size().x + 6.0) / 2.0) * on.clamp(0.0, 1.0);
        let gx = rect.center().x - slide;
        ui.painter().text(Pos2::new(gx, rect.center().y), Align2::CENTER_CENTER, *glyph, icon(14.0), ink);
        if on > 0.6 {
            let fade = ink.gamma_multiply((on - 0.6) / 0.4);
            ui.painter().with_clip_rect(rect).text(Pos2::new(gx + 13.0, rect.center().y), Align2::LEFT_CENTER, *label, medium(12.5), fade);
        }
        if resp.clicked() {
            *tab = *t;
        }
        // The open tab already shows its name.
        if on < 0.6 {
            resp.on_hover_text(*label);
        }
    }
}

/// Media page: art, titles, wavy progress, transport, YouTube Music search.
#[allow(clippy::too_many_arguments)]
type LibArgs<'a> = (&'a mut bool, &'a mut u8, &'a crate::library::State, &'a mut Vec<crate::library::Cmd>);

pub fn media(ui: &mut egui::Ui, p: &Palette, r: Rect, now: &NowPlaying, cover: Option<&TextureHandle>, query: &mut String, results_open: bool, search: &Search, send: &mut Vec<Cmd>, lib: LibArgs, lyr: (&mut bool, &crate::media::Lyrics)) {
    let tone = Tone::of(p);
    let (lib_open, lib_tab, lib_state, lib_send) = lib;
    let (lyrics_open, lyrics) = lyr;
    let ctx = ui.ctx().clone();
    let art = Rect::from_min_size(r.min + Vec2::new(4.0, 2.0), Vec2::splat(76.0));
    match cover {
        Some(t) => {
            egui::Image::new(t).corner_radius(18).paint_at(ui, art);
        }
        None => {
            ui.painter().rect_filled(art, CornerRadius::same(18), p.primary_container);
            ui.painter().text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", icon(28.0), p.on_primary_container);
        }
    }
    let tx = art.right() + 14.0;
    let (title, artist) = if now.active { (clip(&now.title, 28), clip(&now.artist, 34)) } else { ("Nothing playing".into(), "Search for a song, or open your library".into()) };
    // With nothing to control, the two lines sit level with the art.
    let top = art.top() + if now.active { 4.0 } else { 18.0 };
    ui.painter().text(Pos2::new(tx, top), Align2::LEFT_TOP, title, medium(16.0), tone.ink());
    ui.painter().text(Pos2::new(tx, top + 22.0), Align2::LEFT_TOP, artist, text(12.5), tone.sub());
    // Transport on the right of the titles' second line.
    let y = art.bottom() - 14.0;
    let buttons = [("\u{E892}", Cmd::Prev), (if now.playing { "\u{E769}" } else { "\u{E768}" }, Cmd::PlayPause), ("\u{E893}", Cmd::Next)];
    for (k, (glyph, cmd)) in buttons.into_iter().enumerate().filter(|_| now.active) {
        let big = k == 1;
        let c = Pos2::new(tx + 18.0 + k as f32 * 50.0, y);
        let id = Id::new(("tr", k));
        let rect = Rect::from_center_size(c, Vec2::new(if big { 48.0 } else { 36.0 }, 32.0));
        let resp = ui.interact(rect, id, Sense::click());
        let press = spring(&ctx, id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
        let morph = if big { spring(&ctx, id.with("m"), if now.playing { 1.0 } else { 0.0 }, motion::FAST) } else { 0.0 };
        let fill = if big { p.primary } else if resp.hovered() { tone.grey(58) } else { tone.dim() };
        ui.painter().rect_filled(rect.shrink(press * 2.0), CornerRadius::same((16.0 - 6.0 * morph - 4.0 * press) as u8), fill);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(14.0), if big { p.on_primary } else { tone.ink() });
        if resp.clicked() {
            send.push(cmd);
        }
    }
    // Shuffle and repeat, for our own YouTube Music queue.
    if now.own {
        use crate::media::Repeat;
        let modes = [
            ("\u{E8B1}", now.shuffle, if now.shuffle { "Shuffle on" } else { "Shuffle off" }, Cmd::ToggleShuffle),
            (
                if now.repeat == Repeat::One { "\u{E8ED}" } else { "\u{E8EE}" },
                now.repeat != Repeat::Off,
                match now.repeat {
                    Repeat::Off => "Repeat off  \u{00B7}  autoplay continues with similar songs",
                    Repeat::All => "Repeat queue",
                    Repeat::One => "Repeat this song",
                },
                Cmd::CycleRepeat,
            ),
        ];
        for (k, (glyph, on, tip, cmd)) in modes.into_iter().enumerate() {
            let c = Pos2::new(tx + 186.0 + k as f32 * 42.0, y);
            let id = Id::new(("mode", k));
            let rect = Rect::from_center_size(c, Vec2::new(34.0, 32.0));
            let resp = ui.interact(rect, id, Sense::click());
            let onf = spring(&ctx, id.with("on"), if on { 1.0 } else { 0.0 }, motion::FAST);
            let fill = mix(if resp.hovered() { tone.grey(58) } else { tone.dim() }, p.secondary_container, onf);
            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
            ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(14.0), mix(tone.sub(), p.on_secondary_container, onf));
            if resp.clicked() {
                send.push(cmd);
            }
            resp.on_hover_text(tip);
        }
        let sleep_tip = match now.sleep {
            crate::media::Sleep::Off => "Sleep timer".to_string(),
            crate::media::Sleep::In(_, until) => format!("Stops in {} min  \u{00B7}  click to change", until.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60)),
            crate::media::Sleep::AfterSong => "Stops after this song".to_string(),
        };
        for (k, (glyph, on, tip)) in [("\u{E8A5}", *lyrics_open, "Lyrics".to_string()), ("\u{E708}", now.sleep != crate::media::Sleep::Off, sleep_tip)].into_iter().enumerate() {
            let c = Pos2::new(tx + 270.0 + k as f32 * 42.0, y);
            let id = Id::new(("extra", k));
            let rect = Rect::from_center_size(c, Vec2::new(34.0, 32.0));
            let resp = ui.interact(rect, id, Sense::click());
            let onf = spring(&ctx, id.with("on"), if on { 1.0 } else { 0.0 }, motion::FAST);
            let fill = mix(if resp.hovered() { tone.grey(58) } else { tone.dim() }, p.secondary_container, onf);
            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
            let col = mix(tone.sub(), p.on_secondary_container, onf);
            // A running timer shows the minutes left in place of the moon.
            match now.sleep {
                crate::media::Sleep::In(_, until) if k == 1 => {
                    let mins = until.saturating_duration_since(std::time::Instant::now()).as_secs().div_ceil(60);
                    ui.painter().text(c, Align2::CENTER_CENTER, mins.to_string(), medium(12.0), col);
                }
                _ => {
                    ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(14.0), col);
                }
            }
            if resp.clicked() {
                if k == 0 {
                    *lyrics_open = !*lyrics_open;
                    *lib_open = false;
                    query.clear();
                } else {
                    send.push(Cmd::CycleSleep);
                }
            }
            resp.on_hover_text(tip);
        }
    }
    // Progress.
    if now.active && now.duration > 0.0 {
        let ly = art.bottom() + 16.0;
        let line = Rect::from_min_max(Pos2::new(r.left() + 46.0, ly - 8.0), Pos2::new(r.right() - 46.0, ly + 8.0));
        wavy(ui, line, now.position_now() / now.duration, now.playing, p.primary, tone.grey(60), Id::new("isl-wave"));
        ui.painter().text(Pos2::new(r.left() + 4.0, ly), Align2::LEFT_CENTER, mmss(Duration::from_secs_f32(now.position_now().max(0.0))), text(11.0), tone.sub());
        ui.painter().text(Pos2::new(r.right() - 4.0, ly), Align2::RIGHT_CENTER, mmss(Duration::from_secs_f32(now.duration.max(0.0))), text(11.0), tone.sub());
        let seek = ui.interact(line, Id::new("isl-seek"), Sense::click());
        if seek.clicked()
            && let Some(pos) = seek.interact_pointer_pos()
        {
            send.push(Cmd::Seek(((pos.x - line.left()) / line.width()).clamp(0.0, 1.0)));
        }
    }
    // Search.
    let full = Rect::from_min_size(Pos2::new(r.left(), art.bottom() + 34.0), Vec2::new(r.width(), 36.0));
    // Library button at the field's right.
    let lib_btn = Rect::from_min_size(Pos2::new(full.right() - 36.0, full.top()), Vec2::splat(36.0));
    let field = Rect::from_min_max(full.min, Pos2::new(lib_btn.left() - 8.0, full.bottom()));
    {
        let resp = ui.interact(lib_btn, Id::new("lib-btn"), Sense::click());
        let onf = spring(ui.ctx(), Id::new("lib-btn-on"), if *lib_open { 1.0 } else { 0.0 }, motion::FAST);
        let fill = mix(if resp.hovered() { tone.grey(44) } else { tone.grey(30) }, p.secondary_container, onf);
        ui.painter().rect_filled(lib_btn, CornerRadius::same(18), fill);
        ui.painter().text(lib_btn.center(), Align2::CENTER_CENTER, "\u{E8F1}", icon(14.0), mix(tone.sub(), p.on_secondary_container, onf));
        if resp.clicked() {
            *lib_open = !*lib_open;
            if *lib_open {
                *lyrics_open = false;
                query.clear();
                if matches!(lib_state.status, crate::library::Status::Unknown | crate::library::Status::Failed(_)) {
                    lib_send.push(crate::library::Cmd::Load);
                }
            }
        }
        resp.on_hover_text("Your library");
    }
    ui.painter().rect_filled(field, CornerRadius::same(18), tone.grey(30));
    ui.painter().text(field.left_center() + Vec2::new(18.0, 0.0), Align2::CENTER_CENTER, "\u{E721}", icon(13.0), tone.sub());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(field.min + Vec2::new(34.0, 0.0), field.max - Vec2::new(10.0, 0.0))));
    child.add_sized(
        Vec2::new(field.width() - 44.0, field.height()),
        egui::TextEdit::singleline(query).hint_text("Search YouTube Music").frame(egui::Frame::NONE).font(text(13.5)).text_color(tone.ink()).vertical_align(egui::Align::Center),
    );
    if !results_open && *lyrics_open && now.own {
        if lyrics.id != now.id {
            send.push(Cmd::Lyrics(now.id.clone()));
        }
        let area = Rect::from_min_max(Pos2::new(r.left() - 4.0, field.bottom() + 10.0), Pos2::new(r.right() + 4.0, r.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
        child.set_clip_rect(area);
        // A new song starts from the top.
        egui::ScrollArea::vertical().id_salt(("lyrics", &lyrics.id)).auto_shrink([false, false]).show(&mut child, |ui| {
            ui.vertical_centered(|ui| {
                if lyrics.id != now.id || lyrics.busy {
                    ui.add_space(30.0);
                    ui.label(egui::RichText::new("Looking for lyrics\u{2026}").font(text(13.0)).color(tone.sub()));
                } else if lyrics.text.is_empty() {
                    ui.add_space(30.0);
                    ui.label(egui::RichText::new("No lyrics for this song").font(text(13.0)).color(tone.sub()));
                } else {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for line in lyrics.text.lines() {
                        if line.trim().is_empty() {
                            ui.add_space(8.0);
                        } else {
                            ui.label(egui::RichText::new(line.trim_end()).font(medium(15.0)).color(tone.ink()));
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(&lyrics.source).font(text(11.0)).color(tone.sub()));
                }
            });
        });
    } else if !results_open && *lib_open {
        let area = Rect::from_min_max(Pos2::new(r.left() - 4.0, field.bottom() + 10.0), Pos2::new(r.right() + 4.0, r.bottom()));
        library(ui, p, area, lib_tab, lib_state, send, lib_send);
    } else if !results_open && now.own && !now.up_next.is_empty() {
        let top = field.bottom() + 12.0;
        ui.painter().text(Pos2::new(r.left() + 4.0, top + 8.0), Align2::LEFT_CENTER, "Up next", medium(12.5), tone.sub());
        for (i, t) in now.up_next.iter().take(3).enumerate() {
            let rect = Rect::from_min_size(Pos2::new(r.left() - 4.0, top + 22.0 + i as f32 * 44.0), Vec2::new(r.width() + 8.0, 42.0));
            let resp = ui.interact(rect, Id::new(("up-next", i)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(14), tone.grey(34));
            }
            ui.painter().text(rect.left_top() + Vec2::new(12.0, 5.0), Align2::LEFT_TOP, clip(&t.title, 44), text(13.5), tone.ink());
            ui.painter().text(rect.left_top() + Vec2::new(12.0, 23.0), Align2::LEFT_TOP, clip(&t.artist, 50), text(11.5), tone.sub());
            if resp.clicked() {
                send.push(Cmd::PlayNext(i));
            }
        }
    }
    if results_open {
        let list = Rect::from_min_max(Pos2::new(r.left() - 4.0, field.bottom() + 8.0), Pos2::new(r.right() + 4.0, r.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical().show(&mut child, |ui| {
            if search.busy && search.results.is_empty() {
                ui.label(egui::RichText::new("Searching…").color(tone.sub()));
            }
            for (i, t) in search.results.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(14), tone.grey(34));
                }
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 6.0), Align2::LEFT_TOP, clip(&t.title, 44), text(13.5), tone.ink());
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 24.0), Align2::LEFT_TOP, clip(&t.artist, 50), text(11.5), tone.sub());
                if resp.clicked() {
                    send.push(Cmd::Play(search.results.clone(), i));
                }
            }
        });
    }
}

/// Android 13's squiggly progress line: a sine wave up to the position that
/// flattens when paused, then a flat track.
pub fn wavy(ui: &egui::Ui, line: Rect, frac: f32, playing: bool, on: Color32, off: Color32, id: Id) {
    let ctx = ui.ctx();
    let y = line.center().y;
    let amp = spring(ctx, id.with("amp"), if playing { 3.0 } else { 0.0 }, motion::DEFAULT);
    let phase = ctx.input(|i| i.time) as f32 * 5.0;
    let split = line.left() + line.width() * frac.clamp(0.0, 1.0);
    let mut pts = Vec::new();
    let mut x = line.left();
    while x <= split {
        pts.push(Pos2::new(x, y + amp * ((x - line.left()) * 0.3 - phase).sin()));
        x += 1.5;
    }
    if pts.len() > 1 {
        ui.painter().add(Shape::line(pts, Stroke::new(3.5, on)));
    }
    if split + 5.0 < line.right() {
        ui.painter().line_segment([Pos2::new(split + 5.0, y), Pos2::new(line.right(), y)], Stroke::new(3.5, off));
    }
    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(split, y), Vec2::new(4.0, 16.0)), CornerRadius::same(2), on);
    if playing {
        ctx.request_repaint();
    }
}

/// Calendar page: today on the left, the month grid on the right.
pub fn calendar(ui: &mut egui::Ui, p: &Palette, r: Rect, offset: &mut i32) {
    let tone = Tone::of(p);
    let (ty, tm, td) = live::today();
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    // Left: big date.
    let left = Rect::from_min_size(r.min, Vec2::new(120.0, r.height()));
    ui.painter().text(left.left_top() + Vec2::new(4.0, 6.0), Align2::LEFT_TOP, days[live::weekday(ty, tm, td) as usize], medium(14.0), p.primary);
    ui.painter().text(left.left_top() + Vec2::new(2.0, 22.0), Align2::LEFT_TOP, td.to_string(), bold(56.0), tone.ink());
    ui.painter().text(left.left_top() + Vec2::new(4.0, 92.0), Align2::LEFT_TOP, format!("{} {}", months[tm as usize - 1], ty), text(12.5), tone.sub());
    // Right: grid for the shown month.
    let idx = ty * 12 + tm as i32 - 1 + *offset;
    let (y, m) = (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32);
    let grid = Rect::from_min_max(Pos2::new(left.right() + 8.0, r.top()), r.max);
    let head = Rect::from_min_size(grid.min, Vec2::new(grid.width(), 24.0));
    ui.painter().text(head.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{} {}", months[m as usize - 1], y), medium(13.0), tone.ink());
    for (k, (glyph, d)) in [("\u{E76B}", -1), ("\u{E76C}", 1)].into_iter().enumerate() {
        let c = Pos2::new(head.right() - 44.0 + k as f32 * 30.0, head.center().y);
        let rect = Rect::from_center_size(c, Vec2::splat(24.0));
        let resp = ui.interact(rect, Id::new(("cal", k)), Sense::click());
        ui.painter().circle_filled(c, 12.0, if resp.hovered() { tone.grey(52) } else { tone.dim() });
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(10.0), tone.ink());
        if resp.clicked() {
            *offset += d;
        }
    }
    let cw = grid.width() / 7.0;
    let rows = 6.0;
    let ch = (grid.height() - 44.0) / rows;
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        ui.painter().text(Pos2::new(grid.left() + cw * (i as f32 + 0.5), head.bottom() + 9.0), Align2::CENTER_CENTER, *d, medium(10.5), tone.sub());
    }
    let first = live::weekday(y, m, 1);
    for day in 1..=live::days_in_month(y, m) {
        let slot = first + day - 1;
        let c = Pos2::new(grid.left() + cw * ((slot % 7) as f32 + 0.5), head.bottom() + 20.0 + ch * ((slot / 7) as f32 + 0.5));
        let is_today = (y, m, day) == (ty, tm, td);
        if is_today {
            ui.painter().circle_filled(c, ch.min(cw) / 2.0, p.primary);
        }
        let weekend = slot % 7 == 0 || slot % 7 == 6;
        let ink = if is_today { p.on_primary } else if weekend { tone.grey(140) } else { tone.ink() };
        ui.painter().text(c, Align2::CENTER_CENTER, day.to_string(), if is_today { medium(11.5) } else { text(11.5) }, ink);
    }
    if *offset != 0 {
        let rect = Rect::from_min_size(left.left_top() + Vec2::new(4.0, 120.0), Vec2::new(70.0, 26.0));
        let resp = ui.interact(rect, Id::new("cal-today"), Sense::click());
        ui.painter().rect_filled(rect, CornerRadius::same(13), if resp.hovered() { p.primary } else { tone.dim() });
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Today", medium(12.0), if resp.hovered() { p.on_primary } else { tone.ink() });
        if resp.clicked() {
            *offset = 0;
        }
    }
}

/// Weather page: now on the left, three days on the right.
pub fn weather(ui: &mut egui::Ui, p: &Palette, r: Rect, w: Option<&Weather>) {
    let tone = Tone::of(p);
    let Some(w) = w else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Getting the weather…", text(13.0), tone.sub());
        return;
    };
    weather_icon(ui.painter(), Pos2::new(r.left() + 34.0, r.top() + 40.0), 30.0, w.code, p);
    ui.painter().text(Pos2::new(r.left() + 74.0, r.top() + 4.0), Align2::LEFT_TOP, format!("{}°", w.temp), bold(48.0), tone.ink());
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 84.0), Align2::LEFT_TOP, clip(&w.desc, 22), medium(14.0), tone.ink());
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 104.0), Align2::LEFT_TOP, clip(&w.place, 24), text(12.0), tone.sub());
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 124.0), Align2::LEFT_TOP, format!("Feels {}°  ·  {}%  ·  {} km/h", w.feels, w.humidity, w.wind), text(11.5), tone.sub());
    let col = Rect::from_min_max(Pos2::new(r.left() + 200.0, r.top()), r.max);
    let n = w.days.len().min(3).max(1) as f32;
    let cw = col.width() / n;
    for (i, d) in w.days.iter().take(3).enumerate() {
        let cell = Rect::from_min_size(Pos2::new(col.left() + cw * i as f32, col.top()), Vec2::new(cw - 6.0, col.height() - 6.0));
        ui.painter().rect_filled(cell, CornerRadius::same(18), tone.grey(26));
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 16.0), Align2::CENTER_CENTER, &d.label, medium(11.5), if i == 0 { p.primary } else { tone.sub() });
        weather_icon(ui.painter(), Pos2::new(cell.center().x, cell.top() + 58.0), 18.0, d.code, p);
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 96.0), Align2::CENTER_CENTER, format!("{}°", d.max), medium(16.0), tone.ink());
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 116.0), Align2::CENTER_CENTER, format!("{}°", d.min), text(12.0), tone.sub());
    }
}

/// Vector weather icons (sun, cloud, rain, snow, storm, fog) in the theme's colours.
pub fn weather_icon(painter: &egui::Painter, c: Pos2, s: f32, code: u32, p: &Palette) {
    let tone = Tone::of(p);
    let sun = Color32::from_rgb(0xFF, 0xC8, 0x4A);
    let cloud = tone.grey(225);
    let draw_sun = |c: Pos2, s: f32| {
        painter.circle_filled(c, s * 0.42, sun);
        for k in 0..8 {
            let a = k as f32 * TAU / 8.0;
            let d = Vec2::angled(a);
            painter.line_segment([c + d * s * 0.6, c + d * s * 0.8], Stroke::new(s * 0.1, sun));
        }
    };
    let draw_cloud = |c: Pos2, s: f32, col: Color32| {
        painter.circle_filled(c + Vec2::new(-s * 0.35, s * 0.1), s * 0.32, col);
        painter.circle_filled(c + Vec2::new(s * 0.05, -s * 0.12), s * 0.42, col);
        painter.circle_filled(c + Vec2::new(s * 0.42, s * 0.12), s * 0.28, col);
        painter.rect_filled(Rect::from_min_max(c + Vec2::new(-s * 0.35, s * 0.05), c + Vec2::new(s * 0.42, s * 0.42)), CornerRadius::ZERO, col);
        painter.circle_filled(c + Vec2::new(-s * 0.35, s * 0.1), s * 0.32, col);
    };
    let drops = |c: Pos2, s: f32, col: Color32, snow: bool| {
        for k in 0..3 {
            let x = c.x - s * 0.35 + k as f32 * s * 0.35;
            let top = Pos2::new(x, c.y + s * 0.6);
            if snow {
                painter.circle_filled(top + Vec2::new(0.0, s * 0.12), s * 0.08, col);
            } else {
                painter.line_segment([top, top + Vec2::new(-s * 0.1, s * 0.25)], Stroke::new(s * 0.09, col));
            }
        }
    };
    match code {
        113 => draw_sun(c, s),
        116 => {
            draw_sun(c + Vec2::new(-s * 0.25, -s * 0.25), s * 0.75);
            draw_cloud(c + Vec2::new(s * 0.1, s * 0.1), s * 0.8, cloud);
        }
        119 | 122 => draw_cloud(c, s, cloud),
        // Haze/fog: a pale cloud over two short mist strokes (three even
        // bars read as a menu icon).
        143 | 248 | 260 => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.22), s * 0.9, tone.grey(200));
            let mist = tone.grey(150);
            painter.line_segment([Pos2::new(c.x - s * 0.55, c.y + s * 0.5), Pos2::new(c.x + s * 0.25, c.y + s * 0.5)], Stroke::new(s * 0.1, mist));
            painter.line_segment([Pos2::new(c.x - s * 0.2, c.y + s * 0.75), Pos2::new(c.x + s * 0.55, c.y + s * 0.75)], Stroke::new(s * 0.1, mist));
        }
        200 | 386 | 389 | 392 | 395 => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, tone.grey(170));
            let bolt = [c + Vec2::new(s * 0.05, s * 0.2), c + Vec2::new(-s * 0.18, s * 0.6), c + Vec2::new(s * 0.02, s * 0.55), c + Vec2::new(-s * 0.1, s * 0.9)];
            painter.add(Shape::line(bolt.to_vec(), Stroke::new(s * 0.1, sun)));
        }
        179 | 227 | 230 | 323..=338 | 368 | 371 => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, cloud);
            drops(c + Vec2::new(0.0, -s * 0.2), s, tone.ink(), true);
        }
        _ => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, tone.grey(190));
            drops(c + Vec2::new(0.0, -s * 0.2), s, p.primary, false);
        }
    }
}

/// A progress ring.
pub fn ring(painter: &egui::Painter, c: Pos2, radius: f32, width: f32, frac: f32, on: Color32, off: Color32) {
    painter.circle_stroke(c, radius, Stroke::new(width, off));
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.001 {
        let n = (64.0 * frac).ceil() as usize + 1;
        let pts: Vec<Pos2> = (0..n).map(|k| c + Vec2::angled(-PI / 2.0 + TAU * frac * k as f32 / (n - 1) as f32) * radius).collect();
        painter.add(Shape::line(pts, Stroke::new(width, on)));
        // Round caps.
        painter.circle_filled(c + Vec2::angled(-PI / 2.0) * radius, width / 2.0, on);
        painter.circle_filled(c + Vec2::angled(-PI / 2.0 + TAU * frac) * radius, width / 2.0, on);
    }
}

/// Focus timer page. Returns true when a sound-worthy event (start) happened.
pub fn timer(ui: &mut egui::Ui, p: &Palette, r: Rect, timer: &mut Option<Timer>) {
    let tone = Tone::of(p);
    let ctx = ui.ctx().clone();
    let c = Pos2::new(r.left() + 70.0, r.center().y);
    let t = timer.unwrap_or_else(|| Timer::new(25));
    let frac = spring(&ctx, Id::new("timer-frac"), t.progress(), motion::EFFECTS);
    ring(ui.painter(), c, 58.0, 9.0, 1.0 - frac, p.primary, tone.grey(40));
    ui.painter().text(c - Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, mmss(t.remaining()), bold(26.0), tone.ink());
    ui.painter().text(c + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, if t.running() { "Focusing" } else if timer.is_some() { "Paused" } else { "Ready" }, text(11.5), tone.sub());
    if t.running() {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
    // Presets.
    let px = r.left() + 160.0;
    ui.painter().text(Pos2::new(px + 2.0, r.top() + 10.0), Align2::LEFT_CENTER, "Minutes", medium(12.0), tone.sub());
    let pw = (r.right() - px - 18.0) / 4.0;
    for (k, mins) in [5u64, 15, 25, 50].into_iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(px + k as f32 * (pw + 6.0), r.top() + 24.0), Vec2::new(pw, 40.0));
        let resp = ui.interact(rect, Id::new(("preset", k)), Sense::click());
        let chosen = t.total.as_secs() == mins * 60;
        let fill = if chosen { p.secondary_container } else if resp.hovered() { tone.grey(48) } else { tone.dim() };
        ui.painter().rect_filled(rect, CornerRadius::same(if chosen { 12 } else { 20 }), fill);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, mins.to_string(), medium(15.0), if chosen { p.on_secondary_container } else { tone.ink() });
        if resp.clicked() {
            let mut n = Timer::new(mins);
            if t.running() {
                n.running_since = Some(Instant::now());
            }
            *timer = Some(n);
        }
    }
    // Start / pause and reset.
    let row = r.top() + 84.0;
    let main = Rect::from_min_size(Pos2::new(px, row), Vec2::new(r.right() - px - 70.0, 52.0));
    let id = Id::new("timer-go");
    let resp = ui.interact(main, id, Sense::click());
    let press = spring(&ctx, id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    ui.painter().rect_filled(main.shrink(press * 2.0), CornerRadius::same((26.0 - 10.0 * press) as u8), p.primary);
    let (glyph, label) = if t.running() { ("\u{E769}", "Pause") } else if t.remaining().is_zero() { ("\u{E777}", "Again") } else { ("\u{E768}", "Start") };
    ui.painter().text(main.center() - Vec2::new(26.0, 0.0), Align2::CENTER_CENTER, glyph, icon(15.0), p.on_primary);
    ui.painter().text(main.center() + Vec2::new(8.0, 0.0), Align2::CENTER_CENTER, label, medium(15.0), p.on_primary);
    if resp.clicked() {
        let mut n = timer.unwrap_or_else(|| Timer::new(25));
        if n.remaining().is_zero() {
            n = Timer::new(n.total.as_secs() / 60);
        }
        n.toggle();
        *timer = Some(n);
    }
    let reset = Rect::from_min_size(Pos2::new(main.right() + 8.0, row), Vec2::new(r.right() - main.right() - 8.0 - 4.0, 52.0));
    let rr = ui.interact(reset, Id::new("timer-reset"), Sense::click());
    ui.painter().rect_filled(reset, CornerRadius::same(26), if rr.hovered() { tone.grey(52) } else { tone.dim() });
    ui.painter().text(reset.center(), Align2::CENTER_CENTER, "\u{E72C}", icon(15.0), tone.ink());
    if rr.on_hover_text("Reset").clicked() {
        *timer = None;
    }
}

const SESSION_ROWS: usize = 4;
/// Claude's clay orange.
const CLAY: Color32 = Color32::from_rgb(0xD9, 0x77, 0x57);
const METER_ROW: f32 = 26.0;
const SESSION_ROW: f32 = 24.0;

fn meters_height(rows: usize) -> f32 {
    20.0 + rows as f32 * METER_ROW
}

/// The height of the Claude card, or zero when there is nothing to show.
fn claude_height(known: bool, sessions: usize) -> f32 {
    let rows = sessions.min(SESSION_ROWS) as f32 * SESSION_ROW;
    match (known, sessions) {
        (false, 0) => 0.0,
        (false, _) => 42.0 + rows,
        (true, _) => 80.0 + rows,
    }
}

/// The room the System page's cards need.
pub fn system_height(battery: bool, claude_known: bool, sessions: usize) -> f32 {
    let claude = claude_height(claude_known, sessions);
    meters_height(if battery { 4 } else { 3 }) + if claude > 0.0 { 8.0 + claude } else { 0.0 }
}

/// System page: a meter each for CPU, memory, disk and battery, then Claude.
pub fn system(ui: &mut egui::Ui, p: &Palette, r: Rect, s: &Stats, battery: Option<(u8, bool)>, claude: &crate::claude::Usage, sessions: &[crate::claude::Session]) {
    let tone = Tone::of(p);
    let ctx = ui.ctx().clone();
    let up = format!("Up {:.0} h {:02.0} min", s.uptime_h.floor(), s.uptime_h.fract() * 60.0);
    let mut items: Vec<(&str, f32, String)> = vec![
        ("CPU", s.cpu, up),
        ("Memory", s.ram, format!("{:.1} of {:.0} GB", s.ram_used_gb, s.ram_total_gb)),
        ("Disk C:", s.disk, format!("{:.1} GB free", s.disk_free_gb)),
    ];
    if let Some((b, charging)) = battery {
        items.push(("Battery", f32::from(b) / 100.0, if charging { "Charging".into() } else { "On battery".into() }));
    }
    let card = Rect::from_min_size(r.min, Vec2::new(r.width(), meters_height(items.len())));
    ui.painter().rect_filled(card, CornerRadius::same(18), tone.grey(22));
    for (i, (label, v, detail)) in items.iter().enumerate() {
        let y = card.top() + 10.0 + METER_ROW * (i as f32 + 0.5);
        let shown = spring(&ctx, Id::new(("sys", i)), *v, motion::DEFAULT).clamp(0.0, 1.0);
        let warn = (*label == "Battery" && *v < 0.2) || (*label != "Battery" && *v > 0.9);
        let col = if warn { tone.warn() } else { p.primary };
        ui.painter().text(Pos2::new(card.left() + 14.0, y), Align2::LEFT_CENTER, *label, medium(12.5), tone.ink());
        ui.painter().text(Pos2::new(card.right() - 14.0, y), Align2::RIGHT_CENTER, detail, text(11.0), if warn { col } else { tone.sub() });
        ui.painter().text(Pos2::new(card.right() - 112.0, y), Align2::RIGHT_CENTER, format!("{}%", (v * 100.0).round()), medium(12.5), tone.ink());
        let bar = Rect::from_min_max(Pos2::new(card.left() + 76.0, y - 4.0), Pos2::new(card.right() - 156.0, y + 4.0));
        meter(ui.painter(), bar, shown, col, tone.grey(48));
    }
    if claude_height(claude.known, sessions.len()) > 0.0 {
        let at = Pos2::new(r.left(), card.bottom() + 8.0);
        let ink = CardInk { fill: tone.grey(22), ink: tone.ink(), sub: tone.sub(), track: tone.grey(48) };
        claude_card(ui, p, at, r.width(), claude, sessions, false, ink);
    }
    ctx.request_repaint_after(Duration::from_millis(1000));
}

/// A level bar in two parts, the used one and what is left, with a gap.
fn meter(painter: &egui::Painter, r: Rect, frac: f32, on: Color32, off: Color32) {
    let round = CornerRadius::same((r.height() / 2.0) as u8);
    let split = if frac > 0.0 { r.left() + (r.width() * frac).max(r.height()) } else { r.left() };
    if frac > 0.0 {
        painter.rect_filled(Rect::from_min_max(r.min, Pos2::new(split, r.bottom())), round, on);
    }
    let rest = if frac > 0.0 { split + 4.0 } else { r.left() };
    if r.right() - rest >= r.height() {
        painter.rect_filled(Rect::from_min_max(Pos2::new(rest, r.top()), r.max), round, off);
    }
}

/// File tray: files dropped on the island, kept as references. Returns
/// (path to open, index to remove).
pub fn tray(ui: &mut egui::Ui, p: &Palette, r: Rect, files: &[PathBuf], icons: &mut dyn FnMut(&egui::Context, &PathBuf) -> Option<TextureHandle>, dragging: bool) -> (Option<PathBuf>, Option<usize>, bool) {
    let tone = Tone::of(p);
    let ctx = ui.ctx().clone();
    let mut open = None;
    let mut remove = None;
    let mut clear = false;
    if files.is_empty() || dragging {
        let zone = r.shrink(2.0);
        let pulse = if dragging { 0.5 + 0.5 * (ctx.input(|i| i.time) as f32 * 4.0).sin() } else { 0.0 };
        let fill = mix(tone.grey(22), p.primary, if dragging { 0.10 + 0.08 * pulse } else { 0.0 });
        ui.painter().rect_filled(zone, CornerRadius::same(22), fill);
        // The dashed edge only shows while something is over it.
        if dragging {
            dashed_rect(ui.painter(), zone.shrink(5.0), 18.0, Stroke::new(2.0, p.primary));
            ctx.request_repaint();
        }
        let c = zone.center() - Vec2::new(0.0, 22.0);
        ui.painter().circle_filled(c, 24.0, p.primary_container);
        ui.painter().text(c, Align2::CENTER_CENTER, "\u{E8B7}", icon(19.0), p.on_primary_container);
        ui.painter().text(c + Vec2::new(0.0, 42.0), Align2::CENTER_CENTER, if dragging { "Drop to keep it here" } else { "Drop files here" }, medium(14.0), tone.ink());
        ui.painter().text(c + Vec2::new(0.0, 62.0), Align2::CENTER_CENTER, "Keep them handy on the island. Nothing is copied.", text(11.5), tone.sub());
        return (None, None, false);
    }
    let cw = 78.0;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(r.min, Pos2::new(r.right(), r.bottom() - 30.0))));
    egui::ScrollArea::horizontal().show(&mut child, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            for (i, f) in files.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(cw, 112.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(16), tone.grey(34));
                }
                let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 36.0), Vec2::splat(44.0));
                match icons(&ctx, f) {
                    Some(t) => {
                        ui.painter().image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(ir, CornerRadius::same(12), tone.dim());
                        ui.painter().text(ir.center(), Align2::CENTER_CENTER, "\u{E8A5}", icon(18.0), tone.sub());
                    }
                }
                let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.painter().text(Pos2::new(rect.center().x, rect.top() + 72.0), Align2::CENTER_TOP, clip(&name, 11), text(11.0), tone.ink());
                if !f.exists() {
                    ui.painter().text(Pos2::new(rect.center().x, rect.top() + 88.0), Align2::CENTER_TOP, "Missing", text(10.0), tone.warn());
                }
                if resp.hovered() {
                    let x = Rect::from_center_size(rect.right_top() + Vec2::new(-12.0, 12.0), Vec2::splat(20.0));
                    let xr = ui.interact(x, Id::new(("tray-x", i)), Sense::click());
                    ui.painter().circle_filled(x.center(), 10.0, if xr.hovered() { tone.grey(90) } else { tone.grey(60) });
                    ui.painter().text(x.center(), Align2::CENTER_CENTER, "\u{E711}", icon(8.0), tone.ink());
                    if xr.clicked() {
                        remove = Some(i);
                    }
                }
                if resp.clicked() && remove.is_none() {
                    open = Some(f.clone());
                }
                resp.on_hover_text(f.to_string_lossy());
            }
        });
    });
    let foot = Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 26.0), r.max);
    ui.painter().text(foot.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{} item{}  ·  references, not copies", files.len(), if files.len() == 1 { "" } else { "s" }), text(11.0), tone.sub());
    let cb = Rect::from_min_size(Pos2::new(foot.right() - 76.0, foot.top()), Vec2::new(76.0, 26.0));
    let cr = ui.interact(cb, Id::new("tray-clear"), Sense::click());
    ui.painter().rect_filled(cb, CornerRadius::same(13), if cr.hovered() { tone.grey(58) } else { tone.dim() });
    ui.painter().text(cb.center(), Align2::CENTER_CENTER, "Clear", medium(12.0), tone.ink());
    if cr.clicked() {
        clear = true;
    }
    (open, remove, clear)
}

fn dashed_rect(painter: &egui::Painter, r: Rect, radius: f32, stroke: Stroke) {
    // Trace the rounded outline and draw every other segment.
    let mut pts = Vec::new();
    let corners = [(r.right_top() + Vec2::new(-radius, radius), -PI / 2.0), (r.right_bottom() + Vec2::new(-radius, -radius), 0.0), (r.left_bottom() + Vec2::new(radius, -radius), PI / 2.0), (r.left_top() + Vec2::new(radius, radius), PI)];
    for (c, a0) in corners {
        for k in 0..=8 {
            pts.push(c + Vec2::angled(a0 + PI / 2.0 * k as f32 / 8.0) * radius);
        }
    }
    pts.push(pts[0]);
    let mut acc = 0.0;
    let (dash, gap) = (8.0f32, 6.0f32);
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = (b - a).length();
        let mut t = 0.0;
        while t < len {
            let phase = acc % (dash + gap);
            let step = if phase < dash { (dash - phase).min(len - t) } else { (dash + gap - phase).min(len - t) };
            if phase < dash {
                painter.line_segment([a + (b - a) * (t / len), a + (b - a) * ((t + step) / len)], stroke);
            }
            t += step;
            acc += step;
        }
    }
}

/// The collapsed island's audio visualiser: five bars driven by the real
/// output level, each with its own wobble so it reads as a spectrum.
pub fn visualiser(ui: &egui::Ui, right: Pos2, peak: f32, playing: bool, col: Color32) {
    let ctx = ui.ctx();
    let t = ctx.input(|i| i.time) as f32;
    for k in 0..5 {
        let wob = 0.55 + 0.45 * ((t * (7.0 + k as f32 * 1.3)) + k as f32 * 1.9).sin().abs();
        let target = if playing { 3.0 + 13.0 * (peak.sqrt() * wob).min(1.0) } else { 3.0 };
        let h = spring(ctx, Id::new(("viz", k)), target, motion::FAST);
        let x = right.x - (4 - k) as f32 * 5.0;
        ui.painter().rect_filled(Rect::from_center_size(Pos2::new(x, right.y), Vec2::new(3.0, h.max(3.0))), CornerRadius::same(2), col);
    }
    if playing {
        ctx.request_repaint();
    }
}

fn track_row(ui: &mut egui::Ui, p: &Palette, title: &str, sub: &str) -> egui::Response {
    let tone = Tone::of(p);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(14), tone.grey(34));
    }
    ui.painter().text(rect.left_top() + Vec2::new(12.0, 6.0), Align2::LEFT_TOP, clip(title, 44), text(13.5), tone.ink());
    ui.painter().text(rect.left_top() + Vec2::new(12.0, 24.0), Align2::LEFT_TOP, clip(sub, 50), text(11.5), tone.sub());
    resp
}

/// Liked songs, playlists and recent plays, or how to sign in.
fn library(ui: &mut egui::Ui, p: &Palette, area: Rect, tab: &mut u8, st: &crate::library::State, send: &mut Vec<Cmd>, lib_send: &mut Vec<crate::library::Cmd>) {
    let tone = Tone::of(p);
    use crate::library::{Cmd as L, Status};
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let ui = &mut child;
    match &st.status {
        Status::Unknown | Status::Loading => {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Loading your library… (if a sign-in window is open, finish there)").color(tone.sub()));
        }
        Status::SignedOut | Status::Failed(_) => {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Connect YouTube Music").font(medium(15.0)).color(tone.ink()));
            ui.add_space(4.0);
            if let Status::Failed(e) = &st.status {
                ui.label(egui::RichText::new(e).font(text(12.0)).color(p.error));
                ui.add_space(4.0);
            }
            ui.label(egui::RichText::new("Sign in with Google to see your liked songs, playlists and history.").font(text(12.5)).color(tone.sub()));
            ui.add_space(10.0);
            let btn = egui::Button::new(egui::RichText::new("Sign in with Google").color(p.on_primary)).fill(p.primary).corner_radius(18).min_size(Vec2::new(0.0, 34.0));
            if ui.add(btn).clicked() {
                lib_send.push(L::SignIn);
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("A browser window opens; you sign in there. Stored encrypted for your Windows account only.").font(text(11.0)).color(tone.sub()));
        }
        Status::Ready => {
            if let Some((_, name, tracks)) = &st.open {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("\u{E72B}").font(icon(12.0)).color(tone.ink())).fill(tone.dim()).corner_radius(14)).clicked() {
                        lib_send.push(L::Close);
                    }
                    ui.label(egui::RichText::new(clip(name, 36)).font(medium(14.0)).color(tone.ink()));
                    if !tracks.is_empty()
                        && ui.add(egui::Button::new(egui::RichText::new("\u{E768}  Play").color(p.on_primary)).fill(p.primary).corner_radius(14)).clicked()
                    {
                        send.push(Cmd::Play(tracks.clone(), 0));
                    }
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("lib-pl").show(ui, |ui| {
                    if tracks.is_empty() {
                        ui.label(egui::RichText::new("Loading…").color(tone.sub()));
                    }
                    for (i, t) in tracks.iter().enumerate() {
                        if track_row(ui, p, &t.title, &t.artist).clicked() {
                            send.push(Cmd::Play(tracks.clone(), i));
                        }
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                for (k, name) in ["Liked", "Playlists", "Recent"].into_iter().enumerate() {
                    let on = *tab == k as u8;
                    let b = egui::Button::new(egui::RichText::new(name).font(medium(12.5)).color(if on { p.on_secondary_container } else { tone.sub() }))
                        .fill(if on { p.secondary_container } else { tone.dim() })
                        .corner_radius(14)
                        .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(b).clicked() {
                        *tab = k as u8;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Sign out").font(text(11.5)).color(tone.sub())).frame(false)).clicked() {
                        lib_send.push(L::SignOut);
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("\u{E72C}").font(icon(11.0)).color(tone.sub())).frame(false)).on_hover_text("Refresh").clicked() {
                        lib_send.push(L::Load);
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt(("lib", *tab)).show(ui, |ui| match *tab {
                1 => {
                    if st.lib.playlists.is_empty() {
                        ui.label(egui::RichText::new("No saved playlists.").color(tone.sub()));
                    }
                    for (id, name, count) in &st.lib.playlists {
                        let sub = count.map_or("Playlist".to_string(), |c| format!("{c} songs"));
                        if track_row(ui, p, name, &sub).clicked() {
                            lib_send.push(L::Open(id.clone(), name.clone()));
                        }
                    }
                }
                k => {
                    let list = if k == 0 { &st.lib.liked } else { &st.lib.history };
                    if list.is_empty() {
                        ui.label(egui::RichText::new(if k == 0 { "No liked songs yet." } else { "Nothing played recently." }).color(tone.sub()));
                    }
                    for (i, t) in list.iter().enumerate() {
                        if track_row(ui, p, &t.title, &t.artist).clicked() {
                            send.push(Cmd::Play(list.clone(), i));
                        }
                    }
                }
            });
        }
    }
}

/// The colours a Claude card is drawn in.
pub struct CardInk {
    pub fill: Color32,
    pub ink: Color32,
    pub sub: Color32,
    pub track: Color32,
}

/// Claude Code's card: who is working, and this 5-hour window (bar against
/// the week's busiest one). `compact` keeps only the figure and the bar, for
/// the shade. Returns the height used.
#[allow(clippy::too_many_arguments)]
pub fn claude_card(ui: &mut egui::Ui, p: &Palette, at: Pos2, width: f32, u: &crate::claude::Usage, sessions: &[crate::claude::Session], compact: bool, c: CardInk) -> f32 {
    use crate::claude::tokens;
    let height = if compact { COMPACT_CLAUDE } else { claude_height(u.known, sessions.len()) };
    let r = Rect::from_min_size(at, Vec2::new(width, height));
    ui.painter().rect_filled(r, CornerRadius::same(18), c.fill);
    let (left, right) = (r.left() + 14.0, r.right() - 14.0);
    let mut y = r.top() + 20.0;
    logo_claude(ui.painter(), Pos2::new(left + 7.0, y), 7.5, 1.0);
    let title = ui.painter().text(Pos2::new(left + 22.0, y), Align2::LEFT_CENTER, "Claude", medium(13.0), c.ink);
    let figure = if u.block_left.is_some() { format!("{} tokens this session", tokens(u.block_tokens)) } else { "Idle".to_string() };
    if let Some(left) = u.block_left {
        let resets = if left >= 3600 { format!("Resets in {} h {:02} min", left / 3600, left % 3600 / 60) } else { format!("Resets in {} min", left / 60 + 1) };
        ui.painter().text(Pos2::new(right, y), Align2::RIGHT_CENTER, resets, text(11.0), c.sub);
    }
    if compact {
        ui.painter().text(Pos2::new(title.right() + 10.0, y), Align2::LEFT_CENTER, figure, text(12.0), c.sub);
        y += 18.0;
    } else {
        y += 12.0;
        for a in sessions.iter().take(SESSION_ROWS) {
            let mid = y + SESSION_ROW / 2.0;
            ui.painter().circle_filled(Pos2::new(left + 7.0, mid), 3.0, CLAY);
            let time = ui.painter().text(Pos2::new(right, mid), Align2::RIGHT_CENTER, crate::claude::duration(a.elapsed), text(11.0), c.sub);
            let mut edge = time.left() - 10.0;
            if a.name != a.project {
                let folder = ui.painter().text(Pos2::new(edge, mid), Align2::RIGHT_CENTER, &a.project, text(11.0), c.sub.gamma_multiply(0.75));
                edge = folder.left() - 10.0;
            }
            crate::sheets::line(ui.painter(), Pos2::new(left + 22.0, mid), &a.name, medium(12.5), c.ink, (edge - left - 22.0).max(0.0));
            y += SESSION_ROW;
        }
        if u.known {
            let mid = y + 14.0;
            ui.painter().text(Pos2::new(left, mid), Align2::LEFT_CENTER, figure, medium(12.5), c.ink);
            let totals = format!("Today {}  \u{00B7}  Week {}", tokens(u.today_tokens), tokens(u.week_tokens));
            ui.painter().text(Pos2::new(right, mid), Align2::RIGHT_CENTER, totals, text(11.0), c.sub);
            y += 28.0;
        }
    }
    if u.known {
        let bar = Rect::from_min_size(Pos2::new(left, y), Vec2::new(right - left, 6.0));
        let share = spring(ui.ctx(), Id::new("claude-share"), u.block_share(), motion::DEFAULT).clamp(0.0, 1.0);
        meter(ui.painter(), bar, share, mix(CLAY, p.primary, 0.2), c.track);
        ui.interact(r, Id::new("claude-card"), Sense::hover()).on_hover_text("Tokens Claude Code used (input, output and cache writes), read from its local logs. The bar compares this 5-hour session with your busiest one this week; Anthropic's plan limits are not public.");
    }
    height
}

/// The height of the compact Claude card.
pub const COMPACT_CLAUDE: f32 = 54.0;

/// The things the collapsed island can be busy with, in priority order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Download { chromium: bool },
    Record,
    Claude,
    Timer,
    Reminder,
    Media,
}

fn disc(points: usize, c: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let mut v = vec![c];
    for i in 0..=points {
        v.push(c + Vec2::angled(from + (to - from) * i as f32 / points as f32) * r);
    }
    v
}

/// Claude's mark: a clay-orange starburst of tapered rays.
pub fn logo_claude(painter: &egui::Painter, c: Pos2, r: f32, glow: f32) {
    let clay = Color32::from_rgb(0xD9, 0x77, 0x57).gamma_multiply(glow.clamp(0.4, 1.0));
    let lens = [1.0, 0.72, 0.95, 0.66, 0.9, 0.78, 1.0, 0.7, 0.92, 0.68, 0.96, 0.75];
    for (k, len) in lens.iter().enumerate() {
        let a = k as f32 * TAU / lens.len() as f32 - PI / 2.0;
        let d = Vec2::angled(a);
        painter.line_segment([c + d * r * 0.16, c + d * r * *len], Stroke::new((r * 0.21).max(1.2), clay));
    }
}

/// Chrome's mark: red, green and yellow thirds around a blue eye.
pub fn logo_chrome(painter: &egui::Painter, c: Pos2, r: f32) {
    let third = TAU / 3.0;
    let start = -PI / 2.0 - third / 2.0;
    for (k, col) in [Color32::from_rgb(0xEA, 0x43, 0x35), Color32::from_rgb(0xFB, 0xBC, 0x05), Color32::from_rgb(0x34, 0xA8, 0x53)].into_iter().enumerate() {
        let from = start + third * k as f32;
        painter.add(Shape::convex_polygon(disc(18, c, r, from, from + third), col, Stroke::NONE));
    }
    painter.circle_filled(c, r * 0.5, Color32::WHITE);
    painter.circle_filled(c, r * 0.4, Color32::from_rgb(0x42, 0x85, 0xF4));
}

/// A plain download mark for browsers without a logo here.
pub fn logo_download(painter: &egui::Painter, c: Pos2, r: f32, p: &Palette) {
    painter.circle_filled(c, r, p.primary);
    painter.text(c, Align2::CENTER_CENTER, "\u{E896}", icon(r * 1.1), p.on_primary);
}

/// An arc around a centre: progress rings on the bubbles.
pub fn arc(painter: &egui::Painter, c: Pos2, r: f32, frac: f32, width: f32, col: Color32) {
    let frac = frac.clamp(0.0, 1.0);
    if frac <= 0.001 {
        return;
    }
    let n = (48.0 * frac).ceil() as usize + 1;
    let pts: Vec<Pos2> = (0..n).map(|k| c + Vec2::angled(-PI / 2.0 + TAU * frac * k as f32 / (n - 1) as f32) * r).collect();
    painter.add(Shape::line(pts, Stroke::new(width, col)));
}
