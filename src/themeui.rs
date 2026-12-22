//! Trang "Màu sắc" kiểu Double Commander: mỗi màu chọn từ danh sách màu hệ thống Windows
//! hoặc màu tùy chọn; các tùy chọn thanh chọn; xem trước trực tiếp 2 khung.

use crate::colorpick;
use crate::config::{Config, Rgb, THEME_PRESETS, Theme};
use crate::i18n::t;
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Sense, Stroke, Vec2};

/// Màu hệ thống Windows (chỉ số GetSysColor, tên, màu dự phòng khi không lấy được)
pub const SYS_COLORS: &[(u8, &str, Rgb)] = &[
    (8, "Window Text", [0, 0, 0]),
    (5, "Window", [255, 255, 255]),
    (13, "Highlight", [0, 120, 215]),
    (14, "Highlight Text", [255, 255, 255]),
    (15, "Button Face", [240, 240, 240]),
    (18, "Button Text", [0, 0, 0]),
    (17, "Gray Text", [109, 109, 109]),
    (2, "Active Caption", [153, 180, 209]),
    (3, "Inactive Caption", [191, 205, 219]),
    (9, "Caption Text", [0, 0, 0]),
    (19, "Inactive Caption Text", [0, 0, 0]),
    (10, "Active Border", [180, 180, 180]),
    (11, "Inactive Border", [244, 247, 252]),
    (12, "Application Workspace", [171, 171, 171]),
    (6, "Window Frame", [100, 100, 100]),
    (4, "Menu", [240, 240, 240]),
    (7, "Menu Text", [0, 0, 0]),
    (29, "Menu Highlight", [0, 120, 215]),
    (30, "Menu Bar", [240, 240, 240]),
    (16, "Button Shadow", [160, 160, 160]),
    (20, "Button Highlight", [255, 255, 255]),
    (21, "3D Dark Shadow", [105, 105, 105]),
    (22, "3D Light", [227, 227, 227]),
    (23, "Info Text", [0, 0, 0]),
    (24, "Info Background", [255, 255, 225]),
    (26, "Hot Light", [0, 102, 204]),
    (27, "Gradient Active Caption", [185, 209, 234]),
    (28, "Gradient Inactive Caption", [215, 228, 242]),
    (1, "Desktop", [0, 0, 0]),
];

/// 16 màu cơ bản (giống danh sách màu của Double Commander / Lazarus)
pub const NAMED: &[(&str, Rgb)] = &[
    ("Black", [0, 0, 0]),
    ("Maroon", [128, 0, 0]),
    ("Green", [0, 128, 0]),
    ("Olive", [128, 128, 0]),
    ("Navy", [0, 0, 128]),
    ("Purple", [128, 0, 128]),
    ("Teal", [0, 128, 128]),
    ("Gray", [128, 128, 128]),
    ("Silver", [192, 192, 192]),
    ("Red", [255, 0, 0]),
    ("Lime", [0, 255, 0]),
    ("Yellow", [255, 255, 0]),
    ("Blue", [0, 0, 255]),
    ("Fuchsia", [255, 0, 255]),
    ("Aqua", [0, 255, 255]),
    ("White", [255, 255, 255]),
    ("Orange", [255, 128, 64]),
    ("Money Green", [192, 220, 192]),
    ("Sky Blue", [166, 202, 240]),
    ("Cream", [255, 251, 240]),
];

