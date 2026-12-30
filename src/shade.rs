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

/// Clock and date on the left; battery, then settings and power as a
/// connected pair on the right. Returns (settings, power) clicks.
pub fn header(ui: &mut egui::Ui, p: &Palette, st: &State, clock: &str, date: &str) -> (bool, bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
    let painter = ui.painter().clone();
    let cy = rect.center().y;
    painter.text(Pos2::new(rect.left() + 4.0, cy - 9.0), Align2::LEFT_CENTER, clock, bold(36.0), p.on_surface);
    painter.text(Pos2::new(rect.left() + 6.0, cy + 19.0), Align2::LEFT_CENTER, date, medium(12.5), p.on_variant);
    let button = |x: f32, left: bool, glyph: &str, fill: Color32, ink: Color32, id: &str| {
        let r = Rect::from_min_size(Pos2::new(x, cy - 20.0), Vec2::new(42.0, 40.0));
        let resp = ui.interact(r, Id::new(id), Sense::click());
        let hover = spring(ui.ctx(), Id::new((id, "hover")), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
        let press = spring(ui.ctx(), Id::new((id, "press")), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
        // Outer corners are round, the two facing each other are tight;
        // a pressed button rounds off those too and stands on its own.
        let (outer, inner) = (20, (6.0 + 10.0 * press.clamp(0.0, 1.0)) as u8);
        let corners = if left { CornerRadius { nw: outer, sw: outer, ne: inner, se: inner } } else { CornerRadius { nw: inner, sw: inner, ne: outer, se: outer } };
        ui.painter().rect_filled(r, corners, mix(fill, ink, 0.08 * hover));
        ui.painter().text(r.center(), Align2::CENTER_CENTER, glyph, icon(15.0), ink);
        resp.clicked()
    };
    let settings = button(rect.right() - 87.0, true, "\u{E713}", p.container_high, p.on_surface, "hdr-settings");
    let power = button(rect.right() - 42.0, false, "\u{E7E8}", p.primary_container, p.on_primary_container, "hdr-power");
    if let Some(b) = st.battery {
        let low = b <= 20 && !st.charging;
        let ink = if low { p.error } else { p.on_surface };
        let glyph = if st.charging { "\u{EBB5}" } else { "\u{EBAA}" };
        let g = painter.layout_no_wrap(format!("{b}%"), medium(12.5), ink);
        let right = rect.right() - 87.0 - 14.0;
        let x = right - g.size().x;
        painter.text(Pos2::new(x - 13.0, cy), Align2::CENTER_CENTER, glyph, icon(16.0), ink);
        painter.galley(Pos2::new(x, cy - g.size().y / 2.0), g, ink);
    }
    (settings, power)
}

pub const HEADER_H: f32 = 56.0;
const SLIDER_H: f32 = 40.0;
/// Room a button beside a slider takes (the volume row's mixer button).
const SLIDER_MORE: f32 = 44.0;

/// The M3 Expressive slider: icon, a track split by a thin handle, then the
/// value. Returns the new value while dragged or clicked, and whether the icon
/// was clicked.
pub fn slider(ui: &mut egui::Ui, p: &Palette, id: Id, value: f32, glyph: &str, label: &str) -> (Option<f32>, bool) {
    let h = SLIDER_H;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::click_and_drag());
    let ctx = ui.ctx().clone();
    let shown = spring(&ctx, id.with("v"), value, motion::DEFAULT).clamp(0.0, 1.0);
    let gap = 5.0;
    let track = Rect::from_min_max(Pos2::new(rect.left() + 42.0, rect.center().y - 11.0), Pos2::new(rect.right() - 46.0, rect.center().y + 11.0));
    let (from, to) = (track.left() + 8.0, track.right() - 2.0);
    let x = from + (to - from) * shown;
    let painter = ui.painter();
    let (big, small) = (11u8, 3u8);
    let active = Rect::from_min_max(track.min, Pos2::new(x - gap, track.bottom()));
    let inactive = Rect::from_min_max(Pos2::new(x + gap, track.top()), track.max);
    if active.width() > 1.0 {
        painter.rect_filled(active, CornerRadius { nw: big, sw: big, ne: small, se: small }, p.primary);
    }
    if inactive.width() > 1.0 {
        painter.rect_filled(inactive, CornerRadius { nw: small, sw: small, ne: big, se: big }, p.secondary_container);
    }
    if inactive.width() > 16.0 {
        painter.circle_filled(inactive.right_center() - Vec2::new(8.0, 0.0), 2.0, p.on_secondary_container);
    }
    let grab = resp.dragged() || resp.is_pointer_button_down_on();
    let hw = spring(&ctx, id.with("grab"), if grab { 2.0 } else { 4.0 }, motion::FAST);
    painter.rect_filled(Rect::from_center_size(Pos2::new(x, rect.center().y), Vec2::new(hw, 36.0)), radius(2.0), p.primary);

    let icon_hit = Rect::from_min_size(rect.min, Vec2::new(36.0, h));
    let over_icon = resp.hover_pos().is_some_and(|pos| icon_hit.contains(pos));
    if over_icon {
        painter.circle_filled(icon_hit.center(), 17.0, p.on_surface.gamma_multiply(0.09));
    }
    painter.text(icon_hit.center(), Align2::CENTER_CENTER, glyph, icon(17.0), p.on_surface);
    // While dragging, the label shows where the handle is, not the old value.
    let live = format!("{}%", (shown * 100.0).round() as i32);
    let label = if grab { live.as_str() } else { label };
    painter.text(rect.right_center() - Vec2::new(2.0, 0.0), Align2::RIGHT_CENTER, label, medium(12.5), p.on_variant);

    let icon_clicked = resp.clicked() && resp.interact_pointer_pos().is_some_and(|pos| icon_hit.contains(pos));
    let mut out = None;
    if let Some(pos) = resp.interact_pointer_pos()
        && (resp.dragged() || (resp.clicked() && !icon_clicked))
    {
        let v = ((pos.x - from) / (to - from)).clamp(0.0, 1.0);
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

/// One tile; returns its click. A wide tile is a card with its state in the
/// icon; a small one is a shape with its name underneath. On tiles morph to a
/// rounder square, pressing squishes them.
fn tile(ui: &mut egui::Ui, p: &Palette, rect: Rect, t: &Tile) -> egui::Response {
    let id = Id::new(("tile", t.id));
    let resp = ui.interact(rect, id, Sense::click());
    let ctx = ui.ctx().clone();
    let on = t.on == Some(true);
    let onf = spring(&ctx, id.with("on"), if on { 1.0 } else { 0.0 }, motion::EFFECTS);
    let press = spring(&ctx, id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    let shape = spring(&ctx, id.with("shape"), if on { 1.0 } else { 0.0 }, motion::FAST);
    let hover = spring(&ctx, id.with("hover"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    let dim = |c: Color32| if t.on.is_none() { c.gamma_multiply(0.55) } else { c };
    let body = if t.wide { rect } else { Rect::from_min_size(rect.min, Vec2::new(rect.width(), SHAPE_H)) };
    let full = body.height() / 2.0;
    let r = full + (if t.wide { 20.0 } else { 15.0 } - full) * shape - press * 8.0;
    let shown = body.shrink(press * 2.5);
    if t.wide {
        let fill = mix(p.container_high, p.primary_container, onf);
        let ink = mix(p.on_surface, p.on_primary_container, onf);
        ui.painter().rect_filled(shown, radius(r), dim(mix(fill, ink, 0.07 * hover)));
        let c = Pos2::new(shown.left() + 29.0, shown.center().y);
        ui.painter().circle_filled(c, 19.0, dim(mix(p.container_highest, p.primary, onf)));
        ui.painter().text(c, Align2::CENTER_CENTER, t.glyph, icon(16.0), mix(p.on_surface, p.on_primary, onf));
        let x = shown.left() + 57.0;
        if let Some(sub) = &t.sub {
            let w = shown.right() - x - 28.0;
            crate::sheets::line(ui.painter(), Pos2::new(x, shown.center().y - 9.0), t.label, medium(13.5), ink, w);
            crate::sheets::line(ui.painter(), Pos2::new(x, shown.center().y + 10.0), sub, text(12.0), ink.gamma_multiply(0.8), w);
            ui.painter().text(Pos2::new(shown.right() - 16.0 + 2.0 * hover, shown.center().y), Align2::CENTER_CENTER, "\u{E76C}", icon(10.0), ink.gamma_multiply(0.7));
        } else {
            ui.painter().text(Pos2::new(x, shown.center().y), Align2::LEFT_CENTER, t.label, medium(13.5), ink);
        }
        return resp;
    }
    let fill = mix(p.container_high, p.primary, onf);
    let ink = mix(p.on_surface, p.on_primary, onf);
    ui.painter().rect_filled(shown, radius(r), dim(mix(fill, ink, 0.08 * hover)));
    ui.painter().text(shown.center(), Align2::CENTER_CENTER, t.glyph, icon(17.0), dim(ink));
    // The name sits under the icon: nobody should have to guess a glyph.
    let short = match t.id {
        "plane" => "Airplane",
        "dnd" => "Silent",
        "dark" => "Dark",
        "eye" => "Eye comfort",
        "mic" => if on { "Mic on" } else { "Mic off" },
        "power" => match t.sub.as_deref().unwrap_or("Power") {
            "Best efficiency" => "Efficiency",
            "Best performance" => "Performance",
            s => s,
        },
        "shot" => "Screenshot",
        "record" => if on { "Stop" } else { "Record" },
        "hotspot" => "Hotspot",
        "awake" => "Keep awake",
        "pick" => "Pick colour",
        "ocr" => "Copy text",
        "snip" => "Clipboard",
        _ => t.label,
    };
    let name = dim(mix(p.on_variant, p.on_surface, onf.max(hover)));
    let at = Pos2::new(rect.center().x, rect.top() + SHAPE_H + 11.0);
    let g = ui.painter().layout_no_wrap(short.to_owned(), medium(10.5), name);
    if g.size().x <= rect.width() {
        ui.painter().galley(at - g.size() / 2.0, g, name);
    } else {
        crate::sheets::line(ui.painter(), Pos2::new(rect.left(), at.y), short, medium(10.5), name, rect.width());
    }
    resp.on_hover_text(match &t.sub {
        Some(s) => format!("{}  ·  {s}", t.label),
        None => t.label.to_owned(),
    })
}

/// Heights of a wide tile, of a small tile's shape, and of a small tile with its name.
const WIDE_H: f32 = 58.0;
const SHAPE_H: f32 = 44.0;
const SMALL_H: f32 = 62.0;

/// The volume slider; with `more`, a button beside it opens the sound panel.
pub fn volume(ui: &mut egui::Ui, p: &Palette, sys: &System, st: &State, more: bool) -> bool {
    let level = if st.muted { 0.0 } else { st.volume };
    let glyph = if st.muted || level == 0.0 { "\u{E74F}" } else if level < 0.34 { "\u{E992}" } else if level < 0.67 { "\u{E994}" } else { "\u{E995}" };
    let label = if st.muted { "Muted".to_owned() } else { format!("{}%", (st.volume * 100.0).round() as i32) };
    let mut open = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let w = ui.available_width() - if more { SLIDER_MORE } else { 0.0 };
        let (v, mute) = ui.allocate_ui(Vec2::new(w, SLIDER_H), |ui| slider(ui, p, Id::new(("sl-vol", more)), level, glyph, &label)).inner;
        if let Some(v) = v {
            sys.send(S::Volume(v));
        }
        if mute {
            sys.send(S::ToggleMute);
        }
        if more {
            let (r, _) = ui.allocate_exact_size(Vec2::new(SLIDER_MORE, SLIDER_H), Sense::hover());
            open = icon_button(ui, Pos2::new(r.right() - 18.0, r.center().y), 36.0, "\u{E9E9}", p.container_highest, p.on_surface, Id::new("sound-open")).on_hover_text("Sound mixer").clicked();
        }
    });
    open
}

/// Brightness and volume sliders, then the tile grid (Android 16 layout:
/// two wide tiles, then small tiles four to a row). Collapsed, only the first
/// row of small tiles shows; the handle under them opens the rest.
/// Returns a Monet action ("monet:awake", "monet:pick", "monet:text",
/// "monet:mixer") when one of those tiles is clicked.
pub fn quick_settings(ui: &mut egui::Ui, p: &Palette, sys: &System, net: &crate::net::Net, awake: bool, expanded: &mut bool) -> Option<&'static str> {
    let mut action = None;
    let st = sys.state.lock().map(|s| *s).unwrap_or_default();
    let gap = 10.0;
    egui::Frame::new().fill(p.container).corner_radius(radius(26.0)).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if let Some(b) = st.brightness {
            // As wide as the volume track below, which has the mixer button.
            let w = ui.available_width() - SLIDER_MORE;
            let (v, _) = ui.allocate_ui(Vec2::new(w, SLIDER_H), |ui| slider(ui, p, Id::new("sl-bright"), b, "\u{E706}", &format!("{}%", (b * 100.0).round() as i32))).inner;
            if let Some(v) = v {
                sys.send(S::Brightness(v));
            }
        }
        if volume(ui, p, sys, &st, true) {
            action = Some("monet:sound");
        }
    });
    ui.add_space(gap);

    let on_off = |b: Option<bool>| match b {
        Some(true) => Some("On".to_owned()),
        Some(false) => Some("Off".to_owned()),
        None => Some("Unavailable".to_owned()),
    };
    // The tiles say what you're connected to, as Android's do.
    let wifi_sub = net.wifi.lock().ok().and_then(|w| {
        if let Some(j) = &w.joining {
            return Some(format!("Joining {j}"));
        }
        if w.wired {
            return Some("Ethernet".to_owned());
        }
        (st.wifi == Some(true)).then(|| w.networks.iter().find(|n| n.connected).map(|n| n.ssid.clone()).or(w.online.clone()).unwrap_or_else(|| "Not connected".to_owned()))
    }).or_else(|| on_off(st.wifi));
    let bt_sub = net.devices.lock().ok().filter(|_| st.bluetooth == Some(true)).and_then(|d| {
        let on: Vec<_> = d.bluetooth.iter().filter(|b| b.connected).collect();
        match on.as_slice() {
            [] => None,
            [one] => Some(one.battery.map_or_else(|| one.name.clone(), |b| format!("{b}%  ·  {}", one.name))),
            many => Some(format!("{} devices", many.len())),
        }
    }).or_else(|| on_off(st.bluetooth));
    let modes = ["Best efficiency", "Balanced", "Best performance"];
    let recording = crate::record::phase().is_some();
    let tiles: Vec<(Tile, Option<S>, Option<&str>)> = vec![
        (Tile { id: "wifi", glyph: "\u{E701}", label: "Internet", sub: wifi_sub, on: st.wifi, wide: true }, Some(S::ToggleWifi), None),
        (Tile { id: "bt", glyph: "\u{E702}", label: "Bluetooth", sub: bt_sub, on: st.bluetooth, wide: true }, Some(S::ToggleBluetooth), None),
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
        (Tile { id: "record", glyph: "\u{E7C8}", label: "Screen record", sub: Some(if recording { "Recording".into() } else { "Records the screen and its sound".into() }), on: Some(recording), wide: false }, None, Some("monet:record")),
        (Tile { id: "hotspot", glyph: "\u{E704}", label: "Mobile hotspot", sub: None, on: Some(false), wide: false }, None, Some("ms-settings:network-mobilehotspot")),
        (Tile { id: "awake", glyph: "\u{E7F4}", label: "Keep awake", sub: Some(if awake { "Screen stays on".into() } else { "Off".into() }), on: Some(awake), wide: false }, None, Some("monet:awake")),
        (Tile { id: "pick", glyph: "\u{E790}", label: "Colour picker", sub: None, on: Some(false), wide: false }, None, Some("monet:pick")),
        (Tile { id: "ocr", glyph: "\u{E8E9}", label: "Copy text from screen", sub: None, on: Some(false), wide: false }, None, Some("monet:text")),
        (Tile { id: "snip", glyph: "\u{E8C8}", label: "Clipboard history", sub: None, on: Some(false), wide: false }, None, Some("monet:clipboard")),
    ];
    let width = ui.available_width();
    let cols = 4.0;
    let cell = (width - gap * (cols - 1.0)) / cols;
    let origin = ui.cursor().min;
    // Two rows collapsed (wide tiles and four small ones), all of them open.
    let total_rows = (tiles.iter().map(|t| if t.0.wide { 2 } else { 1 }).sum::<usize>() as f32 / cols).ceil();
    let t_open = spring(ui.ctx(), Id::new("qs-open"), if *expanded { 1.0 } else { 0.0 }, motion::DEFAULT).clamp(0.0, 1.0);
    // The wide tiles are the first row, the small ones fill those under it.
    let top = |row: f32| if row < 1.0 { 0.0 } else { WIDE_H + gap + (row - 1.0) * (SMALL_H + gap) };
    let shown_h = top(1.0) + SMALL_H + (total_rows - 2.0) * (SMALL_H + gap) * t_open;
    let area = Rect::from_min_size(origin, Vec2::new(width, shown_h));
    // Tiles rising into view are cut off at the grid's edge, not drawn over the card.
    let mut grid = ui.new_child(egui::UiBuilder::new().max_rect(area));
    grid.shrink_clip_rect(area.expand(1.0));
    let (mut col, mut row) = (0.0f32, 0.0f32);
    for (t, cmd, open) in &tiles {
        let span = if t.wide { 2.0 } else { 1.0 };
        if col + span > cols {
            col = 0.0;
            row += 1.0;
        }
        let rect = Rect::from_min_size(origin + Vec2::new(col * (cell + gap), top(row)), Vec2::new(cell * span + gap * (span - 1.0), if t.wide { WIDE_H } else { SMALL_H }));
        if rect.top() >= area.bottom() {
            col += span;
            continue;
        }
        let resp = tile(&mut grid, p, rect, t);
        if t.wide {
            // The round icon switches it on and off; the rest opens the list.
            let (sheet, action_id) = if t.id == "wifi" { (crate::sheets::Sheet::Wifi, "monet:wifi") } else { (crate::sheets::Sheet::Bluetooth, "monet:bluetooth") };
            let on_icon = resp.interact_pointer_pos().or(resp.hover_pos()).is_some_and(|pos| pos.x < rect.left() + 50.0);
            if resp.clicked() {
                if on_icon && t.on.is_some() {
                    if let Some(cmd) = cmd {
                        sys.send(*cmd);
                    }
                } else {
                    action = Some(action_id);
                }
            } else if on_icon {
                resp.on_hover_text(if t.on == Some(true) { "Turn off" } else { "Turn on" });
            } else if t.on == Some(true) {
                resp.on_hover_ui(|ui| crate::sheets::peek(ui, p, sheet, net));
            }
        } else if resp.clicked() && t.on.is_some() {
            if let Some(cmd) = cmd {
                sys.send(*cmd);
            }
            if let Some(target) = open {
                if target.starts_with("monet:") {
                    action = Some(*target);
                } else {
                    shell::open(target);
                }
            }
        }
        col += span;
    }
    ui.allocate_exact_size(Vec2::new(width, shown_h), Sense::hover());
    // The handle: a small pill that opens or folds the rest of the tiles.
    let (strip, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
    let pill = Rect::from_center_size(Pos2::new(strip.center().x, strip.center().y + 1.0), Vec2::new(96.0, 22.0));
    let resp = ui.interact(pill, Id::new("qs-handle"), Sense::click());
    let hover = spring(ui.ctx(), Id::new("qs-handle-hover"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    ui.painter().rect_filled(pill, radius(11.0), p.on_surface.gamma_multiply(0.08 * hover));
    let (word, glyph) = if *expanded { ("Less", "\u{E70E}") } else { ("More", "\u{E70D}") };
    ui.painter().text(pill.center() - Vec2::new(9.0, 0.0), Align2::CENTER_CENTER, word, medium(11.5), p.on_variant);
    ui.painter().text(pill.center() + Vec2::new(19.0, 1.0), Align2::CENTER_CENTER, glyph, icon(9.0), p.on_variant);
    if resp.clicked() {
        *expanded = !*expanded;
    }
    action
}

/// One slider per app. Returns (app, new volume) and (app, mute toggle).
pub fn mixer_list(ui: &mut egui::Ui, p: &Palette, apps: &[crate::mixer::App], icons: &[Option<TextureHandle>]) -> (Option<(usize, f32)>, Option<usize>) {
    let width = ui.available_width();
    let (mut set, mut mute) = (None, None);
    if apps.is_empty() {
        let (e, _) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::hover());
        ui.painter().text(e.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, "No apps are using sound", text(13.0), p.on_variant);
    }
    for (i, a) in apps.iter().enumerate() {
        let (row, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
        let ic = Rect::from_center_size(Pos2::new(row.left() + 14.0, row.center().y), Vec2::splat(20.0));
        match icons.get(i).and_then(|t| t.as_ref()) {
            Some(t) => {
                ui.painter().image(t.id(), ic, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                ui.painter().text(ic.center(), Align2::CENTER_CENTER, "\u{E7F3}", icon(16.0), p.on_variant);
            }
        }
        ui.painter().text(Pos2::new(row.left() + 32.0, row.center().y), Align2::LEFT_CENTER, &a.name, medium(13.5), p.on_surface);
        if a.active {
            ui.painter().text(Pos2::new(row.right() - 4.0, row.center().y), Align2::RIGHT_CENTER, "Playing", text(11.5), p.primary);
        }
        let level = if a.muted { 0.0 } else { a.volume };
        let glyph = if a.muted || level == 0.0 { "\u{E74F}" } else if level < 0.34 { "\u{E992}" } else if level < 0.67 { "\u{E994}" } else { "\u{E995}" };
        let label = if a.muted { "Muted".to_owned() } else { format!("{}%", (a.volume * 100.0).round() as i32) };
        let (v, m) = slider(ui, p, Id::new(("mx", &a.name)), level, glyph, &label);
        if let Some(v) = v {
            set = Some((i, v));
        }
        if m {
            mute = Some(i);
        }
        ui.add_space(8.0);
    }
    (set, mute)
}

fn time(s: f32) -> String {
    let s = s.max(0.0) as u32;
    format!("{}:{:02}", s / 60, s % 60)
}

/// Android 16's media player, compact: art, titles and transport on one row,
/// a wavy progress line under it (flat when paused). The card takes its
/// colours from the album art (`tint`).
pub fn media_player(ui: &mut egui::Ui, tint: &Palette, now: &NowPlaying, cover: Option<&TextureHandle>, send: &mut Vec<Cmd>) {
    let ctx = ui.ctx().clone();
    let p = tint;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 104.0), Sense::hover());
    ui.painter().rect_filled(rect, radius(24.0), p.primary_container);
    let art = Rect::from_min_size(rect.min + Vec2::new(12.0, 12.0), Vec2::splat(56.0));
    match cover {
        Some(t) => {
            egui::Image::new(t).corner_radius(14).paint_at(ui, art);
        }
        None => {
            ui.painter().rect_filled(art, radius(14.0), p.primary);
            ui.painter().text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", icon(22.0), p.on_primary);
        }
    }

    // Transport, right to left: next, play, previous.
    let cy = art.center().y;
    let pc = Pos2::new(rect.right() - 68.0, cy);
    let pid = Id::new("mp-play");
    let pr = Rect::from_center_size(pc, Vec2::splat(44.0));
    let presp = ui.interact(pr, pid, Sense::click());
    // A circle while paused, a rounded square while playing.
    let morph = spring(&ctx, pid.with("m"), if now.playing { 1.0 } else { 0.0 }, motion::FAST);
    let press = spring(&ctx, pid.with("p"), if presp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    ui.painter().rect_filled(pr.shrink(press * 2.5), radius(22.0 - morph * 9.0 - press * 3.0), p.primary);
    ui.painter().text(pc, Align2::CENTER_CENTER, if now.playing { "\u{E769}" } else { "\u{E768}" }, icon(16.0), p.on_primary);
    if presp.clicked() {
        send.push(Cmd::PlayPause);
    }
    for (k, (glyph, cmd)) in [("\u{E892}", Cmd::Prev), ("\u{E893}", Cmd::Next)].into_iter().enumerate() {
        let c = Pos2::new(pc.x + if k == 0 { -40.0 } else { 40.0 }, cy);
        if icon_button(ui, c, 32.0, glyph, p.primary_container, p.on_primary_container, Id::new(("mp-skip", k))).clicked() {
            send.push(cmd);
        }
    }

    let tx = art.right() + 12.0;
    let room = pc.x - 62.0 - tx;
    crate::sheets::line(ui.painter(), Pos2::new(tx, cy - 10.0), &now.title, medium(14.5), p.on_primary_container, room);
    crate::sheets::line(ui.painter(), Pos2::new(tx, cy + 11.0), &now.artist, text(12.0), p.on_primary_container.gamma_multiply(0.75), room);

    // Progress: a squiggle that flattens when paused, a time at each end.
    let y = rect.bottom() - 18.0;
    let line = Rect::from_min_max(Pos2::new(rect.left() + 52.0, y - 10.0), Pos2::new(rect.right() - 52.0, y + 10.0));
    let frac = if now.duration > 0.0 { now.position_now() / now.duration } else { 0.0 };
    let amp = spring(&ctx, Id::new("mp-amp"), if now.playing { 3.0 } else { 0.0 }, motion::DEFAULT);
    let phase = ctx.input(|i| i.time) as f32 * 6.0;
    let split = line.left() + line.width() * frac.clamp(0.0, 1.0);
    let mut pts = Vec::new();
    let mut x = line.left();
    while x <= split {
        pts.push(Pos2::new(x, y + amp * ((x - line.left()) * 0.32 - phase).sin()));
        x += 2.0;
    }
    if pts.len() > 1 {
        ui.painter().add(Shape::line(pts, Stroke::new(3.5, p.primary)));
    }
    if split + 6.0 < line.right() {
        ui.painter().line_segment([Pos2::new(split + 6.0, y), Pos2::new(line.right(), y)], Stroke::new(3.5, p.on_primary_container.gamma_multiply(0.25)));
    }
    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(split, y), Vec2::new(4.0, 14.0)), radius(2.0), p.primary);
    ui.painter().text(Pos2::new(rect.left() + 14.0, y), Align2::LEFT_CENTER, time(now.position_now()), text(11.0), p.on_primary_container);
    ui.painter().text(Pos2::new(rect.right() - 14.0, y), Align2::RIGHT_CENTER, time(now.duration), text(11.0), p.on_primary_container);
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
        // Armed: the M3 error container pair, readable in light and dark.
        let fill = mix(base, p.error_container, a);
        let ink = mix(base_ink, p.on_error_container, a);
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

/// A wallpaper-and-style swatch: the circle split into the seed's primary,
/// secondary and tertiary, as Android's "Wallpaper & style" shows them.
pub fn swatch(ui: &mut egui::Ui, c: Pos2, r: f32, cols: (Color32, Color32, Color32), selected: bool, id: Id) -> egui::Response {
    let rect = Rect::from_center_size(c, Vec2::splat(r * 2.0 + 8.0));
    let resp = ui.interact(rect, id, Sense::click());
    let ctx = ui.ctx().clone();
    let sel = spring(&ctx, id.with("sel"), if selected { 1.0 } else { 0.0 }, motion::DEFAULT);
    let hover = spring(&ctx, id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    let r = r * (1.0 - 0.12 * sel + 0.05 * hover);
    let painter = ui.painter();
    if sel > 0.01 {
        painter.circle_stroke(c, r + 5.0, Stroke::new(2.5 * sel, cols.0));
    }
    // Top half primary, bottom quarters secondary and tertiary.
    let arc = |a0: f32, a1: f32, col: Color32| {
        let n = 24;
        let mut pts = vec![c];
        for k in 0..=n {
            let a = a0 + (a1 - a0) * k as f32 / n as f32;
            pts.push(c + Vec2::angled(a) * r);
        }
        painter.add(Shape::convex_polygon(pts, col, Stroke::NONE));
    };
    use std::f32::consts::PI;
    arc(PI, 2.0 * PI, cols.0);
    arc(PI / 2.0, PI, cols.1);
    arc(0.0, PI / 2.0, cols.2);
    if selected {
        painter.circle_filled(c, r * 0.36, Color32::from_black_alpha(90));
        painter.text(c, Align2::CENTER_CENTER, "\u{E73E}", icon(r * 0.5), Color32::WHITE);
    }
    resp
}

/// Segmented chips; returns the newly picked value.
pub(crate) fn chips(ui: &mut egui::Ui, p: &Palette, options: &[(&str, &str)], current: &str, id: &str) -> Option<String> {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::hover());
    let gap = 4.0;
    let w = (width - gap * (options.len() - 1) as f32) / options.len() as f32;
    let mut out = None;
    for (i, (value, label)) in options.iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(row.left() + i as f32 * (w + gap), row.top()), Vec2::new(w, 40.0));
        let resp = ui.interact(rect, Id::new((id, i)), Sense::click());
        let on = *value == current;
        let t = spring(ui.ctx(), Id::new((id, i, "on")), if on { 1.0 } else { 0.0 }, motion::EFFECTS);
        // Outer corners round, inner corners tight (M3 connected button group).
        let (l, r) = (if i == 0 { 20u8 } else { (6.0 + 14.0 * t) as u8 }, if i == options.len() - 1 { 20u8 } else { (6.0 + 14.0 * t) as u8 });
        let fill = mix(if resp.hovered() { mix(p.container_highest, p.on_surface, 0.06) } else { p.container_highest }, p.primary, t);
        ui.painter().rect_filled(rect, CornerRadius { nw: l, sw: l, ne: r, se: r }, fill);
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, *label, medium(12.5), mix(p.on_surface, p.on_primary, t));
        if resp.clicked() && !on {
            out = Some((*value).to_owned());
        }
    }
    out
}

