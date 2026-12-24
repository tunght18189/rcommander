//! Khung xem trước: ảnh, văn bản, hex, thông tin thư mục. Đọc file ở luồng nền.

use crate::fsutil::{self, fmt_size};
use crate::i18n::{t, tf};
use eframe::egui;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

const TEXT_LIMIT: usize = 512 * 1024;
const HEX_LIMIT: usize = 16 * 1024;
const IMAGE_FILE_LIMIT: u64 = 150 * 1024 * 1024;
const IMAGE_MAX_DIM: u32 = 2560;

const TEXT_EXT: &[&str] = &[
    "txt", "log", "ini", "cfg", "conf", "json", "xml", "html", "htm", "css", "js", "ts", "md", "csv", "tsv", "bat", "cmd", "ps1", "sh",
    "py", "rs", "c", "h", "cpp", "hpp", "cs", "java", "go", "php", "sql", "yaml", "yml", "toml", "reg", "inf", "nfo", "srt", "vbs", "lua",
    "pas", "lpr", "lfm",
];
const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "bmp", "webp", "ico", "tif", "tiff"];

/// Loại file mà chương trình tự xem trước tốt hơn trình xem của Windows
pub fn own_preview(ext: &str) -> bool {
    TEXT_EXT.contains(&ext) || IMAGE_EXT.contains(&ext) || crate::archive::is_archive(ext)
}

/// Thư mục và file nén: luôn liệt kê bên trong, kể cả khi tắt xem nội dung file
fn always_listed(p: &Path, is_dir: bool) -> bool {
    is_dir || p.extension().is_some_and(|e| crate::archive::is_archive(&e.to_string_lossy().to_lowercase()))
}

pub enum Loaded {
    Image {
        w: u32,
        h: u32,
        orig: (u32, u32),
        rgba: Vec<u8>,
    },
    /// GIF động: các khung hình (rộng, cao, rgba, thời gian hiện – ms)
    Anim {
        orig: (u32, u32),
        frames: Vec<(u32, u32, Vec<u8>, u32)>,
    },
    Text {
        text: String,
        truncated: bool,
        encoding: &'static str,
    },
    Hex(String),
    Folder {
        dirs: usize,
        files: usize,
        size: u64,
        items: Vec<(String, bool)>,
        more: bool,
    },
    Archive(crate::archive::ArchiveInfo),
    Error(String),
}

pub struct Result {
    pub id: u64,
    pub path: PathBuf,
    pub data: Loaded,
}

pub enum Content {
    Empty,
    Loading,
    Image {
        tex: egui::TextureHandle,
        orig: (u32, u32),
    },
    Anim {
        frames: Vec<(egui::TextureHandle, u32)>,
        orig: (u32, u32),
        total_ms: u64,
    },
    Text {
        text: String,
        truncated: bool,
        encoding: &'static str,
    },
    Hex(String),
    Folder {
        dirs: usize,
        files: usize,
        size: u64,
        items: Vec<(String, bool)>,
        more: bool,
    },
    Archive(crate::archive::ArchiveInfo),
    /// Đang tắt xem nội dung file: chỉ hiện thông tin, không mở file
    Info {
        created: String,
        readonly: bool,
    },
    Error(String),
}

struct Slot {
    req: Option<(u64, PathBuf)>,
}

pub struct Previewer {
    slot: Arc<(Mutex<Slot>, Condvar)>,
    rx: Receiver<Result>,
    next_id: u64,
    pub current_id: u64,
    pub path: Option<PathBuf>,
    /// có đọc nội dung file không (thư mục và file nén thì luôn đọc)
    load_files: bool,
    pub content: Content,
    pub meta: Option<(u64, String, bool)>, // size, modified, is_dir
    /// Mức phóng ảnh (None = vừa khung) và độ dịch khi kéo ảnh
    pub zoom: Option<f32>,
    pub pan: egui::Vec2,
    /// lúc bắt đầu chạy ảnh động
    pub anim_start: std::time::Instant,
}

impl Previewer {
    pub fn new(ctx: egui::Context) -> Self {
        let slot = Arc::new((Mutex::new(Slot { req: None }), Condvar::new()));
        let (tx, rx) = channel();
        let s2 = slot.clone();
        std::thread::spawn(move || worker(s2, tx, ctx));
        Self {
            slot,
            rx,
            next_id: 1,
            current_id: 0,
            path: None,
            load_files: true,
            content: Content::Empty,
            meta: None,
            zoom: None,
            pan: egui::Vec2::ZERO,
            anim_start: std::time::Instant::now(),
        }
    }