/// Màu hệ thống hiện tại (trên Windows lấy theo cài đặt Windows, nơi khác dùng màu dự phòng)
pub fn sys_rgb(idx: u8) -> Rgb {
    crate::winshell::sys_color(idx as i32)
        .or_else(|| SYS_COLORS.iter().find(|(i, _, _)| *i == idx).map(|(_, _, c)| *c))
        .unwrap_or([0, 0, 0])
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Làm tối màu nền theo độ sáng (khung không dùng)
pub fn dim(c: Rgb, level: f32) -> Rgb {
    let l = level.clamp(0.3, 1.0);
    [(c[0] as f32 * l) as u8, (c[1] as f32 * l) as u8, (c[2] as f32 * l) as u8]
}

/// Màu của một dòng trong danh sách file
pub struct RowLook {
    pub bg: Option<Color32>,
    pub frame: Option<Color32>,
    pub text: Color32,
}

/// Tính màu nền / khung / chữ của một dòng theo bảng màu (dùng chung cho danh sách thật và xem trước).
/// `base`: màu chữ bình thường của mục (đã tính màu theo đuôi file); `colored`: mục có màu theo đuôi file.
pub fn row_look(th: &Theme, active: bool, cur: bool, marked: bool, base: Color32, colored: bool) -> RowLook {
    let mark = c32(if active { th.marked_text } else { th.inactive_marked_text });
    let mut look = RowLook { bg: None, frame: None, text: if marked { mark } else { base } };
    if marked && th.inverted_selection && !cur {
        look.bg = Some(mark);
        look.text = c32(if active { th.list_bg } else { dim(th.list_bg, th.inactive_brightness) });
    }
    if cur {
        let filled = if active { !th.frame_cursor } else { th.use_inactive_sel };
        let cursor_col = c32(if active { th.cursor_bg } else { th.cursor_inactive });
        if filled {
            look.bg = Some(cursor_col);
            look.text = if marked {
                c32(th.marked_cursor_text)
            } else if th.allow_overcolor && colored {
                base
            } else {
                c32(th.cursor_text)
            };
            if th.cursor_border {
                look.frame = Some(c32(th.cursor_border_color));
            }
        } else {
            look.frame = Some(if th.cursor_border { c32(th.cursor_border_color) } else { cursor_col });
        }
    }
    look
}

// ---------------------------------------------------------------------------

pub struct PreviewState {
    pub cursor: [usize; 2],
    pub marked: [Vec<bool>; 2],
}

impl Default for PreviewState {
    fn default() -> Self {
        let mut m0 = vec![false; SAMPLE.len()];
        m0[3] = true;
        m0[5] = true;
        let mut m1 = vec![false; SAMPLE.len()];
        m1[4] = true;
        Self { cursor: [1, 2], marked: [m0, m1] }
    }
}

const SAMPLE: &[(&str, &str, &str)] = &[
    ("..", "", ""),
    ("Hóa đơn 2026", "", "<DIR>"),
    ("Shipping docs", "", "<DIR>"),
    ("AppCheap", "exe", "785.2 KB"),
    ("Báo cáo tháng 12", "xlsx", "389.8 KB"),
    ("CloserBash", "rar", "949.6 KB"),
    ("Invoice 214", "pdf", "671.2 KB"),
    ("configfst", "ini", "856.5 B"),
    ("FaceCheap", "zip", "183.9 KB"),
    ("ghi chú", "txt", "12.4 KB"),
    ("logo", "png", "48.0 KB"),
];

fn swatch(ui: &mut egui::Ui, c: Rgb) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(16.0, 12.0), Sense::hover());
    ui.painter().rect_filled(r, 1.0, c32(c));
    ui.painter().rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_gray(90)), egui::StrokeKind::Inside);
}

/// Tên hiển thị của màu: tên màu hệ thống, tên màu cơ bản, hoặc mã hex
fn color_name(th: &Theme, key: &str, c: Rgb) -> String {
    if let Some(idx) = th.sys.get(key)
        && let Some((_, n, _)) = SYS_COLORS.iter().find(|(i, _, _)| i == idx)
    {
        return n.to_string();
    }
    if let Some((n, _)) = NAMED.iter().find(|(_, v)| *v == c) {
        return n.to_string();
    }
    colorpick::hex(c)
}