pub(crate) fn section(ui: &mut egui::Ui, p: &Palette, title: &str) {
    ui.add_space(14.0);
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(r.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, title, medium(13.0), p.primary);
    ui.add_space(6.0);
}

/// What the personalise sheet changed.
#[derive(Default)]
pub struct SettingsOut {
    pub look_changed: bool,
    pub autohide: Option<String>,
    pub back: bool,
    pub windows_settings: bool,
    pub all_settings: bool,
}

/// "Wallpaper & style" for Monet: colour, scheme style, light/dark, app icon
/// style and dock behaviour.
pub fn settings_sheet(ui: &mut egui::Ui, p: &Palette, look: &mut crate::ui::Look, autohide: &str, wall: Option<material_colors::color::Argb>) -> SettingsOut {
    settings_body(ui, p, look, autohide, wall, false)
}

/// The same controls; `embedded` drops the sheet's own title bar (used inside
/// the settings window, which has one).
pub fn settings_body(ui: &mut egui::Ui, p: &Palette, look: &mut crate::ui::Look, autohide: &str, wall: Option<material_colors::color::Argb>, embedded: bool) -> SettingsOut {
    use crate::theme;
    let mut out = SettingsOut::default();
    let width = ui.available_width();
    if !embedded {
        let (head, _) = ui.allocate_exact_size(Vec2::new(width, 44.0), Sense::hover());
        ui.painter().text(head.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, "Wallpaper & style", bold(22.0), p.on_surface);
        out.back = icon_button(ui, Pos2::new(head.right() - 22.0, head.center().y), 40.0, "\u{E711}", p.container_highest, p.on_surface, Id::new("st-close")).clicked();
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        // Leave a lane for the scroll bar.
        ui.set_max_width(ui.available_width() - 12.0);
        section(ui, p, "Colour");
        let dark = p.surface.r() < 128;
        let pick = |seed: material_colors::color::Argb| {
            let (l, d) = theme::palettes_styled(seed, &look.style);
            let q = if dark { d } else { l };
            (q.primary, q.secondary_container, q.tertiary)
        };
        let mut sources: Vec<(String, material_colors::color::Argb, &str)> = vec![("wallpaper".into(), wall.unwrap_or(theme::BASELINE), "Wallpaper")];
        for (name, rgb) in theme::PRESETS {
            sources.push((format!("#{rgb:06X}"), theme::argb(rgb), name));
        }
        let per_row = 4;
        let cell = width / per_row as f32;
        let rows = sources.len().div_ceil(per_row);
        let (grid, _) = ui.allocate_exact_size(Vec2::new(width, rows as f32 * 84.0), Sense::hover());
        for (i, (key, seed, name)) in sources.iter().enumerate() {
            let c = Pos2::new(grid.left() + cell * ((i % per_row) as f32 + 0.5), grid.top() + 30.0 + 84.0 * (i / per_row) as f32);
            let resp = swatch(ui, c, 24.0, pick(*seed), look.source == *key, Id::new(("sw", i)));
            ui.painter().text(c + Vec2::new(0.0, 40.0), Align2::CENTER_CENTER, *name, text(11.5), p.on_variant);
            if i == 0 {
                ui.painter().circle_filled(c + Vec2::new(17.0, 17.0), 9.0, p.container_highest);
                ui.painter().text(c + Vec2::new(17.0, 17.0), Align2::CENTER_CENTER, "\u{EB9F}", icon(9.0), p.on_surface);
            }
            if resp.clicked() && look.source != *key {
                look.source = key.clone();
                out.look_changed = true;
            }
        }
        section(ui, p, "Style");
        let styles = [("tonal", "Tonal"), ("vibrant", "Vibrant"), ("expressive", "Expressive")];
        let styles2 = [("neutral", "Neutral"), ("monochrome", "Mono"), ("fruit", "Fruit salad")];
        if let Some(v) = chips(ui, p, &styles, &look.style, "style1") {
            look.style = v;
            out.look_changed = true;
        }
        ui.add_space(6.0);
        if let Some(v) = chips(ui, p, &styles2, &look.style, "style2") {
            look.style = v;
            out.look_changed = true;
        }
        section(ui, p, "Light or dark");
        if let Some(v) = chips(ui, p, &[("system", "Match Windows"), ("light", "Light"), ("dark", "Dark")], &look.mode, "mode") {
            look.mode = v;
            out.look_changed = true;
        }
        section(ui, p, "App icons");
        if let Some(v) = chips(ui, p, &[("adaptive", "Adaptive"), ("original", "Original"), ("squircle", "Squircle"), ("themed", "Themed")], &look.icons, "icons") {
            look.icons = v;
            out.look_changed = true;
        }
        section(ui, p, "Dock");
        if let Some(v) = chips(ui, p, &[("smart", "Hide when covered"), ("always", "Auto-hide"), ("never", "Always show")], autohide, "dock") {
            out.autohide = Some(v);
        }
        ui.add_space(18.0);
        if !embedded {
            let (b, resp) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click());
            ui.painter().rect_filled(b, radius(26.0), p.primary_container);
            ui.painter().text(b.left_center() + Vec2::new(26.0, 0.0), Align2::CENTER_CENTER, "\u{E713}", icon(16.0), p.on_primary_container);
            ui.painter().text(b.left_center() + Vec2::new(48.0, 0.0), Align2::LEFT_CENTER, "All Monet settings", medium(14.0), p.on_primary_container);
            ui.painter().text(b.right_center() - Vec2::new(22.0, 0.0), Align2::CENTER_CENTER, "\u{E8A7}", icon(12.0), p.on_primary_container);
            if resp.clicked() {
                out.all_settings = true;
            }
            ui.add_space(10.0);
        }
        let (b, resp) = ui.allocate_exact_size(Vec2::new(width, 52.0), Sense::click());
        ui.painter().rect_filled(b, radius(26.0), if resp.hovered() { mix(p.container_highest, p.on_surface, 0.06) } else { p.container_highest });
        ui.painter().text(b.left_center() + Vec2::new(26.0, 0.0), Align2::CENTER_CENTER, "\u{E713}", icon(16.0), p.on_surface);
        ui.painter().text(b.left_center() + Vec2::new(48.0, 0.0), Align2::LEFT_CENTER, "Windows Settings", medium(14.0), p.on_surface);
        ui.painter().text(b.right_center() - Vec2::new(22.0, 0.0), Align2::CENTER_CENTER, "\u{E8A7}", icon(12.0), p.on_variant);
        if resp.clicked() {
            out.windows_settings = true;
        }
        ui.add_space(12.0);
    });
    out
}