    pub fn request(&mut self, path: Option<PathBuf>, load_files: bool) {
        let is_dir = self.meta.as_ref().is_some_and(|m| m.2);
        let always = self.path.as_deref().is_some_and(|p| always_listed(p, is_dir));
        let mode_changed = self.load_files != load_files && !always;
        self.load_files = load_files;
        if !mode_changed && path.as_ref().map(|p| fsutil::path_key(p)) == self.path.as_ref().map(|p| fsutil::path_key(p)) {
            return;
        }
        self.path = path.clone();
        self.meta = None;
        self.zoom = None;
        self.pan = egui::Vec2::ZERO;
        match path {
            None => {
                self.content = Content::Empty;
                self.current_id = 0;
            }
            Some(p) => {
                let id = self.next_id;
                self.next_id += 1;
                self.current_id = id;
                if let Ok(md) = std::fs::metadata(&p) {
                    self.meta = Some((md.len(), fsutil::fmt_time(md.modified().ok()), md.is_dir()));
                    if !load_files && !always_listed(&p, md.is_dir()) {
                        self.content =
                            Content::Info { created: fsutil::fmt_time(md.created().ok()), readonly: md.permissions().readonly() };
                        // bỏ yêu cầu đọc file còn đang chờ
                        self.slot.0.lock().unwrap().req = None;
                        return;
                    }
                }
                self.content = Content::Loading;
                let (m, cv) = &*self.slot;
                m.lock().unwrap().req = Some((id, p));
                cv.notify_one();
            }
        }
    }

    /// Làm mới nội dung đang xem (khi file thay đổi)
    pub fn reload(&mut self) {
        let p = self.path.take();
        self.request(p, self.load_files);
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(r) = self.rx.try_recv() {
            if r.id != self.current_id {
                continue;
            }
            self.content = match r.data {
                Loaded::Image { w, h, orig, rgba } => {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    let tex = ctx.load_texture(format!("preview-{}", r.path.display()), img, egui::TextureOptions::LINEAR);
                    Content::Image { tex, orig }
                }
                Loaded::Anim { orig, frames } => {
                    let mut total_ms = 0u64;
                    let frames = frames
                        .into_iter()
                        .enumerate()
                        .map(|(i, (w, h, rgba, ms))| {
                            total_ms += ms as u64;
                            let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                            (ctx.load_texture(format!("anim-{}-{i}", r.path.display()), img, egui::TextureOptions::LINEAR), ms)
                        })
                        .collect();
                    self.anim_start = std::time::Instant::now();
                    Content::Anim { frames, orig, total_ms: total_ms.max(1) }
                }
                Loaded::Text { text, truncated, encoding } => Content::Text { text, truncated, encoding },
                Loaded::Hex(s) => Content::Hex(s),
                Loaded::Folder { dirs, files, size, items, more } => Content::Folder { dirs, files, size, items, more },
                Loaded::Archive(a) => Content::Archive(a),
                Loaded::Error(e) => Content::Error(e),
            };
        }
    }
}

