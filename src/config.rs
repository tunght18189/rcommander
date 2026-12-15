//! Cấu hình người dùng, lưu dạng JSON trong %APPDATA%\RCommander\config.json

use crate::i18n::t;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type Rgb = [u8; 3];

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
pub enum QuickKind {
    Folder,
    App,
}

/// Một nút trên thanh truy cập nhanh: thư mục hoặc ứng dụng.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct QuickItem {
    pub name: String,
    pub path: String,
    pub kind: QuickKind,
    /// Tham số khi chạy ứng dụng. %f = file đang chọn, %s = các file được đánh dấu, %d = thư mục hiện tại
    #[serde(default)]
    pub args: String,
}

/// Ứng dụng trong menu "Mở bằng…"
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct OpenWithApp {
    pub name: String,
    pub path: String,
    #[serde(default = "default_args")]
    pub args: String,
    /// Danh sách đuôi file, cách nhau bởi dấu phẩy. Để trống = mọi loại file.
    #[serde(default)]
    pub extensions: String,
}

fn default_args() -> String {
    "\"%f\"".into()
}

/// Tô màu chữ theo đuôi file (giống "File colors" của Double Commander)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ColorRule {
    pub name: String,
    pub extensions: String,
    pub color: Rgb,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TabSave {
    pub path: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub color: Option<Rgb>,
    #[serde(default)]
    pub locked: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub quick_items: Vec<QuickItem>,
    pub open_with: Vec<OpenWithApp>,
    pub color_rules: Vec<ColorRule>,
    /// Đánh dấu màu nền cho từng file/thư mục (khóa = đường dẫn chuẩn hóa)
    pub highlights: BTreeMap<String, Rgb>,
    /// Danh sách thư mục yêu thích (Ctrl+D)
    pub hotlist: Vec<QuickItem>,
    pub tabs: [Vec<TabSave>; 2],
    pub active_tab: [usize; 2],
    pub active_panel: usize,
    pub show_hidden: bool,
    pub editor: String,
    pub dark_mode: bool,
    pub font_size: f32,
    pub split_frac: f32,
    pub tree_width: f32,
    pub preview_width: f32,
    pub show_tree: bool,
    pub tree_follow: bool,
    pub preview_wrap: bool,
    pub confirm_delete: bool,
    /// "auto", "vi" hoặc "en"
    pub language: String,
    pub show_preview: bool,
    /// Dùng Preview Handler của Windows cho PDF, Office…
    pub shell_preview: bool,
    pub show_icons: bool,
    /// Chuột phải hiện menu của Windows (có thêm các mục của RCommander)
    pub native_menu: bool,
    /// Hỏi xác nhận trước khi sao chép/di chuyển bằng kéo thả (mặc định: không hỏi, chỉ hỏi khi trùng file)
    pub confirm_drop: bool,
    /// Hiện tên thư mục trong dấu [ ] (kiểu Double Commander)
    pub dir_brackets: bool,
}

