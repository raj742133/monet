//! The three surfaces: the dock (this is the main window), the dynamic island
//! and the notification panel (each its own always-on-top window).

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Id, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, ViewportBuilder, ViewportCommand, ViewportId};

use crate::{
    apps::{self, Entry},
    media::{Cmd, Media},
    notifications::Notifications,
    shell,
    theme::{self, Palette},
    ytm::Track,
};

pub const DOCK_H: f32 = 118.0;
pub const DOCK_MAX_W: f32 = 1100.0;
const ICON: f32 = 46.0;
const SLOT: f32 = 58.0;
const MAGNIFY: f32 = 0.55;

type PaletteSlot = Arc<Mutex<Option<(Palette, Palette)>>>;

pub struct App {
    pins: Vec<PathBuf>,
    entries: Vec<Entry>,
    last_refresh: Instant,
    icons: HashMap<PathBuf, Option<TextureHandle>>,
    palettes: (Palette, Palette),
    pending_palette: PaletteSlot,
    dark: bool,
    media: Media,
    notes: Notifications,
    system: crate::system::System,
    panel_open: bool,
    panel_focused: bool,
    launcher: Launcher,
    panel_opened_at: Instant,
    island: Island,
    covers: (u64, Option<TextureHandle>),
    hide_taskbar: bool,
    last_raise: Instant,
    autoplay: Option<String>,
}

#[derive(Default)]
struct Launcher {
    open: bool,
    opened_at: Option<Instant>,
    was_focused: bool,
    query: String,
    selected: usize,
    items: Vec<crate::launcher::AppItem>,
    scanned: bool,
}

struct Island {
    expanded: bool,
    left_at: Option<Instant>,
    query: String,
    sent_query: String,
    results_open: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, hide_taskbar: bool) -> Self {
        let ctx = cc.egui_ctx.clone();
        let wake = {
            let ctx = ctx.clone();
            move || ctx.request_repaint()
        };
        let base = theme::palettes(theme::wallpaper_seed().unwrap_or(theme::BASELINE));
        let pending: PaletteSlot = Arc::new(Mutex::new(None));
        watch_wallpaper(pending.clone(), ctx.clone());
        crate::hook::start(ctx.clone());
        let dark = theme::is_dark_mode();
        theme::install_fonts(&ctx);
        theme::apply(&ctx, if dark { &base.1 } else { &base.0 }, dark);
        Self {
            pins: apps::load_config().pins,
            entries: Vec::new(),
            last_refresh: Instant::now() - Duration::from_secs(10),
            icons: HashMap::new(),
            palettes: base,
            pending_palette: pending,
            dark,
            media: Media::start(wake.clone()),
            system: crate::system::System::start(wake.clone()),
            notes: Notifications::start(wake),
            panel_open: std::env::var_os("MONET_PANEL").is_some(),
            panel_focused: false,
            launcher: Launcher::default(),
            panel_opened_at: Instant::now(),
            island: Island { expanded: std::env::var_os("MONET_ISLAND").is_some(), left_at: None, query: String::new(), sent_query: String::new(), results_open: false },
            covers: (0, None),
            hide_taskbar,
            last_raise: Instant::now() - Duration::from_secs(10),
            autoplay: None,
        }
    }

    fn pal(&self) -> Palette {
        if self.dark { self.palettes.1 } else { self.palettes.0 }
    }

    fn icon(&mut self, ctx: &egui::Context, exe: &PathBuf) -> Option<TextureHandle> {
        self.icons
            .entry(exe.clone())
            .or_insert_with(|| apps::icon(exe).map(|img| ctx.load_texture(exe.to_string_lossy(), img, egui::TextureOptions::LINEAR)))
            .clone()
    }
}

/// Re-reads the wallpaper's colours whenever the wallpaper file changes.
fn watch_wallpaper(slot: PaletteSlot, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut last: Option<String> = None;
        loop {
            std::thread::sleep(Duration::from_secs(5));
            let stamp = wallpaper_stamp();
            if stamp != last {
                last = stamp;
                let seed = theme::wallpaper_seed().unwrap_or(theme::BASELINE);
                if let Ok(mut s) = slot.lock() {
                    *s = Some(theme::palettes(seed));
                }
                ctx.request_repaint();
            }
        }
    });
}

fn wallpaper_stamp() -> Option<String> {
    let dir = std::env::var_os("APPDATA")?;
    let file = std::path::Path::new(&dir).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    let modified = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
    Some(format!("{modified:?}"))
}