fn worker(slot: Arc<(Mutex<Slot>, Condvar)>, tx: Sender<Result>, ctx: egui::Context) {
    crate::winshell::com_init();
    let (m, cv) = &*slot;
    loop {
        let (id, path) = {
            let mut g = m.lock().unwrap();
            while g.req.is_none() {
                g = cv.wait(g).unwrap();
            }
            g.req.take().unwrap()
        };
        let data = load(&path);
        if tx.send(Result { id, path, data }).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(p: &Path) -> Loaded {
    let md = match std::fs::metadata(p) {
        Ok(m) => m,
        Err(e) => return Loaded::Error(e.to_string()),
    };
    if md.is_dir() {
        return load_folder(p);
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if IMAGE_EXT.contains(&ext.as_str()) && md.len() <= IMAGE_FILE_LIMIT {
        if ext == "gif"
            && let Some(a) = load_gif_anim(p)
        {
            return a;
        }
        match load_image(p) {
            Ok(l) => return l,
            Err(e) => return Loaded::Error(tf("Không đọc được ảnh: {}", &[&e])),
        }
    }
    if crate::archive::is_archive(&ext) {
        return match crate::archive::read(p, &ext) {
            Ok(a) => Loaded::Archive(a),
            Err(crate::archive::ArchError::Locked) => {
                Loaded::Error(t("🔒 File nén có mật khẩu cho cả danh sách file – cần mật khẩu mới xem được bên trong.").to_string())
            }
            Err(crate::archive::ArchError::Other(e)) => Loaded::Error(tf("Không đọc được file nén: {}", &[&e])),
        };
    }
    // Windows: ảnh thu nhỏ do hệ thống tạo (video, PDF, ảnh RAW, PSD…)
    if !TEXT_EXT.contains(&ext.as_str())
        && let Some(img) = crate::winshell::thumbnail(p, 1024)
    {
        return Loaded::Image { w: img.w, h: img.h, orig: (img.w, img.h), rgba: img.px };
    }
    let mut f = match std::fs::File::open(p) {
        Ok(f) => f,
        Err(e) => return Loaded::Error(e.to_string()),
    };
    let mut buf = Vec::with_capacity(TEXT_LIMIT.min(md.len() as usize + 1));
    if let Err(e) = (&mut f).take(TEXT_LIMIT as u64).read_to_end(&mut buf) {
        return Loaded::Error(e.to_string());
    }
    let truncated = (buf.len() as u64) < md.len();
    if let Some((text, encoding)) = decode_text(&buf, TEXT_EXT.contains(&ext.as_str())) {
        return Loaded::Text { text, truncated, encoding };
    }
    Loaded::Hex(hex_dump(&buf[..buf.len().min(HEX_LIMIT)]))
}

fn decode_text(buf: &[u8], known_text: bool) -> Option<(String, &'static str)> {
    if buf.starts_with(&[0xFF, 0xFE]) {
        let u: Vec<u16> = buf[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        return Some((String::from_utf16_lossy(&u), "UTF-16 LE"));
    }
    if buf.starts_with(&[0xFE, 0xFF]) {
        let u: Vec<u16> = buf[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        return Some((String::from_utf16_lossy(&u), "UTF-16 BE"));
    }
    let body = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(buf);
    let sample = &body[..body.len().min(8192)];
    if !known_text && sample.contains(&0) {
        return None;
    }
    match std::str::from_utf8(body) {
        Ok(s) => Some((s.to_string(), "UTF-8")),
        Err(e) => {
            // cho phép ký tự bị cắt ở cuối
            if e.valid_up_to() + 4 >= body.len() && e.valid_up_to() > 0 {
                return Some((String::from_utf8_lossy(&body[..e.valid_up_to()]).into_owned(), "UTF-8"));
            }
            let bad = sample.iter().filter(|&&b| b < 0x09 || (b > 0x0D && b < 0x20)).count();
            if known_text || bad * 50 < sample.len().max(1) {
                // Windows-1252/ANSI: hiển thị gần đúng
                let s: String = body.iter().map(|&b| b as char).collect();
                Some((s, "ANSI"))
            } else {
                None
            }
        }
    }
}

fn load_image(p: &Path) -> std::result::Result<Loaded, String> {
    let img = image::ImageReader::open(p)
        .map_err(|e| e.to_string())?
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .decode()
        .map_err(|e| e.to_string())?;
    let orig = (img.width(), img.height());
    let img = if img.width() > IMAGE_MAX_DIM || img.height() > IMAGE_MAX_DIM { img.thumbnail(IMAGE_MAX_DIM, IMAGE_MAX_DIM) } else { img };
    let rgba = img.to_rgba8();
    Ok(Loaded::Image { w: rgba.width(), h: rgba.height(), orig, rgba: rgba.into_raw() })
}

/// GIF có nhiều khung hình → ảnh động. None nếu chỉ có 1 khung hoặc lỗi.
fn load_gif_anim(p: &Path) -> Option<Loaded> {
    use image::AnimationDecoder;
    let f = std::io::BufReader::new(std::fs::File::open(p).ok()?);
    let dec = image::codecs::gif::GifDecoder::new(f).ok()?;
    let mut frames = Vec::new();
    let mut bytes = 0usize;
    let mut orig = (0, 0);
    for fr in dec.into_frames() {
        let fr = fr.ok()?;
        let (n, d) = fr.delay().numer_denom_ms();
        // trình duyệt coi thời gian rất ngắn là 100 ms
        let ms = match n / d.max(1) {
            0..=10 => 100,
            v => v,
        };
        let buf = fr.into_buffer();
        orig = (buf.width(), buf.height());
        bytes += buf.len();
        if bytes > 400 * 1024 * 1024 || frames.len() >= 1500 {
            break;
        }
        frames.push((buf.width(), buf.height(), buf.into_raw(), ms));
    }
    (frames.len() > 1).then_some(Loaded::Anim { orig, frames })
}

fn load_folder(p: &Path) -> Loaded {
    let rd = match std::fs::read_dir(p) {
        Ok(r) => r,
        Err(e) => return Loaded::Error(e.to_string()),
    };
    let mut dirs = 0;
    let mut files = 0;
    let mut size = 0;
    let mut items = Vec::new();
    let mut more = false;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
        if is_dir {
            dirs += 1;
        } else {
            files += 1;
            size += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
        if items.len() < 500 {
            items.push((name, is_dir));
        } else {
            more = true;
        }
    }
    items.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| crate::panel::natural_cmp(&a.0, &b.0)));
    Loaded::Folder { dirs, files, size, items, more }
}

fn hex_dump(b: &[u8]) -> String {
    let mut s = String::with_capacity(b.len() * 4);
    for (i, chunk) in b.chunks(16).enumerate() {
        s.push_str(&format!("{:08X}  ", i * 16));
        for j in 0..16 {
            match chunk.get(j) {
                Some(x) => s.push_str(&format!("{x:02X} ")),
                None => s.push_str("   "),
            }
            if j == 7 {
                s.push(' ');
            }
        }
        s.push(' ');
        for &x in chunk {
            s.push(if (0x20..0x7F).contains(&x) { x as char } else { '.' });
        }
        s.push('\n');
    }
    s
}

/// Vẽ nội dung xem trước vào ui
/// Việc người dùng bấm trong khung xem trước thư mục
pub enum PreviewAction {
    /// mở thư mục con trong khung đang dùng
    OpenDir(PathBuf),
    /// vào thư mục đang xem trước, đặt con trỏ vào file
    FocusFile(PathBuf),
}

/// Vẽ nội dung xem trước. Nếu `external` = true thì chỉ giữ chỗ cho trình xem của Windows
/// và trả về vùng đó. `action` nhận việc người dùng bấm trong danh sách thư mục.
/// Phát video/nhạc trong khung xem trước: trạng thái trình phát và nơi nhận lệnh từ các nút
pub struct MediaUi<'a> {
    pub info: Option<crate::video::VideoInfo>,
    pub muted: &'a mut bool,
    pub volume: &'a mut f32,
    pub cmds: &'a mut Vec<crate::video::VideoCmd>,
    /// chưa phát: hiện ảnh thu nhỏ + nút ▶ (chưa mở file)
    pub idle: bool,
    pub autoplay: &'a mut bool,
}

pub fn show(
    ui: &mut egui::Ui,
    pv: &mut Previewer,
    wrap: &mut bool,
    external: bool,
    action: &mut Option<PreviewAction>,
    media: Option<MediaUi>,
    show_files: Option<&mut bool>,
) -> Option<egui::Rect> {
    let title = pv.path.as_deref().map(fsutil::file_name).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(on) = show_files
                && ui
                    .selectable_label(*on, format!("👁 {}", t("Xem nội dung")))
                    .on_hover_text(t("Bật/tắt xem nội dung file (Ctrl+Shift+Q). Khi tắt chỉ hiện thông tin file; thư mục và file nén (zip, 7z, rar) vẫn được liệt kê như thường"))
                    .clicked()
            {
                *on = !*on;
                ui.ctx().request_repaint();
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(egui::RichText::new(title).strong()).truncate());
            });
        });
    });
    let Some(path) = pv.path.clone() else {
        ui.centered_and_justified(|ui| ui.weak(t("Chọn một file để xem trước")));
        return None;
    };
    if let Content::Info { created, readonly } = &pv.content {
        ui.separator();
        info_ui(ui, &path, pv.meta.as_ref(), created, *readonly);
        return None;
    }
    ui.horizontal_wrapped(|ui| {
        if let Some((size, ref m, is_dir)) = pv.meta {
            if !is_dir {
                ui.weak(format!("{} ({} byte)", fmt_size(size), fsutil::fmt_bytes_grouped(size)));
                ui.weak("•");
            }
            ui.weak(m);
        }
        match &pv.content {
            Content::Image { orig, .. } | Content::Anim { orig, .. } => {
                ui.weak(format!("• {} × {}", orig.0, orig.1));
                if let Content::Anim { frames, .. } = &pv.content {
                    ui.weak(tf("• ảnh động, {} khung hình", &[&frames.len()]));
                }
                ui.separator();
                if ui.selectable_label(pv.zoom.is_none(), t("Vừa khung")).clicked() {
                    pv.zoom = None;
                    pv.pan = egui::Vec2::ZERO;
                }
                if ui.selectable_label(pv.zoom == Some(1.0), "100%").clicked() {
                    pv.zoom = Some(1.0);
                    pv.pan = egui::Vec2::ZERO;
                }
                if let Some(z) = pv.zoom
                    && z != 1.0
                {
                    ui.weak(format!("{:.0}%", z * 100.0));
                }
                ui.weak("ⓘ").on_hover_text(t("Lăn chuột để phóng to / thu nhỏ, kéo để di chuyển ảnh, bấm đúp: vừa khung ↔ 100%"));
            }
            Content::Text { encoding, truncated, .. } => {
                ui.weak(format!("• {encoding}"));
                if *truncated {
                    ui.weak(t("• (chỉ hiện 512 KB đầu)"));
                }
                ui.separator();
                ui.checkbox(wrap, t("Ngắt dòng"));
            }
            _ => {}
        }
    });
    ui.separator();
    if let Some(m) = media {
        if !m.idle {
            return media_ui(ui, m);
        }
        // chưa phát: ảnh thu nhỏ của video + thanh có nút ▶
        let avail = ui.available_rect_before_wrap();
        let top = egui::Rect::from_min_max(avail.min, egui::pos2(avail.max.x, (avail.max.y - MEDIA_BAR_H).max(avail.min.y)));
        let bar = egui::Rect::from_min_max(egui::pos2(avail.min.x, top.max.y), avail.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(top), |ui| content_ui(ui, pv, wrap, action, &path));
        ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui.add_sized([32.0, 26.0], egui::Button::new(egui::RichText::new("▶").size(16.0))).on_hover_text(t("Phát")).clicked() {
                m.cmds.push(crate::video::VideoCmd::Toggle);
            }
            ui.weak(t("Bấm ▶ để phát"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                autoplay_box(ui, m.autoplay, m.cmds);
            });
        });
        ui.allocate_rect(avail, egui::Sense::hover());
        return None;
    }
    if external {
        let r = ui.available_rect_before_wrap();
        ui.allocate_rect(r, egui::Sense::hover());
        ui.painter().text(
            r.center(),
            egui::Align2::CENTER_CENTER,
            t("Đang mở bằng trình xem của Windows…"),
            egui::TextStyle::Body.resolve(ui.style()),
            ui.visuals().weak_text_color(),
        );
        return Some(r);
    }
    content_ui(ui, pv, wrap, action, &path);
    None
}

