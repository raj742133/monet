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

pub const WHITE: Color32 = Color32::WHITE;
pub const GREY: Color32 = Color32::from_gray(160);
pub const DIM: Color32 = Color32::from_gray(38);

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

/// The tab row: icon chips; the selected one widens into a labelled pill.
pub fn tabs(ui: &mut egui::Ui, p: &Palette, r: Rect, tab: &mut Tab) {
    let ctx = ui.ctx().clone();
    let widths: Vec<f32> = TABS.iter().map(|(t, _, _)| 36.0 + 62.0 * spring(&ctx, Id::new(("tabw", *t as u8)), if *t == *tab { 1.0 } else { 0.0 }, motion::DEFAULT)).collect();
    let gap = 6.0;
    let total: f32 = widths.iter().sum::<f32>() + gap * (TABS.len() - 1) as f32;
    let mut x = r.center().x - total / 2.0;
    for (i, (t, glyph, label)) in TABS.iter().enumerate() {
        let w = widths[i];
        let rect = Rect::from_min_size(Pos2::new(x, r.top()), Vec2::new(w, 32.0));
        x += w + gap;
        let resp = ui.interact(rect, Id::new(("tab", i)), Sense::click());
        let on = (w - 36.0) / 62.0;
        let fill = mix(if resp.hovered() { Color32::from_gray(48) } else { Color32::from_gray(30) }, p.primary, on);
        ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
        let ink = mix(Color32::from_gray(200), p.on_primary, on);
        let gx = if on > 0.05 { rect.left() + 18.0 } else { rect.center().x };
        ui.painter().text(Pos2::new(gx, rect.center().y), Align2::CENTER_CENTER, *glyph, icon(14.0), ink);
        if on > 0.6 {
            ui.painter().with_clip_rect(rect).text(Pos2::new(rect.left() + 32.0, rect.center().y), Align2::LEFT_CENTER, *label, medium(12.5), ink.gamma_multiply((on - 0.6) / 0.4));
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
    let (title, artist) = if now.active { (clip(&now.title, 28), clip(&now.artist, 34)) } else { ("Nothing playing".into(), "Search YouTube Music below".into()) };
    ui.painter().text(Pos2::new(tx, art.top() + 4.0), Align2::LEFT_TOP, title, medium(16.0), WHITE);
    ui.painter().text(Pos2::new(tx, art.top() + 26.0), Align2::LEFT_TOP, artist, text(12.5), GREY);
    // Transport on the right of the titles' second line.
    let y = art.bottom() - 14.0;
    let buttons = [("\u{E892}", Cmd::Prev), (if now.playing { "\u{E769}" } else { "\u{E768}" }, Cmd::PlayPause), ("\u{E893}", Cmd::Next)];
    for (k, (glyph, cmd)) in buttons.into_iter().enumerate() {
        let big = k == 1;
        let c = Pos2::new(tx + 18.0 + k as f32 * 50.0, y);
        let id = Id::new(("tr", k));
        let rect = Rect::from_center_size(c, Vec2::new(if big { 48.0 } else { 36.0 }, 32.0));
        let resp = ui.interact(rect, id, Sense::click());
        let press = spring(&ctx, id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
        let morph = if big { spring(&ctx, id.with("m"), if now.playing { 1.0 } else { 0.0 }, motion::FAST) } else { 0.0 };
        let fill = if big { p.primary } else if resp.hovered() { Color32::from_gray(58) } else { DIM };
        ui.painter().rect_filled(rect.shrink(press * 2.0), CornerRadius::same((16.0 - 6.0 * morph - 4.0 * press) as u8), fill);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(14.0), if big { p.on_primary } else { WHITE });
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
            let fill = mix(if resp.hovered() { Color32::from_gray(58) } else { DIM }, p.secondary_container, onf);
            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
            ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(14.0), mix(GREY, p.on_secondary_container, onf));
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
            let fill = mix(if resp.hovered() { Color32::from_gray(58) } else { DIM }, p.secondary_container, onf);
            ui.painter().rect_filled(rect, CornerRadius::same(16), fill);
            let col = mix(GREY, p.on_secondary_container, onf);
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
        wavy(ui, line, now.position_now() / now.duration, now.playing, p.primary, Color32::from_gray(60), Id::new("isl-wave"));
        ui.painter().text(Pos2::new(r.left() + 4.0, ly), Align2::LEFT_CENTER, mmss(Duration::from_secs_f32(now.position_now().max(0.0))), text(11.0), GREY);
        ui.painter().text(Pos2::new(r.right() - 4.0, ly), Align2::RIGHT_CENTER, mmss(Duration::from_secs_f32(now.duration.max(0.0))), text(11.0), GREY);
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
        let fill = mix(if resp.hovered() { Color32::from_gray(44) } else { Color32::from_gray(30) }, p.secondary_container, onf);
        ui.painter().rect_filled(lib_btn, CornerRadius::same(18), fill);
        ui.painter().text(lib_btn.center(), Align2::CENTER_CENTER, "\u{E8F1}", icon(14.0), mix(GREY, p.on_secondary_container, onf));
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
    ui.painter().rect_filled(field, CornerRadius::same(18), Color32::from_gray(30));
    ui.painter().text(field.left_center() + Vec2::new(18.0, 0.0), Align2::CENTER_CENTER, "\u{E721}", icon(13.0), GREY);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(field.min + Vec2::new(34.0, 0.0), field.max - Vec2::new(10.0, 0.0))));
    child.add_sized(
        Vec2::new(field.width() - 44.0, field.height()),
        egui::TextEdit::singleline(query).hint_text("Search YouTube Music").frame(egui::Frame::NONE).font(text(13.5)).text_color(WHITE).vertical_align(egui::Align::Center),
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
                    ui.label(egui::RichText::new("Looking for lyrics\u{2026}").font(text(13.0)).color(GREY));
                } else if lyrics.text.is_empty() {
                    ui.add_space(30.0);
                    ui.label(egui::RichText::new("No lyrics for this song").font(text(13.0)).color(GREY));
                } else {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    for line in lyrics.text.lines() {
                        if line.trim().is_empty() {
                            ui.add_space(8.0);
                        } else {
                            ui.label(egui::RichText::new(line.trim_end()).font(medium(15.0)).color(WHITE));
                        }
                    }
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(&lyrics.source).font(text(11.0)).color(GREY));
                }
            });
        });
    } else if !results_open && *lib_open {
        let area = Rect::from_min_max(Pos2::new(r.left() - 4.0, field.bottom() + 10.0), Pos2::new(r.right() + 4.0, r.bottom()));
        library(ui, p, area, lib_tab, lib_state, send, lib_send);
    } else if !results_open && now.own && !now.up_next.is_empty() {
        let top = field.bottom() + 12.0;
        ui.painter().text(Pos2::new(r.left() + 4.0, top + 8.0), Align2::LEFT_CENTER, "Up next", medium(12.5), GREY);
        for (i, t) in now.up_next.iter().take(3).enumerate() {
            let rect = Rect::from_min_size(Pos2::new(r.left() - 4.0, top + 22.0 + i as f32 * 44.0), Vec2::new(r.width() + 8.0, 42.0));
            let resp = ui.interact(rect, Id::new(("up-next", i)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(14), Color32::from_gray(34));
            }
            ui.painter().text(rect.left_top() + Vec2::new(12.0, 5.0), Align2::LEFT_TOP, clip(&t.title, 44), text(13.5), WHITE);
            ui.painter().text(rect.left_top() + Vec2::new(12.0, 23.0), Align2::LEFT_TOP, clip(&t.artist, 50), text(11.5), GREY);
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
                ui.label(egui::RichText::new("Searching…").color(GREY));
            }
            for (i, t) in search.results.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(14), Color32::from_gray(34));
                }
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 6.0), Align2::LEFT_TOP, clip(&t.title, 44), text(13.5), WHITE);
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 24.0), Align2::LEFT_TOP, clip(&t.artist, 50), text(11.5), GREY);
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
    let (ty, tm, td) = live::today();
    let months = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    // Left: big date.
    let left = Rect::from_min_size(r.min, Vec2::new(120.0, r.height()));
    ui.painter().text(left.left_top() + Vec2::new(4.0, 6.0), Align2::LEFT_TOP, days[live::weekday(ty, tm, td) as usize], medium(14.0), p.primary);
    ui.painter().text(left.left_top() + Vec2::new(2.0, 22.0), Align2::LEFT_TOP, td.to_string(), bold(56.0), WHITE);
    ui.painter().text(left.left_top() + Vec2::new(4.0, 92.0), Align2::LEFT_TOP, format!("{} {}", months[tm as usize - 1], ty), text(12.5), GREY);
    // Right: grid for the shown month.
    let idx = ty * 12 + tm as i32 - 1 + *offset;
    let (y, m) = (idx.div_euclid(12), (idx.rem_euclid(12) + 1) as u32);
    let grid = Rect::from_min_max(Pos2::new(left.right() + 8.0, r.top()), r.max);
    let head = Rect::from_min_size(grid.min, Vec2::new(grid.width(), 24.0));
    ui.painter().text(head.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{} {}", months[m as usize - 1], y), medium(13.0), WHITE);
    for (k, (glyph, d)) in [("\u{E76B}", -1), ("\u{E76C}", 1)].into_iter().enumerate() {
        let c = Pos2::new(head.right() - 44.0 + k as f32 * 30.0, head.center().y);
        let rect = Rect::from_center_size(c, Vec2::splat(24.0));
        let resp = ui.interact(rect, Id::new(("cal", k)), Sense::click());
        ui.painter().circle_filled(c, 12.0, if resp.hovered() { Color32::from_gray(52) } else { DIM });
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(10.0), WHITE);
        if resp.clicked() {
            *offset += d;
        }
    }
    let cw = grid.width() / 7.0;
    let rows = 6.0;
    let ch = (grid.height() - 44.0) / rows;
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        ui.painter().text(Pos2::new(grid.left() + cw * (i as f32 + 0.5), head.bottom() + 9.0), Align2::CENTER_CENTER, *d, medium(10.5), GREY);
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
        let ink = if is_today { p.on_primary } else if weekend { Color32::from_gray(140) } else { WHITE };
        ui.painter().text(c, Align2::CENTER_CENTER, day.to_string(), if is_today { medium(11.5) } else { text(11.5) }, ink);
    }
    if *offset != 0 {
        let rect = Rect::from_min_size(left.left_top() + Vec2::new(4.0, 120.0), Vec2::new(70.0, 26.0));
        let resp = ui.interact(rect, Id::new("cal-today"), Sense::click());
        ui.painter().rect_filled(rect, CornerRadius::same(13), if resp.hovered() { p.primary } else { DIM });
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, "Today", medium(12.0), if resp.hovered() { p.on_primary } else { WHITE });
        if resp.clicked() {
            *offset = 0;
        }
    }
}

