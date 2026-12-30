//! Monet's settings window: appearance, dock, island, music, shortcuts.

use eframe::egui::{self, Align2, Color32, CornerRadius, Id, Pos2, Rect, Sense, Vec2};

use crate::{
    library,
    shade::{bold, chips, medium, mix, section, text},
    theme::Palette,
};

pub const PAGES: [(&str, &str); 7] = [
    ("\u{E790}", "Appearance"),
    ("\u{E7F4}", "Dock"),
    ("\u{E8A5}", "Island"),
    ("\u{E80F}", "Desktop"),
    ("\u{E8D6}", "Music"),
    ("\u{E765}", "Shortcuts"),
    ("\u{E946}", "About"),
];

pub struct Values<'a> {
    pub autohide: &'a str,
    pub island_autohide: bool,
    pub claude_activity: bool,
    /// Where the island sits: "left", "centre" or "right".
    pub island_place: &'a str,
    pub island_theme: &'a str,
    pub clock_style: &'a str,
    pub clock_seconds: bool,
    pub clock_24h: bool,
    pub library: &'a library::State,
    pub widgets: &'a [String],
    pub alt_tab: bool,
    pub check_updates: bool,
}

#[derive(Default)]
pub struct Out {
    pub look_changed: bool,
    pub autohide: Option<String>,
    pub island_autohide: Option<bool>,
    pub claude_activity: Option<bool>,
    pub island_place: Option<String>,
    pub island_theme: Option<String>,
    pub clock_style: Option<String>,
    pub clock_seconds: Option<bool>,
    pub clock_24h: Option<bool>,
    pub unhide_apps: bool,
    pub lib: Vec<library::Cmd>,
    pub windows_settings: bool,
    pub widgets: Option<Vec<String>>,
    pub tidy_widgets: bool,
    pub alt_tab: Option<bool>,
    pub check_updates: Option<bool>,
    pub tour: bool,
}