/// Bảng thông tin file khi tắt xem nội dung
fn info_ui(ui: &mut egui::Ui, path: &Path, meta: Option<&(u64, String, bool)>, created: &str, readonly: bool) {
    let mut rows = vec![(t("Tên"), fsutil::file_name(path))];
    if let Some(ext) = path.extension() {
        rows.push((t("Loại"), ext.to_string_lossy().to_uppercase()));
    }
    if let Some((size, modified, _)) = meta {
        rows.push((t("Kích thước"), format!("{} ({} byte)", fmt_size(*size), fsutil::fmt_bytes_grouped(*size))));
        rows.push((t("Ngày sửa"), modified.clone()));
    }
    if !created.is_empty() {
        rows.push((t("Ngày tạo"), created.to_string()));
    }
    if readonly {
        rows.push((t("Thuộc tính"), t("Chỉ đọc").to_string()));
    }
    if let Some(dir) = fsutil::parent_dir(path) {
        rows.push((t("Thư mục"), dir.display().to_string()));
    }
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        egui::Grid::new("preview-info").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            for (k, v) in rows {
                ui.weak(k);
                ui.add(egui::Label::new(v).wrap());
                ui.end_row();
            }
        });
    });
}

/// Nội dung xem trước (ảnh, văn bản, thư mục, file nén…)
fn content_ui(ui: &mut egui::Ui, pv: &mut Previewer, wrap: &mut bool, action: &mut Option<PreviewAction>, path: &Path) {
    let path = path.to_path_buf();
    match &pv.content {
        Content::Empty | Content::Info { .. } => {}
        Content::Loading => {
            ui.centered_and_justified(|ui| ui.spinner());
        }
        Content::Error(e) => {
            ui.colored_label(egui::Color32::from_rgb(200, 60, 60), e);
        }
        Content::Image { tex, orig } => {
            // kích thước theo ảnh gốc (ảnh rất lớn được thu nhỏ khi nạp) → 100% = đúng điểm ảnh thật
            let (id, size) = (tex.id(), egui::vec2(orig.0 as f32, orig.1 as f32));
            image_view(ui, &mut pv.zoom, &mut pv.pan, id, size);
        }
        Content::Anim { frames, total_ms, orig } => {
            // chọn khung hình theo thời gian đã chạy
            let el = (pv.anim_start.elapsed().as_millis() as u64) % *total_ms;
            let (mut acc, mut idx, mut left) = (0u64, 0usize, 0u64);
            for (i, (_, ms)) in frames.iter().enumerate() {
                acc += *ms as u64;
                if el < acc {
                    idx = i;
                    left = acc - el;
                    break;
                }
            }
            let (id, size) = (frames[idx].0.id(), egui::vec2(orig.0 as f32, orig.1 as f32));
            image_view(ui, &mut pv.zoom, &mut pv.pan, id, size);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(left.max(10)));
        }
        Content::Text { text, .. } => {
            let w = *wrap;
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                let mut t = text.as_str();
                let te = egui::TextEdit::multiline(&mut t)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(if w { ui.available_width() } else { f32::INFINITY })
                    .frame(egui::Frame::NONE);
                ui.add(te);
            });
        }
        Content::Hex(h) => {
            ui.weak(t("File nhị phân – hiển thị 16 KB đầu dạng hex"));
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                let mut t = h.as_str();
                ui.add(
                    egui::TextEdit::multiline(&mut t)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE),
                );
            });
        }
        Content::Archive(a) => archive_ui(ui, a, &path),
        Content::Folder { dirs, files, size, items, more } => {
            ui.label(tf("{} thư mục, {} file ({})", &[&dirs, &files, &fmt_size(*size)]));
            ui.separator();
            ui.weak(t("Bấm vào thư mục để mở, bấm vào file để chuyển tới file đó"));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let font = egui::TextStyle::Body.resolve(ui.style());
                let row_h = ui.text_style_height(&egui::TextStyle::Body) + 6.0;
                for (name, is_dir) in items {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::click());
                    let vis = ui.visuals();
                    if resp.hovered() {
                        ui.painter().rect_filled(r, 2.0, vis.selection.bg_fill.gamma_multiply(0.35));
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                    let cy = r.center().y;
                    if *is_dir {
                        // biểu tượng thư mục nhỏ
                        let body = egui::Rect::from_center_size(egui::pos2(r.min.x + 11.0, cy + 1.0), egui::vec2(14.0, 10.0));
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(egui::pos2(body.min.x, body.min.y - 2.5), egui::vec2(6.0, 3.0)),
                            1.0,
                            egui::Color32::from_rgb(200, 150, 40),
                        );
                        ui.painter().rect_filled(body, 1.5, egui::Color32::from_rgb(250, 200, 80));
                    }
                    ui.painter().with_clip_rect(r).text(
                        egui::pos2(r.min.x + 26.0, cy),
                        egui::Align2::LEFT_CENTER,
                        name,
                        font.clone(),
                        if *is_dir { vis.strong_text_color() } else { vis.text_color() },
                    );
                    let full = path.join(name);
                    if *is_dir {
                        if resp.clicked() {
                            *action = Some(PreviewAction::OpenDir(full));
                        }
                    } else if resp.clicked() {
                        *action = Some(PreviewAction::FocusFile(full));
                    }
                }
                if *more {
                    ui.weak("…");
                }
            });
        }
    }
}