/// Weather page: now on the left, three days on the right.
pub fn weather(ui: &mut egui::Ui, p: &Palette, r: Rect, w: Option<&Weather>) {
    let Some(w) = w else {
        ui.painter().text(r.center(), Align2::CENTER_CENTER, "Getting the weather…", text(13.0), GREY);
        return;
    };
    weather_icon(ui.painter(), Pos2::new(r.left() + 34.0, r.top() + 40.0), 30.0, w.code, p);
    ui.painter().text(Pos2::new(r.left() + 74.0, r.top() + 4.0), Align2::LEFT_TOP, format!("{}°", w.temp), bold(48.0), WHITE);
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 84.0), Align2::LEFT_TOP, clip(&w.desc, 22), medium(14.0), WHITE);
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 104.0), Align2::LEFT_TOP, clip(&w.place, 24), text(12.0), GREY);
    ui.painter().text(Pos2::new(r.left() + 4.0, r.top() + 124.0), Align2::LEFT_TOP, format!("Feels {}°  ·  {}%  ·  {} km/h", w.feels, w.humidity, w.wind), text(11.5), GREY);
    let col = Rect::from_min_max(Pos2::new(r.left() + 200.0, r.top()), r.max);
    let n = w.days.len().min(3).max(1) as f32;
    let cw = col.width() / n;
    for (i, d) in w.days.iter().take(3).enumerate() {
        let cell = Rect::from_min_size(Pos2::new(col.left() + cw * i as f32, col.top()), Vec2::new(cw - 6.0, col.height() - 6.0));
        ui.painter().rect_filled(cell, CornerRadius::same(18), Color32::from_gray(26));
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 16.0), Align2::CENTER_CENTER, &d.label, medium(11.5), if i == 0 { p.primary } else { GREY });
        weather_icon(ui.painter(), Pos2::new(cell.center().x, cell.top() + 58.0), 18.0, d.code, p);
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 96.0), Align2::CENTER_CENTER, format!("{}°", d.max), medium(16.0), WHITE);
        ui.painter().text(Pos2::new(cell.center().x, cell.top() + 116.0), Align2::CENTER_CENTER, format!("{}°", d.min), text(12.0), GREY);
    }
}

