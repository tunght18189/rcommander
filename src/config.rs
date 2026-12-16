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
    /// Icon riêng: đường dẫn file ảnh/.ico/.exe/.dll, hoặc một emoji. None = icon mặc định
    #[serde(default)]
    pub icon: Option<String>,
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
    #[serde(default)]
    pub sort: Option<crate::panel::SortKey>,
    #[serde(default)]
    pub sort_desc: bool,
    /// Tên mục đang đặt con trỏ
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub history: Vec<String>,
}

/// Bảng màu của danh sách file (giống "Colors" của Double Commander / Directory Opus)
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Theme {
    pub list_bg: Rgb,
    pub alt_rows: bool,
    pub alt_bg: Rgb,
    pub text: Rgb,
    pub dir_text: Rgb,
    pub cursor_bg: Rgb,
    pub cursor_text: Rgb,
    pub cursor_inactive: Rgb,
    pub marked_text: Rgb,
    pub marked_cursor_text: Rgb,
    pub header_bg: Rgb,
    pub header_text: Rgb,
    pub path_active_bg: Rgb,
    pub path_active_text: Rgb,
    pub path_inactive_bg: Rgb,
    pub path_inactive_text: Rgb,
    pub panel_border: Rgb,
    /// Giao diện chung (menu, nút…) dùng kiểu tối
    pub dark_ui: bool,
    /// Màu chữ mục đánh dấu ở khung không dùng
    pub inactive_marked_text: Rgb,
    /// Khung không dùng: tô nền thanh chọn (thay vì chỉ vẽ khung)
    pub use_inactive_sel: bool,
    /// Mục đánh dấu: tô nền bằng màu đánh dấu, chữ màu nền (đảo màu)
    pub inverted_selection: bool,
    /// Thanh chọn chỉ là khung viền, không tô nền
    pub frame_cursor: bool,
    /// Vẽ viền quanh thanh chọn
    pub cursor_border: bool,
    pub cursor_border_color: Rgb,
    /// Giữ màu chữ theo đuôi file khi nằm trên thanh chọn
    pub allow_overcolor: bool,
    /// Độ sáng nền của khung không dùng (0.5 – 1.0)
    pub inactive_brightness: f32,
    /// Màu nào đang gắn với màu hệ thống Windows (tên mục -> chỉ số GetSysColor)
    pub sys: std::collections::BTreeMap<String, u8>,
}

impl Theme {
    /// Các giá trị mặc định cho những mục mới (dùng chung cho các mẫu)
    fn with_extras(mut self) -> Self {
        self.inactive_marked_text = [128, 0, 0];
        self.cursor_border_color = self.cursor_bg;
        self.inactive_brightness = 1.0;
        self
    }

    /// Ô màu theo tên mục (để gắn với màu hệ thống)
    pub fn field_mut(&mut self, key: &str) -> Option<&mut Rgb> {
        Some(match key {
            "text" => &mut self.text,
            "dir_text" => &mut self.dir_text,
            "list_bg" => &mut self.list_bg,
            "alt_bg" => &mut self.alt_bg,
            "marked_text" => &mut self.marked_text,
            "marked_cursor_text" => &mut self.marked_cursor_text,
            "inactive_marked_text" => &mut self.inactive_marked_text,
            "cursor_bg" => &mut self.cursor_bg,
            "cursor_text" => &mut self.cursor_text,
            "cursor_inactive" => &mut self.cursor_inactive,
            "cursor_border_color" => &mut self.cursor_border_color,
            "header_bg" => &mut self.header_bg,
            "header_text" => &mut self.header_text,
            "path_active_bg" => &mut self.path_active_bg,
            "path_active_text" => &mut self.path_active_text,
            "path_inactive_bg" => &mut self.path_inactive_bg,
            "path_inactive_text" => &mut self.path_inactive_text,
            "panel_border" => &mut self.panel_border,
            _ => return None,
        })
    }