/// Một dòng chọn màu: [nhãn] [ô màu ▼ danh sách] […]
fn color_row(ui: &mut egui::Ui, th: &mut Theme, key: &str, label: &'static str, enabled: bool, cx: &mut colorpick::Ctx) -> bool {
    let mut changed = false;
    ui.add_enabled_ui(enabled, |ui| {
        ui.label(t(label));
    });
    ui.add_enabled_ui(enabled, |ui| {
        ui.horizontal(|ui| {
            let cur = *th.field_mut(key).unwrap();
            let name = color_name(th, key, cur);
            swatch(ui, cur);
            egui::ComboBox::from_id_salt(("col", key)).width(190.0).height(420.0).selected_text(name).show_ui(ui, |ui| {
                ui.label(RichText::new(t("Màu hệ thống Windows")).weak());
                for (idx, n, _) in SYS_COLORS {
                    let c = sys_rgb(*idx);
                    let sel = th.sys.get(key) == Some(idx);
                    let r = ui.horizontal(|ui| {
                        swatch(ui, c);
                        ui.selectable_label(sel, *n)
                    });
                    if r.inner.clicked() {
                        th.sys.insert(key.to_string(), *idx);
                        *th.field_mut(key).unwrap() = c;
                        changed = true;
                    }
                }
                ui.separator();
                ui.label(RichText::new(t("Màu cơ bản")).weak());
                for (n, c) in NAMED {
                    let sel = !th.sys.contains_key(key) && cur == *c;
                    let r = ui.horizontal(|ui| {
                        swatch(ui, *c);
                        ui.selectable_label(sel, *n)
                    });
                    if r.inner.clicked() {
                        th.sys.remove(key);
                        *th.field_mut(key).unwrap() = *c;
                        changed = true;
                    }
                }
            });
            // "…": bảng chọn màu tùy ý
            let mut c = cur;
            if colorpick::field(ui, &mut c, None, cx) {
                th.sys.remove(key);
                *th.field_mut(key).unwrap() = c;
                changed = true;
            }
        });
    });
    ui.end_row();
    changed
}

