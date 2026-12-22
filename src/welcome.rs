//! The first-run tour: what Monet is, its colours, where everything hides,
//! and what to switch on. Four short pages; can be reopened from About.

use std::f32::consts::TAU;

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, Vec2};

use crate::{
    motion,
    shade::{bold, chips, medium, mix, text},
    theme::{self, Palette},
    widgets::cookie,
};

pub const SIZE: Vec2 = Vec2::new(760.0, 540.0);
const PAGES: u8 = 4;

pub struct Tour {
    pub page: u8,
}

#[derive(Default)]
pub struct Out {
    pub look_changed: bool,
    pub done: bool,
    pub widgets: Option<bool>,
    pub island_autohide: Option<bool>,
}

pub struct Values {
    pub widgets: bool,
    pub island_autohide: bool,
}

/// 0..1 after `delay` seconds on the page: the staggered entrance.
fn enter(t: f32, delay: f32) -> f32 {
    let x = ((t - delay) / 0.45).clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

pub fn show(ui: &mut egui::Ui, p: &Palette, tour: &mut Tour, look: &mut crate::ui::Look, wall: Option<material_colors::color::Argb>, v: &Values) -> Out {
    let mut out = Out::default();
    let ctx = ui.ctx().clone();
    let now = ctx.input(|i| i.time);
    let key = Id::new(("tour-page-at", tour.page));
    let since = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || now));
    let t = (now - since) as f32;
    let card = ui.max_rect().shrink(4.0);
    ui.painter().rect_filled(card, CornerRadius::same(36), p.surface);
    ui.painter().rect_stroke(card, CornerRadius::same(36), Stroke::new(1.0, p.outline_variant), egui::StrokeKind::Inside);
    let body = Rect::from_min_max(card.min + Vec2::new(48.0, 36.0), card.max - Vec2::new(48.0, 92.0));
    let heading = |ui: &egui::Ui, title: &str, sub: &str| {
        let e = enter(t, 0.0);
        ui.painter().text(body.left_top() + Vec2::new(0.0, 14.0 + 10.0 * (1.0 - e)), Align2::LEFT_CENTER, title, bold(30.0), p.on_surface.gamma_multiply(e));
        ui.painter().text(body.left_top() + Vec2::new(0.0, 46.0 + 10.0 * (1.0 - e)), Align2::LEFT_CENTER, sub, text(14.0), p.on_variant.gamma_multiply(e));
    };
    match tour.page {
        0 => hero(ui, p, body, t),
        1 => {
            heading(ui, "Make it yours", "Pick a colour. The dock, the shade and the widgets follow at once.");
            let y = body.top() + 118.0;
            let step = body.width() / 8.0;
            let sources = std::iter::once(("Wallpaper", "wallpaper".to_owned())).chain(theme::PRESETS.iter().map(|(n, c)| (*n, format!("#{c:06X}"))));
            for (i, (name, src)) in sources.enumerate() {
                let e = enter(t, 0.05 + 0.03 * i as f32);
                let (light, dark) = theme::palettes_styled(theme::seed_for(&src, wall), &look.style);
                let q = if theme::is_dark_mode() { dark } else { light };
                let c = Pos2::new(body.left() + step * (i as f32 + 0.5), y);
                let on = look.source.eq_ignore_ascii_case(&src);
                if crate::shade::swatch(ui, c, 27.0 * e.max(0.01), (q.primary, q.secondary, q.tertiary), on, Id::new(("tour-sw", i))).clicked() {
                    look.source = src;
                    out.look_changed = true;
                }
                ui.painter().text(c + Vec2::new(0.0, 48.0), Align2::CENTER_CENTER, name, text(11.5), if on { p.primary } else { p.on_variant });
            }
            let area = Rect::from_min_max(Pos2::new(body.left(), y + 78.0), body.max);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
            let ui = &mut child;
            ui.label(egui::RichText::new("Light or dark").font(medium(13.5)).color(p.on_surface));
            ui.add_space(6.0);
            if let Some(m) = chips(ui, p, &[("system", "Follow Windows"), ("light", "Light"), ("dark", "Dark")], &look.mode, "tour-mode") {
                look.mode = m;
                out.look_changed = true;
            }
            ui.add_space(16.0);
            ui.label(egui::RichText::new("App icons").font(medium(13.5)).color(p.on_surface));
            ui.add_space(6.0);
            if let Some(m) = chips(ui, p, &[("adaptive", "Colourful"), ("themed", "Material You"), ("squircle", "Squircle"), ("original", "Original")], &look.icons, "tour-icons") {
                look.icons = m;
                out.look_changed = true;
            }
        }
        2 => {
            heading(ui, "Everything is one move away", "Monet stays out of sight until you reach for it.");
            let cards = [
                ("Bottom edge", "Your dock"),
                ("Top edge", "Island: music, timers, weather"),
                ("Top-right corner, or Win + N", "Quick settings and notifications"),
                ("Windows key", "Search apps, files, maths, emoji"),
            ];
            let top = body.top() + 78.0;
            let gap = 14.0;
            let size = Vec2::new((body.width() - gap) / 2.0, (body.bottom() - top - gap) / 2.0);
            for (i, (how, what)) in cards.iter().enumerate() {
                let e = enter(t, 0.08 + 0.07 * i as f32);
                let r = Rect::from_min_size(Pos2::new(body.left() + (i % 2) as f32 * (size.x + gap), top + (i / 2) as f32 * (size.y + gap) + 16.0 * (1.0 - e)), size);
                ui.painter().rect_filled(r, CornerRadius::same(26), p.container.gamma_multiply(e));
                if e > 0.5 {
                    let screen = Rect::from_min_size(r.min + Vec2::new(14.0, 14.0), Vec2::new(124.0, r.height() - 28.0));
                    demo(ui.painter(), p, screen, i, now as f32);
                }
                let tx = r.left() + 152.0;
                let w = r.right() - 14.0 - tx;
                let g = ui.painter().layout((*how).to_owned(), medium(14.0), p.primary.gamma_multiply(e), w);
                let g2 = ui.painter().layout((*what).to_owned(), text(13.0), p.on_surface.gamma_multiply(e), w);
                let y = r.center().y - (g.size().y + 6.0 + g2.size().y) / 2.0;
                let h = g.size().y;
                ui.painter().galley(Pos2::new(tx, y), g, p.primary);
                ui.painter().galley(Pos2::new(tx, y + h + 6.0), g2, p.on_surface);
            }
        }
        _ => {
            heading(ui, "Last touches", "You can change all of this later in Monet's settings.");
            let area = Rect::from_min_max(body.min + Vec2::new(0.0, 84.0), body.max);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
            let ui = &mut child;
            if crate::settings::toggle(ui, p, "Desktop widgets", "Clock, weather, calendar, battery and music on your wallpaper. Drag them anywhere.", v.widgets) {
                out.widgets = Some(!v.widgets);
            }
            let auto = crate::autostart::enabled();
            if crate::settings::toggle(ui, p, "Start with Windows", "Monet is ready as soon as you sign in.", auto) {
                crate::autostart::set(!auto);
            }
            if crate::settings::toggle(ui, p, "Hide the island when idle", "It appears for music, timers and notifications, or when you touch the top edge.", v.island_autohide) {
                out.island_autohide = Some(!v.island_autohide);
            }
        }
    }

    // Bottom bar: where you are, back, next.
    let y = card.bottom() - 48.0;
    let mut x = card.left() + 48.0;
    for k in 0..PAGES {
        let s = motion::spring(&ctx, Id::new(("tour-dot", k)), if k == tour.page { 1.0 } else { 0.0 }, motion::FAST).clamp(0.0, 1.2);
        let w = 8.0 + 20.0 * s;
        ui.painter().rect_filled(Rect::from_min_size(Pos2::new(x, y - 4.0), Vec2::new(w, 8.0)), CornerRadius::same(4), mix(p.outline_variant, p.primary, s.min(1.0)));
        x += w + 8.0;
    }
    let last = tour.page + 1 == PAGES;
    let next = Rect::from_min_max(Pos2::new(card.right() - 48.0 - if last { 170.0 } else { 120.0 }, y - 24.0), Pos2::new(card.right() - 48.0, y + 24.0));
    let label = if last { "Start using Monet" } else if tour.page == 0 { "Take a look" } else { "Next" };
    if pill_button(ui, p, next, label, true, "tour-next") || ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::ArrowRight)) {
        if last {
            out.done = true;
        } else {
            go(&ctx, tour, tour.page + 1);
        }
    }
    let back = Rect::from_min_max(Pos2::new(next.left() - 100.0, next.top()), Pos2::new(next.left() - 10.0, next.bottom()));
    if pill_button(ui, p, back, if tour.page == 0 { "Skip" } else { "Back" }, false, "tour-back") || (tour.page > 0 && ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft))) {
        if tour.page == 0 {
            out.done = true;
        } else {
            go(&ctx, tour, tour.page - 1);
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out.done = true;
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(if t < 1.2 || tour.page == 0 || tour.page == 2 { 16 } else { 200 }));
    out
}