impl eframe::App for App {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.hide_taskbar {
            shell::set_taskbar_autohide(false);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.dock(ui);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(p) = self.pending_palette.lock().ok().and_then(|mut s| s.take()) {
            self.palettes = p;
        }
        let dark = theme::is_dark_mode();
        self.dark = dark;
        theme::apply(ctx, &self.pal(), dark);
        if self.last_refresh.elapsed() > Duration::from_millis(800) {
            self.entries = apps::entries(&self.pins);
            self.last_refresh = Instant::now();
        }
        ctx.request_repaint_after(Duration::from_millis(800));

        if self.last_raise.elapsed() > Duration::from_secs(1) {
            shell::raise_all();
            self.last_raise = Instant::now();
        }
        // Test hook: MONET_AUTOPLAY="query" searches YouTube Music and plays the first hit.
        if let Ok(q) = std::env::var("MONET_AUTOPLAY") {
            match self.autoplay.as_deref() {
                None => {
                    self.media.send(Cmd::Search(q));
                    self.autoplay = Some("searching".into());
                }
                Some("searching") => {
                    let res = self.media.search.lock().map(|s| s.results.clone()).unwrap_or_default();
                    if !res.is_empty() {
                        self.media.send(Cmd::Play(res, 0));
                        self.autoplay = Some("playing".into());
                    }
                }
                _ => {}
            }
        }
        if crate::hook::take_tap() {
            self.toggle_launcher();
        }
        self.island(ctx);
        if self.launcher.open {
            self.launcher(ctx);
        }
        if self.panel_open {
            self.panel(ctx);
        }
    }
}

/// Screen size in egui points (the shell reports physical pixels).
fn screen(ctx: &egui::Context) -> (f32, f32) {
    let (w, h) = shell::screen_size();
    let ppp = ctx.pixels_per_point().max(0.5);
    (w / ppp, h / ppp)
}

fn pill(ui: &egui::Ui, rect: Rect, fill: Color32, radius: f32) {
    ui.painter().rect_filled(rect, CornerRadius::same(radius as u8), fill);
}

