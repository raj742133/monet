//! The notification shade's parts, in Material 3 Expressive style (Android 16):
//! header, expressive sliders, quick-settings tiles with shape morphing, the
//! media player with its wavy progress line, and the power sheet.

use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Sense, Shape, Stroke, TextureHandle, Vec2};

use crate::{
    media::{Cmd, NowPlaying},
    motion::{self, spring},
    shell::{self, Power},
    system::{Cmd as S, State, System},
    theme::Palette,
};

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}
pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}
pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

fn radius(r: f32) -> CornerRadius {
    CornerRadius::same(r.clamp(0.0, 255.0) as u8)
}

/// Linear blend of two colours.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// A round icon button (standard M3 icon button, tonal).
pub fn icon_button(ui: &mut egui::Ui, center: Pos2, size: f32, glyph: &str, fill: Color32, ink: Color32, id: Id) -> egui::Response {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let resp = ui.interact(rect, id, Sense::click());
    let press = spring(ui.ctx(), id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    let hover = spring(ui.ctx(), id.with("hover"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    // Pressed buttons squish from a circle toward a squircle (shape morph).
    let r = size / 2.0 - press * size * 0.2;
    let shown = Rect::from_center_size(center, Vec2::splat(size * (1.0 - 0.06 * press)));
    ui.painter().rect_filled(shown, radius(r), mix(fill, ink, 0.08 * hover));
    ui.painter().text(center, Align2::CENTER_CENTER, glyph, icon(size * 0.38), ink);
    resp
}

/// Clock, date, battery chip, settings and power buttons. Returns (settings, power) clicks.
pub fn header(ui: &mut egui::Ui, p: &Palette, st: &State, clock: &str, date: &str) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.text(rect.left_top() + Vec2::new(2.0, -8.0), Align2::LEFT_TOP, clock, bold(58.0), p.on_surface);
    painter.text(rect.left_top() + Vec2::new(4.0, 60.0), Align2::LEFT_TOP, date, medium(14.0), p.on_variant);
    let settings = icon_button(ui, Pos2::new(rect.right() - 74.0, rect.top() + 26.0), 48.0, "\u{E713}", p.container_highest, p.on_surface, Id::new("hdr-settings")).clicked();
    let power = icon_button(ui, Pos2::new(rect.right() - 24.0, rect.top() + 26.0), 48.0, "\u{E7E8}", p.primary_container, p.on_primary_container, Id::new("hdr-power")).clicked();
    if let Some(b) = st.battery {
        let label = format!("{b}%");
        let w = 74.0;
        let chip = Rect::from_min_size(Pos2::new(rect.right() - w, rect.top() + 58.0), Vec2::new(w, 26.0));
        let low = b <= 20 && !st.charging;
        painter.rect_filled(chip, radius(13.0), if low { p.error_container } else { p.container_high });
        let ink = if low { p.on_error_container } else { p.on_surface };
        let glyph = if st.charging { "\u{EBB5}" } else { "\u{EBAA}" };
        painter.text(chip.left_center() + Vec2::new(18.0, 0.0), Align2::CENTER_CENTER, glyph, icon(14.0), ink);
        painter.text(chip.left_center() + Vec2::new(32.0, 0.0), Align2::LEFT_CENTER, label, medium(12.5), ink);
    }
    (settings, power)
}

/// The M3 Expressive slider: a tall track split by a thin handle, the icon
/// inside the filled part. Returns the new value while dragged or clicked.
pub fn slider(ui: &mut egui::Ui, p: &Palette, id: Id, value: f32, glyph: &str, label: &str) -> (Option<f32>, bool) {
    let h = 56.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let shown = spring(&ctx, id.with("v"), value, motion::DEFAULT).clamp(0.0, 1.0);
    let gap = 6.0;
    let handle_w = 4.0;
    let min_fill = 48.0;
    let x = rect.left() + min_fill + (rect.width() - min_fill - gap - handle_w / 2.0) * shown;
    let big = 20.0;
    let small = 4.0;
    let active = Rect::from_min_max(rect.min, Pos2::new(x - gap - handle_w / 2.0, rect.bottom()));
    let inactive = Rect::from_min_max(Pos2::new(x + gap + handle_w / 2.0, rect.top() + 4.0), Pos2::new(rect.right(), rect.bottom() - 4.0));
    let painter = ui.painter();
    if inactive.width() > 1.0 {
        painter.rect_filled(inactive, CornerRadius { nw: small as u8, sw: small as u8, ne: big as u8, se: big as u8 }, p.secondary_container);
    }
    painter.rect_filled(active, CornerRadius { nw: big as u8, sw: big as u8, ne: small as u8, se: small as u8 }, p.primary);
    let grab = resp.dragged() || resp.is_pointer_button_down_on();
    let hw = spring(&ctx, id.with("grab"), if grab { 2.0 } else { 4.0 }, motion::FAST);
    painter.rect_filled(Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(hw, h + 4.0)), radius(2.0), p.primary);
    painter.text(rect.left_center() + Vec2::new(24.0, 0.0), Align2::CENTER_CENTER, glyph, icon(20.0), p.on_primary);
    if inactive.width() > 60.0 {
        painter.text(inactive.right_center() - Vec2::new(16.0, 0.0), Align2::RIGHT_CENTER, label, medium(13.0), p.on_secondary_container);
    } else if active.width() > 120.0 {
        painter.text(active.right_center() - Vec2::new(14.0, 0.0), Align2::RIGHT_CENTER, label, medium(13.0), p.on_primary);
    }
    let icon_hit = Rect::from_min_size(rect.min, Vec2::new(48.0, h));
    let icon_clicked = resp.clicked() && resp.interact_pointer_pos().is_some_and(|pos| icon_hit.contains(pos));
    let mut out = None;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || (resp.clicked() && !icon_clicked))
    {
        let v = ((pos.x - rect.left() - min_fill) / (rect.width() - min_fill - gap)).clamp(0.0, 1.0);
        motion::snap(&ctx, id.with("v"), v);
        out = Some(v);
    }
    (out, icon_clicked)
}