pub fn toggle(ui: &mut egui::Ui, p: &Palette, title: &str, sub: &str, on: bool) -> bool {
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

/// The app logo as a texture, made once.
pub fn logo(ctx: &egui::Context) -> egui::TextureHandle {
    let id = Id::new("monet-logo");
    if let Some(t) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return t;
    }
    let ic = crate::ui::app_icon();
    let t = ctx.load_texture("monet-logo", egui::ColorImage::from_rgba_unmultiplied([ic.width as usize, ic.height as usize], &ic.rgba), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}

/// The whole window's contents. `page` is the selected sidebar entry.
pub fn show(ui: &mut egui::Ui, p: &Palette, page: &mut u8, look: &mut crate::ui::Look, wall: Option<material_colors::color::Argb>, v: &Values) -> Out {
    let mut out = Out::default();
    let full = ui.max_rect();
    ui.painter().rect_filled(full, CornerRadius::ZERO, p.surface);
    let side = Rect::from_min_max(full.min, Pos2::new(full.left() + 210.0, full.bottom()));
    ui.painter().rect_filled(side, CornerRadius::ZERO, p.container_low);
    let logo = logo(ui.ctx());
    egui::Image::new(&logo).paint_at(ui, Rect::from_center_size(side.left_top() + Vec2::new(40.0, 28.0), Vec2::splat(32.0)));
    ui.painter().text(side.left_top() + Vec2::new(64.0, 28.0), Align2::LEFT_CENTER, "Monet", bold(22.0), p.on_surface);
    for (i, (glyph, name)) in PAGES.iter().enumerate() {
        let rect = Rect::from_min_size(Pos2::new(side.left() + 12.0, side.top() + 64.0 + i as f32 * 48.0), Vec2::new(side.width() - 24.0, 42.0));
        let resp = ui.interact(rect, Id::new(("set-page", i)), Sense::click());
        let on = *page as usize == i;
        let t = crate::motion::spring(ui.ctx(), Id::new(("set-page-on", i)), if on { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
        let fill = mix(if resp.hovered() { p.container } else { Color32::TRANSPARENT }, p.secondary_container, t);
        ui.painter().rect_filled(rect, CornerRadius::same(21), fill);
        let ink = mix(p.on_variant, p.on_secondary_container, t);
        let at = rect.left_center() + Vec2::new(20.0, 0.0);
        if *name == "Island" {
            // No glyph looks like it, so it is drawn: a pill at the top of a screen.
            ui.painter().rect_stroke(Rect::from_center_size(at, Vec2::new(16.0, 13.0)), CornerRadius::same(3), egui::Stroke::new(1.2, ink), egui::StrokeKind::Inside);
            ui.painter().rect_filled(Rect::from_center_size(at - Vec2::new(0.0, 2.5), Vec2::new(8.0, 3.0)), CornerRadius::same(2), ink);
        } else {
            ui.painter().text(at, Align2::CENTER_CENTER, *glyph, crate::shade::icon(15.0), ink);
        }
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
                ui.label(egui::RichText::new("The dock steps aside only while a window covers it. Push the pointer to the bottom edge to bring it back.").font(text(12.0)).color(p.on_variant));
                section(ui, p, "Startup");
                if toggle(ui, p, "Start with Windows", "Monet starts by itself when you sign in to Windows.", crate::autostart::enabled()) {
                    crate::autostart::set(!crate::autostart::enabled());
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
                section(ui, p, "Colour");
                if let Some(theme) = chips(ui, p, &[("dark", "Dark"), ("light", "Light"), ("system", "Match theme")], v.island_theme, "set-island-theme") {
                    out.island_theme = Some(theme);
                }
                ui.add_space(10.0);
                section(ui, p, "Position");
                if let Some(place) = chips(ui, p, &[("left", "Left corner"), ("centre", "Centre"), ("right", "Right corner")], v.island_place, "set-island") {
                    out.island_place = Some(place);
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Or drag the island anywhere along the top edge; it snaps into the corners and the centre.").font(text(12.0)).color(p.on_variant));
            }
            3 => {
                ui.label(egui::RichText::new("Widgets live on your wallpaper, under every window. Drag them anywhere; right-click one to come back here.").font(text(12.0)).color(p.on_variant));
                ui.add_space(12.0);
                for row in crate::widgets::ALL.chunks(3) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        for (key, name, glyph, _) in row {
                            let on = v.widgets.iter().any(|k| k == key);
                            let (r, resp) = ui.allocate_exact_size(Vec2::new(164.0, 118.0), Sense::click());
                            let t = crate::motion::spring(ui.ctx(), Id::new(("wg", *key)), if on { 1.0 } else { 0.0 }, crate::motion::FAST).clamp(0.0, 1.0);
                            let fill = mix(p.container, p.primary_container, t);
                            let ink = mix(p.on_variant, p.on_primary_container, t);
                            ui.painter().rect_filled(r, CornerRadius::same((20.0 + 10.0 * t) as u8), if resp.hovered() { mix(fill, ink, 0.07) } else { fill });
                            let c = r.center() - Vec2::new(0.0, 14.0);
                            crate::widgets::cookie(ui.painter(), c, 26.0, 9, 0.05, t * 0.7, mix(p.container_highest, p.primary, t));
                            ui.painter().text(c, Align2::CENTER_CENTER, *glyph, crate::shade::icon(20.0), mix(p.on_variant, p.on_primary, t));
                            ui.painter().text(Pos2::new(r.center().x, r.bottom() - 22.0), Align2::CENTER_CENTER, *name, medium(13.0), ink);
                            if resp.clicked() {
                                let mut l = v.widgets.to_vec();
                                if on { l.retain(|k| k != key) } else { l.push((*key).to_owned()) }
                                out.widgets = Some(l);
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                ui.add_space(8.0);
                if button(ui, p, "Line them up again", false) {
                    out.tidy_widgets = true;
                }
                ui.add_space(14.0);
                section(ui, p, "Clock");
                if let Some(style) = chips(ui, p, &crate::widgets::CLOCKS, v.clock_style, "set-clock") {
                    out.clock_style = Some(style);
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new("Or click the clock on your wallpaper to try the next one.").font(text(12.0)).color(p.on_variant));
                ui.add_space(8.0);
                if toggle(ui, p, "24-hour time", "For the clock, the island, the dock and the shade.", v.clock_24h) {
                    out.clock_24h = Some(!v.clock_24h);
                }
                if toggle(ui, p, "Show seconds", "A second hand, or a running count, on the desktop clock.", v.clock_seconds) {
                    out.clock_seconds = Some(!v.clock_seconds);
                }
                ui.add_space(16.0);
                section(ui, p, "Calendar");
                calendar(ui, p);
            }
            4 => {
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
                ui.add_space(20.0);
                section(ui, p, "Music helper");
                let note = |ui: &mut egui::Ui, t: &str, c| ui.label(egui::RichText::new(t).font(text(13.0)).color(c));
                if crate::helper::present() {
                    note(ui, "Installed. Songs can play.", p.on_surface);
                } else if crate::helper::state() == crate::helper::State::Working {
                    note(ui, "Getting it from GitHub… this can take a minute.", p.primary);
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                } else {
                    if let crate::helper::State::Failed(e) = crate::helper::state() {
                        note(ui, &e, p.error);
                    } else {
                        note(ui, "Not installed. Many songs won't play without it.", p.on_surface);
                    }
                    ui.add_space(10.0);
                    if button(ui, p, "Get the music helper", true) {
                        crate::helper::install();
                    }
                }
                ui.add_space(8.0);
                ui.label(egui::RichText::new("The helper is yt-dlp, a free open-source program. Monet gets it from its official GitHub page and checks it against the published checksum.").font(text(12.0)).color(p.on_variant));
            }
            5 => {
                for (keys, what) in [
                    ("Win", "Launcher and app search"),
                    ("Win + N", "Notification shade"),
                    ("Alt + Tab", "Switch between windows"),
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
                ui.add_space(12.0);
                if toggle(ui, p, "Monet's Alt+Tab", "Large live previews. Off gives Alt+Tab back to Windows.", v.alt_tab) {
                    out.alt_tab = Some(!v.alt_tab);
                }
            }
            _ => {
                ui.label(egui::RichText::new("Monet — a Material You shell for Windows: dock, dynamic island, shade and launcher, written in Rust.").font(text(13.5)).color(p.on_surface));
                ui.add_space(10.0);
                ui.label(egui::RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).font(text(12.5)).color(p.on_variant));
                ui.add_space(16.0);
                section(ui, p, "Updates");
                updates(ui, p);
                ui.add_space(8.0);
                if toggle(ui, p, "Check for updates", "Monet asks GitHub twice a day whether there is a newer release.", v.check_updates) {
                    out.check_updates = Some(!v.check_updates);
                }
                ui.add_space(16.0);
                if button(ui, p, "Take the tour again", false) {
                    out.tour = true;
                }
            }
        }
    });
    out
}


/// The private calendar address: paste it once, and meetings show up in At a
/// Glance and on the calendar widget.
fn calendar(ui: &mut egui::Ui, p: &crate::theme::Palette) {
    use crate::agenda::{self, State};
    let note = |ui: &mut egui::Ui, t: &str, c| {
        ui.label(egui::RichText::new(t).font(text(13.0)).color(c));
        ui.add_space(10.0);
    };
    let state = agenda::state();
    match &state {
        State::Off => note(ui, "Show your meetings in At a Glance and on the calendar widget.", p.on_surface),
        State::Loading => {
            note(ui, "Reading your calendar\u{2026}", p.primary);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
        }
        State::Ready(1) => note(ui, "Connected. 1 event coming up.", p.on_surface),
        State::Ready(n) => note(ui, &format!("Connected. {n} events coming up."), p.on_surface),
        State::Failed(e) => note(ui, e, p.error),
    }
    if matches!(state, State::Ready(_) | State::Loading) {
        ui.horizontal(|ui| {
            if button(ui, p, "Refresh", false) {
                agenda::refresh();
            }
            if button(ui, p, "Disconnect", false) {
                agenda::disconnect();
            }
        });
        return;
    }
    let id = Id::new("calendar-link");
    let mut typed: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        let edit = egui::TextEdit::singleline(&mut typed)
            .password(true)
            .font(text(13.0))
            .hint_text("Paste the secret iCal address")
            .margin(egui::Margin::symmetric(14, 10))
            .desired_width((ui.available_width() - 110.0).max(160.0));
        let entered = ui.add(edit).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if (button(ui, p, "Connect", true) || entered) && !typed.is_empty() && agenda::connect(&typed) {
            typed.clear();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, typed));
    if matches!(state, State::Failed(_)) && button(ui, p, "Forget the saved address", false) {
        agenda::disconnect();
    }
    ui.add_space(8.0);
    ui.label(egui::RichText::new("In Google Calendar on the web: Settings, pick your calendar, Integrate calendar, then copy \"Secret address in iCal format\". Monet keeps it encrypted on this PC. Anyone who has it can read your calendar, so don't share it.").font(text(12.0)).color(p.on_variant));
}

/// What is known about newer releases, and the button that goes with it.
fn updates(ui: &mut egui::Ui, p: &crate::theme::Palette) {
    use crate::update::{self, State};
    let note = |ui: &mut egui::Ui, t: &str, c| {
        ui.label(egui::RichText::new(t).font(text(13.0)).color(c));
        ui.add_space(10.0);
    };
    match update::state() {
        State::Unknown => {
            if button(ui, p, "Check now", false) {
                update::check();
            }
        }
        State::Checking => note(ui, "Asking GitHub\u{2026}", p.primary),
        State::Current => {
            note(ui, "You have the newest version.", p.on_surface);
            if button(ui, p, "Check again", false) {
                update::check();
            }
        }
        State::Available(r) => {
            note(ui, &format!("Monet {} is out.", r.version), p.on_surface);
            if button(ui, p, "Update now", true) {
                update::install();
            }
        }
        State::Downloading(r, done) => note(ui, &format!("Downloading Monet {}\u{2026} {}%", r.version, (done * 100.0) as u32), p.primary),
        State::Installing => note(ui, "Installing. Monet will close and come back.", p.primary),
        State::Failed(e, release) => {
            note(ui, &e, p.error);
            if button(ui, p, "Try again", true) {
                if release.is_some() { update::install() } else { update::check() }
            }
        }
    }
    if matches!(update::state(), State::Checking | State::Downloading(..)) {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
    }
}
