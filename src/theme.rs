//! Material You: the wallpaper's dominant colour seeds Google's Material
//! Color Utilities, and the resulting roles drive every colour in the app.

use eframe::egui::{self, Color32};
use material_colors::{color::Argb, image::{FilterType, Image, ImageReader}, scheme::Scheme, theme::ThemeBuilder};
use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};

#[derive(Clone, Copy)]
pub struct Palette {
    pub surface: Color32,
    pub container: Color32,
    pub container_high: Color32,
    pub on_surface: Color32,
    pub on_variant: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub tertiary: Color32,
    pub outline: Color32,
    pub container_low: Color32,
    pub container_highest: Color32,
    pub secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,
    pub error: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
    pub outline_variant: Color32,
}

fn c(a: Argb) -> Color32 {
    Color32::from_rgb(a.red, a.green, a.blue)
}

fn role(s: &Scheme) -> Palette {
    Palette {
        surface: c(s.surface),
        container: c(s.surface_container),
        container_high: c(s.surface_container_high),
        on_surface: c(s.on_surface),
        on_variant: c(s.on_surface_variant),
        primary: c(s.primary),
        on_primary: c(s.on_primary),
        primary_container: c(s.primary_container),
        on_primary_container: c(s.on_primary_container),
        tertiary: c(s.tertiary),
        outline: c(s.outline),
        container_low: c(s.surface_container_low),
        container_highest: c(s.surface_container_highest),
        secondary: c(s.secondary),
        secondary_container: c(s.secondary_container),
        on_secondary_container: c(s.on_secondary_container),
        tertiary_container: c(s.tertiary_container),
        on_tertiary_container: c(s.on_tertiary_container),
        error: c(s.error),
        error_container: c(s.error_container),
        on_error_container: c(s.on_error_container),
        outline_variant: c(s.outline_variant),
    }
}

fn wallpaper_path() -> Option<String> {
    let mut buf = [0u16; 520];
    // SAFETY: buffer length matches the size passed.
    unsafe {
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr().cast()), Default::default()).ok()?;
    }
    let len = buf.iter().position(|&x| x == 0)?;
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// The wallpaper's seed colour. Decoded here because `ImageReader::open`
/// panics on a bad file.
pub fn wallpaper_seed() -> Option<Argb> {
    let img = image::ImageReader::open(wallpaper_path()?).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let mut img = Image::new(img.into_rgba8());
    img.resize(128, 128, FilterType::Triangle);
    Some(ImageReader::extract_color(&img))
}

/// Seed colour of an encoded image (album art tints the media card).
pub fn image_seed(bytes: &[u8]) -> Option<Argb> {
    let img = image::load_from_memory(bytes).ok()?;
    let mut img = Image::new(img.into_rgba8());
    img.resize(64, 64, FilterType::Triangle);
    Some(ImageReader::extract_color(&img))
}

pub const BASELINE: Argb = Argb { alpha: 255, red: 0x67, green: 0x50, blue: 0xA4 };

/// Light and dark palettes for a seed (Tonal Spot, Android's default).
pub fn palettes(seed: Argb) -> (Palette, Palette) {
    palettes_styled(seed, "tonal")
}

/// Light and dark palettes for a seed in one of Android's wallpaper styles.
pub fn palettes_styled(seed: Argb, style: &str) -> (Palette, Palette) {
    use material_colors::dynamic_color::Variant;
    let variant = match style {
        "vibrant" => Variant::Vibrant,
        "expressive" => Variant::Expressive,
        "neutral" => Variant::Neutral,
        "monochrome" => Variant::Monochrome,
        "fruit" => Variant::FruitSalad,
        "rainbow" => Variant::Rainbow,
        _ => Variant::TonalSpot,
    };
    let t = ThemeBuilder::with_source(seed).variant(variant).build();
    (role(&t.schemes.light), role(&t.schemes.dark))
}

/// The colour presets offered next to "Wallpaper" (Pixel-like seeds).
pub const PRESETS: [(&str, u32); 7] = [
    ("Lavender", 0x6750A4),
    ("Ocean", 0x1B6EF3),
    ("Teal", 0x00897B),
    ("Forest", 0x3F8F3A),
    ("Amber", 0xF29F05),
    ("Coral", 0xF4511E),
    ("Rose", 0xD81B60),
];

