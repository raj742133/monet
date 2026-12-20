//! App icon styles, as Android offers them: the app's own icon, the icon on a
//! uniform squircle tile (so mismatched Windows icons line up), or Material
//! You "themed icons", a monochrome version tinted with the theme's colours.
//!
//! Every app icon loads through [`load`], which also builds a white mask
//! texture for the themed style; [`paint`] draws whichever style is chosen.

use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicU8, Ordering},
    },
};

use eframe::egui::{self, Color32, ColorImage, CornerRadius, Pos2, Rect, TextureHandle, TextureId};

use crate::theme::Palette;

static STYLE: AtomicU8 = AtomicU8::new(0);
static TINTS: Mutex<Option<HashMap<TextureId, Color32>>> = Mutex::new(None);
static MASKS: Mutex<Option<HashMap<TextureId, TextureHandle>>> = Mutex::new(None);

pub fn set(style: &str) {
    STYLE.store(
        match style {
            "squircle" => 1,
            "themed" => 2,
            "adaptive" => 3,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}

/// Loads an icon texture, plus its themed mask.
pub fn load(ctx: &egui::Context, name: &str, img: ColorImage) -> TextureHandle {
    let mask = mask_of(&img);
    let tint = dominant(&img);
    let tex = ctx.load_texture(name, img, egui::TextureOptions::LINEAR);
    let m = ctx.load_texture(format!("{name}#mask"), mask, egui::TextureOptions::LINEAR);
    if let Ok(mut g) = MASKS.lock() {
        g.get_or_insert_with(HashMap::new).insert(tex.id(), m);
    }
    if let Ok(mut g) = TINTS.lock() {
        g.get_or_insert_with(HashMap::new).insert(tex.id(), tint);
    }
    tex
}

/// The icon's own colour: the average of its opaque pixels weighted by how
/// colourful they are, so a red logo on white gives red and not grey.
fn dominant(img: &ColorImage) -> Color32 {
    // A hue histogram, so a multi-coloured logo (Chrome) gives its strongest
    // colour and not the muddy average of all of them.
    const BINS: usize = 12;
    let mut mass = [0.0f32; BINS];
    let mut sum = [[0.0f32; 3]; BINS];
    for c in img.pixels() {
        if c.a() < 200 {
            continue;
        }
        let (cr, cg, cb) = (c.r() as f32, c.g() as f32, c.b() as f32);
        let (mx, mn) = (cr.max(cg).max(cb), cr.min(cg).min(cb));
        let sat = if mx > 0.0 { (mx - mn) / mx } else { 0.0 };
        if sat < 0.18 || mx < 50.0 {
            continue;
        }
        let d = mx - mn;
        let hue = if mx == cr { ((cg - cb) / d).rem_euclid(6.0) } else if mx == cg { (cb - cr) / d + 2.0 } else { (cr - cg) / d + 4.0 };
        let bin = ((hue / 6.0 * BINS as f32) as usize).min(BINS - 1);
        let w = sat * sat * (mx / 255.0);
        mass[bin] += w;
        sum[bin][0] += cr * w;
        sum[bin][1] += cg * w;
        sum[bin][2] += cb * w;
    }
    // The strongest hue with its neighbours.
    let score = |b: usize| mass[b] + 0.5 * (mass[(b + 1) % BINS] + mass[(b + BINS - 1) % BINS]);
    let best = (0..BINS).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0);
    let (mut m, mut r, mut g, mut b) = (0.0, 0.0, 0.0, 0.0);
    for k in [(best + BINS - 1) % BINS, best, (best + 1) % BINS] {
        m += mass[k];
        r += sum[k][0];
        g += sum[k][1];
        b += sum[k][2];
    }
    if m <= 0.0001 {
        return Color32::from_gray(128);
    }
    Color32::from_rgb((r / m) as u8, (g / m) as u8, (b / m) as u8)
}

fn tint_for(tex: &TextureHandle) -> Color32 {
    TINTS.lock().ok().and_then(|g| g.as_ref()?.get(&tex.id()).copied()).unwrap_or(Color32::from_gray(128))
}

fn mixc(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

fn mask_for(tex: &TextureHandle) -> Option<TextureHandle> {
    MASKS.lock().ok()?.as_ref()?.get(&tex.id()).cloned()
}

/// A monochrome line-art version of an icon, like Android's themed icons:
/// edges of the shape and of its inner detail (a Sobel filter on alpha and
/// luminance) drawn solid over a faint fill. Icons that are a full opaque
/// plate keep only their inner detail, not the plate's outline.
fn mask_of(img: &ColorImage) -> ColorImage {
    let [w, h] = img.resolution();
    let px = img.pixels();
    let alpha: Vec<f32> = px.iter().map(|c| c.a() as f32 / 255.0).collect();
    // Premultiplied colours: luminance of the colour over black.
    let lum: Vec<f32> = px.iter().map(|c| (0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32) / 255.0).collect();
    let opaque = alpha.iter().filter(|a| **a > 0.8).count() as f32 / alpha.len().max(1) as f32;
    let plate = opaque > 0.8;
    let at = |v: &[f32], x: isize, y: isize| -> f32 {
        let x = x.clamp(0, w as isize - 1) as usize;
        let y = y.clamp(0, h as isize - 1) as usize;
        v[y * w + x]
    };
    let sobel = |v: &[f32], x: isize, y: isize| -> f32 {
        let gx = at(v, x + 1, y - 1) + 2.0 * at(v, x + 1, y) + at(v, x + 1, y + 1) - at(v, x - 1, y - 1) - 2.0 * at(v, x - 1, y) - at(v, x - 1, y + 1);
        let gy = at(v, x - 1, y + 1) + 2.0 * at(v, x, y + 1) + at(v, x + 1, y + 1) - at(v, x - 1, y - 1) - 2.0 * at(v, x, y - 1) - at(v, x + 1, y - 1);
        (gx * gx + gy * gy).sqrt() / 4.0
    };
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h as isize {
        for x in 0..w as isize {
            let edge_l = sobel(&lum, x, y) * 2.2;
            let edge_a = if plate { 0.0 } else { sobel(&alpha, x, y) * 1.4 };
            let a = at(&alpha, x, y);
            let fill = if plate { 0.0 } else { 0.2 * a };
            let v = (edge_l.max(edge_a)).clamp(0.0, 1.0).max(fill);
            pixels.push(Color32::from_white_alpha((v * 255.0) as u8));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// Draws an app icon in the chosen style inside `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, tex: &TextureHandle, p: &Palette) {
    let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
    match STYLE.load(Ordering::Relaxed) {
        1 => {
            let r = rect.shrink(rect.width() * 0.02);
            painter.rect_filled(r, CornerRadius::same((r.width() * 0.3) as u8), p.container_highest);
            painter.image(tex.id(), Rect::from_center_size(r.center(), r.size() * 0.66), uv, Color32::WHITE);
        }
        3 => {
            // ChromeOS / One UI style: each app keeps its own colour on a
            // squircle plate that is a soft tone of that colour, lifted by a
            // gentle gradient and a highlight along the top.
            let r = rect.shrink(rect.width() * 0.02);
            let tint = tint_for(tex);
            let dark = p.surface.r() < 128;
            let base = if dark { mixc(p.container_highest, tint, 0.34) } else { mixc(Color32::WHITE, tint, 0.2) };
            let top = if dark { mixc(base, Color32::WHITE, 0.1) } else { mixc(base, Color32::WHITE, 0.55) };
            let radius = CornerRadius::same((r.width() * 0.32) as u8);
            painter.rect_filled(r.translate(egui::vec2(0.0, r.height() * 0.025)), radius, Color32::from_black_alpha(if dark { 70 } else { 28 }));
            painter.rect_filled(r, radius, base);
            // The lighter top half, as a rounded cap.
            let cap = Rect::from_min_max(r.min, Pos2::new(r.max.x, r.min.y + r.height() * 0.55));
            painter.rect_filled(cap.shrink(r.width() * 0.01), CornerRadius { nw: radius.nw, ne: radius.ne, sw: (r.width() * 0.2) as u8, se: (r.width() * 0.2) as u8 }, top.gamma_multiply(0.55));
            painter.rect_stroke(r, radius, egui::Stroke::new(1.0, Color32::from_white_alpha(if dark { 22 } else { 90 })), egui::StrokeKind::Inside);
            painter.image(tex.id(), Rect::from_center_size(r.center(), r.size() * 0.64), uv, Color32::WHITE);
        }
        2 => {
            let r = rect.shrink(rect.width() * 0.02);
            painter.circle_filled(r.center(), r.width() / 2.0, p.primary_container);
            match mask_for(tex) {
                Some(m) => painter.image(m.id(), Rect::from_center_size(r.center(), r.size() * 0.6), uv, p.on_primary_container),
                None => painter.image(tex.id(), Rect::from_center_size(r.center(), r.size() * 0.6), uv, Color32::WHITE),
            };
        }
        _ => {
            painter.image(tex.id(), rect, uv, Color32::WHITE);
        }
    }
}