/// Xem trước file nén: tóm tắt, nhận xét có thư mục chung hay không, cây thư mục bên trong
fn archive_ui(ui: &mut egui::Ui, a: &crate::archive::ArchiveInfo, path: &Path) {
    ui.label(tf("{} thư mục, {} file • {} khi giải nén (nén: {})", &[&a.dirs, &a.files, &fmt_size(a.size), &fmt_size(a.packed)]));
    let (ok, warn) = (egui::Color32::from_rgb(40, 150, 70), egui::Color32::from_rgb(210, 120, 20));
    let top = &a.root.children;
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if top.is_empty() {
            ui.weak(t("File nén trống"));
        } else if let Some(n) = a.single_root() {
            ui.colored_label(ok, tf("✔ Tất cả nằm trong thư mục “{}”", &[&n]));
            ui.weak(t("Có thể giải nén ngay tại đây (Extract here) mà không bị lẫn file."));
        } else {
            let d = top.iter().filter(|n| n.is_dir).count();
            let f = top.len() - d;
            ui.colored_label(warn, tf("⚠ Không có thư mục chung: {} thư mục và {} file nằm ngay ở gốc", &[&d, &f]));
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            ui.weak(tf("Nên giải nén vào thư mục mới (Extract to “{}\\”).", &[&stem]));
        }
        if a.encrypted {
            ui.colored_label(warn, t("🔒 Có file được đặt mật khẩu"));
        }
    });
    if a.truncated {
        ui.weak(t("(file nén có quá nhiều mục, chỉ hiện một phần)"));
    }
    ui.separator();
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        // một thư mục chung thì mở sẵn
        let open_top = a.single_root().is_some();
        for n in top {
            node_ui(ui, n, String::new(), open_top);
        }
    });
}

