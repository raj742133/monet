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

pub const BASELINE: Argb = Argb { alpha: 255, red: 0x67, green: 0x50, blue: 0xA4 };

/// Light and dark palettes for a seed.
pub fn palettes(seed: Argb) -> (Palette, Palette) {
    let t = ThemeBuilder::with_source(seed).build();
    (role(&t.schemes.light), role(&t.schemes.dark))
}

/// Applies a palette to egui's style.
pub fn apply(ctx: &egui::Context, p: &Palette, dark: bool) {
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = p.container;
    v.override_text_color = Some(p.on_surface);
    v.widgets.noninteractive.bg_fill = p.container;
    v.widgets.inactive.bg_fill = p.container_high;
    v.widgets.hovered.bg_fill = p.primary_container;
    v.widgets.active.bg_fill = p.primary_container;
    v.selection.bg_fill = p.primary;
    ctx.set_visuals(v);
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

/// Registers Windows' own icon font (Segoe Fluent Icons, or MDL2 on Windows 10)
/// as the "icons" family, and Segoe UI Symbol as a fallback for ordinary text.
pub fn install_fonts(ctx: &egui::Context) {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    let mut fonts = egui::FontDefinitions::default();
    let mut icons = false;
    for file in ["SegoeIcons.ttf", "segmdl2.ttf"] {
        if let Ok(bytes) = std::fs::read(format!(r"{windir}\Fonts\{file}")) {
            fonts.font_data.insert("icons".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
            fonts.families.insert(egui::FontFamily::Name("icons".into()), vec!["icons".into()]);
            icons = true;
            break;
        }
    }
    if !icons {
        fonts.families.insert(egui::FontFamily::Name("icons".into()), vec![]);
    }
    if let Ok(bytes) = std::fs::read(format!(r"{windir}\Fonts\seguisym.ttf")) {
        fonts.font_data.insert("symbols".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        if let Some(f) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            f.push("symbols".into());
        }
    }
    ctx.set_fonts(fonts);
}
