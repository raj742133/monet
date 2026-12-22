//! The shade's detail panels: Internet, Bluetooth and Sound. Each is a page
//! that slides in over the quick settings, built from grouped list rows whose
//! corners follow their place in the group (Material 3 Expressive lists).

use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};

use crate::{
    motion::{self, spring},
    net::{self, Cmd, DevCmd, Lock, Net, Network},
    shade::{self, bold, icon, icon_button, medium, mix, text},
    system::{Cmd as S, State, System},
    theme::Palette,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet {
    Wifi,
    Bluetooth,
    Sound,
}

/// What the open panel remembers between frames.
#[derive(Default)]
pub struct Ui {
    pub open: Option<Sheet>,
    /// The row that is expanded (network name).
    expanded: Option<String>,
    password: String,
    reveal: bool,
    /// "Forget" was tapped once and waits for the second tap.
    forget: Option<Instant>,
    /// Network names in the order shown, and when that last changed.
    order: Vec<String>,
    moved_at: Option<Instant>,
}

/// A click this soon after the list moved was aimed at another row.
const SETTLE: Duration = Duration::from_millis(600);

/// Keeps rows where they were: names already shown stay in place, new ones
/// go to the end, gone ones drop out.
fn keep_order(old: &[String], now: &[Network]) -> Vec<String> {
    let mut v: Vec<String> = old.iter().filter(|o| now.iter().any(|n| n.ssid == **o)).cloned().collect();
    for n in now {
        if !v.contains(&n.ssid) {
            v.push(n.ssid.clone());
        }
    }
    v
}

impl Ui {
    pub fn show(&mut self, s: Sheet) {
        *self = Self { open: Some(s), ..Default::default() };
    }

    fn expand(&mut self, name: Option<String>) {
        self.expanded = name;
        self.password.clear();
        self.reveal = false;
        self.forget = None;
    }
}

#[derive(Default)]
pub struct Out {
    pub back: bool,
    /// A Windows settings page to open.
    pub open: Option<&'static str>,
    pub mix_set: Option<(usize, f32)>,
    pub mix_mute: Option<usize>,
}

/// One line of text, cut with "…" where the space ends.
pub fn line(painter: &egui::Painter, left_center: Pos2, s: &str, font: FontId, color: Color32, width: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(s.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(8.0));
    let g = painter.layout_job(job);
    let w = g.size().x;
    painter.galley(left_center - Vec2::new(0.0, g.size().y / 2.0), g, color);
    w
}

/// The Material switch. Returns true when clicked.
fn switch(ui: &mut egui::Ui, p: &Palette, center: Pos2, id: Id, on: bool, enabled: bool) -> bool {
    let rect = Rect::from_center_size(center, Vec2::new(52.0, 32.0));
    let resp = ui.interact(rect, id, if enabled { Sense::click() } else { Sense::hover() });
    let t = spring(ui.ctx(), id.with("on"), if on { 1.0 } else { 0.0 }, motion::FAST);
    let c = t.clamp(0.0, 1.0);
    let press = spring(ui.ctx(), id.with("press"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    let fade = if enabled { 1.0 } else { 0.4 };
    ui.painter().rect_filled(rect, CornerRadius::same(16), mix(p.container_highest, p.primary, c).gamma_multiply(fade));
    ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(15), Stroke::new(2.0, mix(p.outline, p.primary, c).gamma_multiply(fade)), egui::StrokeKind::Inside);
    let knob = Pos2::new(rect.left() + 16.0 + 20.0 * t, rect.center().y);
    ui.painter().circle_filled(knob, 8.0 + 4.0 * c + 2.0 * press, mix(p.outline, p.on_primary, c).gamma_multiply(fade));
    if c > 0.6 {
        ui.painter().text(knob, Align2::CENTER_CENTER, "\u{E73E}", icon(11.0), p.primary);
    }
    resp.clicked()
}

/// Back arrow, title, and an on/off switch when the panel has one.
fn head(ui: &mut egui::Ui, p: &Palette, title: &str, on: Option<Option<bool>>) -> (bool, bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 48.0), Sense::hover());
    let back = icon_button(ui, Pos2::new(r.left() + 22.0, r.center().y), 44.0, "\u{E72B}", p.container_high, p.on_surface, Id::new("sheet-back")).clicked();
    ui.painter().text(Pos2::new(r.left() + 58.0, r.center().y), Align2::LEFT_CENTER, title, bold(24.0), p.on_surface);
    let mut flip = false;
    if let Some(state) = on {
        flip = switch(ui, p, Pos2::new(r.right() - 28.0, r.center().y), Id::new(("sheet-switch", title)), state == Some(true), state.is_some());
    }
    ui.add_space(14.0);
    (back, flip)
}