fn node_ui(ui: &mut egui::Ui, n: &crate::archive::Node, parent: String, open: bool) {
    let key = format!("{parent}/{}", n.name);
    if n.is_dir {
        let head = egui::RichText::new(format!("📁 {}", n.name)).strong();
        let r = egui::CollapsingHeader::new(head).id_salt(("zip", &key)).default_open(open).show(ui, |ui| {
            for c in &n.children {
                node_ui(ui, c, key.clone(), false);
            }
        });
        r.header_response.on_hover_text(tf("{} file, {}", &[&n.files, &fmt_size(n.size)]));
    } else {
        ui.horizontal(|ui| {
            ui.add_space(18.0);
            ui.label(format!("📄 {}", n.name));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(fmt_size(n.size));
            });
        });
    }
}

/// Ảnh có phóng to (lăn chuột, quanh vị trí con trỏ), kéo để di chuyển, bấm đúp: vừa khung ↔ 100%
fn image_view(ui: &mut egui::Ui, zoom: &mut Option<f32>, pan: &mut egui::Vec2, id: egui::TextureId, size: egui::Vec2) {
    let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
    if size.x < 1.0 || size.y < 1.0 {
        return;
    }
    let fit = (rect.width() / size.x).min(rect.height() / size.y).min(1.0);
    let mut z = zoom.unwrap_or(fit);
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.zoom_delta().ln() * 200.0);
        if scroll.abs() > 0.1 {
            let nz = (z * (scroll / 300.0).exp()).clamp(0.02, 32.0);
            if let Some(m) = resp.hover_pos() {
                // giữ nguyên điểm ảnh dưới con trỏ
                let rel = m - (rect.center() + *pan);
                *pan += rel - rel * (nz / z);
            }
            z = nz;
            *zoom = Some(z);
        }
    }
    if resp.dragged() {
        *pan += resp.drag_delta();
        if zoom.is_none() {
            *zoom = Some(z);
        }
    }
    if resp.double_clicked() {
        *pan = egui::Vec2::ZERO;
        *zoom = if zoom.is_some_and(|v| (v - 1.0).abs() < 0.001) { None } else { Some(1.0) };
        z = zoom.unwrap_or(fit);
    }
    if zoom.is_none() {
        *pan = egui::Vec2::ZERO;
    }
    let s = size * z;
    let r = egui::Rect::from_center_size(rect.center() + *pan, s);
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    ui.painter().with_clip_rect(rect).image(id, r, uv, egui::Color32::WHITE);
    if resp.hovered() && (s.x > rect.width() || s.y > rect.height()) {
        ui.ctx().set_cursor_icon(if resp.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
    }
}