impl App {
    fn dock(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        let ctx = &ctx;
        let p = self.pal();
        let n = self.entries.len();
        let width = (n as f32 * SLOT + SLOT + 40.0).min(DOCK_MAX_W);
        let (sw, sh) = screen(ctx);
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(width, DOCK_H)));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new((sw - width) / 2.0, sh - DOCK_H - 4.0)));

        ctx.send_viewport_cmd(ViewportCommand::WindowLevel(egui::WindowLevel::AlwaysOnTop));
        let mut activate: Option<usize> = None;
        let mut toggle_pin: Option<usize> = None;
        let mut bell = false;
        let counts = self.notification_counts();
        {
            let ui = &mut *root;
            let area = ui.max_rect();
            let bar_h = ICON + 22.0;
            let bar = Rect::from_min_max(Pos2::new(area.left() + 6.0, area.bottom() - bar_h - 6.0), Pos2::new(area.right() - 6.0, area.bottom() - 6.0));
            pill(ui, bar, p.container.gamma_multiply(0.94), 26.0);
            ui.painter().rect_stroke(bar, CornerRadius::same(26), Stroke::new(1.0, p.outline.gamma_multiply(0.35)), egui::StrokeKind::Inside);

            let pointer = ui.input(|i| i.pointer.hover_pos());
            let slots = n + 1;
            let start_x = bar.center().x - slots as f32 * SLOT / 2.0;
            for i in 0..slots {
                let cx = start_x + (i as f32 + 0.5) * SLOT;
                let near = pointer.map_or(0.0, |pt| {
                    if pt.y < bar.top() - 30.0 { 0.0 } else { (1.0 - ((pt.x - cx).abs() / (SLOT * 2.2))).max(0.0) }
                });
                let scale = 1.0 + MAGNIFY * near * near;
                let size = ICON * scale;
                let rect = Rect::from_center_size(Pos2::new(cx, bar.bottom() - 12.0 - size / 2.0 - 2.0), Vec2::splat(size));
                let id = Id::new(("slot", i));
                let resp = ui.interact(rect, id, Sense::click());
                if i == n {
                    // Notification bell, always last.
                    let on = self.panel_open;
                    let fill = if on { p.primary } else { p.primary_container };
                    let ink = if on { p.on_primary } else { p.on_primary_container };
                    let r = Rect::from_center_size(rect.center(), Vec2::splat(size * 0.86));
                    ui.painter().rect_filled(r, CornerRadius::same((size * 0.3) as u8), fill);
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, "\u{EA8F}", icon_font(size * 0.42), ink);
                    let total: usize = self.notes.state.lock().map(|s| s.items.len()).unwrap_or(0);
                    if total > 0 {
                        dot(ui, r.right_top() + Vec2::new(-2.0, 4.0), total, &p);
                    }
                    if resp.clicked() {
                        bell = true;
                    }
                    resp.on_hover_text("Notifications");
                    continue;
                }
                let exe = self.entries[i].exe.clone();
                let tex = self.icon(ctx, &exe);
                let entry = &self.entries[i];
                match tex {
                    Some(t) => {
                        ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().rect_filled(rect, CornerRadius::same(12), p.primary_container);
                        let letter = entry.name.chars().next().unwrap_or('?').to_uppercase().to_string();
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, letter, FontId::proportional(size * 0.5), p.on_primary_container);
                    }
                }
                if !entry.windows.is_empty() {
                    ui.painter().circle_filled(Pos2::new(cx, bar.bottom() - 7.0), 2.6, p.primary);
                }
                let key = entry.name.to_lowercase();
                if let Some(&c) = counts.get(&key) {
                    dot(ui, rect.right_top() + Vec2::new(-3.0, 5.0), c, &p);
                }
                if resp.clicked() {
                    activate = Some(i);
                }
                resp.context_menu(|ui| {
                    if ui.button(if entry.pinned { "Unpin from dock" } else { "Pin to dock" }).clicked() {
                        toggle_pin = Some(i);
                        ui.close();
                    }
                });
                let label = if entry.windows.len() > 1 {
                    format!("{} ({} windows)", entry.name, entry.windows.len())
                } else {
                    entry.name.clone()
                };
                ui.interact(rect, id.with("tip"), Sense::hover()).on_hover_text(label);
            }
        }
        if let Some(i) = activate {
            apps::activate(&self.entries[i]);
            self.last_refresh = Instant::now() - Duration::from_secs(10);
        }
        if let Some(i) = toggle_pin {
            let exe = self.entries[i].exe.clone();
            if self.entries[i].pinned {
                self.pins.retain(|p| p != &exe);
            } else {
                self.pins.push(exe);
            }
            apps::save_config(&apps::Config { pins: self.pins.clone() });
            self.last_refresh = Instant::now() - Duration::from_secs(10);
        }
        if bell {
            self.panel_open = !self.panel_open;
            self.panel_opened_at = Instant::now();
        }
    }

    /// Unread notifications per app, keyed by lower-case app name.
    fn notification_counts(&self) -> HashMap<String, usize> {
        let mut map = HashMap::new();
        if let Ok(s) = self.notes.state.lock() {
            for it in &s.items {
                *map.entry(it.app.to_lowercase()).or_insert(0) += 1;
            }
        }
        // Match by app name: "Google Chrome" notifies a dock entry named "chrome".
        let names: Vec<String> = self.entries.iter().map(|e| e.name.to_lowercase()).collect();
        let mut out = HashMap::new();
        for (app, c) in map {
            if app.chars().count() < 3 {
                continue;
            }
            for n in &names {
                if n.chars().count() < 3 {
                    continue;
                }
                if app.contains(n.as_str()) || n.contains(app.as_str()) {
                    *out.entry(n.clone()).or_insert(0) += c;
                }
            }
        }
        out
    }

    fn island(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let (sw, _) = screen(ctx);
        let now = self.media.now.lock().map(|n| n.clone()).unwrap_or_default();
        let (collapsed_w, collapsed_h) = if now.active { (250.0, 38.0) } else { (150.0, 36.0) };
        let (full_w, full_h) = (400.0, if self.island.results_open { 380.0 } else { 178.0 });
        let target = if self.island.expanded { 1.0 } else { 0.0 };
        let t = ctx.animate_value_with_time(Id::new("island_t"), target, 0.22);
        let ease = t * t * (3.0 - 2.0 * t);
        let w = collapsed_w + (full_w - collapsed_w) * ease;
        let h = collapsed_h + (full_h - collapsed_h) * ease;

        let mut send: Vec<Cmd> = Vec::new();
        let mut hovered = false;
        let mut toggle = false;
        let builder = ViewportBuilder::default()
            .with_title("Monet island")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([(sw - w) / 2.0, 6.0]);
        let covers = &mut self.covers;
        let island = &mut self.island;
        let search = self.media.search.lock().map(|s| s.clone()).unwrap_or_default();
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-island"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            let ctx = &ctx;
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(Vec2::new(w, h)));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(Pos2::new((sw - w) / 2.0, 6.0)));
            if covers.0 != now.cover_id {
                covers.1 = now
                    .cover
                    .as_ref()
                    .and_then(|b| image::load_from_memory(b).ok())
                    .map(|im| {
                        let im = im.resize_to_fill(160, 160, image::imageops::FilterType::Triangle).to_rgba8();
                        ctx.load_texture("cover", egui::ColorImage::from_rgba_unmultiplied([160, 160], im.as_raw()), egui::TextureOptions::LINEAR)
                    });
                covers.0 = now.cover_id;
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect();
                let radius = (collapsed_h / 2.0 + (28.0 - collapsed_h / 2.0) * ease) as u8;
                ui.painter().rect_filled(r, CornerRadius::same(radius), Color32::BLACK);
                let bg = ui.interact(r, Id::new("island_bg"), Sense::click());
                hovered = bg.hovered() || ui.rect_contains_pointer(r);
                if bg.clicked() && !island.expanded {
                    toggle = true;
                }
                if ease < 0.5 {
                    // Collapsed: cover dot, title, equaliser or clock.
                    let ink = Color32::WHITE;
                    if now.active {
                        let txt = if now.artist.is_empty() { now.title.clone() } else { format!("{} · {}", now.title, now.artist) };
                        let clipped: String = txt.chars().take(24).collect();
                        ui.painter().text(Pos2::new(r.left() + 16.0, r.center().y), Align2::LEFT_CENTER, clipped, FontId::proportional(12.5), ink);
                        let time = ui.input(|i| i.time) as f32;
                        for k in 0..3 {
                            let hgt = if now.playing { 4.0 + 8.0 * ((time * 6.0 + k as f32 * 1.7).sin() * 0.5 + 0.5) } else { 4.0 };
                            let x = r.right() - 22.0 + k as f32 * 5.0;
                            ui.painter().rect_filled(Rect::from_center_size(Pos2::new(x, r.center().y), Vec2::new(3.0, hgt)), CornerRadius::same(2), p.primary);
                        }
                        if now.playing {
                            ctx.request_repaint();
                        }
                    } else {
                        let clock = clock_text();
                        ui.painter().text(r.center(), Align2::CENTER_CENTER, clock, FontId::proportional(13.0), ink);
                    }
                } else {
                    expanded_ui(ui, ctx, r, &p, &now, covers.1.as_ref(), island, &search, &mut send);
                }
            });
        });
        // Collapse once the pointer has been away a moment.
        if self.island.expanded {
            if hovered || ctx.input(|i| i.focused) && self.island.results_open && false {
                self.island.left_at = None;
            } else {
                let at = *self.island.left_at.get_or_insert_with(Instant::now);
                if at.elapsed() > Duration::from_millis(1400) && !self.island.query_focused(ctx) && std::env::var_os("MONET_ISLAND").is_none() {
                    self.island.expanded = false;
                    self.island.results_open = false;
                    self.island.left_at = None;
                }
            }
        }
        if toggle {
            self.island.expanded = true;
        }
        for c in send {
            self.media.send(c);
        }
        if self.island.query != self.island.sent_query {
            self.island.sent_query = self.island.query.clone();
            self.media.send(Cmd::Search(self.island.query.clone()));
            self.island.results_open = !self.island.query.trim().is_empty();
        }
    }

    fn toggle_launcher(&mut self) {
        if self.launcher.open {
            self.launcher.open = false;
            return;
        }
        if !self.launcher.scanned {
            self.launcher.items = crate::launcher::scan();
            self.launcher.scanned = true;
        }
        self.launcher.open = true;
        self.launcher.opened_at = Some(Instant::now());
        self.launcher.was_focused = false;
        self.launcher.query.clear();
        self.launcher.selected = 0;
        self.panel_open = false;
    }

    fn launcher(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let (w, h) = (760.0, 560.0);
        let opened_at = self.launcher.opened_at.unwrap_or_else(Instant::now);
        let mut launch: Option<PathBuf> = None;
        let mut close = false;
        let builder = ViewportBuilder::default()
            .with_title("Monet launcher")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([(sw - w) / 2.0, (sh - h) / 2.0 - 60.0]);
        let mut icons: Vec<(PathBuf, Option<TextureHandle>)> = Vec::new();
        let items = self.launcher.items.clone();
        let mut query = std::mem::take(&mut self.launcher.query);
        let mut selected = self.launcher.selected;
        let mut was_focused = self.launcher.was_focused;
        let mut icon_cache = std::mem::take(&mut self.icons);
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-launcher"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
            let focused = ctx.input(|i| i.viewport().focused == Some(true));
            if focused {
                was_focused = true;
            } else if opened_at.elapsed() < Duration::from_millis(1500) {
                ctx.send_viewport_cmd(ViewportCommand::Focus);
            } else if was_focused {
                close = true;
            }
            let hits = crate::launcher::filter(&items, &query);
            let cols = 6usize;
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                selected = (selected + 1).min(hits.len().saturating_sub(1));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                selected = selected.saturating_sub(1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                selected = (selected + cols).min(hits.len().saturating_sub(1));
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                selected = selected.saturating_sub(cols);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(item) = hits.get(selected)
            {
                launch = Some(item.path.clone());
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect().shrink(4.0);
                ui.painter().rect_filled(r, CornerRadius::same(36), p.surface);
                ui.painter().rect_stroke(r, CornerRadius::same(36), Stroke::new(1.0, p.outline.gamma_multiply(0.3)), egui::StrokeKind::Inside);
                let field = Rect::from_min_size(r.min + Vec2::new(24.0, 24.0), Vec2::new(r.width() - 48.0, 52.0));
                ui.painter().rect_filled(field, CornerRadius::same(26), p.container_high);
                let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field.shrink2(Vec2::new(20.0, 0.0))));
                let edit = child.add_sized(
                    Vec2::new(field.width() - 40.0, field.height()),
                    egui::TextEdit::singleline(&mut query).hint_text("Search apps").frame(egui::Frame::NONE).font(FontId::proportional(18.0)).vertical_align(egui::Align::Center),
                );
                edit.request_focus();
                if edit.changed() {
                    selected = 0;
                }
                let grid = Rect::from_min_max(Pos2::new(r.left() + 24.0, field.bottom() + 18.0), Pos2::new(r.right() - 24.0, r.bottom() - 20.0));
                let mut g = ui.new_child(egui::UiBuilder::new().max_rect(grid));
                let cell = Vec2::new(grid.width() / cols as f32, 108.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut g, |ui| {
                    let rows = hits.len().div_ceil(cols);
                    let origin = ui.cursor().min;
                    ui.allocate_space(Vec2::new(grid.width(), rows as f32 * cell.y));
                    let view = ui.clip_rect();
                    for (i, item) in hits.iter().enumerate() {
                        let (row, col) = (i / cols, i % cols);
                        let rect = Rect::from_min_size(origin + Vec2::new(col as f32 * cell.x, row as f32 * cell.y), cell).shrink(4.0);
                        if !rect.intersects(view) {
                            continue;
                        }
                        let resp = ui.interact(rect, Id::new(("app", i)), Sense::click());
                        if resp.hovered() {
                            selected = i;
                        }
                        if i == selected {
                            ui.painter().rect_filled(rect, CornerRadius::same(22), p.primary_container);
                            if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown) || i.key_pressed(egui::Key::ArrowUp)) {
                                ui.scroll_to_rect(rect, None);
                            }
                        }
                        let tex = icon_cache
                            .entry(item.path.clone())
                            .or_insert_with(|| apps::lnk_icon(&item.path).or_else(|| apps::icon(&item.path)).map(|img| ctx.load_texture(item.path.to_string_lossy(), img, egui::TextureOptions::LINEAR)))
                            .clone();
                        let irect = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + 36.0), Vec2::splat(44.0));
                        match tex {
                            Some(t) => {
                                ui.painter().image(t.id(), irect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                ui.painter().rect_filled(irect, CornerRadius::same(12), p.secondary_fill());
                            }
                        }
                        let color = if i == selected { p.on_primary_container } else { p.on_surface };
                        ui.painter().text(Pos2::new(rect.center().x, rect.top() + 74.0), Align2::CENTER_TOP, clip(&item.name, 15), FontId::proportional(12.5), color);
                        if resp.clicked() {
                            launch = Some(item.path.clone());
                        }
                    }
                    if hits.is_empty() {
                        ui.label(egui::RichText::new("No apps found").color(p.on_variant));
                    }
                });
            });
            icons.clear();
        });
        self.launcher.query = query;
        self.launcher.selected = selected;
        self.launcher.was_focused = was_focused;
        self.icons = icon_cache;
        if let Some(path) = launch {
            shell::open(&path.to_string_lossy());
            close = true;
        }
        if close {
            self.launcher.open = false;
        }
    }

    fn panel(&mut self, ctx: &egui::Context) {
        let p = self.pal();
        let (sw, sh) = screen(ctx);
        let (w, h) = (390.0, sh - 40.0);
        let snapshot = self.notes.state.lock().map(|s| s.clone()).unwrap_or_default();
        let mut close = false;
        let mut dismiss: Vec<u32> = Vec::new();
        let mut clear = false;
        let builder = ViewportBuilder::default()
            .with_title("Monet notifications")
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false)
            .with_inner_size([w, h])
            .with_position([sw - w - 8.0, 12.0]);
        let opened_at = self.panel_opened_at;
        let mut panel_focused = self.panel_focused;
        ctx.show_viewport_immediate(ViewportId::from_hash_of("monet-panel"), builder, |vui, _| {
            let ctx = vui.ctx().clone();
            let ctx = &ctx;
            if ctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
            // Click elsewhere closes it, as Android's shade does.
            let focused_now = ctx.input(|i| i.viewport().focused == Some(true));
            if focused_now {
                panel_focused = true;
            } else if panel_focused && opened_at.elapsed() > Duration::from_millis(500) {
                close = true;
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE).show(vui, |ui| {
                let r = ui.max_rect().shrink(4.0);
                ui.painter().rect_filled(r, CornerRadius::same(32), p.surface);
                let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(r.shrink(18.0)));
                inner.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(clock_text()).size(34.0).color(p.on_surface));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.add(egui::Button::new(egui::RichText::new("Clear all").color(p.on_primary_container)).fill(p.primary_container).corner_radius(16)).clicked() {
                                clear = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    quick_tiles(ui, &p, &self.system);
                    ui.add_space(12.0);
                    if !snapshot.allowed {
                        ui.label(egui::RichText::new("Allow notification access: Windows Settings > Privacy > Notifications.").color(p.on_variant));
                        if ui.button("Open settings").clicked() {
                            shell::open("ms-settings:privacy-notifications");
                        }
                    } else if snapshot.items.is_empty() {
                        ui.add_space(30.0);
                        ui.vertical_centered(|ui| ui.label(egui::RichText::new("No notifications").size(16.0).color(p.on_variant)));
                    }
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        for it in &snapshot.items {
                            let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 84.0), Sense::click());
                            ui.painter().rect_filled(rect, CornerRadius::same(24), p.container);
                            let c = rect.left_center() + Vec2::new(30.0, 0.0);
                            ui.painter().circle_filled(c, 18.0, p.primary_container);
                            let initial = it.app.chars().next().unwrap_or('?').to_uppercase().to_string();
                            ui.painter().text(c, Align2::CENTER_CENTER, initial, FontId::proportional(18.0), p.on_primary_container);
                            let x = rect.left() + 62.0;
                            ui.painter().text(Pos2::new(x, rect.top() + 14.0), Align2::LEFT_TOP, &it.app, FontId::proportional(11.5), p.on_variant);
                            ui.painter().text(Pos2::new(x, rect.top() + 32.0), Align2::LEFT_TOP, clip(&it.title, 34), FontId::proportional(14.5), p.on_surface);
                            ui.painter().text(Pos2::new(x, rect.top() + 54.0), Align2::LEFT_TOP, clip(&it.body.replace('\n', " "), 40), FontId::proportional(12.5), p.on_variant);
                            let x_rect = Rect::from_center_size(rect.right_top() + Vec2::new(-20.0, 20.0), Vec2::splat(24.0));
                            let xr = ui.interact(x_rect, Id::new(("dismiss", it.id)), Sense::click());
                            ui.painter().text(x_rect.center(), Align2::CENTER_CENTER, "\u{E711}", icon_font(12.0), p.on_variant);
                            if xr.clicked() {
                                dismiss.push(it.id);
                            }
                            let _ = resp;
                            ui.add_space(8.0);
                        }
                    });
                });
            });
        });
        for id in dismiss {
            self.notes.dismiss(id);
        }
        if clear {
            self.notes.clear();
        }
        self.panel_focused = panel_focused && !close;
        if close {
            self.panel_open = false;
        }
    }
}