impl Default for Config {
    fn default() -> Self {
        let mut quick = Vec::new();
        let mut add_folder = |name: &str, p: Option<PathBuf>| {
            if let Some(p) = p {
                quick.push(QuickItem {
                    name: name.into(),
                    path: p.to_string_lossy().into_owned(),
                    kind: QuickKind::Folder,
                    args: String::new(),
                });
            }
        };
        add_folder("Desktop", dirs::desktop_dir());
        add_folder("Download", dirs::download_dir());
        add_folder("Documents", dirs::document_dir());
        if cfg!(windows) {
            quick.push(QuickItem {
                name: "CMD".into(),
                path: "cmd.exe".into(),
                kind: QuickKind::App,
                args: String::new(),
            });
            quick.push(QuickItem {
                name: "Notepad".into(),
                path: "notepad.exe".into(),
                kind: QuickKind::App,
                args: "\"%f\"".into(),
            });
        }
        let open_with = if cfg!(windows) {
            vec![
                OpenWithApp {
                    name: "Notepad".into(),
                    path: "notepad.exe".into(),
                    args: default_args(),
                    extensions: String::new(),
                },
                OpenWithApp {
                    name: "Paint".into(),
                    path: "mspaint.exe".into(),
                    args: default_args(),
                    extensions: "jpg,jpeg,png,bmp,gif,tif,tiff".into(),
                },
            ]
        } else {
            Vec::new()
        };
        let home = dirs::home_dir()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".into());
        Self {
            quick_items: quick,
            open_with,
            color_rules: vec![
                ColorRule {
                    name: t("Nén").into(),
                    extensions: "zip,rar,7z,tar,gz,xz,bz2,iso".into(),
                    color: [200, 60, 60],
                },
                ColorRule {
                    name: t("Chương trình").into(),
                    extensions: "exe,msi,bat,cmd,ps1,com".into(),
                    color: [30, 140, 60],
                },
                ColorRule {
                    name: t("Ảnh").into(),
                    extensions: "jpg,jpeg,png,gif,bmp,webp,tif,tiff,ico,svg".into(),
                    color: [150, 70, 180],
                },
                ColorRule {
                    name: t("Tài liệu").into(),
                    extensions: "pdf,doc,docx,xls,xlsx,ppt,pptx,txt".into(),
                    color: [30, 90, 200],
                },
            ],
            highlights: BTreeMap::new(),
            hotlist: Vec::new(),
            tabs: [
                vec![TabSave {
                    path: home.clone(),
                    ..Default::default()
                }],
                vec![TabSave {
                    path: home,
                    ..Default::default()
                }],
            ],
            active_tab: [0, 0],
            active_panel: 0,
            show_hidden: false,
            editor: if cfg!(windows) { "notepad.exe".into() } else { "xdg-open".into() },
            dark_mode: false,
            font_size: 14.0,
            split_frac: 0.5,
            tree_width: 220.0,
            preview_width: 0.0, // 0 = tự tính (≈ nửa màn hình)
            show_tree: true,
            tree_follow: true,
            preview_wrap: false,
            confirm_delete: true,
            language: "auto".into(),
            show_preview: true,
            shell_preview: true,
            show_icons: true,
            native_menu: true,
            confirm_drop: false,
            dir_brackets: true,
        }
    }
}

/// Bản portable: lưu cấu hình cạnh file .exe.
/// Bật khi build với `--features portable`, hoặc khi có file `portable` / `config.json` cạnh .exe.
pub fn is_portable() -> bool {
    if cfg!(feature = "portable") {
        return true;
    }
    exe_dir().is_some_and(|d| d.join("portable").exists() || d.join("config.json").exists())
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(|p| p.to_path_buf())
}

pub fn config_path() -> PathBuf {
    if is_portable()
        && let Some(dir) = exe_dir()
    {
        return dir.join("config.json");
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("RCommander")
        .join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let p = config_path();
        match std::fs::read_to_string(&p) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> std::io::Result<()> {
        let p = config_path();
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let s = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = p.with_extension("json.tmp");
        std::fs::write(&tmp, s)?;
        std::fs::rename(&tmp, &p)
    }

    /// Màu chữ theo đuôi file
    pub fn rule_color(&self, ext: &str) -> Option<Rgb> {
        if ext.is_empty() {
            return None;
        }
        self.color_rules
            .iter()
            .find(|r| ext_in_list(ext, &r.extensions))
            .map(|r| r.color)
    }
}

pub fn ext_in_list(ext: &str, list: &str) -> bool {
    list.split([',', ';', ' '])
        .map(|s| s.trim().trim_start_matches('.'))
        .any(|s| !s.is_empty() && s.eq_ignore_ascii_case(ext))
}

/// Bảng màu đánh dấu nhanh (Ctrl+1 … Ctrl+8)
pub const PALETTE: [(&str, Rgb); 8] = [
    ("Vàng", [255, 221, 87]),
    ("Xanh lá", [130, 210, 120]),
    ("Xanh dương", [120, 170, 240]),
    ("Đỏ", [240, 110, 110]),
    ("Cam", [255, 170, 80]),
    ("Tím", [190, 140, 230]),
    ("Hồng", [245, 160, 205]),
    ("Xám", [180, 180, 180]),
];
