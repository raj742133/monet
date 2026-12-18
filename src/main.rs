#![windows_subsystem = "windows"]

mod apps;
mod hook;
mod launcher;
mod media;
mod notifications;
mod shell;
mod system;
mod theme;
mod ui;
mod ytm;

use eframe::egui;

fn main() -> eframe::Result {
    let hide_taskbar = std::env::args().any(|a| a == "--hide-taskbar");
    if std::env::args().any(|a| a == "--show-taskbar") {
        shell::set_taskbar_autohide(false);
        return Ok(());
    }
    let (sw, sh) = shell::screen_size();
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Monet")
            .with_transparent(std::env::var_os("MONET_OPAQUE").is_none())
            .with_decorations(false)
            .with_resizable(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_inner_size([ui::DOCK_MAX_W, ui::DOCK_H])
            .with_position([(sw - ui::DOCK_MAX_W) / 2.0, sh - ui::DOCK_H - 4.0]),
        ..Default::default()
    };
    if hide_taskbar {
        shell::set_taskbar_autohide(true);
    }
    let result = eframe::run_native("Monet", opts, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, hide_taskbar)))));
    if hide_taskbar {
        shell::set_taskbar_autohide(false);
    }
    result
}
