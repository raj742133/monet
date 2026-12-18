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
static MASKS: Mutex<Option<HashMap<TextureId, TextureHandle>>> = Mutex::new(None);

pub fn set(style: &str) {
    STYLE.store(
        match style {
            "squircle" => 1,
            "themed" => 2,
            _ => 0,
        },
        Ordering::Relaxed,
    );
}

/// Loads an icon texture, plus its themed mask.
pub fn load(ctx: &egui::Context, name: &str, img: ColorImage) -> TextureHandle {
    let mask = mask_of(&img);
    let tex = ctx.load_texture(name, img, egui::TextureOptions::LINEAR);
    let m = ctx.load_texture(format!("{name}#mask"), mask, egui::TextureOptions::LINEAR);
    if let Ok(mut g) = MASKS.lock() {
        g.get_or_insert_with(HashMap::new).insert(tex.id(), m);
    }
    tex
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
