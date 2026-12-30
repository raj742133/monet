#![windows_subsystem = "windows"]

mod agenda;
mod helper;
mod apps;
mod autostart;
mod capture;
mod claude;
mod clipboard;
mod currency;
mod update;
mod downloads;
mod emoji;
mod hook;
mod icons;
mod iconstyle;
mod island;
mod launcher;
mod library;
mod mixer;
mod live;
mod media;
mod motion;
mod notes;
mod preview;
mod record;
mod reminders;
mod net;
mod notifications;
mod settings;
mod signin;
mod shade;
mod sheets;
mod shell;
mod switcher;
mod system;
mod theme;
mod ui;
mod welcome;
mod widgets;
mod ytm;

use eframe::egui;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--hook") {
        hook::run_helper(args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or(0));
    }
    if std::env::args().any(|a| a == "--show-taskbar") {
        shell::restore_taskbar();
        return Ok(());
    }
    // The installer and "Start with Windows" use this.
    if let Some(i) = args.iter().position(|a| a == "--autostart") {
        autostart::set(args.get(i + 1).is_some_and(|v| v == "on"));
        return Ok(());
    }
    // One Monet at a time: a second launch opens the first one's settings.
    if !shell::first_instance() {
        return Ok(());
    }
    autostart::heal();
    if args.iter().any(|a| a == "--startup") {
        // At sign-in Monet can be up before Explorer is.
        shell::wait_for_explorer(std::time::Duration::from_secs(30));
    }
    let hide_taskbar = !std::env::args().any(|a| a == "--keep-taskbar") && !apps::load_config().keep_taskbar;
    if hide_taskbar {
        // Whatever happens, give the taskbar back.
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            shell::restore_taskbar();
            system::reset_display();
            previous(info);
        }));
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
        shell::hide_taskbar();
    }
    launcher::refresh_store();
    let result = eframe::run_native("Monet", opts, Box::new(move |cc| Ok(Box::new(ui::App::new(cc, hide_taskbar)))));
    if hide_taskbar {
        shell::restore_taskbar();
    }
    result
}
