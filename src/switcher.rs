//! The Alt+Tab switcher: every window as a live preview, most recent first.
//! The keys come from the keyboard hook; this draws the choice and makes it.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2, ViewportBuilder, ViewportId};

use crate::{
    preview::{self, Thumbs},
    shell,
    theme::Palette,
    ui::{clip, icon_font, on_screen, place, show_when_ready},
};

const TITLE: &str = "Monet switcher";
/// A quick Alt+Tab goes straight to the other window without showing anything.
const SHOW_AFTER: Duration = Duration::from_millis(90);
/// Card sizes, largest first: width and the height of the live image.
const SIZES: [(f32, f32); 3] = [(324.0, 190.0), (268.0, 156.0), (220.0, 128.0)];
const GAP: f32 = 12.0;
const PAD: f32 = 18.0;
/// The title row and the margins around the live image.
const CHROME: f32 = 58.0;

#[derive(Default)]
pub struct Switcher {
    open: Option<Open>,
    thumbs: Thumbs,
}

struct Open {
    wins: Vec<(isize, String, PathBuf)>,
    at: usize,
    since: Instant,
}

impl Switcher {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The apps whose icons the cards need.
    pub fn apps(&self) -> Vec<PathBuf> {
        self.open.iter().flat_map(|o| o.wins.iter().map(|w| w.2.clone())).collect()
    }

    /// Takes in what the keys did: opens, moves the choice, or ends it.
    /// Returns true when the switcher has just opened.
    pub fn keys(&mut self, keys: &crate::hook::Switch) -> bool {
        let mut opened = false;
        if self.open.is_none() && keys.presses > 0 {
            let (wins, in_front) = crate::apps::switchable();
            if !wins.is_empty() {
                // The first Tab lands on the window before this one; from
                // the desktop it lands on the first (Shift: on the last).
                let at = if !in_front && keys.turns > 0 { wins.len() - 1 } else { 0 };
                self.open = Some(Open { wins, at, since: Instant::now() });
                opened = true;
            }
        }
        if let Some(o) = self.open.as_mut() {
            o.at = turn(o.at, keys.turns, o.wins.len());
        }
        let mut end = keys.end;
        // Should the release ever go unseen, don't stay up without Alt.
        if end.is_none() && self.open.as_ref().is_some_and(|o| o.since.elapsed() > Duration::from_millis(400)) && !alt_down() {
            end = Some(true);
        }
        match end {
            Some(true) => self.pick(None),
            Some(false) => self.close(),
            None => {}
        }
        opened && self.open.is_some()
    }

    fn close(&mut self) {
        self.open = None;
        self.thumbs.clear();
    }

    /// Goes to `hwnd`, or to the chosen window.
    fn pick(&mut self, hwnd: Option<isize>) {
        if let Some(hwnd) = hwnd.or_else(|| self.open.as_ref().and_then(|o| o.wins.get(o.at).map(|w| w.0))) {
            shell::bring_forward(hwnd);
        }
        self.close();
    }