/// Trang Cài đặt › Màu sắc
pub fn page(ui: &mut egui::Ui, cfg: &mut Config, st: &mut PreviewState, hwnd: Option<crate::winshell::Hwnd>) -> (bool, bool) {
    let mut changed = false;
    let mut style_changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.label(t("Mẫu có sẵn:"));
        for (name, f) in THEME_PRESETS {
            if ui.button(t(name)).clicked() {
                cfg.theme = f();
                cfg.theme.resolve_sys();
                cfg.dark_mode = cfg.theme.dark_ui;
                changed = true;
                style_changed = true;
            }
        }
    });
    ui.separator();

    let Config { theme: th, recent_colors, custom_colors, .. } = cfg;
    let mut cx = colorpick::Ctx { recent: recent_colors, custom: custom_colors, hwnd };
    ui.horizontal_top(|ui| {
        // cột trái: màu danh sách
        ui.vertical(|ui| {
            egui::Grid::new("dc_colors").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                changed |= color_row(ui, th, "text", "Màu chữ:", true, &mut cx);
                changed |= color_row(ui, th, "dir_text", "Màu chữ thư mục:", true, &mut cx);
                changed |= color_row(ui, th, "list_bg", "Nền:", true, &mut cx);
                let alt = th.alt_rows;
                changed |= color_row(ui, th, "alt_bg", "Nền 2 (dòng xen kẽ):", alt, &mut cx);
                changed |= color_row(ui, th, "marked_text", "Màu đánh dấu:", true, &mut cx);
                changed |= color_row(ui, th, "marked_cursor_text", "Màu đánh dấu trên thanh chọn:", true, &mut cx);
                changed |= color_row(ui, th, "cursor_bg", "Màu thanh chọn:", true, &mut cx);
                changed |= color_row(ui, th, "cursor_text", "Chữ trên thanh chọn:", true, &mut cx);
                changed |= color_row(ui, th, "cursor_inactive", "Thanh chọn khung không dùng:", true, &mut cx);
                changed |= color_row(ui, th, "inactive_marked_text", "Màu đánh dấu khung không dùng:", true, &mut cx);
                // viền thanh chọn: ô tích + màu
                changed |= ui.checkbox(&mut th.cursor_border, t("Viền thanh chọn")).changed();
                let en = th.cursor_border;
                ui.add_enabled_ui(en, |ui| {
                    ui.horizontal(|ui| {
                        let cur = th.cursor_border_color;
                        swatch(ui, cur);
                        let mut c = cur;
                        if colorpick::field(ui, &mut c, None, &mut cx) {
                            th.sys.remove("cursor_border_color");
                            th.cursor_border_color = c;
                            changed = true;
                        }
                        ui.label(color_name(th, "cursor_border_color", th.cursor_border_color));
                    });
                });
                ui.end_row();
                changed |= color_row(ui, th, "header_bg", "Nền tiêu đề cột:", true, &mut cx);
                changed |= color_row(ui, th, "header_text", "Chữ tiêu đề cột:", true, &mut cx);
                changed |= color_row(ui, th, "panel_border", "Viền khung đang dùng:", true, &mut cx);
            });
        });
        ui.add_space(24.0);
        // cột phải: tùy chọn + đường dẫn
        ui.vertical(|ui| {
            egui::Grid::new("dc_opts").num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
                changed |= ui
                    .checkbox(&mut th.inverted_selection, t("Đảo màu mục đánh dấu"))
                    .on_hover_text(t("Mục đánh dấu được tô nền bằng màu đánh dấu"))
                    .changed();
                changed |= ui.checkbox(&mut th.use_inactive_sel, t("Tô thanh chọn ở khung không dùng")).changed();
                ui.end_row();
                changed |= ui.checkbox(&mut th.frame_cursor, t("Thanh chọn dạng khung viền")).changed();
                changed |= ui.checkbox(&mut th.allow_overcolor, t("Giữ màu theo đuôi file trên thanh chọn")).changed();
                ui.end_row();
                changed |= ui.checkbox(&mut th.alt_rows, t("Tô màu dòng xen kẽ")).changed();
                if ui.checkbox(&mut th.dark_ui, t("Menu và nút kiểu tối")).changed() {
                    changed = true;
                    style_changed = true;
                }
                ui.end_row();
            });
            ui.horizontal(|ui| {
                ui.label(t("Độ sáng khung không dùng:"));
                let mut pct = (th.inactive_brightness * 100.0).round();
                if ui.add(egui::Slider::new(&mut pct, 50.0..=100.0).suffix("%")).changed() {
                    th.inactive_brightness = pct / 100.0;
                    changed = true;
                }
            });
            ui.add_space(6.0);
            ui.label(RichText::new(t("Thanh đường dẫn")).strong());
            egui::Grid::new("dc_path").num_columns(2).spacing([10.0, 5.0]).show(ui, |ui| {
                changed |= color_row(ui, th, "path_active_text", "Màu chữ:", true, &mut cx);
                changed |= color_row(ui, th, "path_active_bg", "Nền:", true, &mut cx);
                changed |= color_row(ui, th, "path_inactive_text", "Chữ khung không dùng:", true, &mut cx);
                changed |= color_row(ui, th, "path_inactive_bg", "Nền khung không dùng:", true, &mut cx);
            });
            ui.add_space(6.0);
            if ui.button(t("Về mặc định Double Commander")).clicked() {
                *th = Theme::double_commander();
                changed = true;
                style_changed = true;
            }
        });
    });
    if style_changed {
        cfg.dark_mode = cfg.theme.dark_ui;
    }

    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.separator();
        ui.label(RichText::new(t("Xem trước: bấm để di chuyển thanh chọn, Ctrl+bấm để đánh dấu.")).strong());
        ui.separator();
    });
    ui.columns(2, |cols| {
        preview(&mut cols[0], &cfg.theme, cfg, st, 0, true);
        preview(&mut cols[1], &cfg.theme, cfg, st, 1, false);
    });
    (changed, style_changed)
}