fn go(ctx: &egui::Context, tour: &mut Tour, page: u8) {
    tour.page = page;
    // Play that page's entrance again.
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(Id::new(("tour-page-at", page)), now));
}

fn pill_button(ui: &mut egui::Ui, p: &Palette, r: Rect, label: &str, primary: bool, id: &str) -> bool {
    let resp = ui.interact(r, Id::new(id), Sense::click());
    let press = motion::spring(ui.ctx(), Id::new((id, "p")), if resp.is_pointer_button_down_on() { 1.0 } else { 0.0 }, motion::FAST).clamp(0.0, 1.0);
    let (fill, ink) = if primary { (p.primary, p.on_primary) } else { (Color32::TRANSPARENT, p.primary) };
    let fill = if resp.hovered() { if primary { mix(fill, ink, 0.1) } else { p.container_high } } else { fill };
    ui.painter().rect_filled(r, CornerRadius::same((24.0 - 10.0 * press) as u8), fill);
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, medium(14.5), ink);
    resp.clicked()
}

fn hero(ui: &mut egui::Ui, p: &Palette, body: Rect, t: f32) {
    let painter = ui.painter();
    let c = Pos2::new(body.center().x, body.top() + 138.0);
    let e = enter(t, 0.0);
    // Soft M3 shapes drifting around the logo.
    for (k, (lobes, r, dist, speed, col)) in [
        (4usize, 34.0, 200.0, 0.16, p.tertiary_container),
        (8, 24.0, 172.0, -0.12, p.secondary_container),
        (6, 40.0, 250.0, 0.10, p.primary_container),
        (12, 18.0, 226.0, -0.2, p.tertiary),
        (5, 14.0, 150.0, 0.24, p.secondary),
        (9, 22.0, 280.0, -0.08, p.primary),
    ]
    .into_iter()
    .enumerate()
    {
        let a = k as f32 * TAU / 6.0 + t * speed;
        let at = c + Vec2::new(a.cos() * dist * 1.05, a.sin() * dist * 0.42) * e;
        cookie(painter, at, r * e.max(0.01), lobes, 0.07, t * speed * 3.0, col);
    }
    cookie(painter, c, 104.0 * e.max(0.01), 12, 0.04, t * 0.15, p.primary_container);
    if let Some(logo) = ui.ctx().data(|d| d.get_temp::<egui::TextureHandle>(Id::new("monet-logo"))) {
        egui::Image::new(&logo).paint_at(ui, Rect::from_center_size(c, Vec2::splat(124.0 * e)));
    }
    let e2 = enter(t, 0.2);
    ui.painter().text(Pos2::new(c.x, body.bottom() - 74.0 + 12.0 * (1.0 - e2)), Align2::CENTER_CENTER, "Welcome to Monet", bold(38.0), p.on_surface.gamma_multiply(e2));
    let e3 = enter(t, 0.32);
    ui.painter().text(Pos2::new(c.x, body.bottom() - 30.0 + 12.0 * (1.0 - e3)), Align2::CENTER_CENTER, "Your Windows desktop, painted in the colours of your wallpaper.", text(15.5), p.on_variant.gamma_multiply(e3));
}