pub fn argb(rgb: u32) -> Argb {
    Argb { alpha: 255, red: (rgb >> 16) as u8, green: (rgb >> 8) as u8, blue: rgb as u8 }
}

/// The seed for a configured source: the wallpaper, or "#RRGGBB".
pub fn seed_for(source: &str, wallpaper: Option<Argb>) -> Argb {
    source
        .strip_prefix('#')
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map(argb)
        .unwrap_or_else(|| wallpaper.unwrap_or(BASELINE))
}

/// Applies a palette to egui's style.
pub fn apply(ctx: &egui::Context, p: &Palette, dark: bool) {
    ctx.set_visuals(visuals(p, dark));
}

/// The same style as a value, for a surface that keeps its own light or dark.
pub fn visuals(p: &Palette, dark: bool) -> egui::Visuals {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.container;
    v.override_text_color = Some(p.on_surface);
    v.widgets.noninteractive.bg_fill = p.container;
    v.widgets.inactive.bg_fill = p.container_high;
    v.widgets.hovered.bg_fill = p.primary_container;
    v.widgets.active.bg_fill = p.primary_container;
    v.selection.bg_fill = p.primary;
    // egui frames windows and panels with a stroke; Monet draws its own edges.
    v.window_stroke = egui::Stroke::NONE;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
    v
}

pub fn is_dark_mode() -> bool {
    use windows::Win32::System::Registry::*;
    let mut data = 1u32;
    let mut size = 4u32;
    // SAFETY: out-pointers are live locals.
    unsafe {
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            windows::core::w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            windows::core::w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some((&mut data as *mut u32).cast()),
            Some(&mut size),
        );
        r.is_ok() && data == 0
    }
}

impl Palette {
    /// A quiet fill for placeholders.
    pub fn secondary_fill(&self) -> Color32 {
        self.container_high
    }
}

/// Fonts: Segoe UI Variable (Windows 11's variable UI face) for text, its
/// Semibold cut as the "medium" family and Bold as "bold" for emphasis, and
/// Windows' icon font (Segoe Fluent Icons, or MDL2 on Windows 10) as "icons".
pub fn install_fonts(ctx: &egui::Context) {
    use std::sync::Arc;
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let read = |f: &str| std::fs::read(format!(r"{windir}\Fonts\{f}")).ok();
    let mut fonts = egui::FontDefinitions::default();
    let mut add = |fonts: &mut egui::FontDefinitions, name: &str, files: &[&str]| -> bool {
        for f in files {
            if let Some(bytes) = read(f) {
                fonts.font_data.insert(name.into(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let text = add(&mut fonts, "text", &["SegUIVar.ttf", "segoeui.ttf"]);
    let medium = add(&mut fonts, "medium", &["seguisb.ttf", "segoeui.ttf"]);
    let bold = add(&mut fonts, "bold", &["segoeuib.ttf", "seguisb.ttf"]);
    let icons = add(&mut fonts, "icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let symbols = add(&mut fonts, "symbols", &["seguisym.ttf"]);
    // Emoji outlines (one colour; egui draws no colour glyphs).
    let emoji = add(&mut fonts, "emoji", &["seguiemj.ttf"]);
    let base: Vec<String> = fonts.families.get(&egui::FontFamily::Proportional).cloned().unwrap_or_default();
    let mut chain = |first: Option<&str>| -> Vec<String> {
        let mut v: Vec<String> = first.into_iter().map(str::to_owned).collect();
        v.extend(base.iter().cloned());
        if symbols {
            v.push("symbols".into());
        }
        if emoji {
            v.push("emoji".into());
        }
        v
    };
    let text_chain = chain(text.then_some("text"));
    let medium_chain = chain(medium.then_some("medium"));
    let bold_chain = chain(bold.then_some("bold"));
    fonts.families.insert(egui::FontFamily::Proportional, text_chain);
    fonts.families.insert(egui::FontFamily::Name("medium".into()), medium_chain);
    fonts.families.insert(egui::FontFamily::Name("bold".into()), bold_chain);
    fonts.families.insert(egui::FontFamily::Name("icons".into()), if icons { vec!["icons".into()] } else { vec![] });
    ctx.set_fonts(fonts);
}
