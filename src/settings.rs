//! Monet's settings window: appearance, dock, island, music, shortcuts.

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Vec2};

use crate::{
    library,
    shade::{bold, chips, medium, mix, section, text},
    theme::Palette,
};

pub const PAGES: [(&str, &str); 6] = [
    ("\u{E790}", "Appearance"),
    ("\u{E7F4}", "Dock"),
    ("\u{E8A5}", "Island"),
    ("\u{E8D6}", "Music"),
    ("\u{E765}", "Shortcuts"),
    ("\u{E946}", "About"),
];

pub struct Values<'a> {
    pub autohide: &'a str,
    pub island_autohide: bool,
    pub claude_activity: bool,
    pub library: &'a library::State,
}

#[derive(Default)]
pub struct Out {
    pub look_changed: bool,
    pub autohide: Option<String>,
    pub island_autohide: Option<bool>,
    pub claude_activity: Option<bool>,
    pub reset_island: bool,
    pub unhide_apps: bool,
    pub lib: Vec<library::Cmd>,
    pub windows_settings: bool,
}

fn toggle(ui: &mut egui::Ui, p: &Palette, title: &str, sub: &str, on: bool) -> bool {
    let (row, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 74.0), Sense::click());
    ui.painter().text(row.left_top() + Vec2::new(4.0, 12.0), Align2::LEFT_TOP, title, medium(14.0), p.on_surface);
    let galley = ui.painter().layout(sub.to_owned(), text(12.0), p.on_variant, row.width() - 100.0);
    ui.painter().galley(row.left_top() + Vec2::new(4.0, 32.0), galley, p.on_variant);
    let t = crate::motion::spring(ui.ctx(), Id::new(("tg", title)), if on { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
    let track = Rect::from_center_size(Pos2::new(row.right() - 36.0, row.center().y), Vec2::new(52.0, 30.0));
    ui.painter().rect_filled(track, CornerRadius::same(15), mix(p.container_highest, p.primary, t));
    let knob = Pos2::new(track.left() + 15.0 + 22.0 * t, track.center().y);
    ui.painter().circle_filled(knob, 8.0 + 3.0 * t, mix(p.on_variant, p.on_primary, t));
    resp.clicked()
}

fn button(ui: &mut egui::Ui, p: &Palette, label: &str, primary: bool) -> bool {
    let b = egui::Button::new(egui::RichText::new(label).font(medium(13.0)).color(if primary { p.on_primary } else { p.on_surface }))
        .fill(if primary { p.primary } else { p.container_highest })
        .corner_radius(20)
        .min_size(Vec2::new(0.0, 40.0));
    ui.add(b).clicked()
}

/// The whole window's contents. `page` is the selected sidebar entry.
pub fn show(ui: &mut egui::Ui, p: &Palette, page: &mut u8, look: &mut crate::ui::Look, wall: Option<material_colors::color::Argb>, v: &Values) -> Out {
    let mut out = Out::default();
    let full = ui.max_rect();
    ui.painter().rect_filled(full, CornerRadius::ZERO, p.surface);
    let side = Rect::from_min_max(full.min, Pos2::new(full.left() + 210.0, full.bottom()));
    ui.painter().rect_filled(side, CornerRadius::ZERO, p.container_low);
    let logo = ui.ctx().data_mut(|d| d.get_temp::<egui::TextureHandle>(egui::Id::new("monet-logo")));
    let logo = logo.unwrap_or_else(|| {
        let ic = crate::ui::app_icon();
        let t = ui.ctx().load_texture("monet-logo", egui::ColorImage::from_rgba_unmultiplied([ic.width as usize, ic.height as usize], &ic.rgba), egui::TextureOptions::LINEAR);
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("monet-logo"), t.clone()));
        t
    });
    egui::Image::new(&logo).paint_at(ui, Rect::from_center_size(side.left_top() + Vec2::new(40.0, 28.0), Vec2::splat(32.0)));
    ui.painter().text(side.left_top() + Vec2::new(64.0, 28.0), Align2::LEFT_CENTER, "Monet", bold(22.0), p.on_surface);
    for (i, (glyph, name)) in PAGES.iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(side.left() + 12.0, side.top() + 64.0 + i as f32 * 48.0), Vec2::new(side.width() - 24.0, 42.0));
        let resp = ui.interact(rect, Id::new(("set-page", i)), Sense::click());
        let on = *page as usize == i;
        let t = crate::motion::spring(ui.ctx(), Id::new(("set-page-on", i)), if on { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
        let fill = mix(if resp.hovered() { p.container } else { Color32::TRANSPARENT }, p.secondary_container, t);
        ui.painter().rect_filled(rect, CornerRadius::same(21), fill);
        ui.painter().text(rect.left_center() + Vec2::new(20.0, 0.0), Align2::CENTER_CENTER, *glyph, crate::shade::icon(15.0), mix(p.on_variant, p.on_secondary_container, t));
        ui.painter().text(rect.left_center() + Vec2::new(42.0, 0.0), Align2::LEFT_CENTER, *name, medium(14.0), mix(p.on_surface, p.on_secondary_container, t));
        if resp.clicked() {
            *page = i as u8;
        }
    }
    let content = Rect::from_min_max(Pos2::new(side.right() + 28.0, full.top() + 20.0), Pos2::new(full.right() - 28.0, full.bottom() - 12.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(content));
    let ui = &mut child;
    ui.painter().text(content.left_top() + Vec2::new(0.0, 14.0), Align2::LEFT_CENTER, PAGES[*page as usize].1, bold(24.0), p.on_surface);
    ui.add_space(40.0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("set-scroll", *page)).show(ui, |ui| {
        ui.set_max_width(ui.available_width() - 14.0);
        match *page {
            0 => {
                let o = crate::shade::settings_body(ui, p, look, v.autohide, wall, true);
                out.look_changed = o.look_changed;
                out.windows_settings = o.windows_settings;
            }
            1 => {
                section(ui, p, "Dock visibility");
                if let Some(a) = chips(ui, p, &[("smart", "Hide when covered"), ("always", "Auto-hide"), ("never", "Always show")], v.autohide, "set-dock") {
                    out.autohide = Some(a);
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Smart hides the dock only while a window covers it. Push the pointer to the bottom edge to bring it back.").font(text(12.0)).color(p.on_variant));
                section(ui, p, "Startup");
                if toggle(ui, p, "Start with Windows", "Monet starts by itself when you sign in to Windows.", autostart::enabled()) {
                    autostart::set(!autostart::enabled());
                }
                section(ui, p, "App drawer");
                ui.label(egui::RichText::new("Right-click an app in the drawer to remove it from the list.").font(text(12.0)).color(p.on_variant));
                ui.add_space(8.0);
                if button(ui, p, "Bring back hidden apps", false) {
                    out.unhide_apps = true;
                }
            }
            2 => {
                if toggle(ui, p, "Hide when idle", "The island appears for music, timers and notifications, and when you rest the pointer on the top edge.", v.island_autohide) {
                    out.island_autohide = Some(!v.island_autohide);
                }
                if toggle(ui, p, "Show Claude activity", "Which project Claude Code is working on, how long it has run, and a notice when it finishes.", v.claude_activity) {
                    out.claude_activity = Some(!v.claude_activity);
                }
                ui.add_space(10.0);
                ui.label(egui::RichText::new("Drag the island sideways to move it out of the way of browser tabs. It remembers the spot.").font(text(12.0)).color(p.on_variant));
                ui.add_space(10.0);
                if button(ui, p, "Centre the island", false) {
                    out.reset_island = true;
                }
            }
            3 => {
                use library::Status;
                section(ui, p, "YouTube Music library");
                let (msg, signed_in) = match &v.library.status {
                    Status::Ready => ("Signed in. Liked songs, playlists and history are in the island's library button.", true),
                    Status::Loading => ("Working…", false),
                    Status::Failed(e) => (e.as_str(), false),
                    _ => ("Not signed in.", false),
                };
                ui.label(egui::RichText::new(msg).font(text(13.0)).color(p.on_surface));
                ui.add_space(12.0);
                if signed_in {
                    if button(ui, p, "Sign out", false) {
                        out.lib.push(library::Cmd::SignOut);
                    }
                } else if matches!(v.library.status, Status::Loading) {
                    ui.label(egui::RichText::new("Finish signing in in the browser window that opened.").font(text(12.5)).color(p.primary));
                } else if button(ui, p, "Sign in with Google", true) {
                    out.lib.push(library::Cmd::SignIn);
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("A browser window opens at music.youtube.com. Sign in there yourself; Monet never sees your password.").font(text(12.0)).color(p.on_variant));
            }
            4 => {
                for (keys, what) in [
                    ("Win", "Launcher and app search"),
                    ("Win + N", "Notification shade"),
                    ("Win + Shift + S", "Screenshot (Windows)"),
                    ("; then a word", "Text snippets in the launcher"),
                    (":", "Emoji picker in the launcher"),
                    ("snap …", "Snap the last window to a layout"),
                    ("Esc", "Close any Monet panel"),
                ] {
                    let (row, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 40.0), Sense::hover());
                    ui.painter().text(row.left_center() + Vec2::new(4.0, 0.0), Align2::LEFT_CENTER, keys, medium(13.5), p.primary);
                    ui.painter().text(row.left_center() + Vec2::new(190.0, 0.0), Align2::LEFT_CENTER, what, text(13.0), p.on_surface);
                }
            }
            _ => {
                ui.label(egui::RichText::new("Monet — a Material You shell for Windows: dock, dynamic island, shade and launcher, written in Rust.").font(text(13.5)).color(p.on_surface));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).font(text(12.5)).color(p.on_variant));
            }
        }
    });
    out
}


/// Start with Windows: the per-user Run key.
mod autostart {
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::{os::windows::process::CommandExt, process::Command};

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    /// 0 = not read yet, 1 = off, 2 = on.
    static CACHE: AtomicU8 = AtomicU8::new(0);

    fn reg(args: &[&str]) -> bool {
        Command::new("reg").args(args).creation_flags(0x0800_0000).output().is_ok_and(|o| o.status.success())
    }

    pub fn enabled() -> bool {
        if CACHE.load(Ordering::Relaxed) == 0 {
            let on = reg(&["query", KEY, "/v", "Monet"]);
            CACHE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
        }
        CACHE.load(Ordering::Relaxed) == 2
    }

    pub fn set(on: bool) {
        let ok = if on {
            let Ok(exe) = std::env::current_exe() else { return };
            reg(&["add", KEY, "/v", "Monet", "/t", "REG_SZ", "/d", &format!("\"{}\"", exe.display()), "/f"])
        } else {
            reg(&["delete", KEY, "/v", "Monet", "/f"])
        };
        if ok {
            CACHE.store(if on { 2 } else { 1 }, Ordering::Relaxed);
        }
    }
}