/// A tiny screen that acts a gesture out in a loop.
fn demo(painter: &egui::Painter, p: &Palette, s: Rect, which: usize, time: f32) {
    painter.rect_filled(s, CornerRadius::same(12), p.primary_container);
    let q = painter.with_clip_rect(s);
    cookie(&q, s.center() + Vec2::new(-20.0, 18.0), 30.0, 8, 0.06, 0.3, mix(p.primary_container, p.primary, 0.18));
    // 0..1 pointer travel, hold, back.
    let f = (time * 0.32 + which as f32 * 0.21).fract();
    let ramp = |a: f32, b: f32| ((f - a) / (b - a)).clamp(0.0, 1.0);
    let ease = |x: f32| x * x * (3.0 - 2.0 * x);
    let go = ease(ramp(0.05, 0.3)) - ease(ramp(0.8, 0.98));
    let open = ease(ramp(0.3, 0.42)) - ease(ramp(0.74, 0.84));
    let rest = s.center() + Vec2::new(6.0, 4.0);
    let target = match which {
        0 => Pos2::new(s.center().x, s.bottom() - 3.0),
        1 => Pos2::new(s.center().x, s.top() + 3.0),
        2 => Pos2::new(s.right() - 10.0, s.top() + 2.0),
        _ => rest,
    };
    match which {
        0 => {
            let r = Rect::from_center_size(Pos2::new(s.center().x, s.bottom() + 12.0 - 26.0 * open), Vec2::new(78.0, 17.0));
            q.rect_filled(r, CornerRadius::same(8), p.surface);
            for (k, col) in [p.primary, p.tertiary, p.secondary, p.primary].into_iter().enumerate() {
                q.circle_filled(Pos2::new(r.left() + 15.0 + 16.0 * k as f32, r.center().y), 5.0, col);
            }
        }
        1 => {
            let r = Rect::from_center_size(Pos2::new(s.center().x, s.top() - 14.0 + 27.0 * open), Vec2::new(34.0 + 34.0 * open, 15.0));
            q.rect_filled(r, CornerRadius::same(8), Color32::BLACK);
            q.circle_filled(r.left_center() + Vec2::new(9.0, 0.0), 4.0, p.tertiary);
            q.line_segment([r.right_center() - Vec2::new(18.0, 0.0), r.right_center() - Vec2::new(8.0, 0.0)], Stroke::new(2.0, Color32::WHITE));
        }
        2 => {
            let r = Rect::from_min_size(Pos2::new(s.right() - 52.0 * open, s.top() + 4.0), Vec2::new(48.0, s.height() - 8.0));
            q.rect_filled(r, CornerRadius::same(9), p.surface);
            for k in 0..4 {
                let c = r.left_top() + Vec2::new(5.0 + 20.0 * (k % 2) as f32, 6.0 + 13.0 * (k / 2) as f32);
                q.rect_filled(Rect::from_min_size(c, Vec2::new(18.0, 11.0)), CornerRadius::same(5), if k == 0 || k == 3 { p.primary } else { p.container_highest });
            }
            q.rect_filled(Rect::from_min_size(r.left_top() + Vec2::new(5.0, 36.0), Vec2::new(38.0, 8.0)), CornerRadius::same(4), p.container_highest);
        }
        _ => {
            let r = Rect::from_center_size(s.center() - Vec2::new(0.0, 6.0 * (1.0 - open)), Vec2::new(84.0, s.height() - 22.0));
            q.rect_filled(r, CornerRadius::same(10), p.surface.gamma_multiply(open));
            q.rect_filled(Rect::from_min_size(r.min + Vec2::splat(6.0), Vec2::new(72.0, 9.0)), CornerRadius::same(4), p.container_highest.gamma_multiply(open));
            for k in 0..8 {
                let c = r.left_top() + Vec2::new(15.0 + 18.0 * (k % 4) as f32, 26.0 + 15.0 * (k / 4) as f32);
                if c.y + 5.0 < r.bottom() {
                    q.circle_filled(c, 5.0, [p.primary, p.tertiary, p.secondary][k % 3].gamma_multiply(open));
                }
            }
            // The key itself, pressed at the moment it opens.
            let down = (1.0 - (f - 0.28).abs() / 0.05).clamp(0.0, 1.0);
            let k = Rect::from_center_size(s.left_bottom() + Vec2::new(15.0, -13.0), Vec2::splat(18.0 - 4.0 * down));
            q.rect_filled(k, CornerRadius::same(5), mix(p.surface, p.primary, down));
            for (dx, dy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                q.rect_filled(Rect::from_center_size(k.center() + Vec2::new(dx, dy) * 2.3, Vec2::splat(3.6)), CornerRadius::ZERO, p.on_surface);
            }
            return;
        }
    }
    let at = rest + (target - rest) * go;
    let tip = [at, at + Vec2::new(0.0, 12.0), at + Vec2::new(3.2, 9.2), at + Vec2::new(8.5, 8.5)];
    q.add(egui::Shape::convex_polygon(vec![tip[0], tip[1], tip[2]], Color32::WHITE, Stroke::NONE));
    q.add(egui::Shape::convex_polygon(vec![tip[0], tip[2], tip[3]], Color32::WHITE, Stroke::NONE));
}