fn label(ui: &mut egui::Ui, p: &Palette, s: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 28.0), Sense::hover());
    ui.painter().text(r.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, s, medium(13.0), p.primary);
}

/// Icon, headline and explanation for a panel with nothing to list.
fn empty(ui: &mut egui::Ui, p: &Palette, glyph: &str, title: &str, sub: &str) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 190.0), Sense::hover());
    let c = r.center();
    ui.painter().circle_filled(c - Vec2::new(0.0, 36.0), 34.0, p.container_high);
    ui.painter().text(c - Vec2::new(0.0, 36.0), Align2::CENTER_CENTER, glyph, icon(28.0), p.on_variant);
    ui.painter().text(c + Vec2::new(0.0, 22.0), Align2::CENTER_CENTER, title, medium(16.0), p.on_surface);
    let g = ui.painter().layout(sub.to_owned(), text(13.0), p.on_variant, r.width() - 60.0);
    ui.painter().galley(Pos2::new(c.x - g.size().x / 2.0, c.y + 38.0), g, p.on_variant);
}

/// A pill button as wide as its label. Returns its click and width.
fn pill(ui: &mut egui::Ui, p: &Palette, at: Pos2, s: &str, primary: bool, enabled: bool, id: Id) -> (bool, f32) {
    let (fill, ink) = if primary { (p.primary, p.on_primary) } else { (p.container_highest, p.on_surface) };
    let fade = if enabled { 1.0 } else { 0.4 };
    let g = ui.painter().layout_no_wrap(s.to_owned(), medium(13.0), ink.gamma_multiply(fade));
    let r = Rect::from_min_size(at, Vec2::new(g.size().x + 32.0, 38.0));
    let resp = ui.interact(r, id, if enabled { Sense::click() } else { Sense::hover() });
    let hover = spring(ui.ctx(), id.with("h"), if resp.hovered() && enabled { 1.0 } else { 0.0 }, motion::EFFECTS);
    let press = spring(ui.ctx(), id.with("p"), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST);
    ui.painter().rect_filled(r, CornerRadius::same((19.0 - 7.0 * press).clamp(0.0, 19.0) as u8), mix(fill, ink, 0.1 * hover).gamma_multiply(fade));
    ui.painter().galley(r.center() - g.size() / 2.0, g, ink);
    (resp.clicked(), r.width())
}

/// Corners by position: the group's outer corners are round, the inner ones tight.
fn corners(first: bool, last: bool) -> CornerRadius {
    let (t, b) = (if first { 22 } else { 6 }, if last { 22 } else { 6 });
    CornerRadius { nw: t, ne: t, sw: b, se: b }
}

struct Row<'a> {
    id: Id,
    glyph: &'a str,
    /// Wi-Fi bars instead of the glyph.
    bars: Option<u32>,
    title: &'a str,
    sub: &'a str,
    selected: bool,
    trailing: &'a str,
    busy: bool,
    first: bool,
    last: bool,
    /// Extra height below the 60 pt line, for expanded content.
    extra: f32,
}