/// Vector weather icons (sun, cloud, rain, snow, storm, fog) in the theme's colours.
pub fn weather_icon(painter: &egui::Painter, c: Pos2, s: f32, code: u32, p: &Palette) {
    let sun = Color32::from_rgb(0xFF, 0xC8, 0x4A);
    let cloud = Color32::from_gray(225);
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
            draw_cloud(c + Vec2::new(0.0, -s * 0.22), s * 0.9, Color32::from_gray(200));
            let mist = Color32::from_gray(150);
            painter.line_segment([Pos2::new(c.x - s * 0.55, c.y + s * 0.5), Pos2::new(c.x + s * 0.25, c.y + s * 0.5)], Stroke::new(s * 0.1, mist));
            painter.line_segment([Pos2::new(c.x - s * 0.2, c.y + s * 0.75), Pos2::new(c.x + s * 0.55, c.y + s * 0.75)], Stroke::new(s * 0.1, mist));
        }
        200 | 386 | 389 | 392 | 395 => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, Color32::from_gray(170));
            let bolt = [c + Vec2::new(s * 0.05, s * 0.2), c + Vec2::new(-s * 0.18, s * 0.6), c + Vec2::new(s * 0.02, s * 0.55), c + Vec2::new(-s * 0.1, s * 0.9)];
            painter.add(Shape::line(bolt.to_vec(), Stroke::new(s * 0.1, sun)));
        }
        179 | 227 | 230 | 323..=338 | 368 | 371 => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, cloud);
            drops(c + Vec2::new(0.0, -s * 0.2), s, WHITE, true);
        }
        _ => {
            draw_cloud(c + Vec2::new(0.0, -s * 0.2), s, Color32::from_gray(190));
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
    let ctx = ui.ctx().clone();
    let c = Pos2::new(r.left() + 70.0, r.center().y);
    let t = timer.unwrap_or_else(|| Timer::new(25));
    let frac = spring(&ctx, Id::new("timer-frac"), t.progress(), motion::EFFECTS);
    ring(ui.painter(), c, 58.0, 9.0, 1.0 - frac, p.primary, Color32::from_gray(40));
    ui.painter().text(c - Vec2::new(0.0, 6.0), Align2::CENTER_CENTER, mmss(t.remaining()), bold(26.0), WHITE);
    ui.painter().text(c + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, if t.running() { "Focusing" } else if timer.is_some() { "Paused" } else { "Ready" }, text(11.5), GREY);
    if t.running() {
        ctx.request_repaint_after(Duration::from_millis(250));
    }
    // Presets.
    let px = r.left() + 160.0;
    ui.painter().text(Pos2::new(px + 2.0, r.top() + 10.0), Align2::LEFT_CENTER, "Minutes", medium(12.0), GREY);
    let pw = (r.right() - px - 18.0) / 4.0;
    for (k, mins) in [5u64, 15, 25, 50].into_iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(px + k as f32 * (pw + 6.0), r.top() + 24.0), Vec2::new(pw, 40.0));
        let resp = ui.interact(rect, Id::new(("preset", k)), Sense::click());
        let chosen = t.total.as_secs() == mins * 60;
        let fill = if chosen { p.secondary_container } else if resp.hovered() { Color32::from_gray(48) } else { DIM };
        ui.painter().rect_filled(rect, CornerRadius::same(if chosen { 12 } else { 20 }), fill);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, mins.to_string(), medium(15.0), if chosen { p.on_secondary_container } else { WHITE });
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
    ui.painter().rect_filled(reset, CornerRadius::same(26), if rr.hovered() { Color32::from_gray(52) } else { DIM });
    ui.painter().text(reset.center(), Align2::CENTER_CENTER, "\u{E72C}", icon(15.0), WHITE);
    if rr.on_hover_text("Reset").clicked() {
        *timer = None;
    }
}

