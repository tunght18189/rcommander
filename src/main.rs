// Ẩn cửa sổ console trên Windows
#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod archive;
mod colorpick;
mod config;
mod fsutil;
mod i18n;
mod panel;
mod platform;
mod preview;
mod themeui;
mod video;
mod winshell;

fn main() -> eframe::Result {
    install_crash_log();
    let opts = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(if config::is_portable() { "RCommander (Portable)" } else { "RCommander" })
            .with_inner_size([1500.0, 900.0])
            .with_min_inner_size([800.0, 500.0])
            .with_maximized(true)
            .with_icon(app_icon()),
        // Ctrl+C/X/V, Shift+Del… đến chương trình như phím thường (để chép/cắt/dán/xóa file).
        // Chép/dán trong ô nhập chữ do app.rs tự xử lý.
        clipboard_shortcuts: false,
        ..Default::default()
    };
    eframe::run_native("RCommander", opts, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}

/// Ghi panic (kèm backtrace) vào crash.log cạnh file cấu hình: bản release không có console
/// và dùng panic = "abort", nên nếu không ghi lại thì app chỉ tự tắt mà không để lại dấu vết.
fn install_crash_log() {
    let log = config::config_path().with_file_name("crash.log");
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let bt = std::backtrace::Backtrace::force_capture();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let msg = format!("=== v{} unix={now}\n{info}\n{bt}\n\n", env!("CARGO_PKG_VERSION"));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) {
            use std::io::Write;
            let _ = f.write_all(msg.as_bytes());
        }
        prev(info);
    }));
}

/// Icon cửa sổ (thanh tiêu đề, taskbar khi đang chạy)
fn app_icon() -> std::sync::Arc<eframe::egui::IconData> {
    let bytes = include_bytes!("../resources/icon-256.png");
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let img = img.to_rgba8();
            let (w, h) = img.dimensions();
            std::sync::Arc::new(eframe::egui::IconData { rgba: img.into_raw(), width: w, height: h })
        }
        Err(_) => std::sync::Arc::new(eframe::egui::IconData::default()),
    }
}