struct Tile<'a> {
    id: &'a str,
    glyph: &'a str,
    label: &'a str,
    sub: Option<String>,
    on: Option<bool>,
    wide: bool,
}

/// One tile; returns its click. Off tiles are pills, on tiles morph to a
/// rounder square and take the primary colour, pressing squishes them.
fn tile(ui: &mut egui::Ui, p: &Palette, rect: Rect, t: &Tile) -> egui::Response {
    let id = Id::new(("tile", t.id));
    let resp = ui.interact(rect, id, Sense::click());
    let ctx = ui.ctx().clone();
    let on = t.on == Some(true);
    let onf = spring(&ctx, id.with("on"), if on { 1.0 } else { 0.0 }, motion::EFFECTS);
    let press = spring(&ctx, id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    let shape = spring(&ctx, id.with("shape"), if on { 1.0 } else { 0.0 }, motion::FAST);
    let hover = spring(&ctx, id.with("hover"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    let full = rect.height() / 2.0;
    let r = full + (22.0 - full) * shape - press * 10.0;
    let shown = rect.shrink(press * 2.5);
    let fill = mix(p.container_highest, p.primary, onf);
    let ink = mix(p.on_surface, p.on_primary, onf);
    let fill = mix(fill, ink, 0.07 * hover);
    let fill = if t.on.is_none() { fill.gamma_multiply(0.55) } else { fill };
    ui.painter().rect_filled(shown, radius(r), fill);
    if t.wide {
        let c = Pos2::new(shown.left() + 32.0, shown.center().y);
        ui.painter().circle_filled(c, 20.0, mix(p.container_high, mix(p.on_primary, p.primary, 0.75), onf));
        ui.painter().text(c, Align2::CENTER_CENTER, t.glyph, icon(18.0), mix(p.on_surface, p.on_primary, onf));
        let x = shown.left() + 62.0;
        if let Some(sub) = &t.sub {
            ui.painter().text(Pos2::new(x, shown.center().y - 9.0), Align2::LEFT_CENTER, t.label, medium(14.0), ink);
            ui.painter().text(Pos2::new(x, shown.center().y + 10.0), Align2::LEFT_CENTER, sub, text(12.0), ink.gamma_multiply(0.75));
        } else {
            ui.painter().text(Pos2::new(x, shown.center().y), Align2::LEFT_CENTER, t.label, medium(14.0), ink);
        }
    } else {
        ui.painter().text(shown.center(), Align2::CENTER_CENTER, t.glyph, icon(20.0), ink);
    }
    if !t.wide {
        return resp.on_hover_text(match &t.sub {
            Some(s) => format!("{}  ·  {s}", t.label),
            None => t.label.to_owned(),
        });
    }
    resp
}

/// Brightness and volume sliders, then the tile grid (Android 16 layout:
/// two wide tiles, then icon-only tiles four to a row).
pub fn quick_settings(ui: &mut egui::Ui, p: &Palette, sys: &System) {
    let st = sys.state.lock().map(|s| *s).unwrap_or_default();
    let gap = 10.0;
    if let Some(b) = st.brightness {
        let (v, _) = slider(ui, p, Id::new("sl-bright"), b, "\u{E706}", &format!("{}%", (b * 100.0).round() as i32));
        if let Some(v) = v {
            sys.send(S::Brightness(v));
        }
        ui.add_space(gap);
    }
    let level = if st.muted { 0.0 } else { st.volume };
    let vol_glyph = if st.muted || level == 0.0 { "\u{E74F}" } else if level < 0.34 { "\u{E992}" } else if level < 0.67 { "\u{E994}" } else { "\u{E995}" };
    let vol_label = if st.muted { "Muted".to_owned() } else { format!("{}%", (st.volume * 100.0).round() as i32) };
    let (v, mute) = slider(ui, p, Id::new("sl-vol"), level, vol_glyph, &vol_label);
    if let Some(v) = v {
        sys.send(S::Volume(v));
    }
    if mute {
        sys.send(S::ToggleMute);
    }
    ui.add_space(gap + 4.0);

    let on_off = |b: Option<bool>| match b {
        Some(true) => Some("On".to_owned()),
        Some(false) => Some("Off".to_owned()),
        None => Some("Unavailable".to_owned()),
    };
    let modes = ["Best efficiency", "Balanced", "Best performance"];
    let tiles: Vec<(Tile, Option<S>, Option<&str>)> = vec![
        (Tile { id: "wifi", glyph: "\u{E701}", label: "Internet", sub: on_off(st.wifi), on: st.wifi, wide: true }, Some(S::ToggleWifi), None),
        (Tile { id: "bt", glyph: "\u{E702}", label: "Bluetooth", sub: on_off(st.bluetooth), on: st.bluetooth, wide: true }, Some(S::ToggleBluetooth), None),
        (Tile { id: "plane", glyph: "\u{E709}", label: "Airplane mode", sub: None, on: Some(st.airplane), wide: false }, Some(S::ToggleAirplane), None),
        (Tile { id: "dnd", glyph: "\u{E7ED}", label: "Do not disturb", sub: None, on: Some(st.dnd), wide: false }, Some(S::ToggleDnd), None),
        (Tile { id: "dark", glyph: "\u{E793}", label: "Dark theme", sub: None, on: Some(st.dark), wide: false }, Some(S::ToggleDark), None),
        (Tile { id: "eye", glyph: "\u{F08C}", label: "Eye comfort", sub: None, on: Some(st.eye_comfort), wide: false }, Some(S::ToggleEyeComfort), None),
        (
            Tile { id: "mic", glyph: if st.mic_muted == Some(true) { "\u{EC54}" } else { "\u{E720}" }, label: "Microphone", sub: Some(if st.mic_muted == Some(true) { "Muted".into() } else { "On".into() }), on: st.mic_muted.map(|m| !m), wide: false },
            Some(S::ToggleMic),
            None,
        ),
        (
            Tile { id: "power", glyph: "\u{EC4A}", label: "Power mode", sub: st.power_mode.map(|m| modes[m as usize % 3].to_owned()), on: st.power_mode.map(|m| m != 1), wide: false },
            Some(S::CyclePowerMode),
            None,
        ),
        (Tile { id: "shot", glyph: "\u{E722}", label: "Screenshot", sub: None, on: Some(false), wide: false }, None, Some("ms-screenclip:")),
        (Tile { id: "hotspot", glyph: "\u{E704}", label: "Mobile hotspot", sub: None, on: Some(false), wide: false }, None, Some("ms-settings:network-mobilehotspot")),
    ];
    let width = ui.available_width();
    let cols = 4.0;
    let cell = (width - gap * (cols - 1.0)) / cols;
    let h = 64.0;
    let origin = ui.cursor().min;
    let (mut col, mut row) = (0.0f32, 0.0f32);
    let mut rows = 0.0;
    for (t, cmd, open) in &tiles {
        let span = if t.wide { 2.0 } else { 1.0 };
        if col + span > cols {
            col = 0.0;
            row += 1.0;
        }
        let rect = Rect::from_min_size(origin + Vec2::new(col * (cell + gap), row * (h + gap)), Vec2::new(cell * span + gap * (span - 1.0), h));
        let resp = tile(ui, p, rect, t);
        if resp.clicked() && t.on.is_some() {
            if let Some(cmd) = cmd {
                sys.send(*cmd);
            }
            if let Some(target) = open {
                shell::open(target);
            }
        }
        col += span;
        rows = row + 1.0;
    }
    ui.allocate_exact_size(Vec2::new(width, rows * (h + gap) - gap), Sense::hover());
}

fn time(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Android 16's media player: art, titles, a wavy progress line while
/// playing (flat when paused), times, and a morphing play button. The card
/// takes its colours from the album art (`tint`).
pub fn media_player(ui: &mut egui::Ui, tint: &Palette, now: &NowPlaying, cover: Option<&TextureHandle>, send: &mut Vec<Cmd>) {
    let ctx = ui.ctx().clone();
    let p = tint;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 156.0), Sense::hover());
    ui.painter().rect_filled(rect, radius(28.0), p.primary_container);
    let art = Rect::from_min_size(rect.min + Vec2::new(16.0, 16.0), Vec2::splat(64.0));
    match cover {
        Some(t) => {
            egui::Image::new(t).corner_radius(16).paint_at(ui, art);
        }
        None => {
            ui.painter().rect_filled(art, radius(16.0), p.primary);
            ui.painter().text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", icon(26.0), p.on_primary);
        }
    }
    let tx = art.right() + 14.0;
    let clip = |s: &str, n: usize| if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) };
    ui.painter().text(Pos2::new(tx, art.top() + 8.0), Align2::LEFT_TOP, clip(&now.title, 26), medium(16.0), p.on_primary_container);
    ui.painter().text(Pos2::new(tx, art.top() + 32.0), Align2::LEFT_TOP, clip(&now.artist, 32), text(13.0), p.on_primary_container.gamma_multiply(0.75));

    // Play button: a circle while paused, a rounded square while playing.
    let pc = Pos2::new(rect.right() - 44.0, art.center().y);
    let pid = Id::new("mp-play");
    let pr = Rect::from_center_size(pc, Vec2::splat(56.0));
    let presp = ui.interact(pr, pid, Sense::click());
    let morph = spring(&ctx, pid.with("m"), if now.playing { 1.0 } else { 0.0 }, motion::FAST);
    let press = spring(&ctx, pid.with("p"), if presp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    ui.painter().rect_filled(pr.shrink(press * 3.0), radius(28.0 - morph * 12.0 - press * 4.0), p.primary);
    ui.painter().text(pc, Align2::CENTER_CENTER, if now.playing { "\u{E769}" } else { "\u{E768}" }, icon(20.0), p.on_primary);
    if presp.clicked() {
        send.push(Cmd::PlayPause);
    }

    // Progress: a squiggle that flattens when paused.
    let y = rect.bottom() - 50.0;
    let line = Rect::from_min_max(Pos2::new(rect.left() + 64.0, y - 10.0), Pos2::new(rect.right() - 64.0, y + 10.0));
    let frac = if now.duration > 0.0 { now.position_now() / now.duration } else { 0.0 };
    let amp = spring(&ctx, Id::new("mp-amp"), if now.playing { 3.5 } else { 0.0 }, motion::DEFAULT);
    let phase = ctx.input(|i| i.time) as f32 * 6.0;
    let split = line.left() + line.width() * frac.clamp(0.0, 1.0);
    let mut pts = Vec::new();
    let mut x = line.left();
    while x <= split {
        pts.push(Pos2::new(x, y + amp * ((x - line.left()) * 0.32 - phase).sin()));
        x += 2.0;
    }
    if pts.len() > 1 {
        ui.painter().add(Shape::line(pts, Stroke::new(4.0, p.primary)));
    }
    if split + 6.0 < line.right() {
        ui.painter().line_segment([Pos2::new(split + 6.0, y), Pos2::new(line.right(), y)], Stroke::new(4.0, p.on_primary_container.gamma_multiply(0.25)));
    }
    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(split, y), Vec2::new(4.0, 18.0)), radius(2.0), p.primary);
    ui.painter().text(Pos2::new(rect.left() + 20.0, y), Align2::LEFT_CENTER, time(now.position_now()), text(11.5), p.on_primary_container);
    ui.painter().text(Pos2::new(rect.right() - 20.0, y), Align2::RIGHT_CENTER, time(now.duration), text(11.5), p.on_primary_container);
    let seek = ui.interact(line, Id::new("mp-seek"), Sense::click());
    if seek.clicked()
        && let Some(pos) = seek.interact_pointer_pos()
        && now.duration > 0.0
    {
        send.push(Cmd::Seek((pos.x - line.left()) / line.width()));
    }
    if now.playing {
        ctx.request_repaint();
    }

    // Previous / next under the line.
    let by = rect.bottom() - 20.0;
    for (k, (glyph, cmd)) in [("\u{E892}", Cmd::Prev), ("\u{E893}", Cmd::Next)].into_iter().enumerate() {
        let c = Pos2::new(rect.center().x + if k == 0 { -40.0 } else { 40.0 }, by);
        let r = icon_button(ui, c, 34.0, glyph, p.primary_container, p.on_primary_container, Id::new(("mp-skip", k)));
        if r.clicked() {
            send.push(cmd);
        }
    }
}