impl Island {
    fn query_focused(&self, ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused().is_some()) && !self.query.is_empty()
    }
}

/// The Segoe icon font Windows ships (registered by `theme::install_fonts`).
fn icon_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("icons".into()))
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn clock_text() -> String {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    // SAFETY: plain query returning a struct.
    let t = unsafe { GetLocalTime() };
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

/// Android-style badge dot with the count.
fn dot(ui: &egui::Ui, at: Pos2, count: usize, p: &Palette) {
    let r = if count > 9 { 9.0 } else { 8.0 };
    ui.painter().circle_filled(at, r + 1.5, p.container);
    ui.painter().circle_filled(at, r, p.primary);
    ui.painter().text(at, Align2::CENTER_CENTER, if count > 9 { "9+".to_owned() } else { count.to_string() }, FontId::proportional(10.0), p.on_primary);
}

fn quick_tiles(ui: &mut egui::Ui, p: &Palette, sys: &crate::system::System) {
    use crate::system::Cmd as S;
    let st = sys.state.lock().map(|s| *s).unwrap_or_default();
    let full = ui.available_width();
    let gap = 8.0;
    // Toggle tiles: filled with the primary colour when on, as Android's are.
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
        let w = (full - gap) / 2.0;
        for (name, glyph, on, cmd) in [("Wi-Fi", "\u{E701}", st.wifi, S::ToggleWifi), ("Bluetooth", "\u{E702}", st.bluetooth, S::ToggleBluetooth)] {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 68.0), Sense::click());
            let active = on == Some(true);
            let fill = if active { p.primary } else { p.container_high };
            let ink = if active { p.on_primary } else { p.on_surface };
            ui.painter().rect_filled(rect, CornerRadius::same(if active { 34 } else { 22 }), fill);
            let c = rect.left_center() + Vec2::new(30.0, 0.0);
            ui.painter().circle_filled(c, 18.0, if active { p.on_primary.gamma_multiply(0.18) } else { p.primary_container });
            ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon_font(18.0), if active { p.on_primary } else { p.on_primary_container });
            ui.painter().text(rect.left_center() + Vec2::new(58.0, -9.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), ink);
            let sub = match on { Some(true) => "On", Some(false) => "Off", None => "Unavailable" };
            ui.painter().text(rect.left_center() + Vec2::new(58.0, 10.0), Align2::LEFT_CENTER, sub, FontId::proportional(11.5), ink.gamma_multiply(0.75));
            if resp.clicked() && on.is_some() {
                sys.send(cmd);
            }
        }
    });
    ui.add_space(gap);
    // Volume: a fat pill slider, the speaker icon mutes.
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(full, 56.0), Sense::click_and_drag());
    ui.painter().rect_filled(rect, CornerRadius::same(28), p.container_high);
    let level = if st.muted { 0.0 } else { st.volume };
    let track = Rect::from_min_max(rect.min, Pos2::new(rect.left() + 56.0 + (rect.width() - 56.0) * level, rect.bottom()));
    ui.painter().rect_filled(track, CornerRadius::same(28), p.primary);
    let icon = if st.muted || level == 0.0 { "\u{E74F}" } else if level < 0.34 { "\u{E992}" } else if level < 0.67 { "\u{E994}" } else { "\u{E995}" };
    ui.painter().text(rect.left_center() + Vec2::new(28.0, 0.0), Align2::CENTER_CENTER, icon, icon_font(20.0), p.on_primary);
    ui.painter().text(rect.right_center() - Vec2::new(18.0, 0.0), Align2::RIGHT_CENTER, format!("{}%", (st.volume * 100.0).round() as i32), FontId::proportional(12.0), if level > 0.9 { p.on_primary } else { p.on_variant });
    if let Some(pos) = resp.interact_pointer_pos() && (resp.dragged() || resp.clicked()) {
        if pos.x < rect.left() + 56.0 && resp.clicked() {
            sys.send(S::ToggleMute);
        } else {
            sys.send(S::Volume(((pos.x - rect.left() - 28.0) / (rect.width() - 56.0)).clamp(0.0, 1.0)));
        }
    }
    ui.add_space(gap);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
        let w = (full - gap * 2.0) / 3.0;
        let battery = st.battery.map_or("Battery".to_owned(), |b| format!("{b}%"));
        for (name, glyph, target) in [("Display", "\u{E706}", "ms-settings:display"), ("Focus", "\u{E708}", "ms-settings:quiethours"), (battery.as_str(), if st.charging { "\u{EBB5}" } else { "\u{EBAA}" }, "ms-settings:batterysaver")] {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 56.0), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::same(22), if resp.hovered() { p.primary_container } else { p.container_high });
            ui.painter().text(rect.left_center() + Vec2::new(22.0, 0.0), Align2::CENTER_CENTER, glyph, icon_font(17.0), p.on_primary_container);
            ui.painter().text(rect.left_center() + Vec2::new(40.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.5), p.on_surface);
            if resp.clicked() {
                shell::open(target);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn expanded_ui(ui: &mut egui::Ui, ctx: &egui::Context, r: Rect, p: &Palette, now: &crate::media::NowPlaying, cover: Option<&TextureHandle>, island: &mut Island, search: &crate::media::Search, send: &mut Vec<Cmd>) {
    let white = Color32::WHITE;
    let grey = Color32::from_gray(170);
    let art = Rect::from_min_size(r.min + Vec2::new(18.0, 18.0), Vec2::splat(84.0));
    match cover {
        Some(t) => {
            ui.painter().image(t.id(), art, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), white);
        }
        None => {
            ui.painter().rect_filled(art, CornerRadius::same(18), p.primary_container);
            ui.painter().text(art.center(), Align2::CENTER_CENTER, "\u{E8D6}", icon_font(34.0), p.on_primary_container);
        }
    }
    let tx = art.right() + 14.0;
    let (title, artist) = if now.active { (clip(&now.title, 26), clip(&now.artist, 30)) } else { ("Nothing playing".into(), "Search YouTube Music below".into()) };
    ui.painter().text(Pos2::new(tx, art.top() + 6.0), Align2::LEFT_TOP, title, FontId::proportional(17.0), white);
    ui.painter().text(Pos2::new(tx, art.top() + 30.0), Align2::LEFT_TOP, artist, FontId::proportional(13.0), grey);
    // Transport.
    let y = art.bottom() - 18.0;
    for (k, (glyph, cmd)) in [("\u{E892}", Cmd::Prev), (if now.playing { "\u{E769}" } else { "\u{E768}" }, Cmd::PlayPause), ("\u{E893}", Cmd::Next)].into_iter().enumerate() {
        let c = Pos2::new(tx + 22.0 + k as f32 * 54.0, y);
        let big = k == 1;
        let rect = Rect::from_center_size(c, Vec2::new(if big { 46.0 } else { 38.0 }, 34.0));
        let resp = ui.interact(rect, Id::new(("tr", k)), Sense::click());
        let fill = if big { p.primary } else if resp.hovered() { Color32::from_gray(60) } else { Color32::from_gray(38) };
        ui.painter().rect_filled(rect, CornerRadius::same(17), fill);
        ui.painter().text(c, Align2::CENTER_CENTER, glyph, icon_font(16.0), if big { p.on_primary } else { white });
        if resp.clicked() {
            send.push(cmd);
        }
    }
    // Search field.
    let field = Rect::from_min_size(Pos2::new(r.left() + 18.0, art.bottom() + 14.0), Vec2::new(r.width() - 36.0, 36.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(field));
    child.add_sized(field.size(), egui::TextEdit::singleline(&mut island.query).hint_text("Search YouTube Music").desired_width(field.width()).margin(Vec2::new(14.0, 8.0)).text_color(white));
    if island.results_open {
        let list = Rect::from_min_max(Pos2::new(r.left() + 14.0, field.bottom() + 8.0), Pos2::new(r.right() - 14.0, r.bottom() - 12.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical().show(&mut child, |ui| {
            if search.busy && search.results.is_empty() {
                ui.label(egui::RichText::new("Searching…").color(grey));
            }
            for (i, t) in search.results.iter().enumerate() {
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 44.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(14), Color32::from_gray(36));
                }
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 6.0), Align2::LEFT_TOP, clip(&t.title, 40), FontId::proportional(13.5), white);
                ui.painter().text(rect.left_top() + Vec2::new(12.0, 24.0), Align2::LEFT_TOP, clip(&t.artist, 44), FontId::proportional(11.5), grey);
                if resp.clicked() {
                    send.push(Cmd::Play(search.results.clone(), i));
                }
            }
        });
    }
    let _ = ctx;
    let _: Option<&Track> = None;
}