    /// Cập nhật các màu gắn với màu hệ thống Windows (gọi khi khởi động / khi đổi)
    pub fn resolve_sys(&mut self) {
        let map = self.sys.clone();
        for (k, idx) in map {
            let c = crate::themeui::sys_rgb(idx);
            if let Some(f) = self.field_mut(&k) {
                *f = c;
            }
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

impl Theme {
    pub fn light() -> Self {
        let t = Self {
            list_bg: [252, 252, 252],
            alt_rows: true,
            alt_bg: [244, 244, 244],
            text: [40, 40, 40],
            dir_text: [40, 40, 40],
            cursor_bg: [144, 209, 255],
            cursor_text: [0, 40, 80],
            cursor_inactive: [120, 170, 220],
            marked_text: [220, 40, 40],
            marked_cursor_text: [170, 0, 0],
            header_bg: [232, 232, 232],
            header_text: [30, 30, 30],
            path_active_bg: [144, 209, 255],
            path_active_text: [0, 40, 80],
            path_inactive_bg: [230, 230, 230],
            path_inactive_text: [60, 60, 60],
            panel_border: [120, 180, 230],
            dark_ui: false,
            inactive_marked_text: [0, 0, 0],
            use_inactive_sel: false,
            inverted_selection: false,
            frame_cursor: false,
            cursor_border: false,
            cursor_border_color: [0, 0, 0],
            allow_overcolor: false,
            inactive_brightness: 1.0,
            sys: Default::default(),
        };
        t.with_extras()
    }

    /// Màu hệ thống của Windows (màu chữ, nền, thanh chọn… theo cài đặt Windows)
    pub fn windows() -> Self {
        use crate::winshell::sys_color;
        let l = Self::light();
        let g = |i: i32, d: Rgb| sys_color(i).unwrap_or(d);
        let window = g(5, [255, 255, 255]);
        let text = g(8, [0, 0, 0]);
        let hl = g(13, [0, 120, 215]);
        let hl_text = g(14, [255, 255, 255]);
        let face = g(15, [240, 240, 240]);
        let btn_text = g(18, [0, 0, 0]);
        let gray = g(17, [109, 109, 109]);
        let shade = |c: Rgb| [c[0].saturating_sub(8), c[1].saturating_sub(8), c[2].saturating_sub(6)];
        let t = Self {
            list_bg: window,
            alt_rows: false,
            alt_bg: shade(window),
            text,
            dir_text: text,
            cursor_bg: hl,
            cursor_text: hl_text,
            cursor_inactive: gray,
            marked_text: l.marked_text,
            marked_cursor_text: [255, 230, 120],
            header_bg: face,
            header_text: btn_text,
            path_active_bg: hl,
            path_active_text: hl_text,
            path_inactive_bg: face,
            path_inactive_text: btn_text,
            panel_border: hl,
            dark_ui: false,
            inactive_marked_text: [0, 0, 0],
            use_inactive_sel: false,
            inverted_selection: false,
            frame_cursor: false,
            cursor_border: false,
            cursor_border_color: [0, 0, 0],
            allow_overcolor: false,
            inactive_brightness: 1.0,
            sys: Default::default(),
        };
        let mut t = t.with_extras();
        for (k, idx) in [
            ("text", 8u8),
            ("dir_text", 8),
            ("list_bg", 5),
            ("cursor_bg", 13),
            ("cursor_text", 14),
            ("cursor_inactive", 17),
            ("header_bg", 15),
            ("header_text", 18),
            ("path_active_bg", 13),
            ("path_active_text", 14),
            ("path_inactive_bg", 15),
            ("path_inactive_text", 18),
            ("panel_border", 13),
        ] {
            t.sys.insert(k.to_string(), idx);
        }
        t
    }

    pub fn dark() -> Self {
        let t = Self {
            list_bg: [28, 28, 30],
            alt_rows: true,
            alt_bg: [34, 34, 37],
            text: [215, 215, 215],
            dir_text: [235, 235, 235],
            cursor_bg: [0, 92, 140],
            cursor_text: [255, 255, 255],
            cursor_inactive: [70, 110, 150],
            marked_text: [255, 110, 110],
            marked_cursor_text: [255, 225, 120],
            header_bg: [45, 45, 48],
            header_text: [230, 230, 230],
            path_active_bg: [0, 92, 140],
            path_active_text: [255, 255, 255],
            path_inactive_bg: [45, 45, 48],
            path_inactive_text: [200, 200, 200],
            panel_border: [0, 120, 180],
            dark_ui: true,
            inactive_marked_text: [0, 0, 0],
            use_inactive_sel: false,
            inverted_selection: false,
            frame_cursor: false,
            cursor_border: false,
            cursor_border_color: [0, 0, 0],
            allow_overcolor: false,
            inactive_brightness: 1.0,
            sys: Default::default(),
        };
        t.with_extras()
    }

    /// Giống màu mặc định của Double Commander (nhiều màu gắn với màu hệ thống Windows)
    pub fn double_commander() -> Self {
        let mut t = Self::light();
        t.alt_rows = false;
        t.cursor_bg = [255, 128, 64];
        t.marked_text = [255, 0, 0];
        t.marked_cursor_text = [128, 0, 0];
        t.inactive_marked_text = [128, 0, 0];
        t.path_active_bg = [255, 128, 64];
        t.panel_border = [255, 128, 64];
        t.use_inactive_sel = false;
        t.inverted_selection = false;
        t.frame_cursor = false;
        t.cursor_border = false;
        t.allow_overcolor = true;
        t.inactive_brightness = 1.0;
        t.dark_ui = false;
        // chỉ số GetSysColor: 5 Window, 8 Window Text, 3 Inactive Caption, 13 Highlight, 15 Button Face, 18 Button Text
        for (k, i) in [
            ("text", 8u8),
            ("dir_text", 8),
            ("list_bg", 5),
            ("alt_bg", 5),
            ("cursor_text", 8),
            ("cursor_inactive", 3),
            ("cursor_border_color", 13),
            ("path_active_text", 8),
            ("path_inactive_text", 18),
            ("path_inactive_bg", 15),
            ("header_bg", 15),
            ("header_text", 18),
        ] {
            t.sys.insert(k.to_string(), i);
        }
        t.resolve_sys();
        t
    }

    pub fn opus() -> Self {
        let t = Self {
            list_bg: [255, 255, 255],
            alt_rows: true,
            alt_bg: [247, 249, 252],
            text: [30, 30, 30],
            dir_text: [30, 30, 30],
            cursor_bg: [204, 232, 255],
            cursor_text: [0, 0, 0],
            cursor_inactive: [217, 217, 217],
            marked_text: [0, 102, 204],
            marked_cursor_text: [0, 70, 160],
            header_bg: [250, 250, 250],
            header_text: [70, 70, 70],
            path_active_bg: [229, 243, 255],
            path_active_text: [0, 0, 0],
            path_inactive_bg: [242, 242, 242],
            path_inactive_text: [90, 90, 90],
            panel_border: [153, 209, 255],
            dark_ui: false,
            inactive_marked_text: [0, 0, 0],
            use_inactive_sel: false,
            inverted_selection: false,
            frame_cursor: false,
            cursor_border: false,
            cursor_border_color: [0, 0, 0],
            allow_overcolor: false,
            inactive_brightness: 1.0,
            sys: Default::default(),
        };
        t.with_extras()
    }

    pub fn norton() -> Self {
        let t = Self {
            list_bg: [0, 0, 128],
            alt_rows: false,
            alt_bg: [0, 0, 140],
            text: [0, 255, 255],
            dir_text: [255, 255, 255],
            cursor_bg: [0, 128, 128],
            cursor_text: [0, 0, 0],
            cursor_inactive: [0, 160, 160],
            marked_text: [255, 255, 0],
            marked_cursor_text: [255, 255, 0],
            header_bg: [0, 0, 170],
            header_text: [255, 255, 0],
            path_active_bg: [0, 128, 128],
            path_active_text: [0, 0, 0],
            path_inactive_bg: [0, 0, 170],
            path_inactive_text: [0, 255, 255],
            panel_border: [0, 255, 255],
            dark_ui: true,
            inactive_marked_text: [0, 0, 0],
            use_inactive_sel: false,
            inverted_selection: false,
            frame_cursor: false,
            cursor_border: false,
            cursor_border_color: [0, 0, 0],
            allow_overcolor: false,
            inactive_brightness: 1.0,
            sys: Default::default(),
        };
        t.with_extras()
    }
}

/// Các bảng màu có sẵn
pub const THEME_PRESETS: [(&str, fn() -> Theme); 6] = [
    ("Windows (màu hệ thống)", Theme::windows),
    ("Sáng", Theme::light),
    ("Tối", Theme::dark),
    ("Double Commander", Theme::double_commander),
    ("Directory Opus", Theme::opus),
    ("Norton / Far", Theme::norton),
];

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
    pub theme: Theme,
    /// Các tab vừa đóng (để mở lại bằng Ctrl+Shift+T)
    pub closed_tabs: Vec<TabSave>,
    /// Bật màu chữ theo đuôi file (tắt: dùng màu chữ mặc định)
    pub ext_colors: bool,
    /// Màu vừa chọn gần đây (bảng chọn màu)
    pub recent_colors: Vec<Rgb>,
    /// 16 màu tùy chỉnh của hộp thoại chọn màu Windows
    pub custom_colors: Vec<u32>,
    /// Độ rộng cột Đuôi, Kích thước, Ngày (0 = tự động). Cột Tên chiếm phần còn lại.
    pub col_widths: [f32; 3],
    /// Gõ chữ trong danh sách = lọc (false: nhảy tới file theo tên)
    pub type_to_filter: bool,
    /// Bấm vào chỗ trống trong danh sách: 0 = không làm gì, 1 = bấm đúp lên thư mục cha, 2 = bấm một lần
    pub empty_click: u8,
    /// Tab xuống nhiều dòng khi không đủ chỗ (false: một dòng, cuộn ngang)
    pub tabs_multiline: bool,
    /// Bấm chuột thường (không Ctrl/Shift) vào một file chưa chọn sẽ bỏ chọn các file đang được đánh dấu
    pub click_clears_selection: bool,
    /// Chỉ hiện 1 khung duyệt file (khung đang dùng), cao hết chiều dọc
    pub single_panel: bool,
    /// Thanh cuộn luôn hiện rõ (tắt: kiểu nổi, mỏng, chỉ to ra khi rê chuột)
    pub solid_scrollbar: bool,
    /// Độ rộng thanh cuộn (px)
    pub scrollbar_width: f32,
    /// Màu tay cầm thanh cuộn danh sách file (None: tự theo màu chữ/nền)
    pub scrollbar_color: Option<Rgb>,
    /// Cách đánh dấu khung đang dùng: 0 viền quanh khung, 1 vạch màu phía trên, 2 vạch màu bên trái, 3 chỉ tô thanh đường dẫn
    pub active_mark: u8,
    /// Độ dày vạch màu đánh dấu khung đang dùng (px)
    pub active_mark_size: f32,
    /// Phát video / nhạc ngay trong khung xem trước
    pub media_preview: bool,
    /// Tự phát khi chọn file
    pub media_autoplay: bool,
    pub media_muted: bool,
    pub media_volume: f32,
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
                    icon: None,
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
                icon: None,
            });
            quick.push(QuickItem {
                name: "Notepad".into(),
                path: "notepad.exe".into(),
                kind: QuickKind::App,
                args: "\"%f\"".into(),
                icon: None,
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
            theme: Theme::light(),
            closed_tabs: Vec::new(),
            ext_colors: true,
            recent_colors: Vec::new(),
            custom_colors: vec![0xFFFFFF; 16],
            col_widths: [0.0; 3],
            type_to_filter: true,
            empty_click: 1,
            tabs_multiline: true,
            click_clears_selection: true,
            single_panel: false,
            solid_scrollbar: true,
            scrollbar_width: 8.0,
            scrollbar_color: None,
            active_mark: 1,
            active_mark_size: 3.0,
            media_preview: true,
            media_autoplay: true,
            media_muted: false,
            media_volume: 0.8,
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
        if ext.is_empty() || !self.ext_colors {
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