/// The power sheet: big tonal buttons; the ones that end the session ask
/// for a second tap. Returns the action to run and whether to close the sheet.
pub fn power_sheet(ui: &mut egui::Ui, p: &Palette, armed: &mut Option<Power>) -> (Option<Power>, bool) {
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::hover());
    ui.painter().text(head.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, "Power", bold(24.0), p.on_surface);
    let close = icon_button(ui, Pos2::new(head.right() - 22.0, head.center().y), 40.0, "\u{E711}", p.container_highest, p.on_surface, Id::new("pw-close")).clicked();
    ui.add_space(10.0);
    let items = [
        (Power::Shutdown, "\u{E7E8}", "Power off", true),
        (Power::Restart, "\u{E777}", "Restart", true),
        (Power::Sleep, "\u{E708}", "Sleep", false),
        (Power::Lock, "\u{E72E}", "Lock", false),
        (Power::SignOut, "\u{F3B1}", "Sign out", true),
    ];
    let gap = 10.0;
    let cell = (width - gap) / 2.0;
    let h = 92.0;
    let origin = ui.cursor().min;
    let mut run = None;
    for (i, (action, glyph, label, confirm)) in items.iter().enumerate() {
        let (row, col) = (i / 2, i % 2);
        let wide = i == items.len() - 1 && items.len() % 2 == 1;
        let rect = Rect::from_min_size(origin + Vec2::new(col as f32 * (cell + gap), row as f32 * (h + gap)), Vec2::new(if wide { width } else { cell }, h));
        let id = Id::new(("pw", i));
        let resp = ui.interact(rect, id, Sense::click());
        let is_armed = *armed == Some(*action);
        let primary = i == 0;
        let a = spring(ui.ctx(), id.with("a"), if is_armed { 1.0 } else { 0.0 }, motion::EFFECTS);
        let press = spring(ui.ctx(), id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
        let base = if primary { p.primary_container } else { p.container_high };
        let base_ink = if primary { p.on_primary_container } else { p.on_surface };
        let fill = mix(base, p.error, a);
        let ink = mix(base_ink, Color32::WHITE, a);
        let fill = if resp.hovered() { mix(fill, ink, 0.06) } else { fill };
        ui.painter().rect_filled(rect.shrink(press * 3.0), radius(28.0 - press * 10.0), fill);
        ui.painter().text(rect.left_top() + Vec2::new(22.0, 30.0), Align2::LEFT_CENTER, *glyph, icon(22.0), ink);
        let title = if is_armed { "Tap again" } else { label };
        ui.painter().text(rect.left_bottom() + Vec2::new(22.0, -26.0), Align2::LEFT_CENTER, title, medium(15.0), ink);
        if is_armed {
            ui.painter().text(rect.left_bottom() + Vec2::new(22.0, -10.0), Align2::LEFT_CENTER, *label, text(11.0), ink.gamma_multiply(0.8));
        }
        if resp.clicked() {
            if !confirm || is_armed {
                run = Some(*action);
            } else {
                *armed = Some(*action);
            }
        }
    }
    let rows = items.len().div_ceil(2) as f32;
    ui.allocate_exact_size(Vec2::new(width, rows * (h + gap)), Sense::hover());
    (run, close)
}