/// Draws a row and returns (clicked, the rect for expanded content).
fn row(ui: &mut egui::Ui, p: &Palette, r: &Row) -> (bool, Rect) {
    let extra = spring(ui.ctx(), r.id.with("extra"), r.extra, motion::DEFAULT).max(0.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 60.0 + extra), Sense::hover());
    let top = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 60.0));
    let resp = ui.interact(top, r.id, Sense::click());
    let hover = spring(ui.ctx(), r.id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, motion::EFFECTS);
    let sel = spring(ui.ctx(), r.id.with("s"), if r.selected { 1.0 } else { 0.0 }, motion::EFFECTS);
    let ink = mix(p.on_surface, p.on_primary_container, sel);
    let soft = mix(p.on_variant, p.on_primary_container.gamma_multiply(0.8), sel);
    ui.painter().rect_filled(rect, corners(r.first, r.last), mix(mix(p.container_high, p.primary_container, sel), ink, 0.07 * hover));
    let c = Pos2::new(top.left() + 30.0, top.center().y);
    if r.busy {
        spinner(ui, c, 10.0, p.primary);
    } else if let Some(b) = r.bars {
        // The faint full fan under the lit part reads as "3 of 4".
        ui.painter().text(c, Align2::CENTER_CENTER, "\u{E701}", icon(20.0), ink.gamma_multiply(0.28));
        ui.painter().text(c, Align2::CENTER_CENTER, ["\u{E872}", "\u{E873}", "\u{E874}", "\u{E701}"][(b.clamp(1, 4) - 1) as usize], icon(20.0), ink);
    } else {
        ui.painter().text(c, Align2::CENTER_CENTER, r.glyph, icon(20.0), ink);
    }
    let x = top.left() + 58.0;
    let w = top.right() - x - if r.trailing.is_empty() { 14.0 } else { 44.0 };
    if r.sub.is_empty() {
        line(ui.painter(), Pos2::new(x, top.center().y), r.title, medium(14.5), ink, w);
    } else {
        line(ui.painter(), Pos2::new(x, top.center().y - 9.0), r.title, medium(14.5), ink, w);
        line(ui.painter(), Pos2::new(x, top.center().y + 11.0), r.sub, text(12.0), soft, w);
    }
    ui.painter().text(Pos2::new(top.right() - 24.0, top.center().y), Align2::CENTER_CENTER, r.trailing, icon(14.0), soft);
    ui.add_space(2.0);
    (resp.clicked(), Rect::from_min_max(Pos2::new(rect.left() + 16.0, top.bottom()), Pos2::new(rect.right() - 16.0, rect.bottom())))
}

fn spinner(ui: &egui::Ui, c: Pos2, r: f32, color: Color32) {
    let t = ui.input(|i| i.time) as f32;
    let sweep = 1.2 + (t * 2.4).sin() * 0.9 + 1.0;
    let from = t * 5.0;
    let pts: Vec<Pos2> = (0..=24).map(|i| from + sweep * i as f32 / 24.0).map(|a| c + Vec2::angled(a) * r).collect();
    ui.painter().add(egui::Shape::line(pts, Stroke::new(2.5, color)));
    ui.ctx().request_repaint_after(Duration::from_millis(16));
}

/// A thin bar that runs under the title while a scan is going.
fn scan_bar(ui: &mut egui::Ui, p: &Palette, on: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
    let a = spring(ui.ctx(), Id::new("scan-bar"), if on { 1.0 } else { 0.0 }, motion::EFFECTS).clamp(0.0, 1.0);
    if a > 0.01 {
        let t = (ui.input(|i| i.time) as f32 * 0.8).fract();
        let (from, to) = ((t * 1.6 - 0.6).max(0.0), (t * 1.6).min(1.0));
        ui.painter().rect_filled(r, CornerRadius::same(2), p.container_highest.gamma_multiply(a));
        ui.painter().rect_filled(Rect::from_min_max(Pos2::new(r.left() + r.width() * from, r.top()), Pos2::new(r.left() + r.width() * to.max(from), r.bottom())), CornerRadius::same(2), p.primary.gamma_multiply(a));
        ui.ctx().request_repaint_after(Duration::from_millis(16));
    }
    ui.add_space(10.0);
}