    pub fn show(&mut self, ctx: &egui::Context, p: Palette, screen: (f32, f32), icons: &[(PathBuf, TextureHandle)]) {
        let Some(o) = self.open.as_ref() else { return };
        let waited = o.since.elapsed();
        if waited < SHOW_AFTER {
            ctx.request_repaint_after(SHOW_AFTER - waited);
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(33));
        let (sw, sh) = screen;
        let n = o.wins.len();
        let ((card_w, thumb_h), cols, rows) = layout(n, sw, sh);
        let card_h = thumb_h + CHROME;
        // A long list turns over a page at a time, with the choice on it.
        let per = cols * rows;
        let first = o.at / per * per;
        let shown = &o.wins[first..(first + per).min(n)];
        let (cols_now, rows_now) = (cols.min(n), if n > per { rows } else { n.div_ceil(cols) });
        let dots = n > per;
        let w = cols_now as f32 * (card_w + GAP) - GAP + 2.0 * PAD + 16.0;
        let h = rows_now as f32 * (card_h + GAP) - GAP + 2.0 * PAD + 16.0 + if dots { 18.0 } else { 0.0 };
        let (x, y) = (((sw - w) / 2.0).round(), ((sh - h) / 2.0).round());
        let ppp = ctx.pixels_per_point().max(0.5);
        let at = o.at;
        let sizes: Vec<Option<(f32, f32)>> = shown.iter().map(|w| self.thumbs.source_size(w.0)).collect();
        let enter = crate::motion::spring(ctx, Id::new("switcher-enter"), if on_screen(ctx, "monet-switcher") { 1.0 } else { 0.0 }, crate::motion::FAST);
        let builder = ViewportBuilder::default()
            .with_title(TITLE)
            .with_visible(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([x, y]);
        let mut picked: Option<isize> = None;
        let mut closed: Option<isize> = None;
        let mut items: Vec<(isize, [i32; 4], u8)> = Vec::new();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-switcher"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            shell::clean_window(TITLE);
            show_when_ready(vui.ctx());
            shell::make_noactivate(TITLE);
            place(&ctx, "switcher", Pos2::new(x, y), Some(Vec2::new(w, h)));
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect().shrink(8.0);
                for k in 1..=3 {
                    ui.painter().rect_filled(r.expand(k as f32 * 2.0), CornerRadius::same(32 + k * 2), Color32::from_black_alpha(16));
                }
                ui.painter().rect_filled(r, CornerRadius::same(32), p.container);
                for (k, (hwnd, title, exe)) in shown.iter().enumerate() {
                    let (col, row) = (k % cols, k / cols);
                    // A short last row sits in the middle.
                    let in_row = (shown.len() - row * cols).min(cols);
                    let indent = (cols_now - in_row) as f32 * (card_w + GAP) / 2.0;
                    let min = Pos2::new(r.left() + PAD + indent + col as f32 * (card_w + GAP), r.top() + PAD + row as f32 * (card_h + GAP));
                    let card = Rect::from_min_size(min, Vec2::new(card_w, card_h));
                    let id = Id::new(("switcher-card", *hwnd));
                    let resp = ui.interact(card, id, Sense::click());
                    let chosen = crate::motion::spring(&ctx, id.with("s"), if first + k == at { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
                    let hover = crate::motion::spring(&ctx, id.with("h"), if resp.hovered() { 1.0 } else { 0.0 }, crate::motion::EFFECTS);
                    let rest = crate::shade::mix(p.container, p.container_highest, 0.45 + 0.55 * hover);
                    ui.painter().rect_filled(card, CornerRadius::same(22), crate::shade::mix(rest, p.secondary_container, chosen));
                    if chosen > 0.02 {
                        ui.painter().rect_stroke(card, CornerRadius::same(22), Stroke::new(3.0 * chosen, p.primary), StrokeKind::Inside);
                    }
                    let ink = crate::shade::mix(p.on_surface, p.on_secondary_container, chosen);
                    let icon = icons.iter().find(|i| &i.0 == exe).map(|i| &i.1);
                    let row_y = card.top() + 24.0;
                    if let Some(t) = icon {
                        crate::iconstyle::paint(ui.painter(), Rect::from_center_size(Pos2::new(card.left() + 24.0, row_y), Vec2::splat(20.0)), t, &p);
                    }
                    let room = ((card_w - 84.0) / 7.2) as usize;
                    ui.painter().text(Pos2::new(card.left() + 42.0, row_y), Align2::LEFT_CENTER, clip(title, room), crate::shade::medium(13.0), ink);
                    let xr = Rect::from_center_size(Pos2::new(card.right() - 22.0, row_y), Vec2::splat(26.0));
                    let xresp = ui.interact(xr, id.with("x"), Sense::click());
                    if hover > 0.05 || xresp.hovered() {
                        ui.painter().circle_filled(xr.center(), 13.0, if xresp.hovered() { p.error } else { p.container.gamma_multiply(hover) });
                        ui.painter().text(xr.center(), Align2::CENTER_CENTER, "\u{E711}", icon_font(10.0), if xresp.hovered() { Color32::WHITE } else { ink.gamma_multiply(hover) });
                    }
                    if xresp.clicked() {
                        closed = Some(*hwnd);
                    } else if resp.clicked() {
                        picked = Some(*hwnd);
                    }
                    let bx = Rect::from_min_max(Pos2::new(card.left() + 10.0, card.top() + 46.0), Pos2::new(card.right() - 10.0, card.bottom() - 10.0));
                    // A minimized window has no picture to show.
                    if preview::minimized(*hwnd) {
                        ui.painter().rect_filled(bx, CornerRadius::same(14), p.container_high);
                        if let Some(t) = icon {
                            crate::iconstyle::paint(ui.painter(), Rect::from_center_size(bx.center() - Vec2::new(0.0, 10.0), Vec2::splat(52.0)), t, &p);
                        }
                        ui.painter().text(bx.center() + Vec2::new(0.0, 36.0), Align2::CENTER_CENTER, "Minimised", crate::shade::text(11.5), p.on_variant);
                        continue;
                    }
                    let (from_w, from_h) = sizes.get(k).copied().flatten().unwrap_or((16.0, 10.0));
                    let scale = (bx.width() / from_w).min(bx.height() / from_h);
                    let fit = Rect::from_center_size(bx.center(), Vec2::new(from_w * scale, from_h * scale));
                    let px = |v: f32| (v * ppp).round() as i32;
                    items.push((*hwnd, [px(fit.left()), px(fit.top()), px(fit.right()), px(fit.bottom())], (255.0 * enter.clamp(0.0, 1.0)) as u8));
                }
                if dots {
                    let pages = n.div_ceil(per);
                    for i in 0..pages {
                        let c = Pos2::new(r.center().x + (i as f32 - (pages - 1) as f32 / 2.0) * 14.0, r.bottom() - 13.0);
                        ui.painter().circle_filled(c, 3.5, if i == at / per { p.primary } else { p.outline_variant });
                    }
                }
            });
        });
        if let Some(dest) = preview::own_window(TITLE) {
            self.thumbs.sync(dest, &items);
        }
        if let Some(hwnd) = picked {
            self.pick(Some(hwnd));
        }
        if let Some(hwnd) = closed {
            preview::close(hwnd);
            if let Some(o) = self.open.as_mut() {
                o.wins.retain(|w| w.0 != hwnd);
                o.at = o.at.min(o.wins.len().saturating_sub(1));
                if o.wins.is_empty() {
                    self.close();
                }
            }
        }
    }
}

