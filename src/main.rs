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
mod themeui;
mod winshell;

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(if config::is_portable() { "RCommander (Portable)" } else { "RCommander" })
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_maximized(true),
        // Ctrl+C/X/V, Shift+Del… đến chương trình như phím thường (để chép/cắt/dán/xóa file).
        // Chép/dán trong ô nhập chữ do app.rs tự xử lý.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native("RCommander", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