const SESSION_ROWS: usize = 4;

/// The room the System page needs for its list of working Claude sessions.
pub fn sessions_height(n: usize) -> f32 {
    n.min(SESSION_ROWS) as f32 * 22.0
}

/// System page: rings for CPU, memory, disk and battery.
pub fn system(ui: &mut egui::Ui, p: &Palette, r: Rect, s: &Stats, battery: Option<(u8, bool)>, claude: &crate::claude::Usage, sessions: &[crate::claude::Session]) {
    let ctx = ui.ctx().clone();
    let mut items: Vec<(&str, f32, String, String)> = vec![
        ("CPU", s.cpu, format!("{}%", (s.cpu * 100.0).round()), String::new()),
        ("Memory", s.ram, format!("{}%", (s.ram * 100.0).round()), format!("{:.1} / {:.0} GB", s.ram_used_gb, s.ram_total_gb)),
        ("Disk C:", s.disk, format!("{}%", (s.disk * 100.0).round()), format!("{:.1} GB free", s.disk_free_gb)),
    ];
    if let Some((b, charging)) = battery {
        items.push(("Battery", f32::from(b) / 100.0, format!("{b}%"), if charging { "Charging".into() } else { "On battery".into() }));
    }
    let cw = r.width() / items.len() as f32;
    for (i, (label, v, big, small)) in items.iter().enumerate() {
        let c = Pos2::new(r.left() + cw * (i as f32 + 0.5), r.top() + 52.0);
        let shown = spring(&ctx, Id::new(("sys", i)), *v, motion::DEFAULT);
        let warn = (*label == "Battery" && *v < 0.2) || (*label != "Battery" && *v > 0.9);
        let col = if warn { Color32::from_rgb(0xFF, 0x8A, 0x80) } else { p.primary };
        ring(ui.painter(), c, 40.0, 8.0, shown, col, Color32::from_gray(40));
        ui.painter().text(c, Align2::CENTER_CENTER, big, medium(15.0), WHITE);
        ui.painter().text(Pos2::new(c.x, r.top() + 112.0), Align2::CENTER_CENTER, *label, medium(12.5), WHITE);
        ui.painter().text(Pos2::new(c.x, r.top() + 130.0), Align2::CENTER_CENTER, small, text(11.0), if warn { col } else { GREY });
    }
    // Who is working, one row each, above the usage bar (or the uptime).
    let shown = sessions.len().min(SESSION_ROWS);
    let top = r.bottom() - if claude.known { 34.0 } else { 20.0 } - sessions_height(sessions.len());
    for (i, a) in sessions.iter().take(shown).enumerate() {
        let y = top + 12.0 + i as f32 * 22.0;
        ui.painter().circle_filled(Pos2::new(r.left() + 6.0, y), 3.5, Color32::from_rgb(0xD9, 0x77, 0x57));
        let time = ui.painter().text(Pos2::new(r.right(), y), Align2::RIGHT_CENTER, crate::claude::duration(a.elapsed), text(11.0), GREY);
        let mut right = time.left() - 10.0;
        if a.name != a.project {
            let folder = ui.painter().text(Pos2::new(right, y), Align2::RIGHT_CENTER, &a.project, text(11.0), Color32::from_gray(110));
            right = folder.left() - 10.0;
        }
        crate::sheets::line(ui.painter(), Pos2::new(r.left() + 20.0, y), &a.name, medium(12.5), WHITE, (right - r.left() - 20.0).max(0.0));
    }
    if claude.known {
        claude_row(ui, p, Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 30.0), r.max), claude, WHITE, GREY, Color32::from_gray(40));
    } else {
        ui.painter().text(Pos2::new(r.center().x, r.bottom() - 4.0), Align2::CENTER_BOTTOM, format!("Up {:.0} h {:02.0} min", s.uptime_h.floor(), s.uptime_h.fract() * 60.0), text(11.0), GREY);
    }
    ctx.request_repaint_after(Duration::from_millis(1000));
}