fn turn(at: usize, by: i32, n: usize) -> usize {
    (at as i64 + i64::from(by)).rem_euclid(n.max(1) as i64) as usize
}

/// The largest card size at which `n` windows fit the screen, and the grid.
fn layout(n: usize, sw: f32, sh: f32) -> ((f32, f32), usize, usize) {
    let grid = |(w, h): (f32, f32)| {
        let cols = (((sw - 96.0 - 2.0 * PAD + GAP) / (w + GAP)) as usize).max(1);
        let rows = (((sh - 96.0 - 2.0 * PAD + GAP) / (h + CHROME + GAP)) as usize).max(1);
        ((w, h), cols, rows)
    };
    SIZES.iter().map(|&s| grid(s)).find(|&(_, cols, rows)| cols * rows >= n).unwrap_or_else(|| grid(SIZES[2]))
}

fn alt_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
    // SAFETY: plain call.
    unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choosing_wraps_and_cards_fit() {
        assert_eq!(turn(0, 1, 3), 1);
        assert_eq!(turn(2, 1, 3), 0);
        assert_eq!(turn(0, -1, 3), 2);
        assert_eq!(turn(0, 1, 0), 0);
        // Few windows get the large cards, many the smallest.
        assert_eq!(layout(4, 1536.0, 864.0).0, SIZES[0]);
        assert_eq!(layout(60, 1536.0, 864.0).0, SIZES[2]);
        for n in 1..60 {
            let ((w, h), cols, rows) = layout(n, 1536.0, 864.0);
            assert!(cols as f32 * (w + GAP) < 1536.0 && rows as f32 * (h + CHROME + GAP) < 864.0);
        }
    }
}