fn preview(ui: &mut egui::Ui, th: &Theme, cfg: &Config, st: &mut PreviewState, p: usize, active: bool) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 5.0;
    let w = ui.available_width();
    let lvl = if active { 1.0 } else { th.inactive_brightness };
    // thanh đường dẫn
    let (pr, _) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::hover());
    let (pbg, ptx) = if active { (th.path_active_bg, th.path_active_text) } else { (th.path_inactive_bg, th.path_inactive_text) };
    ui.painter().rect_filled(pr, 0.0, c32(pbg));
    ui.painter().text(
        Pos2::new(pr.min.x + 6.0, pr.center().y),
        egui::Align2::LEFT_CENTER,
        "C: › RCommander › Demo",
        font.clone(),
        c32(ptx),
    );
    // tiêu đề cột
    let (hr, _) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::hover());
    ui.painter().rect_filled(hr, 0.0, c32(th.header_bg));
    let name_w = w - 150.0;
    for (x, s) in [(6.0, t("Tên")), (name_w, t("Đuôi")), (name_w + 50.0, t("Kích thước"))] {
        ui.painter().text(Pos2::new(hr.min.x + x, hr.center().y), egui::Align2::LEFT_CENTER, s, font.clone(), c32(th.header_text));
    }
    // các dòng
    let mods = ui.input(|i| i.modifiers);
    for (row, (name, ext, size)) in SAMPLE.iter().enumerate() {
        let (r, resp) = ui.allocate_exact_size(Vec2::new(w, row_h), Sense::click());
        let painter = ui.painter();
        let bg = if th.alt_rows && row % 2 == 1 { th.alt_bg } else { th.list_bg };
        painter.rect_filled(r, 0.0, c32(dim(bg, lvl)));
        let is_dir = size == &"<DIR>" || *name == "..";
        let rule = if is_dir { None } else { cfg.rule_color(ext) };
        let base = if is_dir { c32(th.dir_text) } else { rule.map(c32).unwrap_or(c32(th.text)) };
        let marked = st.marked[p][row] && row > 0;
        let look = row_look(th, active, st.cursor[p] == row, marked, base, rule.is_some());
        if let Some(b) = look.bg {
            painter.rect_filled(r, 0.0, b);
        }
        if let Some(f) = look.frame {
            painter.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.5, f), egui::StrokeKind::Inside);
        }
        let label = if is_dir && *name != ".." && cfg.dir_brackets { format!("[{name}]") } else { name.to_string() };
        let tf = if marked { egui::FontId::new(font.size, font.family.clone()) } else { font.clone() };
        painter.with_clip_rect(Rect::from_min_max(r.min, Pos2::new(r.min.x + name_w - 4.0, r.max.y))).text(
            Pos2::new(r.min.x + 6.0, r.center().y),
            egui::Align2::LEFT_CENTER,
            label,
            tf.clone(),
            look.text,
        );
        painter.text(Pos2::new(r.min.x + name_w, r.center().y), egui::Align2::LEFT_CENTER, *ext, tf.clone(), look.text);
        painter.text(Pos2::new(r.max.x - 6.0, r.center().y), egui::Align2::RIGHT_CENTER, *size, tf, look.text);
        if resp.clicked() {
            if mods.ctrl || mods.command {
                st.marked[p][row] = !st.marked[p][row];
            } else {
                st.cursor[p] = row;
            }
        }
    }
    // viền khung đang dùng
    let all = Rect::from_min_max(pr.min, ui.min_rect().max);
    if active {
        ui.painter().rect_stroke(all, 2.0, Stroke::new(1.5, c32(th.panel_border)), egui::StrokeKind::Outside);
    }
}