const MEDIA_BAR_H: f32 = 34.0;

/// Ô "Tự phát" trên thanh điều khiển (cũng có trong Cài đặt › Chung)
fn autoplay_box(ui: &mut egui::Ui, autoplay: &mut bool, cmds: &mut Vec<crate::video::VideoCmd>) {
    if ui.checkbox(autoplay, t("Tự phát")).on_hover_text(t("Tự phát video / nhạc khi chọn file. Tắt: chỉ phát khi bấm ▶")).changed()
    {
        cmds.push(crate::video::VideoCmd::Autoplay);
    }
}

fn fmt_secs(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

/// Vùng video (trả về để đặt cửa sổ video của Windows vào) + thanh điều khiển
fn media_ui(ui: &mut egui::Ui, m: MediaUi) -> Option<egui::Rect> {
    use crate::video::VideoCmd;
    let avail = ui.available_rect_before_wrap();
    let bar_h = MEDIA_BAR_H;
    let info = m.info.unwrap_or_default();
    let video_rect = egui::Rect::from_min_max(avail.min, egui::pos2(avail.max.x, (avail.max.y - bar_h).max(avail.min.y)));
    let has_video = info.has_video != Some(false);
    ui.allocate_rect(video_rect, egui::Sense::hover());
    if has_video {
        ui.painter().rect_filled(video_rect, 0.0, egui::Color32::BLACK);
        if m.info.is_none() || info.has_video.is_none() {
            ui.painter().text(
                video_rect.center(),
                egui::Align2::CENTER_CENTER,
                t("Đang mở…"),
                egui::TextStyle::Body.resolve(ui.style()),
                egui::Color32::GRAY,
            );
        }
    } else {
        // chỉ có tiếng (nhạc)
        ui.painter().text(
            video_rect.center(),
            egui::Align2::CENTER_CENTER,
            "♫",
            egui::FontId::proportional(96.0),
            ui.visuals().weak_text_color(),
        );
    }
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let icon = if info.playing { "⏸" } else { "▶" };
        let tip = if info.playing { t("Tạm dừng (hoặc bấm vào video)") } else { t("Phát (hoặc bấm vào video)") };
        if ui.add_sized([32.0, 26.0], egui::Button::new(egui::RichText::new(icon).size(16.0))).on_hover_text(tip).clicked() {
            m.cmds.push(VideoCmd::Toggle);
        }
        ui.monospace(format!("{} / {}", fmt_secs(info.pos), if info.dur > 0.0 { fmt_secs(info.dur) } else { "--:--".into() }));
        let rest = ui.available_width() - 200.0;
        if rest > 40.0 && info.dur > 0.0 {
            ui.spacing_mut().slider_width = rest;
            let mut pos = info.pos;
            if ui.add(egui::Slider::new(&mut pos, 0.0..=info.dur).show_value(false)).changed() {
                m.cmds.push(VideoCmd::Seek(pos));
            }
        }
        let snd = if *m.muted || *m.volume <= 0.0 { "🔇" } else { "🔊" };
        if ui.button(snd).on_hover_text(t("Tắt / bật tiếng")).clicked() {
            *m.muted = !*m.muted;
            m.cmds.push(VideoCmd::Mute(*m.muted));
        }
        ui.spacing_mut().slider_width = 70.0;
        if ui.add(egui::Slider::new(m.volume, 0.0..=1.0).show_value(false)).on_hover_text(t("Âm lượng")).changed() {
            m.cmds.push(VideoCmd::Volume(*m.volume));
            if *m.muted {
                *m.muted = false;
                m.cmds.push(VideoCmd::Mute(false));
            }
        }
        autoplay_box(ui, m.autoplay, m.cmds);
    });
    if info.playing {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    has_video.then_some(video_rect)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_off_shows_info_only() {
        let dir = std::env::temp_dir().join(format!("rc-preview-off-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "abc").unwrap();
        let mut pv = Previewer::new(egui::Context::default());
        // tắt: file chỉ có thông tin, thư mục vẫn được đọc
        pv.request(Some(file.clone()), false);
        assert!(matches!(pv.content, Content::Info { .. }));
        assert_eq!(pv.meta.as_ref().unwrap().0, 3);
        pv.reload();
        assert!(matches!(pv.content, Content::Info { .. }));
        pv.request(Some(dir.clone()), false);
        assert!(matches!(pv.content, Content::Loading));
        // bật / tắt khi đang đứng ở thư mục: không đọc lại
        let id = pv.current_id;
        pv.request(Some(dir.clone()), true);
        assert_eq!(pv.current_id, id);
        // file nén cũng luôn được đọc
        for name in ["b.zip", "b.7Z", "b.rar"] {
            let arc = dir.join(name);
            std::fs::write(&arc, "x").unwrap();
            pv.request(Some(arc.clone()), false);
            assert!(matches!(pv.content, Content::Loading));
            let id = pv.current_id;
            pv.request(Some(arc), true);
            assert_eq!(pv.current_id, id);
        }
        // bật / tắt khi đang đứng ở file: đổi ngay
        pv.request(Some(file.clone()), true);
        assert!(matches!(pv.content, Content::Loading));
        pv.request(Some(file), false);
        assert!(matches!(pv.content, Content::Info { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