/// File tray: files dropped on the island, kept as references. Returns
/// (path to open, index to remove).
pub fn tray(ui: &mut egui::Ui, p: &Palette, r: Rect, files: &[PathBuf], icons: &mut dyn FnMut(&egui::Context, &PathBuf) -> Option<TextureHandle>, dragging: bool) -> (Option<PathBuf>, Option<usize>, bool) {
    let ctx = ui.ctx().clone();
    let mut open = None;
    let mut remove = None;
    let mut clear = false;
    if files.is_empty() || dragging {
        let zone = r.shrink(4.0);
        let pulse = if dragging { 0.5 + 0.5 * (ctx.input(|i| i.time) as f32 * 4.0).sin() } else { 0.0 };
        let col = mix(Color32::from_gray(70), p.primary, if dragging { 0.6 + 0.4 * pulse } else { 0.0 });
        dashed_rect(ui.painter(), zone, 22.0, Stroke::new(2.0, col));
        ui.painter().text(zone.center() - Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, "\u{E8B7}", icon(24.0), col);
        ui.painter().text(zone.center() + Vec2::new(0.0, 18.0), Align2::CENTER_CENTER, if dragging { "Drop to keep it here" } else { "Drag files onto the island to keep them handy" }, text(12.5), if dragging { WHITE } else { GREY });
        if dragging {
            ctx.request_repaint();
        }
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
                    ui.painter().rect_filled(rect, CornerRadius::same(16), Color32::from_gray(34));
                }
                let ir = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 36.0), Vec2::splat(44.0));
                match icons(&ctx, f) {
                    Some(t) => {
                        ui.painter().image(t.id(), ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(ir, CornerRadius::same(12), DIM);
                        ui.painter().text(ir.center(), Align2::CENTER_CENTER, "\u{E8A5}", icon(18.0), GREY);
                    }
                }
                let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                ui.painter().text(Pos2::new(rect.center().x, rect.top() + 72.0), Align2::CENTER_TOP, clip(&name, 11), text(11.0), WHITE);
                if !f.exists() {
                    ui.painter().text(Pos2::new(rect.center().x, rect.top() + 88.0), Align2::CENTER_TOP, "Missing", text(10.0), Color32::from_rgb(0xFF, 0x8A, 0x80));
                }
                if resp.hovered() {
                    let x = Rect::from_center_size(rect.right_top() + Vec2::new(-12.0, 12.0), Vec2::splat(20.0));
                    let xr = ui.interact(x, Id::new(("tray-x", i)), Sense::click());
                    ui.painter().circle_filled(x.center(), 10.0, if xr.hovered() { Color32::from_gray(90) } else { Color32::from_gray(60) });
                    ui.painter().text(x.center(), Align2::CENTER_CENTER, "\u{E711}", icon(8.0), WHITE);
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
    ui.painter().text(foot.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, format!("{} item{}  ·  references, not copies", files.len(), if files.len() == 1 { "" } else { "s" }), text(11.0), GREY);
    let cb = Rect::from_min_size(Pos2::new(foot.right() - 76.0, foot.top()), Vec2::new(76.0, 26.0));
    let cr = ui.interact(cb, Id::new("tray-clear"), Sense::click());
    ui.painter().rect_filled(cb, CornerRadius::same(13), if cr.hovered() { Color32::from_gray(58) } else { DIM });
    ui.painter().text(cb.center(), Align2::CENTER_CENTER, "Clear", medium(12.0), WHITE);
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

fn track_row(ui: &mut egui::Ui, title: &str, sub: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(14), Color32::from_gray(34));
    }
    ui.painter().text(rect.left_top() + Vec2::new(12.0, 6.0), Align2::LEFT_TOP, clip(title, 44), text(13.5), WHITE);
    ui.painter().text(rect.left_top() + Vec2::new(12.0, 24.0), Align2::LEFT_TOP, clip(sub, 50), text(11.5), GREY);
    resp
}