fn scroll(ui: &mut egui::Ui, keep: f32, add: impl FnOnce(&mut egui::Ui)) {
    let max = (ui.available_height() - keep).max(80.0);
    egui::ScrollArea::vertical().max_height(max).auto_shrink([false, true]).show(ui, |ui| {
        ui.set_width(ui.available_width() - 10.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

pub fn wifi(ui: &mut egui::Ui, p: &Palette, s: &mut Ui, net: &Net, sys: &System, st: &State) -> Out {
    let mut out = Out::default();
    let mut w = net.wifi.lock().map(|w| w.clone()).unwrap_or_default();
    // Signal strengths wobble with every scan; the rows shouldn't.
    let order = keep_order(&s.order, &w.networks);
    if order != s.order {
        s.order = order;
        s.moved_at = Some(Instant::now());
    }
    w.networks.sort_by_key(|n| (!n.connected, s.order.iter().position(|o| *o == n.ssid)));
    let (back, flip) = head(ui, p, "Internet", Some(st.wifi));
    out.back = back;
    if flip {
        sys.send(S::ToggleWifi);
        net.send(Cmd::Scan);
    }
    scan_bar(ui, p, w.scanning && st.wifi == Some(true));

    if w.wired
        && let Some(name) = &w.online
    {
        row(ui, p, &Row { id: Id::new("net-wired"), glyph: "\u{E839}", bars: None, title: name, sub: "Connected by cable", selected: true, trailing: "\u{E73E}", busy: false, first: true, last: true, extra: 0.0 });
        ui.add_space(10.0);
    }
    if w.needs_location {
        empty(ui, p, "\u{E707}", "Location access is off", "Windows shows nearby networks only to apps that may use location. Turn on Location services and desktop app access.");
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::hover());
        if pill(ui, p, Pos2::new(r.center().x - 78.0, r.top()), "Open location settings", true, true, Id::new("wf-loc")).0 {
            out.open = Some("ms-settings:privacy-location");
        }
    } else if st.wifi == Some(false) {
        empty(ui, p, "\u{EB5E}", "Wi-Fi is off", "Turn it on to see networks nearby.");
    } else if w.no_adapter {
        empty(ui, p, "\u{EB5E}", "No Wi-Fi adapter", "This PC has no Wi-Fi hardware that Windows can use.");
    } else if w.networks.is_empty() {
        empty(ui, p, "\u{E701}", if w.scanning { "Looking for networks" } else { "No networks in range" }, "");
    } else {
        scroll(ui, 60.0, |ui| {
            let (known, other): (Vec<&Network>, Vec<&Network>) = w.networks.iter().partition(|n| n.connected || n.saved.is_some());
            for (title, group) in [("Your networks", known), ("Nearby", other)] {
                if group.is_empty() {
                    continue;
                }
                label(ui, p, title);
                let last = group.len() - 1;
                for (i, n) in group.iter().enumerate() {
                    network(ui, p, s, net, &w, n, i == 0, i == last, &mut out);
                }
                ui.add_space(8.0);
            }
        });
    }
    foot(ui, p, "All network settings", "ms-settings:network", &mut out);
    out
}

#[allow(clippy::too_many_arguments)]
fn network(ui: &mut egui::Ui, p: &Palette, s: &mut Ui, net: &Net, w: &net::Wifi, n: &Network, first: bool, last: bool, out: &mut Out) {
    let joining = w.joining.as_deref() == Some(&n.ssid);
    let failed = w.failed.as_ref().filter(|f| f.0 == n.ssid).map(|f| f.1.as_str());
    let open = s.expanded.as_deref() == Some(&n.ssid) && !joining;
    let ask = n.saved.is_none() && n.lock.needs_password();
    let sub = if joining {
        "Connecting…"
    } else if let Some(f) = failed {
        f
    } else if n.connected {
        if w.wired || w.online.is_some() { "Connected" } else { "Connected, no internet" }
    } else if n.saved.is_some() {
        "Saved"
    } else {
        match n.lock {
            Lock::Open | Lock::Enhanced => "Open network",
            Lock::Enterprise => "Needs a work or school sign-in",
            _ => "Password needed",
        }
    };
    let trailing = if n.connected || n.saved.is_some() {
        if open { "\u{E70E}" } else { "\u{E70D}" }
    } else if n.lock == Lock::Open {
        ""
    } else {
        "\u{E72E}"
    };
    let extra = if open { if ask { 108.0 } else { 54.0 } } else { 0.0 };
    let id = Id::new(("wifi-row", &n.ssid));
    let (clicked, body) = row(ui, p, &Row { id, glyph: "", bars: Some(net::bars(n.signal)), title: &n.ssid, sub, selected: n.connected, trailing, busy: joining, first, last, extra });
    if clicked && w.joining.is_none() && s.moved_at.is_none_or(|t| t.elapsed() > SETTLE) {
        if open {
            s.expand(None);
        } else if n.connected || ask {
            s.expand(Some(n.ssid.clone()));
        } else if n.lock == Lock::Enterprise && n.saved.is_none() {
            out.open = Some("ms-availablenetworks:");
        } else if n.saved.is_some() || n.lock == Lock::Open || n.lock == Lock::Enhanced {
            // One tap switches to a network this PC already knows.
            s.expand(None);
            net.send(Cmd::Join(n.clone()));
        }
    }
    // Saved but not connected: the arrow opens its options instead.
    if n.saved.is_some() && !n.connected && !joining {
        let r = Rect::from_center_size(Pos2::new(body.right() - 8.0, body.top() - 30.0), Vec2::splat(44.0));
        if ui.interact(r, id.with("more"), Sense::click()).clicked() {
            s.expand((!open).then(|| n.ssid.clone()));
        }
    }
    if !open || body.height() < extra - 6.0 {
        return;
    }
    if ask {
        let field = Rect::from_min_size(body.min, Vec2::new(body.width(), 46.0));
        ui.painter().rect_filled(field, CornerRadius::same(14), p.container_low);
        let edit = egui::TextEdit::singleline(&mut s.password)
            .id(id.with("pw"))
            .password(!s.reveal)
            .hint_text(egui::RichText::new("Password").color(p.on_variant))
            .font(text(14.0))
            .text_color(p.on_surface)
            .frame(egui::Frame::NONE);
        // A child ui: `put` would pull the next row up over this one.
        let at = Rect::from_min_max(field.min + Vec2::new(14.0, 13.0), field.max - Vec2::new(48.0, 8.0));
        let r = ui.new_child(egui::UiBuilder::new().max_rect(at)).add_sized(at.size(), edit);
        ui.painter().rect_stroke(field, CornerRadius::same(14), Stroke::new(if r.has_focus() { 2.0 } else { 1.0 }, if r.has_focus() { p.primary } else { p.outline_variant }), egui::StrokeKind::Inside);
        if s.password.is_empty() && !r.has_focus() && !r.lost_focus() {
            r.request_focus();
        }
        let eye = Rect::from_center_size(Pos2::new(field.right() - 24.0, field.center().y), Vec2::splat(36.0));
        if ui.interact(eye, id.with("eye"), Sense::click()).on_hover_text(if s.reveal { "Hide password" } else { "Show password" }).clicked() {
            s.reveal = !s.reveal;
        }
        ui.painter().text(eye.center(), Align2::CENTER_CENTER, if s.reveal { "\u{ED1A}" } else { "\u{E7B3}" }, icon(16.0), p.on_variant);
        let ready = s.password.chars().count() >= 8;
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let y = field.bottom() + 8.0;
        let (go, gw) = pill(ui, p, Pos2::new(body.left(), y), "Connect", true, ready, id.with("go"));
        let (cancel, _) = pill(ui, p, Pos2::new(body.left() + gw + 8.0, y), "Cancel", false, true, id.with("no"));
        if (go || enter) && ready {
            net.send(Cmd::JoinWith(n.clone(), std::mem::take(&mut s.password)));
            s.expand(None);
        } else if cancel {
            s.expand(None);
        }
    } else {
        let mut x = body.left();
        if n.connected {
            let (leave, lw) = pill(ui, p, Pos2::new(x, body.top()), "Disconnect", true, true, id.with("leave"));
            x += lw + 8.0;
            if leave {
                net.send(Cmd::Leave);
                s.expand(None);
            }
        } else {
            let (go, gw) = pill(ui, p, Pos2::new(x, body.top()), "Connect", true, true, id.with("join"));
            x += gw + 8.0;
            if go {
                net.send(Cmd::Join(n.clone()));
                s.expand(None);
            }
        }
        // Forgetting loses the password, so it takes two taps.
        let sure = s.forget.is_some_and(|t| t.elapsed() < Duration::from_secs(4));
        if let Some(profile) = &n.saved
            && pill(ui, p, Pos2::new(x, body.top()), if sure { "Tap again to forget" } else { "Forget" }, false, true, id.with("forget")).0
        {
            if sure {
                net.send(Cmd::Forget(profile.clone()));
                s.expand(None);
            } else {
                s.forget = Some(Instant::now());
            }
        }
    }
}

fn foot(ui: &mut egui::Ui, p: &Palette, s: &str, uri: &'static str, out: &mut Out) {
    ui.add_space(12.0);
    let at = ui.cursor().min;
    if pill(ui, p, at, s, false, true, Id::new(("foot", uri))).0 {
        out.open = Some(uri);
    }
    ui.allocate_exact_size(Vec2::new(10.0, 38.0), Sense::hover());
}

pub fn bluetooth(ui: &mut egui::Ui, p: &Palette, net: &Net, sys: &System, st: &State) -> Out {
    let mut out = Out::default();
    let d = net.devices.lock().map(|d| d.clone()).unwrap_or_default();
    let (back, flip) = head(ui, p, "Bluetooth", Some(st.bluetooth));
    out.back = back;
    if flip {
        sys.send(S::ToggleBluetooth);
        net.device(DevCmd::Refresh);
    }
    if st.bluetooth != Some(true) {
        empty(ui, p, "\u{E702}", if st.bluetooth.is_none() { "No Bluetooth adapter" } else { "Bluetooth is off" }, if st.bluetooth.is_none() { "This PC has no Bluetooth that Windows can use." } else { "Turn it on to reach your devices." });
    } else if d.bluetooth.is_empty() {
        empty(ui, p, "\u{E702}", if d.ready { "No paired devices" } else { "Reading your devices" }, if d.ready { "Pair one, and it shows up here." } else { "" });
    } else {
        scroll(ui, 60.0, |ui| {
            let (on, off): (Vec<&net::Device>, Vec<&net::Device>) = d.bluetooth.iter().partition(|x| x.connected);
            for (title, group) in [("Connected", on), ("Paired", off)] {
                if group.is_empty() {
                    continue;
                }
                label(ui, p, title);
                let last = group.len() - 1;
                for (i, x) in group.iter().enumerate() {
                    let busy = d.busy.as_deref() == Some(&x.id);
                    let failed = d.failed.as_ref().filter(|f| f.0 == x.id).map(|f| f.1.clone());
                    let sub = if busy {
                        if x.connected { "Disconnecting…".to_owned() } else { "Connecting…".to_owned() }
                    } else if let Some(f) = failed {
                        f
                    } else if let Some(b) = x.battery {
                        format!("Battery {b}%")
                    } else if x.connected {
                        "Active".to_owned()
                    } else if x.audio {
                        "Tap to connect".to_owned()
                    } else {
                        "Connects when you switch it on".to_owned()
                    };
                    let id = Id::new(("bt-row", &x.id));
                    let (clicked, _) = row(ui, p, &Row { id, glyph: x.glyph, bars: None, title: &x.name, sub: &sub, selected: x.connected, trailing: if x.audio && x.connected { "\u{E711}" } else { "" }, busy, first: i == 0, last: i == last, extra: 0.0 });
                    if clicked && d.busy.is_none() {
                        if x.audio {
                            net.device(DevCmd::Bluetooth((*x).clone()));
                        } else {
                            out.open = Some("ms-settings:bluetooth");
                        }
                    }
                }
                ui.add_space(8.0);
            }
        });
    }
    foot(ui, p, "Pair a new device", "ms-settings:bluetooth", &mut out);
    out
}

pub fn sound(ui: &mut egui::Ui, p: &Palette, net: &Net, sys: &System, st: &State, apps: &[crate::mixer::App], icons: &[Option<TextureHandle>]) -> Out {
    let mut out = Out::default();
    let d = net.devices.lock().map(|d| d.clone()).unwrap_or_default();
    out.back = head(ui, p, "Sound", None).0;
    shade::volume(ui, p, sys, st, false);
    ui.add_space(12.0);
    scroll(ui, 60.0, |ui| {
        for (title, list) in [("Play sound on", &d.outputs), ("Listen with", &d.inputs)] {
            if list.is_empty() {
                continue;
            }
            label(ui, p, title);
            let last = list.len() - 1;
            for (i, e) in list.iter().enumerate() {
                let (clicked, _) = row(ui, p, &Row { id: Id::new(("snd", &e.id)), glyph: e.glyph, bars: None, title: &e.name, sub: &e.detail, selected: e.current, trailing: if e.current { "\u{E73E}" } else { "" }, busy: false, first: i == 0, last: i == last, extra: 0.0 });
                if clicked && !e.current {
                    net.device(DevCmd::Use(e.id.clone()));
                }
            }
            ui.add_space(8.0);
        }
        label(ui, p, "Apps");
        let (set, mute) = shade::mixer_list(ui, p, apps, icons);
        out.mix_set = set;
        out.mix_mute = mute;
    });
    foot(ui, p, "Sound settings", "ms-settings:sound", &mut out);
    out
}

/// The little card that appears when the pointer rests on the Internet or
/// Bluetooth tile: what's in reach, before you click.
pub fn peek(ui: &mut egui::Ui, p: &Palette, which: Sheet, net: &Net) {
    ui.set_width(230.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    let rows: Vec<(String, &'static str, Option<u32>, bool)> = match which {
        Sheet::Wifi => net.wifi.lock().map(|w| w.networks.iter().map(|n| (n.ssid.clone(), "", Some(net::bars(n.signal)), n.connected)).collect()).unwrap_or_default(),
        _ => net.devices.lock().map(|d| d.bluetooth.iter().map(|b| (b.name.clone(), b.glyph, None, b.connected)).collect()).unwrap_or_default(),
    };
    let more = rows.len().saturating_sub(5);
    for (name, glyph, bars, on) in rows.iter().take(5) {
        let (r, _) = ui.allocate_exact_size(Vec2::new(230.0, 30.0), Sense::hover());
        let ink = if *on { p.primary } else { p.on_surface };
        let c = r.left_center() + Vec2::new(12.0, 0.0);
        if let Some(b) = bars {
            ui.painter().text(c, Align2::CENTER_CENTER, "\u{E701}", icon(15.0), ink.gamma_multiply(0.28));
            ui.painter().text(c, Align2::CENTER_CENTER, ["\u{E872}", "\u{E873}", "\u{E874}", "\u{E701}"][(b - 1) as usize], icon(15.0), ink);
        } else {
            ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon(15.0), ink);
        }
        line(ui.painter(), r.left_center() + Vec2::new(32.0, 0.0), name, if *on { medium(13.0) } else { text(13.0) }, ink, 194.0);
    }
    let tail = match (rows.is_empty(), more, which) {
        (true, _, Sheet::Wifi) => "No networks found".to_owned(),
        (true, ..) => "No paired devices".to_owned(),
        (_, 0, _) => "Click to switch".to_owned(),
        (_, m, _) => format!("{m} more. Click to switch"),
    };
    let (r, _) = ui.allocate_exact_size(Vec2::new(230.0, 26.0), Sense::hover());
    ui.painter().text(r.left_center() + Vec2::new(4.0, 2.0), Align2::LEFT_CENTER, tail, text(11.5), p.on_variant);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn net(ssid: &str) -> Network {
        Network { ssid: ssid.into(), signal: 50, lock: Lock::Wpa2, saved: None, connected: false }
    }

    #[test]
    fn rows_stay_put_when_a_scan_reorders_them() {
        let old = vec!["a".to_owned(), "b".to_owned(), "c".to_owned()];
        assert_eq!(keep_order(&old, &[net("d"), net("c"), net("a")]), ["a", "c", "d"]);
    }
}
