//! Ô chọn màu: bấm vào sẽ hiện bảng màu (48 màu cơ bản giống Windows, màu gần đây,
//! mã hex, bánh xe màu, hộp thoại màu của Windows, nút "Mặc định Windows").

use crate::config::Rgb;
use crate::i18n::t;
use crate::winshell;
use eframe::egui::{self, Color32, Sense, Stroke, Vec2};

/// 48 màu cơ bản (cùng bảng với hộp thoại chọn màu của Windows)
const BASIC: [u32; 48] = [
    0xFF8080, 0xFFFF80, 0x80FF80, 0x00FF80, 0x80FFFF, 0x0080FF, 0xFF80C0, 0xFF80FF, //
    0xFF0000, 0xFFFF00, 0x80FF00, 0x00FF40, 0x00FFFF, 0x0080C0, 0x8080C0, 0xFF00FF, //
    0x804040, 0xFF8040, 0x00FF00, 0x008080, 0x004080, 0x8080FF, 0x800040, 0xFF0080, //
    0x800000, 0xFF8000, 0x008000, 0x008040, 0x0000FF, 0x0000A0, 0x800080, 0x8000FF, //
    0x400000, 0x804000, 0x004000, 0x004040, 0x000080, 0x000040, 0x400040, 0x400080, //
    0x000000, 0x808000, 0x808040, 0x808080, 0x408080, 0xC0C0C0, 0xE0E0E0, 0xFFFFFF,
];

fn rgb(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

pub fn hex(c: Rgb) -> String {
    format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(rgb(v))
}

/// Dữ liệu dùng chung cho các ô chọn màu
pub struct Ctx<'a> {
    pub recent: &'a mut Vec<Rgb>,
    /// 16 màu tùy chỉnh của hộp thoại Windows
    pub custom: &'a mut Vec<u32>,
    pub hwnd: Option<winshell::Hwnd>,
}

impl Ctx<'_> {
    fn remember(&mut self, c: Rgb) {
        self.recent.retain(|x| *x != c);
        self.recent.insert(0, c);
        self.recent.truncate(16);
    }
}

fn swatch(ui: &mut egui::Ui, c: Rgb, size: Vec2, selected: bool) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 2.0, Color32::from_rgb(c[0], c[1], c[2]));
    let stroke = if selected {
        Stroke::new(2.0, ui.visuals().strong_text_color())
    } else if resp.hovered() {
        Stroke::new(1.5, ui.visuals().widgets.hovered.fg_stroke.color)
    } else {
        Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
    };
    p.rect_stroke(r, 2.0, stroke, egui::StrokeKind::Inside);
    resp.on_hover_text(hex(c))
}

/// Ô màu. `def` = màu mặc định của Windows cho mục này (hiện nút "Mặc định Windows").
/// Trả về true nếu màu thay đổi.
pub fn field(ui: &mut egui::Ui, c: &mut Rgb, def: Option<Rgb>, cx: &mut Ctx) -> bool {
    let before = *c;
    let resp = swatch(ui, *c, Vec2::new(40.0, 18.0), false);
    let id = resp.id;
    egui::Popup::from_toggle_button_response(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(250.0);
            ui.spacing_mut().item_spacing = Vec2::new(3.0, 3.0);
            ui.label(t("Màu cơ bản"));
            egui::Grid::new(id.with("basic")).spacing([3.0, 3.0]).show(ui, |ui| {
                for (i, v) in BASIC.iter().enumerate() {
                    let col = rgb(*v);
                    if swatch(ui, col, Vec2::splat(20.0), col == *c).clicked() {
                        *c = col;
                        cx.remember(col);
                    }
                    if i % 8 == 7 {
                        ui.end_row();
                    }
                }
            });
            if !cx.recent.is_empty() {
                ui.label(t("Màu gần đây"));
                ui.horizontal_wrapped(|ui| {
                    let rec = cx.recent.clone();
                    for col in rec {
                        if swatch(ui, col, Vec2::splat(20.0), col == *c).clicked() {
                            *c = col;
                        }
                    }
                });
            }
            ui.separator();
            // mã hex
            let hid = id.with("hex");
            ui.horizontal(|ui| {
                ui.label("Hex:");
                let mut s: String = ui.data_mut(|d| d.get_temp::<String>(hid)).unwrap_or_else(|| hex(*c));
                let r = ui.add(egui::TextEdit::singleline(&mut s).desired_width(80.0).font(egui::TextStyle::Monospace));
                if r.changed()
                    && let Some(v) = parse_hex(&s)
                {
                    *c = v;
                }
                if !r.has_focus() {
                    s = hex(*c);
                }
                if r.lost_focus() && parse_hex(&s).is_some() {
                    cx.remember(*c);
                }
                ui.data_mut(|d| d.insert_temp(hid, s));
                ui.label(format!("RGB {}, {}, {}", c[0], c[1], c[2]));
            });
            // bánh xe màu
            let mut c32 = Color32::from_rgb(c[0], c[1], c[2]);
            if egui::widgets::color_picker::color_picker_color32(ui, &mut c32, egui::widgets::color_picker::Alpha::Opaque) {
                *c = [c32.r(), c32.g(), c32.b()];
            }
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                if cfg!(windows)
                    && let Some(h) = cx.hwnd
                    && ui.button(t("Bảng màu Windows…")).clicked()
                {
                    let mut custom = [0u32; 16];
                    for (i, v) in cx.custom.iter().take(16).enumerate() {
                        custom[i] = *v;
                    }
                    if let Some(v) = winshell::choose_color(h, *c, &mut custom) {
                        *c = v;
                        cx.remember(v);
                    }
                    *cx.custom = custom.to_vec();
                }
                if let Some(d) = def
                    && ui.button(t("Mặc định Windows")).on_hover_text(hex(d)).clicked()
                {
                    *c = d;
                }
            });
        });
    *c != before
}