/// Liked songs, playlists and recent plays, or how to sign in.
fn library(ui: &mut egui::Ui, p: &Palette, area: Rect, tab: &mut u8, st: &crate::library::State, send: &mut Vec<Cmd>, lib_send: &mut Vec<crate::library::Cmd>) {
    use crate::library::{Cmd as L, Status};
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
    let ui = &mut child;
    match &st.status {
        Status::Unknown | Status::Loading => {
            ui.add_space(8.0);
            ui.label(egui::RichText::new("Loading your library… (if a sign-in window is open, finish there)").color(GREY));
        }
        Status::SignedOut | Status::Failed(_) => {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Connect YouTube Music").font(medium(15.0)).color(WHITE));
            ui.add_space(4.0);
            if let Status::Failed(e) = &st.status {
                ui.label(egui::RichText::new(e).font(text(12.0)).color(p.error));
                ui.add_space(4.0);
            }
            ui.label(egui::RichText::new("Sign in with Google to see your liked songs, playlists and history.").font(text(12.5)).color(GREY));
            ui.add_space(10.0);
            let btn = egui::Button::new(egui::RichText::new("Sign in with Google").color(p.on_primary)).fill(p.primary).corner_radius(18).min_size(Vec2::new(0.0, 34.0));
            if ui.add(btn).clicked() {
                lib_send.push(L::SignIn);
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("A browser window opens; you sign in there. Stored encrypted for your Windows account only.").font(text(11.0)).color(GREY));
        }
        Status::Ready => {
            if let Some((_, name, tracks)) = &st.open {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("\u{E72B}").font(icon(12.0)).color(WHITE)).fill(DIM).corner_radius(14)).clicked() {
                        lib_send.push(L::Close);
                    }
                    ui.label(egui::RichText::new(clip(name, 36)).font(medium(14.0)).color(WHITE));
                    if !tracks.is_empty()
                        && ui.add(egui::Button::new(egui::RichText::new("\u{E768}  Play").color(p.on_primary)).fill(p.primary).corner_radius(14)).clicked()
                    {
                        send.push(Cmd::Play(tracks.clone(), 0));
                    }
                });
                ui.add_space(4.0);
                egui::ScrollArea::vertical().id_salt("lib-pl").show(ui, |ui| {
                    if tracks.is_empty() {
                        ui.label(egui::RichText::new("Loading…").color(GREY));
                    }
                    for (i, t) in tracks.iter().enumerate() {
                        if track_row(ui, &t.title, &t.artist).clicked() {
                            send.push(Cmd::Play(tracks.clone(), i));
                        }
                    }
                });
                return;
            }
            ui.horizontal(|ui| {
                for (k, name) in ["Liked", "Playlists", "Recent"].into_iter().enumerate() {
                    let on = *tab == k as u8;
                    let b = egui::Button::new(egui::RichText::new(name).font(medium(12.5)).color(if on { p.on_secondary_container } else { GREY }))
                        .fill(if on { p.secondary_container } else { DIM })
                        .corner_radius(14)
                        .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(b).clicked() {
                        *tab = k as u8;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(egui::RichText::new("Sign out").font(text(11.5)).color(GREY)).frame(false)).clicked() {
                        lib_send.push(L::SignOut);
                    }
                    if ui.add(egui::Button::new(egui::RichText::new("\u{E72C}").font(icon(11.0)).color(GREY)).frame(false)).on_hover_text("Refresh").clicked() {
                        lib_send.push(L::Load);
                    }
                });
            });
            ui.add_space(4.0);
            egui::ScrollArea::vertical().id_salt(("lib", *tab)).show(ui, |ui| match *tab {
                1 => {
                    if st.lib.playlists.is_empty() {
                        ui.label(egui::RichText::new("No saved playlists.").color(GREY));
                    }
                    for (id, name, count) in &st.lib.playlists {
                        let sub = count.map_or("Playlist".to_string(), |c| format!("{c} songs"));
                        if track_row(ui, name, &sub).clicked() {
                            lib_send.push(L::Open(id.clone(), name.clone()));
                        }
                    }
                }
                k => {
                    let list = if k == 0 { &st.lib.liked } else { &st.lib.history };
                    if list.is_empty() {
                        ui.label(egui::RichText::new(if k == 0 { "No liked songs yet." } else { "Nothing played recently." }).color(GREY));
                    }
                    for (i, t) in list.iter().enumerate() {
                        if track_row(ui, &t.title, &t.artist).clicked() {
                            send.push(Cmd::Play(list.clone(), i));
                        }
                    }
                }
            });
        }
    }
}

