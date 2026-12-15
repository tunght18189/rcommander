// Ẩn cửa sổ console trên Windows
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod colorpick;
mod config;
mod fsutil;
mod i18n;
mod panel;
mod platform;
mod preview;
mod winshell;

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(if config::is_portable() { "RCommander (Portable)" } else { "RCommander" })
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_maximized(true),
        ..Default::default()
    };
    eframe::run_native("RCommander", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