/// Claude usage: this 5-hour window (bar against the week's busiest
/// window), when it resets, today and the week.
pub fn claude_row(ui: &mut egui::Ui, p: &Palette, r: Rect, u: &crate::claude::Usage, ink: Color32, sub_ink: Color32, track: Color32) {
    use crate::claude::tokens;
    let accent = Color32::from_rgb(0xD9, 0x77, 0x57); // Claude's clay orange
    let y = r.top() + 8.0;
    ui.painter().text(Pos2::new(r.left() + 2.0, y), Align2::LEFT_CENTER, "\u{2733}", text(13.0), accent);
    ui.painter().text(Pos2::new(r.left() + 20.0, y), Align2::LEFT_CENTER, "Claude", medium(12.5), ink);
    let now = if u.block_left.is_some() { format!("{} this session", tokens(u.block_tokens)) } else { "Idle".to_string() };
    let left = ui.painter().text(Pos2::new(r.left() + 76.0, y), Align2::LEFT_CENTER, now, text(12.0), ink).right() + 12.0;
    let resets = u.block_left.map(|left| if left >= 3600 { format!("resets in {} h {:02} min", left / 3600, left % 3600 / 60) } else { format!("resets in {} min", left / 60 + 1) });
    let (today, week) = (format!("today {}", tokens(u.today_tokens)), format!("week {}", tokens(u.week_tokens)));
    // As many of the figures as fit beside the first one.
    let mut parts: Vec<String> = resets.into_iter().chain([week, today]).collect();
    while !parts.is_empty() {
        let g = ui.painter().layout_no_wrap(parts.join("  \u{00B7}  "), text(11.0), sub_ink);
        if r.right() - g.size().x >= left {
            ui.painter().galley(Pos2::new(r.right() - g.size().x, y - g.size().y / 2.0), g, sub_ink);
            break;
        }
        parts.pop();
    }
    let bar = Rect::from_min_size(Pos2::new(r.left(), r.top() + 20.0), Vec2::new(r.width(), 5.0));
    ui.painter().rect_filled(bar, CornerRadius::same(3), track);
    let share = spring(ui.ctx(), Id::new("claude-share"), u.block_share(), motion::DEFAULT).clamp(0.0, 1.0);
    if share > 0.0 {
        ui.painter().rect_filled(Rect::from_min_size(bar.min, Vec2::new((bar.width() * share).max(5.0), 5.0)), CornerRadius::same(3), mix(accent, p.primary, 0.2));
    }
    let resp = ui.interact(r, Id::new("claude-row"), Sense::hover());
    resp.on_hover_text("Tokens Claude Code used (input, output and cache writes), read from its local logs. The bar compares this 5-hour session with your busiest one this week; Anthropic's plan limits are not public.");
}


/// The things the collapsed island can be busy with, in priority order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    Download { chromium: bool },
    Claude,
    Timer,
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
