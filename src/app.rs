//! Giao diện chính: cây thư mục | 2 khung file trên/dưới | khung xem trước

use crate::colorpick;
use crate::config::{self, Config, OpenWithApp, PALETTE, QuickItem, QuickKind, Rgb};
use crate::fsutil::{self, Job, JobKind, Overwrite, SizeCache, fmt_size, path_key};
use crate::i18n::{t as tr, tf};
use crate::panel::{BackspaceGuard, Panel, SortKey, Tab, normalize};
use crate::platform;
use crate::preview::{self, Previewer};
use crate::winshell::{self, IconCache, PreviewHost};
use eframe::egui::{self, Color32, Key, Modifiers, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

// ---------------------------------------------------------------------------

enum Action {
    SetActive(usize),
    Click {
        p: usize,
        row: usize,
        mods: Modifiers,
    },
    RightClick {
        p: usize,
        row: usize,
    },
    Open {
        p: usize,
        row: usize,
    },
    Navigate {
        p: usize,
        path: PathBuf,
    },
    NavigateNewTab {
        p: usize,
        path: PathBuf,
    },
    NavigateOther(PathBuf),
    Up(usize),
    History(usize, isize),
    Sort {
        p: usize,
        key: SortKey,
    },
    SelectTab {
        p: usize,
        t: usize,
    },
    /// kéo thả tab: chuyển tab `from` tới trước vị trí `to` (to = số tab: cuối hàng)
    MoveTab {
        p: usize,
        from: usize,
        to: usize,
    },
    NewTab(usize),
    CloseTab {
        p: usize,
        t: usize,
    },
    CloseOtherTabs {
        p: usize,
        t: usize,
    },
    DuplicateTab {
        p: usize,
        t: usize,
    },
    RenameTab {
        p: usize,
        t: usize,
    },
    Highlight(Option<Rgb>),
    OpenWith(usize),
    OpenDefault,
    ShowInExplorer,
    Properties,
    CopyPathText,
    ClipCopy(bool),
    ClipPaste,
    Copy,
    /// Sao chép một mục sang khung kia với tên mới
    CopyAs,
    Move,
    Mkdir,
    Rename,
    Delete(bool),
    View,
    Edit,
    Refresh,
    Quick(usize),
    QuickRemove(usize),
    QuickMove(usize, isize),
    AddQuickFolder,
    AddQuickApp,
    AddHot,
    RemoveHot(usize),
    SwapPanels,
    Equalize,
    SelectAll(bool),
    Invert,
    Filter,
    OpenSettings,
    OpenCmd,
    Dirty,
    Exit,
    TogglePreview,
    /// bật/tắt xem nội dung file trong khung xem trước
    TogglePreviewFiles,
    ToggleTree,
    StartDrag {
        p: usize,
        row: usize,
    },
    QuickWithFiles {
        i: usize,
        files: Vec<PathBuf>,
    },
    DropCopy {
        files: Vec<PathBuf>,
        dest: PathBuf,
        kind: JobKind,
    },
    DropOnToolbar(Vec<PathBuf>),
    NativeMenu {
        p: usize,
        keyboard: bool,
    },
    /// menu nền thư mục (chuột phải vào chỗ trống)
    BackgroundMenu {
        p: usize,
        keyboard: bool,
    },
    FolderProperties(usize),
    ReopenTab,
    QuickSetMode(usize, bool),
    ToggleSinglePanel,
    Search(String),
    GoToContaining(PathBuf),
    /// Đưa con trỏ tới các mục vừa tạo. `follow` = false: người dùng đã đi tiếp, giữ nguyên con trỏ
    /// và đánh dấu của khung đang dùng
    SelectCreated {
        paths: Vec<PathBuf>,
        follow: bool,
    },
    QuickIcon(usize, Option<String>),
    ColWidths([f32; 3]),
}

/// Đang kéo file từ một khung
struct DragState {
    files: Vec<PathBuf>,
}

/// Tên mới trùng với một mục đã có: thông tin để người dùng chọn cách xử lý
struct RenameClash {
    target: PathBuf,
    /// tên còn trống gợi ý, dạng "tên (1).đuôi"
    free: Option<PathBuf>,
    /// kích thước, ngày sửa của mục đã có và của mục đang đổi tên
    old_info: String,
    new_info: String,
    /// chỉ ghi đè được file lên file
    can_overwrite: bool,
}

/// Việc kiểm tra tên trùng đang chạy ở luồng nền: ổ đĩa hay phần mềm bảo mật có thể giữ lệnh đọc file
/// rất lâu, chạy ở luồng giao diện thì app đứng theo
struct NameCheck {
    target: PathBuf,
    rx: std::sync::mpsc::Receiver<Option<RenameClash>>,
    since: Instant,
}

impl NameCheck {
    fn start(kind: JobKind, path: PathBuf, target: PathBuf, ctx: egui::Context) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let t = target.clone();
        std::thread::spawn(move || {
            let _ = tx.send(fsutil::name_clash(kind, &path, &t).then(|| RenameClash::new(&path, t)));
            ctx.request_repaint();
        });
        Self { target, rx, since: Instant::now() }
    }
}

impl RenameClash {
    fn new(path: &Path, target: PathBuf) -> Self {
        let info = |p: &Path| match std::fs::metadata(p) {
            Ok(m) if m.is_dir() => format!("{}, {}", tr("Thư mục"), fsutil::fmt_time(m.modified().ok())),
            Ok(m) => format!("{}, {}", fmt_size(m.len()), fsutil::fmt_time(m.modified().ok())),
            Err(_) => String::new(),
        };
        Self {
            free: fsutil::free_name(&target, path.is_dir()),
            old_info: info(&target),
            new_info: info(path),
            can_overwrite: !path.is_dir() && !target.is_dir() && path_key(path) != path_key(&target),
            target,
        }
    }
}

enum Dialog {
    /// Phiên bản, loại bản dựng và nơi đặt file exe
    About,
    CopyMove {
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: String,
        overwrite: Overwrite,
        from_drop: bool,
    },
    /// Kéo thả mà ở đích đã có file trùng tên
    Conflict {
        kind: JobKind,
        sources: Vec<PathBuf>,
        dest: PathBuf,
        names: Vec<String>,
    },
    Mkdir {
        name: String,
    },
    /// Nhập tên mới: đổi tên, hoặc sao chép với tên mới
    Name {
        /// Rename hoặc Copy
        kind: JobKind,
        path: PathBuf,
        is_dir: bool,
        /// thư mục chứa tên mới
        dir: PathBuf,
        name: String,
        clash: Option<RenameClash>,
        checking: Option<NameCheck>,
    },
    Delete {
        sources: Vec<PathBuf>,
        permanent: bool,
    },
    /// Không đưa vào Thùng rác được → hỏi xóa vĩnh viễn
    NotRecycled {
        items: Vec<(PathBuf, String)>,
    },
    TabRename {
        p: usize,
        t: usize,
        name: String,
    },
    Message(String),
    Keys,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum SettingsTab {
    General,
    Quick,
    OpenWith,
    Colors,
    Highlights,
    Theme,
}

#[derive(Default)]
struct TreeState {
    children: HashMap<String, Vec<PathBuf>>,
    expanded: HashSet<String>,
    synced: String,
    scroll_pending: bool,
}

pub struct App {
    cfg: Config,
    panels: [Panel; 2],
    active: usize,
    pv: Previewer,
    jobs: Vec<Arc<Job>>,
    dialog: Option<Dialog>,
    dialog_focus: bool,
    settings_open: bool,
    settings_tab: SettingsTab,
    sizes: SizeCache,
    tree: TreeState,
    drives: Vec<PathBuf>,
    drives_checked: Instant,
    space_cache: HashMap<String, (Option<(u64, u64)>, Instant)>,
    dirty: bool,
    last_save: Instant,
    qsearch: String,
    qsearch_t: Instant,
    viewer_open: bool,
    status: Option<(String, Instant)>,
    job_errors: Option<Vec<String>>,
    /// Phím bấm dồn trong cùng khung hình, đứng sau một phím lệnh: xử lý ở khung hình kế
    key_queue: Vec<(Key, Modifiers, bool)>,
    /// Mục không vào Thùng rác được, chờ hỏi khi hộp thoại đang mở đóng lại
    not_recycled: Vec<(PathBuf, String)>,
    preview_w: f32,
    icons: IconCache,
    host: PreviewHost,
    /// trình phát video / nhạc trong khung xem trước
    video: crate::video::VideoPlayer,
    video_rect: Option<Rect>,
    /// file video được bấm ▶ khi tắt tự phát
    media_started: Option<PathBuf>,
    hwnd: Option<winshell::Hwnd>,
    /// vùng dành cho trình xem của Windows trong khung hình này
    host_rect: Option<Rect>,
    host_path: Option<PathBuf>,
    quick_rects: Vec<(Rect, usize)>,
    toolbar_rect: Rect,
    panel_rects: [Rect; 2],
    drag: Option<DragState>,
    drop_row: Option<PathBuf>,
    /// vị trí dòng con trỏ của mỗi khung (để mở menu bằng bàn phím)
    cursor_rects: [Rect; 2],
    /// menu dự phòng của RCommander khi không mở được menu Windows
    fallback_menu: Option<(usize, Pos2)>,
    /// menu nền dự phòng (khi không mở được menu Windows)
    fallback_bg: Option<(usize, Pos2)>,
    refresh_at: Option<Instant>,
    search_text: String,
    focus_search: bool,
    /// icon tùy chọn của các nút (ảnh .png/.ico…)
    img_icons: HashMap<String, Option<egui::TextureHandle>>,
    theme_preview: crate::themeui::PreviewState,
    /// tiêu đề cửa sổ hiện tại (hiện trên taskbar)
    win_title: String,
    preview_action: Option<preview::PreviewAction>,
    /// chặn Backspace thừa ngay sau khi xóa hết chữ trong ô lọc
    bs_guard: BackspaceGuard,
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn contrast(c: Rgb) -> Color32 {
    let l = 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    if l > 150.0 { Color32::from_rgb(20, 20, 20) } else { Color32::WHITE }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = cc.egui_ctx.clone();
        winshell::com_init();
        crate::i18n::apply("auto");
        let cfg = Config::load();
        crate::i18n::apply(&cfg.language);
        let mut cfg = cfg;
        // cấu hình cũ (trước khi có bảng màu) đang dùng giao diện tối
        if cfg.dark_mode && !cfg.theme.dark_ui {
            cfg.theme = config::Theme::dark();
        }
        // màu gắn với màu hệ thống Windows: lấy lại theo cài đặt Windows hiện tại
        cfg.theme.resolve_sys();
        setup_fonts(&ctx);
        apply_style(&ctx, &cfg);

        let mk_panel = |i: usize| {
            let mut tabs: Vec<Tab> = cfg.tabs[i].iter().map(Tab::from_save).collect();
            if tabs.is_empty() {
                tabs.push(Tab::new(dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))));
            }
            for t in tabs.iter_mut() {
                if !t.path.exists() {
                    t.path = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
                }
                t.reload(cfg.show_hidden, &ctx);
            }
            let active = cfg.active_tab[i].min(tabs.len() - 1);
            Panel { tabs, active }
        };
        let panels = [mk_panel(0), mk_panel(1)];
        Self {
            active: cfg.active_panel.min(1),
            panels,
            pv: Previewer::new(ctx.clone()),
            jobs: Vec::new(),
            dialog: None,
            dialog_focus: false,
            settings_open: false,
            settings_tab: SettingsTab::General,
            sizes: Arc::new(Mutex::new(HashMap::new())),
            tree: TreeState::default(),
            drives: fsutil::drives(),
            drives_checked: Instant::now(),
            space_cache: HashMap::new(),
            dirty: false,
            last_save: Instant::now(),
            qsearch: String::new(),
            qsearch_t: Instant::now(),
            viewer_open: false,
            status: None,
            job_errors: None,
            key_queue: Vec::new(),
            not_recycled: Vec::new(),
            preview_w: 0.0,
            icons: IconCache::new(&ctx),
            host: PreviewHost::new(),
            video: crate::video::VideoPlayer::new(),
            video_rect: None,
            media_started: None,
            hwnd: None,
            host_rect: None,
            host_path: None,
            quick_rects: Vec::new(),
            toolbar_rect: Rect::NOTHING,
            panel_rects: [Rect::NOTHING; 2],
            drag: None,
            drop_row: None,
            cursor_rects: [Rect::NOTHING; 2],
            fallback_menu: None,
            fallback_bg: None,
            refresh_at: None,
            search_text: String::new(),
            focus_search: false,
            img_icons: HashMap::new(),
            theme_preview: Default::default(),
            win_title: String::new(),
            preview_action: None,
            bs_guard: BackspaceGuard::default(),
            cfg,
        }
    }

    fn tab(&self) -> &Tab {
        self.panels[self.active].tab()
    }
    fn tab_mut(&mut self) -> &mut Tab {
        self.panels[self.active].tab_mut()
    }
    fn other(&self) -> usize {
        1 - self.active
    }

    /// Chế độ 1 khung: khung ẩn coi như không có. Trả về true (kèm thông báo) nếu lệnh cần khung kia.
    fn no_other_panel(&mut self) -> bool {
        if self.cfg.single_panel {
            self.set_status(tr("Đang ở chế độ 1 khung: bật lại 2 khung (Ctrl+F9) để dùng lệnh này"));
        }
        self.cfg.single_panel
    }

    fn set_status(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), Instant::now()));
    }

    fn save_config(&mut self) {
        for i in 0..2 {
            self.cfg.tabs[i] = self.panels[i].tabs.iter().map(|t| t.to_save()).collect();
            self.cfg.active_tab[i] = self.panels[i].active;
        }
        self.cfg.active_panel = self.active;
        if let Err(e) = self.cfg.save() {
            self.set_status(tf("Không lưu được cấu hình: {}", &[&e]));
        }
        self.dirty = false;
        self.last_save = Instant::now();
    }

    fn navigate(&mut self, p: usize, path: PathBuf, focus: Option<String>, ctx: &egui::Context) {
        let hidden = self.cfg.show_hidden;
        let panel = &mut self.panels[p];
        if panel.tab().locked && path_key(&path) != path_key(&panel.tab().path) {
            // Tab bị khóa: mở thư mục trong tab mới (giống Double Commander)
            let mut t = Tab::new(path);
            t.focus_after_load = focus;
            t.reload(hidden, ctx);
            panel.tabs.insert(panel.active + 1, t);
            panel.active += 1;
        } else {
            panel.tab_mut().go(path, focus, hidden, ctx);
        }
        self.dirty = true;
    }

    fn refresh_all(&mut self, ctx: &egui::Context) {
        let h = self.cfg.show_hidden;
        for (i, p) in self.panels.iter_mut().enumerate() {
            // khung đang ẩn: để yên, sẽ đọc lại khi bật 2 khung
            if !self.cfg.single_panel || i == self.active {
                p.tab_mut().reload(h, ctx);
            }
        }
        self.tree.children.clear();
    }

    fn disk_space_cached(&mut self, root: &Path) -> Option<(u64, u64)> {
        let k = path_key(root);
        if let Some((v, t)) = self.space_cache.get(&k)
            && t.elapsed().as_secs() < 5
        {
            return *v;
        }
        let v = fsutil::disk_space(root);
        self.space_cache.insert(k, (v, Instant::now()));
        v
    }

    // -----------------------------------------------------------------------
    // Bàn phím

    fn handle_keys(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        let mut events = std::mem::take(&mut self.key_queue);
        if ctx.text_edit_focused() {
            text_edit_clipboard(ctx);
            return;
        }
        if self.dialog.is_some() || ctx.any_popup_open() {
            return;
        }
        ctx.input_mut(|i| {
            let shift_down = i.modifiers.shift;

            i.events.retain(|e| match e {
                // egui đổi Ctrl+C / Ctrl+X / Ctrl+V thành sự kiện riêng: bắt lại để chép/cắt/dán file
                egui::Event::Copy => {
                    events.push((Key::C, if shift_down { Modifiers::CTRL | Modifiers::SHIFT } else { Modifiers::CTRL }, false));
                    false
                }
                egui::Event::Cut => {
                    events.push((Key::X, Modifiers::CTRL, false));
                    false
                }
                egui::Event::Paste(_) => {
                    events.push((Key::V, Modifiers::CTRL, false));
                    false
                }
                egui::Event::Key { key, pressed: true, modifiers, repeat, .. } if is_our_key(*key, *modifiers) => {
                    events.push((*key, *modifiers, *repeat));
                    false
                }
                _ => true,
            });
        });
        let texts: Vec<String> =
            ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None }).collect());
        let hidden = self.cfg.show_hidden;
        let queued = actions.len();
        let mut events = events.into_iter();
        while let Some((key, m, repeat)) = events.next() {
            if key != Key::Backspace {
                self.bs_guard = BackspaceGuard::default();
            }
            let ctrl = m.ctrl || m.command;
            let shift = m.shift;
            let alt = m.alt;
            let tab = self.panels[self.active].tab_mut();
            let page = tab.page_rows();
            match (key, ctrl, shift, alt) {
                (Key::ArrowUp, false, s, false) | (Key::ArrowDown, false, s, false) => {
                    let d = if key == Key::ArrowUp { -1 } else { 1 };
                    if s {
                        tab.toggle_select(tab.cursor);
                    }
                    tab.move_cursor(d);
                }
                (Key::PageUp, false, _, false) => tab.move_cursor(-page),
                (Key::PageDown, false, _, false) => tab.move_cursor(page),
                (Key::Home, false, s, false) => {
                    if s {
                        let c = tab.cursor;
                        tab.select_range(0, c, true);
                    }
                    tab.set_cursor(0)
                }
                (Key::End, false, s, false) => {
                    let n = tab.view.len().saturating_sub(1);
                    if s {
                        let c = tab.cursor;
                        tab.select_range(c, n, true);
                    }
                    tab.set_cursor(n)
                }
                (Key::Enter, false, false, false) => {
                    let r = tab.cursor;
                    actions.push(Action::Open { p: self.active, row: r })
                }
                (Key::Enter, false, false, true) => actions.push(Action::Properties),
                (Key::Backspace, false, false, false) if !tab.filter.is_empty() => {
                    tab.filter.pop();
                    tab.rebuild_view(None);
                    // tính giờ sau khi dựng lại danh sách (thư mục lớn có thể mất một lúc)
                    if tab.filter.is_empty() {
                        self.bs_guard.arm(Instant::now());
                    }
                }
                // vừa xóa hết chữ lọc mà vẫn đang bấm dồn / giữ phím: không nhảy ra thư mục cha
                (Key::Backspace, false, false, false) if self.bs_guard.swallow(repeat, Instant::now()) => {}
                (Key::Backspace, false, false, false) | (Key::PageUp, true, false, false) => actions.push(Action::Up(self.active)),
                (Key::Enter, true, false, false) => {
                    if let Some(e) = tab.current()
                        && !e.is_parent
                        && tab.search.is_some()
                    {
                        actions.push(Action::GoToContaining(e.path.clone()));
                    }
                }
                (Key::PageDown, true, false, false) => {
                    let r = tab.cursor;
                    actions.push(Action::Open { p: self.active, row: r })
                }
                (Key::ArrowLeft, false, false, true) => actions.push(Action::History(self.active, -1)),
                (Key::ArrowRight, false, false, true) => actions.push(Action::History(self.active, 1)),
                (Key::Tab, false, false, false) => {
                    if !self.no_other_panel() {
                        actions.push(Action::SetActive(self.other()));
                    }
                }
                (Key::Tab, true, s, false) => {
                    let p = &mut self.panels[self.active];
                    let n = p.tabs.len();
                    let t = if s { (p.active + n - 1) % n } else { (p.active + 1) % n };
                    actions.push(Action::SelectTab { p: self.active, t });
                }
                (Key::Insert, false, false, false) => {
                    let c = tab.cursor;
                    tab.toggle_select(c);
                    tab.move_cursor(1);
                }
                (Key::Space, false, false, false) => {
                    let c = tab.cursor;
                    tab.toggle_select(c);
                    if let Some(e) = tab.current()
                        && e.is_dir
                        && !e.is_parent
                    {
                        fsutil::spawn_dir_size(e.path.clone(), self.sizes.clone(), ctx.clone());
                    }
                }
                (Key::F10, false, true, false) => actions.push(Action::NativeMenu { p: self.active, keyboard: true }),
                (Key::F2, false, false, false) | (Key::F6, false, true, false) => actions.push(Action::Rename),
                (Key::F3, false, false, false) => actions.push(Action::View),
                (Key::F4, false, false, false) => actions.push(Action::Edit),
                (Key::F5, false, false, false) => actions.push(Action::Copy),
                (Key::F5, false, true, false) => actions.push(Action::CopyAs),
                (Key::F6, false, false, false) => actions.push(Action::Move),
                (Key::F7, false, false, false) => actions.push(Action::Mkdir),
                (Key::F8, false, s, false) | (Key::Delete, false, s, false) => actions.push(Action::Delete(s)),
                (Key::A, true, false, false) => actions.push(Action::SelectAll(true)),
                (Key::A, true, true, false) => actions.push(Action::SelectAll(false)),
                (Key::I, true, false, false) => actions.push(Action::Invert),
                (Key::T, true, true, false) => actions.push(Action::ReopenTab),
                (Key::T, true, false, false) => actions.push(Action::NewTab(self.active)),
                (Key::W, true, false, false) => {
                    let t = self.panels[self.active].active;
                    actions.push(Action::CloseTab { p: self.active, t })
                }
                (Key::R, true, false, false) | (Key::F5, true, false, false) => actions.push(Action::Refresh),
                (Key::H, true, false, false) => {
                    self.cfg.show_hidden = !self.cfg.show_hidden;
                    actions.push(Action::Refresh);
                    actions.push(Action::Dirty);
                }
                (Key::U, true, false, false) => actions.push(Action::SwapPanels),
                (Key::F, true, false, false) => actions.push(Action::Filter),
                (Key::D, true, false, false) => actions.push(Action::AddHot),
                (Key::O, true, false, false) => {
                    if let Some(e) = tab.current()
                        && e.is_dir
                    {
                        actions.push(Action::NavigateOther(e.path.clone()));
                    }
                }
                (Key::Equals, true, false, false) => actions.push(Action::Equalize),
                (Key::Q, true, false, false) => actions.push(Action::TogglePreview),
                (Key::Q, true, true, false) => actions.push(Action::TogglePreviewFiles),
                (Key::F7, false, false, true) | (Key::F, true, true, false) => self.focus_search = true,
                (Key::F9, false, false, false) => actions.push(Action::ToggleTree),
                (Key::F9, true, false, false) => actions.push(Action::ToggleSinglePanel),
                (Key::C, true, true, false) => actions.push(Action::CopyPathText),
                (Key::C, true, false, false) => actions.push(Action::ClipCopy(false)),
                (Key::X, true, false, false) => actions.push(Action::ClipCopy(true)),
                (Key::V, true, false, false) => actions.push(Action::ClipPaste),
                (Key::L, true, false, false) => {
                    tab.path_edit = Some(tab.path.display().to_string());
                }
                (Key::Backslash, true, false, false) => {
                    let root = fsutil::drive_root(&tab.path);
                    actions.push(Action::Navigate { p: self.active, path: root });
                }
                (Key::Escape, false, false, false) => {
                    if tab.filter_open || !tab.filter.is_empty() {
                        tab.filter.clear();
                        tab.filter_open = false;
                        tab.rebuild_view(None);
                    }
                    self.qsearch.clear();
                }
                (k, true, false, false) if digit(k).is_some() => {
                    let d = digit(k).unwrap();
                    if d == 0 {
                        actions.push(Action::Highlight(None));
                    } else if d <= PALETTE.len() {
                        actions.push(Action::Highlight(Some(PALETTE[d - 1].1)));
                    }
                }
                _ => {}
            }
            // Lệnh chỉ chạy ở cuối khung hình, còn phím mũi tên / đánh dấu có tác dụng ngay. Để các phím
            // sau lại khung hình kế, nếu không "F6 rồi ↓" bấm nhanh sẽ di chuyển nhầm file kế tiếp.
            if actions.len() > queued {
                self.key_queue = events.collect();
                if !self.key_queue.is_empty() {
                    ctx.request_repaint();
                }
                return;
            }
        }
        let _ = hidden;
        // Gõ chữ = lọc danh sách (mặc định), hoặc nhảy nhanh tới file theo tên
        if self.cfg.type_to_filter && !texts.is_empty() && !ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command) {
            let tab = self.tab_mut();
            let mut added = false;
            for t in texts.iter() {
                if t == " " && tab.filter.is_empty() {
                    continue;
                }
                tab.filter.push_str(t);
                added = true;
            }
            if added {
                tab.rebuild_view(None);
                // đặt con trỏ vào mục khớp đầu tiên (bỏ qua "..")
                let first = (0..tab.view.len()).find(|&r| tab.entry_at(r).is_some_and(|e| !e.is_parent)).unwrap_or(0);
                tab.set_cursor(first);
            }
            return;
        }
        if !texts.is_empty() && !ctx.input(|i| i.modifiers.ctrl || i.modifiers.alt || i.modifiers.command) {
            if self.qsearch_t.elapsed().as_millis() > 1200 {
                self.qsearch.clear();
            }
            for t in texts {
                if t == " " {
                    continue;
                }
                self.qsearch.push_str(&t);
            }
            self.qsearch_t = Instant::now();
            let q = self.qsearch.to_lowercase();
            if !q.is_empty() {
                let tab = self.tab_mut();
                if let Some(pos) =
                    (0..tab.view.len()).find(|&r| tab.entry_at(r).map(|e| e.name.to_lowercase().starts_with(&q)).unwrap_or(false))
                {
                    tab.set_cursor(pos);
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Xử lý hành động

    fn apply(&mut self, a: Action, ctx: &egui::Context) {
        let hidden = self.cfg.show_hidden;
        match a {
            Action::SetActive(p) => self.active = p,
            Action::Click { p, row, mods } => {
                self.active = p;
                let clears = self.cfg.click_clears_selection;
                let tab = self.panels[p].tab_mut();
                if mods.ctrl || mods.command {
                    tab.toggle_select(row);
                    tab.anchor = Some(row);
                } else if mods.shift {
                    let a = tab.anchor.unwrap_or(tab.cursor);
                    tab.select_range(a, row, true);
                } else {
                    // bấm thường vào file chưa chọn: bỏ chọn nhóm file đang bôi đỏ (giống Explorer)
                    if clears && tab.entry_at(row).is_some_and(|e| !tab.is_selected(e)) {
                        tab.selected.clear();
                    }
                    tab.anchor = Some(row);
                }
                tab.cursor = row;
            }
            Action::RightClick { p, row } => {
                self.active = p;
                self.panels[p].tab_mut().cursor = row;
            }
            Action::Open { p, row } => {
                self.active = p;
                let Some(e) = self.panels[p].tab().entry_at(row).cloned() else { return };
                if e.is_parent {
                    self.apply(Action::Up(p), ctx);
                } else if e.is_dir {
                    self.navigate(p, e.path, None, ctx);
                } else if let Err(err) = open::that_detached(&e.path) {
                    self.set_status(tf("Không mở được: {}", &[&err]));
                }
            }
            Action::Navigate { p, path } => {
                self.active = p;
                self.navigate(p, path, None, ctx);
            }
            Action::NavigateNewTab { p, path } => {
                let mut t = Tab::new(normalize(&path));
                t.reload(hidden, ctx);
                let panel = &mut self.panels[p];
                panel.tabs.insert(panel.active + 1, t);
                panel.active += 1;
                self.active = p;
                self.dirty = true;
            }
            Action::NavigateOther(path) => {
                if self.no_other_panel() {
                    return;
                }
                let o = self.other();
                self.navigate(o, path, None, ctx);
            }
            Action::Up(p) => {
                if self.panels[p].tab().search.is_some() {
                    self.panels[p].tab_mut().exit_search(hidden, ctx);
                    return;
                }
                let tab = self.panels[p].tab();
                if let Some(parent) = fsutil::parent_dir(&tab.path) {
                    let name = fsutil::file_name(&tab.path);
                    self.navigate(p, parent, Some(name), ctx);
                }
            }
            Action::History(p, d) => self.panels[p].tab_mut().go_history(d, hidden, ctx),
            Action::Sort { p, key } => {
                let tab = self.panels[p].tab_mut();
                if tab.sort == key {
                    tab.sort_desc = !tab.sort_desc;
                } else {
                    tab.sort = key;
                    tab.sort_desc = matches!(key, SortKey::Size | SortKey::Date);
                }
                let keep = tab.current().map(|e| e.name.clone());
                tab.sort_entries();
                tab.rebuild_view(keep.as_deref());
            }
            Action::MoveTab { p, from, to } => {
                let panel = &mut self.panels[p];
                if from < panel.tabs.len() && to <= panel.tabs.len() && to != from && to != from + 1 {
                    let active = panel.active;
                    let tab = panel.tabs.remove(from);
                    let to = if to > from { to - 1 } else { to };
                    panel.tabs.insert(to, tab);
                    // giữ nguyên tab đang mở
                    panel.active = if active == from {
                        to
                    } else if from < active && active <= to {
                        active - 1
                    } else if to <= active && active < from {
                        active + 1
                    } else {
                        active
                    };
                    self.dirty = true;
                }
            }
            Action::SelectTab { p, t } => {
                let panel = &mut self.panels[p];
                if t < panel.tabs.len() {
                    panel.active = t;
                    let tab = panel.tab_mut();
                    tab.pending_scroll = Some(tab.scroll_y);
                    tab.auto_refresh(hidden, ctx);
                }
                self.active = p;
                self.dirty = true;
            }
            Action::NewTab(p) => {
                let path = self.panels[p].tab().path.clone();
                self.apply(Action::NavigateNewTab { p, path }, ctx);
            }
            Action::CloseTab { p, t } => {
                let panel = &mut self.panels[p];
                if panel.tabs.len() > 1 && t < panel.tabs.len() {
                    if panel.tabs[t].locked {
                        self.set_status(tr("Tab đang khóa – mở khóa trước khi đóng"));
                        return;
                    }
                    let closed = panel.tabs.remove(t);
                    self.cfg.closed_tabs.push(closed.to_save());
                    if self.cfg.closed_tabs.len() > 20 {
                        self.cfg.closed_tabs.remove(0);
                    }
                    let panel = &mut self.panels[p];
                    if panel.active >= panel.tabs.len() || panel.active > t {
                        panel.active = panel.active.saturating_sub(1);
                    }
                    let tab = panel.tab_mut();
                    tab.pending_scroll = Some(tab.scroll_y);
                    self.dirty = true;
                }
            }
            Action::CloseOtherTabs { p, t } => {
                let panel = &mut self.panels[p];
                let keep_key = t;
                let mut i = 0;
                panel.tabs.retain(|tab| {
                    let k = i == keep_key || tab.locked;
                    i += 1;
                    k
                });
                panel.active = panel.active.min(panel.tabs.len() - 1);
                self.dirty = true;
            }
            Action::DuplicateTab { p, t } => {
                let src = &self.panels[p].tabs[t];
                let mut n = Tab::new(src.path.clone());
                n.color = src.color;
                n.reload(hidden, ctx);
                self.panels[p].tabs.insert(t + 1, n);
                self.panels[p].active = t + 1;
                self.dirty = true;
            }
            Action::RenameTab { p, t } => {
                let name = self.panels[p].tabs[t].title.clone().unwrap_or_default();
                self.open_dialog(Dialog::TabRename { p, t, name });
            }
            Action::Highlight(color) => {
                let targets = self.tab().targets();
                for t in &targets {
                    let k = path_key(t);
                    match color {
                        Some(c) => {
                            self.cfg.highlights.insert(k, c);
                        }
                        None => {
                            self.cfg.highlights.remove(&k);
                        }
                    }
                }
                self.dirty = true;
            }
            Action::OpenWith(i) => {
                let Some(app) = self.cfg.open_with.get(i).cloned() else { return };
                self.run_app(&app.path, &app.args);
            }
            Action::OpenDefault => {
                if let Some(e) = self.tab().current()
                    && let Err(err) = open::that_detached(&e.path)
                {
                    self.set_status(tf("Không mở được: {}", &[&err]));
                }
            }
            Action::ShowInExplorer => {
                if let Some(e) = self.tab().current() {
                    platform::show_in_explorer(&e.path);
                }
            }
            Action::Properties => {
                if let Some(e) = self.tab().current() {
                    let p = if e.is_parent { self.tab().path.clone() } else { e.path.clone() };
                    platform::properties(&p);
                }
            }
            Action::CopyPathText => {
                let t = self.tab().targets();
                let s = if t.is_empty() {
                    self.tab().path.display().to_string()
                } else {
                    t.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\r\n")
                };
                ctx.copy_text(s);
                self.set_status(tr("Đã chép đường dẫn vào clipboard"));
            }
            Action::ClipCopy(cut) => {
                let t = self.tab().targets();
                if !t.is_empty() && platform::clipboard_set_files(&t, cut) {
                    self.set_status(tf("Đã {} {} mục vào clipboard", &[&if cut { tr("cắt") } else { tr("chép") }, &t.len()]));
                }
            }
            Action::ClipPaste => {
                if let Some((files, cut)) = platform::clipboard_get_files()
                    && !files.is_empty()
                {
                    let dest = self.tab().path.clone();
                    let kind = if cut { JobKind::Move } else { JobKind::Copy };
                    // dán vào chính thư mục chứa file: tạo bản sao có tên mới (giống Explorer)
                    let (same, other): (Vec<PathBuf>, Vec<PathBuf>) =
                        files.into_iter().partition(|f| f.parent().is_some_and(|pp| path_key(pp) == path_key(&dest)));
                    if !same.is_empty() && kind == JobKind::Copy {
                        self.start_job(kind, same, dest.clone(), Overwrite::RenameNew, ctx);
                    }
                    if !other.is_empty() {
                        self.apply(Action::DropCopy { files: other, dest, kind }, ctx);
                    }
                } else if let Some(h) = self.hwnd {
                    // không có danh sách file thường (vd: chép từ Remote Desktop – file ảo):
                    // nhờ lệnh Paste của Windows
                    let dir = self.tab().path.clone();
                    if winshell::shell_paste(h, &dir) {
                        self.refresh_at = Some(Instant::now() + std::time::Duration::from_millis(800));
                    } else {
                        self.set_status(tr("Clipboard không có file để dán"));
                    }
                }
            }
            Action::Copy | Action::Move => {
                let sources = self.tab().targets();
                if sources.is_empty() {
                    return;
                }
                let kind = if matches!(a, Action::Copy) { JobKind::Copy } else { JobKind::Move };
                // chế độ 1 khung: không dùng thư mục của khung ẩn, mở hộp thoại để nhập nơi đến
                let target = if self.cfg.single_panel { self.active } else { self.other() };
                let other_path = self.panels[target].tab().path.clone();
                let same_dir = path_key(&other_path) == path_key(&self.tab().path);
                // không hỏi: chép ngay sang khung kia, chỉ hỏi khi có file trùng
                if !self.cfg.confirm_drop && !same_dir {
                    self.apply(Action::DropCopy { files: sources, dest: other_path, kind }, ctx);
                    return;
                }
                let mut dest = other_path.display().to_string();
                if same_dir && sources.len() == 1 {
                    // cùng thư mục (hoặc chế độ 1 khung): gợi ý tên mới (sao chép thành / đổi tên)
                    dest = sources[0].display().to_string();
                }
                self.open_dialog(Dialog::CopyMove { kind, sources, dest, overwrite: Overwrite::Skip, from_drop: !same_dir });
            }
            Action::CopyAs => {
                let sources = self.tab().targets();
                if sources.is_empty() {
                    return;
                }
                // nhiều mục thì không đặt tên từng cái được: chép như F5.
                // Chế độ 1 khung: hộp thoại của F5 cho nhập cả nơi đến lẫn tên mới
                if sources.len() > 1 || self.cfg.single_panel {
                    self.apply(Action::Copy, ctx);
                    return;
                }
                let src = &sources[0];
                let is_dir = self.tab().entries.iter().any(|e| e.is_dir && e.path == *src);
                let d = Dialog::Name {
                    kind: JobKind::Copy,
                    path: src.clone(),
                    is_dir,
                    dir: self.panels[self.other()].tab().path.clone(),
                    name: fsutil::file_name(src),
                    clash: None,
                    checking: None,
                };
                self.open_dialog(d);
            }
            Action::Mkdir => {
                let name = match self.tab().current() {
                    Some(e) if !e.is_parent => e.stem().to_string(),
                    _ => String::new(),
                };
                self.open_dialog(Dialog::Mkdir { name: if name.is_empty() { tr("Thư mục mới").into() } else { name } });
            }
            Action::Rename => {
                if let Some(e) = self.tab().current()
                    && !e.is_parent
                {
                    let d = Dialog::Name {
                        kind: JobKind::Rename,
                        path: e.path.clone(),
                        is_dir: e.is_dir,
                        dir: e.path.parent().unwrap_or(Path::new("")).to_path_buf(),
                        name: e.name.clone(),
                        clash: None,
                        checking: None,
                    };
                    self.open_dialog(d);
                }
            }
            Action::Delete(permanent) => {
                let sources = self.tab().targets();
                if sources.is_empty() {
                    return;
                }
                if self.cfg.confirm_delete {
                    self.open_dialog(Dialog::Delete { sources, permanent });
                } else {
                    let k = if permanent { JobKind::DeleteForever } else { JobKind::Trash };
                    self.start_job(k, sources, PathBuf::new(), Overwrite::Skip, ctx);
                }
            }
            Action::View => {
                self.viewer_open = !self.viewer_open;
            }
            Action::Edit => {
                if let Some(e) = self.tab().current()
                    && !e.is_dir
                {
                    let ed = self.cfg.editor.clone();
                    self.run_app(&ed, "\"%f\"");
                }
            }
            Action::Refresh => {
                self.refresh_all(ctx);
                self.pv.reload();
            }
            Action::Quick(i) => {
                let Some(q) = self.cfg.quick_items.get(i).cloned() else { return };
                match q.kind {
                    QuickKind::Folder => {
                        let p = self.active;
                        self.navigate(p, PathBuf::from(&q.path), None, ctx);
                    }
                    QuickKind::App => {
                        // chỉ mở file (không mở thư mục); không có file nào thì chạy ứng dụng như bình thường
                        let tab = self.tab();
                        let files: Vec<PathBuf> = tab.targets().into_iter().filter(|p| !p.is_dir()).collect();
                        let dir = tab.path.clone();
                        let args = if platform::opens_files(&q.args) && !files.is_empty() {
                            q.args.clone()
                        } else {
                            platform::strip_file_args(&q.args)
                        };
                        self.launch_with(&q.path, &args, files.first().map(|p| p.as_path()), &files, &dir);
                    }
                }
            }
            Action::Search(q) => {
                let q = q.trim().to_string();
                if q.is_empty() {
                    return;
                }
                let p = self.active;
                let root = self.panels[p].tab().path.clone();
                let mut t = Tab::new(root);
                t.search = Some(q);
                t.reload(hidden, ctx);
                let panel = &mut self.panels[p];
                // dùng lại tab tìm kiếm đang mở (nếu có) thay vì mở thêm tab
                if panel.tab().search.is_some() {
                    let a = panel.active;
                    panel.tabs[a] = t;
                } else {
                    panel.tabs.insert(panel.active + 1, t);
                    panel.active += 1;
                }
            }
            Action::GoToContaining(path) => {
                if let Some(parent) = path.parent() {
                    let p = self.active;
                    let name = fsutil::file_name(&path);
                    self.panels[p].tab_mut().stop_search();
                    self.panels[p].tab_mut().search = None;
                    self.navigate(p, parent.to_path_buf(), Some(name), ctx);
                }
            }
            Action::SelectCreated { paths, follow } => {
                let Some(dir) = paths[0].parent().map(path_key) else { return };
                for (i, panel) in self.panels.iter_mut().enumerate() {
                    if self.cfg.single_panel && i != self.active {
                        continue;
                    }
                    let tab = panel.tab_mut();
                    if tab.search.is_none() && path_key(&tab.path) == dir {
                        if i == self.active && !follow {
                            tab.reload(hidden, ctx);
                            continue;
                        }
                        if paths.len() > 1 {
                            tab.selected = paths.iter().map(|p| path_key(p)).collect();
                        }
                        tab.focus_after_load = Some(fsutil::file_name(&paths[0]));
                        tab.reload(hidden, ctx);
                    }
                }
            }
            Action::QuickIcon(i, icon) => {
                if let Some(q) = self.cfg.quick_items.get_mut(i) {
                    q.icon = icon;
                    self.dirty = true;
                }
            }
            Action::ColWidths(w) => {
                self.cfg.col_widths = w;
                self.dirty = true;
            }
            Action::QuickSetMode(i, on) => {
                if let Some(q) = self.cfg.quick_items.get_mut(i) {
                    q.args = platform::set_open_files(&q.args, on);
                    self.dirty = true;
                }
            }
            Action::QuickRemove(i) => {
                if i < self.cfg.quick_items.len() {
                    self.cfg.quick_items.remove(i);
                    self.dirty = true;
                }
            }
            Action::QuickMove(i, d) => {
                let j = i as isize + d;
                if j >= 0 && (j as usize) < self.cfg.quick_items.len() {
                    self.cfg.quick_items.swap(i, j as usize);
                    self.dirty = true;
                }
            }
            Action::AddQuickFolder => {
                let p = self.tab().path.clone();
                self.cfg.quick_items.push(QuickItem {
                    name: fsutil::file_name(&p),
                    path: p.display().to_string(),
                    kind: QuickKind::Folder,
                    args: String::new(),
                    icon: None,
                });
                self.dirty = true;
            }
            Action::AddQuickApp => {
                if let Some(f) = pick_program() {
                    self.cfg.quick_items.push(QuickItem {
                        name: f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
                        path: f.display().to_string(),
                        kind: QuickKind::App,
                        args: "%s".into(),
                        icon: None,
                    });
                    self.dirty = true;
                }
            }
            Action::AddHot => {
                let p = self.tab().path.clone();
                if !self.cfg.hotlist.iter().any(|h| path_key(Path::new(&h.path)) == path_key(&p)) {
                    self.cfg.hotlist.push(QuickItem {
                        name: fsutil::file_name(&p),
                        path: p.display().to_string(),
                        kind: QuickKind::Folder,
                        args: String::new(),
                        icon: None,
                    });
                    self.dirty = true;
                    self.set_status(tf("Đã thêm vào Yêu thích: {}", &[&p.display()]));
                }
            }
            Action::RemoveHot(i) => {
                if i < self.cfg.hotlist.len() {
                    self.cfg.hotlist.remove(i);
                    self.dirty = true;
                }
            }
            Action::SwapPanels => {
                if self.no_other_panel() {
                    return;
                }
                let [a, b] = &mut self.panels;
                std::mem::swap(a, b);
                self.dirty = true;
            }
            Action::Equalize => {
                if self.no_other_panel() {
                    return;
                }
                let p = self.tab().path.clone();
                let o = self.other();
                self.navigate(o, p, None, ctx);
            }
            Action::SelectAll(on) => self.tab_mut().select_all(on),
            Action::Invert => self.tab_mut().invert_selection(),
            Action::Filter => {
                let t = self.tab_mut();
                t.filter_open = !t.filter_open;
                if !t.filter_open {
                    t.filter.clear();
                    t.rebuild_view(None);
                }
            }
            Action::OpenSettings => self.settings_open = true,
            Action::OpenCmd => {
                let dir = self.tab().path.clone();
                let prog = if cfg!(windows) { "cmd.exe" } else { "x-terminal-emulator" };
                let mut c = std::process::Command::new(prog);
                c.current_dir(&dir);
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(0x0000_0010); // CREATE_NEW_CONSOLE
                }
                if let Err(e) = c.spawn() {
                    self.set_status(tf("Không mở được CMD: {}", &[&e]));
                }
            }
            Action::Dirty => self.dirty = true,
            Action::Exit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::ReopenTab => {
                if let Some(s) = self.cfg.closed_tabs.pop() {
                    let mut t = Tab::from_save(&s);
                    t.reload(hidden, ctx);
                    let panel = &mut self.panels[self.active];
                    panel.tabs.insert(panel.active + 1, t);
                    panel.active += 1;
                    self.dirty = true;
                } else {
                    self.set_status(tr("Không có tab nào vừa đóng"));
                }
            }
            Action::TogglePreview => {
                self.cfg.show_preview = !self.cfg.show_preview;
                self.dirty = true;
            }
            Action::TogglePreviewFiles => {
                self.cfg.preview_files = !self.cfg.preview_files;
                self.dirty = true;
                self.set_status(if self.cfg.preview_files {
                    tr("Đã bật xem nội dung file")
                } else {
                    tr("Đã tắt xem nội dung file")
                });
            }
            Action::ToggleSinglePanel => {
                self.cfg.single_panel = !self.cfg.single_panel;
                // khung kia hiện lại: đọc lại vì lúc ẩn không được làm mới
                let o = self.other();
                let tab = self.panels[o].tab_mut();
                if !self.cfg.single_panel && tab.search.is_none() {
                    tab.reload(hidden, ctx);
                }
                self.dirty = true;
            }
            Action::ToggleTree => {
                self.cfg.show_tree = !self.cfg.show_tree;
                self.dirty = true;
            }
            Action::StartDrag { p, row } => {
                let tab = self.panels[p].tab();
                let Some(e) = tab.entry_at(row) else { return };
                if e.is_parent {
                    return;
                }
                let files = if tab.is_selected(e) { tab.targets() } else { vec![e.path.clone()] };
                self.active = p;
                self.panels[p].tab_mut().cursor = row;
                self.drag = Some(DragState { files });
            }
            Action::QuickWithFiles { i, files } => {
                let Some(q) = self.cfg.quick_items.get(i).cloned() else { return };
                match q.kind {
                    QuickKind::App => {
                        let args = if q.args.contains("%s") || q.args.contains("%f") {
                            q.args.clone()
                        } else {
                            format!("{} %s", q.args).trim().to_string()
                        };
                        let dir = self.tab().path.clone();
                        self.launch_with(&q.path, &args, files.first().map(|p| p.as_path()), &files, &dir);
                    }
                    QuickKind::Folder => {
                        let kind = if ctx.input(|i| i.modifiers.shift) { JobKind::Move } else { JobKind::Copy };
                        self.apply(Action::DropCopy { files, dest: PathBuf::from(&q.path), kind }, ctx);
                    }
                }
            }
            Action::DropCopy { files, dest, kind } => {
                let files: Vec<PathBuf> = files
                    .into_iter()
                    .filter(|f| path_key(f) != path_key(&dest) && f.parent().is_none_or(|pp| path_key(pp) != path_key(&dest)))
                    .collect();
                // nhiều file thả cùng lúc có thể đến ở các khung hình liên tiếp: gộp vào hộp thoại đang mở
                if let Some(Dialog::CopyMove { sources, dest: d, .. }) = &mut self.dialog
                    && path_key(Path::new(d.as_str())) == path_key(&dest)
                {
                    for f in files {
                        if !sources.contains(&f) {
                            sources.push(f);
                        }
                    }
                    return;
                }
                if files.is_empty() {
                    return;
                }
                if self.cfg.confirm_drop {
                    self.open_dialog(Dialog::CopyMove {
                        kind,
                        sources: files,
                        dest: dest.display().to_string(),
                        overwrite: Overwrite::Skip,
                        from_drop: true,
                    });
                    return;
                }
                // không hỏi: chỉ hỏi khi có file trùng tên ở đích
                let dup = |f: &PathBuf| f.file_name().filter(|n| dest.join(n).exists()).map(|n| n.to_string_lossy().into_owned());
                if let Some(Dialog::Conflict { sources, dest: d, names, .. }) = &mut self.dialog
                    && path_key(d) == path_key(&dest)
                {
                    for f in files {
                        if !sources.contains(&f) {
                            if let Some(n) = dup(&f) {
                                names.push(n);
                            }
                            sources.push(f);
                        }
                    }
                    return;
                }
                let names: Vec<String> = files.iter().filter_map(dup).collect();
                if names.is_empty() {
                    let n = files.len();
                    // có mục bị bỏ qua: giữ thông báo của start_job
                    if self.start_job(kind, files, dest.clone(), Overwrite::Skip, ctx) == n {
                        let msg =
                            if kind == JobKind::Move { "Đang di chuyển {} mục vào {}" } else { "Đang sao chép {} mục vào {}" };
                        self.set_status(tf(msg, &[&n, &fsutil::file_name(&dest)]));
                    }
                } else {
                    self.open_dialog(Dialog::Conflict { kind, sources: files, dest, names });
                }
            }
            Action::NativeMenu { p, keyboard } => {
                self.active = p;
                let files = self.tab().targets();
                if files.is_empty() {
                    self.apply(Action::BackgroundMenu { p, keyboard }, ctx);
                    return;
                }
                let (entries, table) = self.menu_entries(&files);
                let at = if keyboard {
                    let r = self.cursor_rects[p];
                    let ppp = ctx.pixels_per_point();
                    self.hwnd.map(|h| winshell::client_to_screen(h, ((r.min.x + 40.0) * ppp) as i32, (r.max.y * ppp) as i32))
                } else {
                    None
                };
                let Some(hwnd) = self.hwnd else {
                    self.fallback_menu = ctx.pointer_latest_pos().map(|pos| (p, pos));
                    return;
                };
                let shift = ctx.input(|i| i.modifiers.shift);
                match winshell::show_context_menu(hwnd, &files, &entries, at, shift) {
                    winshell::MenuOutcome::Ours(id) => {
                        if let Some(a) = table.into_iter().nth(id as usize) {
                            self.apply(a, ctx);
                        }
                    }
                    winshell::MenuOutcome::Rename => self.apply(Action::Rename, ctx),
                    winshell::MenuOutcome::OpenFolder => {
                        let path = files[0].clone();
                        self.navigate(p, path, None, ctx);
                    }
                    winshell::MenuOutcome::Invoked => {
                        self.refresh_at = Some(Instant::now() + std::time::Duration::from_millis(600));
                    }
                    winshell::MenuOutcome::Cancelled => {}
                    winshell::MenuOutcome::Failed => {
                        let pos = if keyboard { Some(self.cursor_rects[p].left_bottom()) } else { ctx.pointer_latest_pos() };
                        self.fallback_menu = pos.map(|pos| (p, pos));
                    }
                }
            }
            Action::BackgroundMenu { p, keyboard } => {
                self.active = p;
                let folder = self.panels[p].tab().path.clone();
                let (entries, table) = self.background_entries(p);
                let at = if keyboard {
                    let r = self.cursor_rects[p];
                    let ppp = ctx.pixels_per_point();
                    self.hwnd.map(|h| winshell::client_to_screen(h, ((r.min.x + 40.0) * ppp) as i32, (r.max.y * ppp) as i32))
                } else {
                    None
                };
                let Some(hwnd) = self.hwnd else {
                    self.fallback_bg = ctx.pointer_latest_pos().map(|pos| (p, pos));
                    return;
                };
                let shift = ctx.input(|i| i.modifiers.shift);
                match winshell::show_background_menu(hwnd, &folder, &entries, at, shift) {
                    winshell::MenuOutcome::Ours(id) => {
                        if let Some(a) = table.into_iter().nth(id as usize) {
                            self.apply(a, ctx);
                        }
                    }
                    winshell::MenuOutcome::Invoked => {
                        self.refresh_at = Some(Instant::now() + std::time::Duration::from_millis(600));
                    }
                    winshell::MenuOutcome::Failed => {
                        self.fallback_bg = ctx.pointer_latest_pos().or(Some(self.cursor_rects[p].left_bottom())).map(|pos| (p, pos));
                    }
                    _ => {}
                }
            }
            Action::FolderProperties(p) => {
                let path = self.panels[p].tab().path.clone();
                platform::properties(&path);
            }
            Action::DropOnToolbar(files) => {
                for f in files {
                    let is_dir = f.is_dir();
                    let name = if is_dir {
                        fsutil::file_name(&f)
                    } else {
                        f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
                    };
                    self.cfg.quick_items.push(QuickItem {
                        name,
                        path: f.display().to_string(),
                        kind: if is_dir { QuickKind::Folder } else { QuickKind::App },
                        args: if is_dir { String::new() } else { "%s".into() },
                        icon: None,
                    });
                }
                self.dirty = true;
                self.set_status(tr("Đã thêm vào thanh công cụ"));
            }
        }
    }

    fn run_app(&mut self, prog: &str, args: &str) {
        let tab = self.tab();
        let cur = tab.current().filter(|e| !e.is_parent).map(|e| e.path.clone());
        let sel = tab.targets();
        let dir = tab.path.clone();
        self.launch_with(prog, args, cur.as_deref(), &sel, &dir);
    }

    fn launch_with(&mut self, prog: &str, args: &str, cur: Option<&Path>, sel: &[PathBuf], dir: &Path) {
        let a = platform::expand_args(args, cur, sel, dir);
        if let Err(e) = platform::launch(prog, &a, dir) {
            self.set_status(tf("Không chạy được {}: {}", &[&prog, &e]));
        }
    }

    fn open_dialog(&mut self, d: Dialog) {
        self.dialog = Some(d);
        self.dialog_focus = true;
    }

    // -----------------------------------------------------------------------
    // Vẽ giao diện

    fn menu_bar(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(tr("Tệp"), |ui| {
                if ui.add(egui::Button::new(tr("Tạo thư mục")).shortcut_text("F7")).clicked() {
                    acts.push(Action::Mkdir);
                }
                if ui.add(egui::Button::new(tr("Đổi tên")).shortcut_text("F2")).clicked() {
                    acts.push(Action::Rename);
                }
                if ui.add(egui::Button::new(tr("Sao chép")).shortcut_text("F5")).clicked() {
                    acts.push(Action::Copy);
                }
                if ui.add(egui::Button::new(tr("Sao chép với tên mới…")).shortcut_text("Shift+F5")).clicked() {
                    acts.push(Action::CopyAs);
                }
                if ui.add(egui::Button::new(tr("Di chuyển")).shortcut_text("F6")).clicked() {
                    acts.push(Action::Move);
                }
                if ui.add(egui::Button::new(tr("Xóa vào Thùng rác")).shortcut_text("F8")).clicked() {
                    acts.push(Action::Delete(false));
                }
                if ui.add(egui::Button::new(tr("Xóa vĩnh viễn")).shortcut_text("Shift+Del")).clicked() {
                    acts.push(Action::Delete(true));
                }
                ui.separator();
                if ui.add(egui::Button::new(tr("Thuộc tính")).shortcut_text("Alt+Enter")).clicked() {
                    acts.push(Action::Properties);
                }
                if ui.button(tr("Mở CMD tại đây")).clicked() {
                    acts.push(Action::OpenCmd);
                }
                ui.separator();
                if ui.button(tr("Thoát")).clicked() {
                    acts.push(Action::Exit);
                }
            });
            ui.menu_button(tr("Đánh dấu"), |ui| {
                if ui.add(egui::Button::new(tr("Chọn tất cả")).shortcut_text("Ctrl+A")).clicked() {
                    acts.push(Action::SelectAll(true));
                }
                if ui.add(egui::Button::new(tr("Bỏ chọn tất cả")).shortcut_text("Ctrl+Shift+A")).clicked() {
                    acts.push(Action::SelectAll(false));
                }
                if ui.add(egui::Button::new(tr("Đảo chọn")).shortcut_text("Ctrl+I")).clicked() {
                    acts.push(Action::Invert);
                }
                if ui.add(egui::Button::new(tr("Lọc theo tên")).shortcut_text("Ctrl+F")).clicked() {
                    acts.push(Action::Filter);
                }
                ui.separator();
                ui.menu_button(tr("Tô màu đánh dấu"), |ui| highlight_menu(ui, acts));
            });
            ui.menu_button("Tab", |ui| {
                let p = self.active;
                let t = self.panels[p].active;
                if ui.add(egui::Button::new(tr("Tab mới")).shortcut_text("Ctrl+T")).clicked() {
                    acts.push(Action::NewTab(p));
                }
                if ui.add(egui::Button::new(tr("Đóng tab")).shortcut_text("Ctrl+W")).clicked() {
                    acts.push(Action::CloseTab { p, t });
                }
                if ui
                    .add_enabled(
                        !self.cfg.closed_tabs.is_empty(),
                        egui::Button::new(tr("Mở lại tab vừa đóng")).shortcut_text("Ctrl+Shift+T"),
                    )
                    .clicked()
                {
                    acts.push(Action::ReopenTab);
                }
                if ui.button(tr("Đổi tên tab…")).clicked() {
                    acts.push(Action::RenameTab { p, t });
                }
                let tab = &mut self.panels[p].tabs[t];
                if ui.checkbox(&mut tab.locked, tr("Khóa tab")).changed() {
                    acts.push(Action::Dirty);
                }
                ui.menu_button(tr("Màu tab"), |ui| tab_color_menu(ui, tab, acts));
            });
            ui.menu_button(tr("Yêu thích"), |ui| {
                if ui.add(egui::Button::new(tr("★ Thêm thư mục hiện tại")).shortcut_text("Ctrl+D")).clicked() {
                    acts.push(Action::AddHot);
                    ui.close();
                }
                if !self.cfg.hotlist.is_empty() {
                    ui.separator();
                }
                hotlist_menu(ui, &self.cfg.hotlist, self.active, acts);
            });
            ui.menu_button(tr("Hiển thị"), |ui| {
                if ui.checkbox(&mut self.cfg.show_hidden, tr("Hiện file ẩn  (Ctrl+H)")).changed() {
                    acts.push(Action::Refresh);
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.show_tree, tr("Cây thư mục  (F9)")).changed() {
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.show_preview, tr("Khung xem trước  (Ctrl+Q)")).changed() {
                    acts.push(Action::Dirty);
                }
                let mut single = self.cfg.single_panel;
                if ui.checkbox(&mut single, tr("Chỉ 1 khung duyệt file  (Ctrl+F9)")).changed() {
                    acts.push(Action::ToggleSinglePanel);
                }
                if ui.checkbox(&mut self.cfg.show_icons, tr("Icon file theo Windows")).changed() {
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.dir_brackets, tr("Tên thư mục trong dấu [ ]")).changed() {
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.tabs_multiline, tr("Tab xuống nhiều dòng khi mở nhiều tab")).changed() {
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.tree_follow, tr("Cây tự theo thư mục hiện tại")).changed() {
                    acts.push(Action::Dirty);
                }
                if ui.checkbox(&mut self.cfg.dark_mode, tr("Giao diện tối")).changed() {
                    self.cfg.theme = if self.cfg.dark_mode { config::Theme::dark() } else { config::Theme::light() };
                    apply_style(ui.ctx(), &self.cfg);
                    acts.push(Action::Dirty);
                }
                ui.menu_button("🌐 Ngôn ngữ / Language", |ui| {
                    if language_picker(ui, &mut self.cfg.language) {
                        acts.push(Action::Dirty);
                    }
                });
                ui.separator();
                if ui.add_enabled(!single, egui::Button::new(tr("Đổi chỗ 2 khung")).shortcut_text("Ctrl+U")).clicked() {
                    acts.push(Action::SwapPanels);
                }
                if ui.add_enabled(!single, egui::Button::new(tr("Khung kia = khung này")).shortcut_text("Ctrl+=")).clicked() {
                    acts.push(Action::Equalize);
                }
                if ui.add(egui::Button::new(tr("Làm mới")).shortcut_text("Ctrl+R")).clicked() {
                    acts.push(Action::Refresh);
                }
            });
            ui.menu_button(tr("Cấu hình"), |ui| {
                if ui.button(tr("Cài đặt…")).clicked() {
                    acts.push(Action::OpenSettings);
                }
                if ui.button(tr("Mở thư mục cấu hình")).clicked() {
                    let p = config::config_path();
                    if let Some(d) = p.parent() {
                        let _ = std::fs::create_dir_all(d);
                        let _ = open::that_detached(d);
                    }
                }
            });
            ui.menu_button(tr("Trợ giúp"), |ui| {
                if ui.button(tr("Phím tắt")).clicked() {
                    self.open_dialog(Dialog::Keys);
                }
                ui.separator();
                if ui.button(tf("Phiên bản {}", &[&env!("CARGO_PKG_VERSION")])).clicked() {
                    self.open_dialog(Dialog::About);
                }
            });
        });
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let normal_style = ui.style().clone();
        flat_style(ui);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui.button("⬆").on_hover_text(tr("Lên thư mục cha (Backspace)")).clicked() {
                acts.push(Action::Up(self.active));
            }
            if ui.button("⟳").on_hover_text(tr("Làm mới (Ctrl+R)")).clicked() {
                acts.push(Action::Refresh);
            }
            if ui.button(">_").on_hover_text(tr("Mở CMD tại thư mục hiện tại")).clicked() {
                acts.push(Action::OpenCmd);
            }
            if ui
                .selectable_label(self.cfg.show_tree, format!("🌲 {}", tr("Cây")))
                .on_hover_text(tr("Bật/tắt cây thư mục (F9)"))
                .clicked()
            {
                acts.push(Action::ToggleTree);
            }
            if ui
                .selectable_label(self.cfg.show_preview, format!("👁 {}", tr("Xem trước")))
                .on_hover_text(tr("Bật/tắt khung xem trước (Ctrl+Q)"))
                .clicked()
            {
                acts.push(Action::TogglePreview);
            }
            if ui
                .selectable_label(self.cfg.single_panel, format!("▭ {}", tr("1 khung")))
                .on_hover_text(tr("Chỉ hiện 1 khung duyệt file, cao hết chiều dọc. Khung kia được giữ nguyên tới khi bật lại (Ctrl+F9)"))
                .clicked()
            {
                acts.push(Action::ToggleSinglePanel);
            }
            ui.separator();
            let n = self.cfg.quick_items.len();
            self.quick_rects.clear();
            let drag_pos = if self.drag.is_some() { ui.ctx().pointer_latest_pos() } else { None };
            for (i, q) in self.cfg.quick_items.iter().enumerate() {
                let (custom_tex, emoji) = match q.icon.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    Some(ic) if is_emoji_icon(ic) => (None, Some(ic.to_string())),
                    Some(ic) => (custom_icon(&mut self.img_icons, &mut self.icons, ui.ctx(), ic), None),
                    None => (None, None),
                };
                let tex = if custom_tex.is_some() || emoji.is_some() { custom_tex } else { match q.kind {
                    QuickKind::Folder => self.icons.get(Path::new(&q.path), true, ""),
                    QuickKind::App => {
                        let exe = platform::resolve_program(&q.path);
                        let ext = exe.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                        self.icons.get(&exe, false, &ext)
                    }
                } };
                let btn = match (tex, &emoji) {
                    (_, Some(e)) => egui::Button::new(format!("{e} {}", q.name)),
                    (Some(id), _) => egui::Button::image_and_text(egui::Image::new((id, Vec2::splat(16.0))), q.name.as_str()),
                    (None, None) => egui::Button::new(format!(
                        "{} {}",
                        if q.kind == QuickKind::Folder { "📁" } else { "▶" },
                        q.name
                    )),
                };
                let r = ui.add(btn).on_hover_text(if q.kind == QuickKind::App {
                    let mode = if platform::opens_files(&q.args) {
                        tr("Bấm: mở các file đang chọn bằng ứng dụng này (không chọn file thì chỉ chạy ứng dụng).")
                    } else {
                        tr("Bấm: chỉ chạy ứng dụng.")
                    };
                    format!("{} {}\n{}\n{}", q.path, q.args, mode, tr("Kéo file thả vào nút để mở bằng ứng dụng này. Chuột phải để đổi chế độ."))
                } else {
                    q.path.clone()
                });
                if let Some(p) = drag_pos
                    && r.rect.contains(p)
                {
                    ui.painter().rect_stroke(r.rect.expand(1.0), 3.0, Stroke::new(2.0, ui.visuals().selection.bg_fill), egui::StrokeKind::Outside);
                }
                self.quick_rects.push((r.rect, i));
                if r.clicked() {
                    acts.push(Action::Quick(i));
                }
                r.context_menu(|ui| {
                    if q.kind == QuickKind::App {
                        let on = platform::opens_files(&q.args);
                        ui.label(RichText::new(tr("Khi bấm nút:")).strong());
                        if ui.radio(on, tr("Mở file đang chọn bằng ứng dụng này")).clicked() {
                            acts.push(Action::QuickSetMode(i, true));
                            ui.close();
                        }
                        if ui.radio(!on, tr("Chỉ chạy ứng dụng")).clicked() {
                            acts.push(Action::QuickSetMode(i, false));
                            ui.close();
                        }
                        ui.separator();
                    }
                    ui.menu_button(tr("Icon"), |ui| {
                        if ui.button(tr("Chọn icon từ file… (.ico, .png, .exe, .dll)")).clicked() {
                            if let Some(f) = pick_icon_file() {
                                acts.push(Action::QuickIcon(i, Some(f.display().to_string())));
                            }
                            ui.close();
                        }
                        ui.label(tr("Hoặc chọn emoji:"));
                        ui.horizontal_wrapped(|ui| {
                            ui.set_max_width(220.0);
                            for e in ICON_EMOJIS {
                                if ui.button(*e).clicked() {
                                    acts.push(Action::QuickIcon(i, Some(e.to_string())));
                                    ui.close();
                                }
                            }
                        });
                        ui.separator();
                        if ui.button(tr("Icon mặc định")).clicked() {
                            acts.push(Action::QuickIcon(i, None));
                            ui.close();
                        }
                    });
                    ui.separator();
                    if ui.button(tr("◀ Sang trái")).clicked() && i > 0 {
                        acts.push(Action::QuickMove(i, -1));
                    }
                    if ui.button(tr("▶ Sang phải")).clicked() && i + 1 < n {
                        acts.push(Action::QuickMove(i, 1));
                    }
                    if ui.button(tr("Sửa…")).clicked() {
                        acts.push(Action::OpenSettings);
                        self.settings_tab = SettingsTab::Quick;
                    }
                    if ui.button(tr("Xóa khỏi thanh")).clicked() {
                        acts.push(Action::QuickRemove(i));
                    }
                });
            }
            ui.menu_button("＋", |ui| {
                if ui.button(tr("📁 Thêm thư mục hiện tại")).clicked() {
                    acts.push(Action::AddQuickFolder);
                }
                if ui.button(tr("▶ Thêm ứng dụng…")).clicked() {
                    acts.push(Action::AddQuickApp);
                }
                if ui.button(tr("Sửa thanh công cụ…")).clicked() {
                    acts.push(Action::OpenSettings);
                    self.settings_tab = SettingsTab::Quick;
                }
            });
            ui.separator();
            // ô tìm kiếm: phải bấm vào ô (hoặc Alt+F7 / Ctrl+Shift+F) rồi gõ, Enter để tìm
            let r = ui
                .scope(|ui| {
                    *ui.style_mut() = (*normal_style).clone();
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_text)
                            .desired_width(230.0)
                            .hint_text(tr("🔍 Tìm file (cả thư mục con)…")),
                    )
                })
                .inner;
            if std::mem::take(&mut self.focus_search) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                acts.push(Action::Search(self.search_text.clone()));
            }
            r.on_hover_text(tr("Tìm theo tên trong thư mục hiện tại và mọi thư mục con. Dùng được ký tự đại diện: *.pdf, hoa*don*. Nhiều mẫu cách nhau bởi dấu ; (Alt+F7)"));
        });
    }

    fn fkey_bar(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        // tiến trình các tác vụ nền
        let mut remove = Vec::new();
        let at = self.tab().current().map(|e| e.path.clone());
        for (i, j) in self.jobs.iter().enumerate() {
            let st = j.state.lock().unwrap();
            if st.finished {
                if !st.errors.is_empty() {
                    // nhiều tác vụ xong sát nhau: gộp lỗi, không để lỗi sau che lỗi trước
                    self.job_errors.get_or_insert_default().extend(st.errors.iter().cloned());
                }
                if !st.not_recycled.is_empty() {
                    self.not_recycled.extend(st.not_recycled.iter().cloned());
                }
                // cập nhật danh sách ngay, không đợi đọc lại thư mục
                let gone: std::collections::HashSet<String> = st.gone.iter().map(|p| path_key(p)).collect();
                for (k, panel) in self.panels.iter_mut().enumerate() {
                    if self.cfg.single_panel && k != self.active {
                        continue;
                    }
                    let tab = panel.tab_mut();
                    tab.remove_gone(&gone);
                    if j.kind == JobKind::Rename
                        && let (Some(from), Some(to)) = (j.sources.first(), st.created.first())
                    {
                        // ghi đè: bỏ dòng của file cũ, nếu không sẽ có hai dòng trùng tên
                        if path_key(from) != path_key(to) {
                            tab.remove_gone(&std::iter::once(path_key(to)).collect());
                        }
                        tab.apply_rename(from, to);
                    }
                }
                // đổi tên xong: giữ màu đánh dấu
                if j.kind == JobKind::Rename
                    && let (Some(from), Some(to)) = (j.sources.first(), st.created.first())
                    && let Some(c) = self.cfg.highlights.remove(&path_key(from))
                {
                    self.cfg.highlights.insert(path_key(to), c);
                    self.dirty = true;
                }
                if matches!(j.kind, JobKind::Copy | JobKind::Move | JobKind::Rename) && !st.created.is_empty() {
                    acts.push(Action::SelectCreated { paths: st.created.clone(), follow: at == j.origin });
                }
                remove.push(i);
                continue;
            }
            let cur = st.current.clone();
            let txt = if st.total_bytes > 0 {
                format!("{} / {}", fmt_size(st.done_bytes), fmt_size(st.total_bytes))
            } else {
                format!("{} / {}", st.done_files, st.total_files)
            };
            drop(st);
            ui.horizontal(|ui| {
                ui.label(&j.title);
                ui.add(egui::ProgressBar::new(j.progress()).desired_width(220.0).text(txt));
                if ui.button(tr("Hủy")).clicked() {
                    j.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                ui.weak(cur);
            });
        }
        if !remove.is_empty() {
            for i in remove.into_iter().rev() {
                self.jobs.remove(i);
            }
            acts.push(Action::Refresh);
        }
        // không chen ngang hộp thoại đang mở (vd: đang gõ tên mới)
        if self.dialog.is_none() && !self.not_recycled.is_empty() {
            self.dialog = Some(Dialog::NotRecycled { items: std::mem::take(&mut self.not_recycled) });
        }
        if let Some(errs) = self.job_errors.clone() {
            let n = errs.len();
            ui.horizontal(|ui| {
                ui.colored_label(Color32::from_rgb(200, 60, 60), tf("Tác vụ vừa xong có {} lỗi/cảnh báo", &[&n]));
                if ui.button(tr("Xem")).clicked() {
                    let msg = errs.join("\n");
                    self.dialog = Some(Dialog::Message(msg));
                }
                if ui.button(tr("Bỏ qua")).clicked() {
                    self.job_errors = None;
                }
            });
        }
        if let Some((s, t)) = &self.status {
            if t.elapsed().as_secs() < 6 {
                ui.weak(s);
            } else {
                self.status = None;
            }
        }
        {
            let items: [(&str, fn() -> Action); 7] = [
                (tr("F2 Đổi tên"), || Action::Rename),
                (tr("F3 Xem"), || Action::View),
                (tr("F4 Sửa"), || Action::Edit),
                (tr("Shift+F5 Sao chép"), || Action::CopyAs),
                (tr("F6 Di chuyển"), || Action::Move),
                (tr("F7 Thư mục mới"), || Action::Mkdir),
                (tr("F8 Xóa"), || Action::Delete(false)),
            ];
            // thanh phím F kiểu phẳng (giống Double Commander): ô chia đều, vạch ngăn mỏng
            let h = 24.0;
            let (bar, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
            let w = bar.width() / items.len() as f32;
            let vis = ui.visuals().clone();
            let line = vis.widgets.noninteractive.bg_stroke.color;
            let font = egui::TextStyle::Button.resolve(ui.style());
            ui.painter().hline(bar.x_range(), bar.min.y, Stroke::new(1.0, line));
            for (i, (label, f)) in items.into_iter().enumerate() {
                let r = Rect::from_min_size(Pos2::new(bar.min.x + i as f32 * w, bar.min.y), Vec2::new(w, h));
                let resp = ui.interact(r, ui.make_persistent_id(("fkey", i)), Sense::click());
                if resp.is_pointer_button_down_on() {
                    ui.painter().rect_filled(r.shrink(1.0), 0.0, vis.selection.bg_fill.gamma_multiply(0.6));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r.shrink(1.0), 0.0, vis.selection.bg_fill.gamma_multiply(0.3));
                    ui.painter().rect_stroke(r.shrink(1.0), 0.0, Stroke::new(1.0, vis.selection.bg_fill), egui::StrokeKind::Inside);
                }
                // "F5" đậm + tên lệnh
                let (key, rest) = label.split_once(' ').unwrap_or((label, ""));
                let mut job = egui::text::LayoutJob::default();
                job.append(key, 0.0, egui::TextFormat { font_id: font.clone(), color: vis.strong_text_color(), ..Default::default() });
                job.append(
                    &format!(" {rest}"),
                    0.0,
                    egui::TextFormat { font_id: font.clone(), color: vis.text_color(), ..Default::default() },
                );
                let galley = ui.fonts_mut(|fo| fo.layout_job(job));
                let pos = r.center() - galley.size() / 2.0;
                ui.painter().with_clip_rect(r).galley(pos, galley, vis.text_color());
                if i > 0 {
                    ui.painter().vline(r.min.x, r.y_range().shrink(4.0), Stroke::new(1.0, line));
                }
                if resp.clicked() {
                    acts.push(f());
                }
            }
        }
    }

    fn tree_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let cur = self.tab().path.clone();
        let cur_key = path_key(&cur);
        if self.cfg.tree_follow && self.tree.synced != cur_key {
            self.tree.synced = cur_key.clone();
            for a in cur.ancestors().skip(1) {
                self.tree.expanded.insert(path_key(a));
            }
            self.tree.scroll_pending = true;
        }
        ui.horizontal(|ui| {
            ui.strong(tr("Cây thư mục"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("⟳").on_hover_text(tr("Làm mới cây")).clicked() {
                    self.tree.children.clear();
                }
                if ui.small_button("⌖").on_hover_text(tr("Tới thư mục hiện tại")).clicked() {
                    self.tree.synced.clear();
                    self.cfg.tree_follow = true;
                }
            });
        });
        ui.separator();
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(h) = dirs::home_dir() {
            roots.push(h);
        }
        roots.extend(self.drives.iter().cloned());
        let cur_root = match fsutil::unc_parts(&cur) {
            Some((server, _, _)) => PathBuf::from(format!("\\\\{server}")),
            None => fsutil::drive_root(&cur),
        };
        if fsutil::is_network(&cur) && !roots.iter().any(|r| path_key(r) == path_key(&cur_root)) {
            roots.push(cur_root);
        }
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in roots {
                self.tree_node(ui, &r, 0, &cur_key, acts);
            }
        });
        self.tree.scroll_pending = false;
    }

    fn tree_node(&mut self, ui: &mut egui::Ui, path: &Path, depth: usize, cur_key: &str, acts: &mut Vec<Action>) {
        let key = path_key(path);
        let expanded = self.tree.expanded.contains(&key);
        let row_h = ui.text_style_height(&egui::TextStyle::Body) + 4.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width().max(160.0), row_h), Sense::click());
        let is_cur = key == cur_key;
        let vis = ui.visuals();
        let th = self.cfg.theme.clone();
        if is_cur {
            ui.painter().rect_filled(rect, 2.0, c32(th.cursor_bg));
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 2.0, vis.widgets.hovered.bg_fill);
        }
        let x0 = rect.min.x + 4.0 + depth as f32 * 14.0;
        let arrow_rect = Rect::from_center_size(Pos2::new(x0 + 6.0, rect.center().y), Vec2::splat(12.0));
        let col = if is_cur { c32(th.cursor_text) } else { vis.text_color() };
        paint_triangle(ui.painter(), arrow_rect, expanded, col);
        let tex =
            if self.cfg.show_icons { if depth == 0 { self.icons.get_path(path) } else { self.icons.get(path, true, "") } } else { None };
        match tex {
            Some(id) => {
                let ir = Rect::from_center_size(Pos2::new(x0 + 18.0, rect.center().y), Vec2::splat(16.0));
                ui.painter().image(id, ir, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
            None => paint_folder(ui.painter(), Pos2::new(x0 + 16.0, rect.center().y), depth == 0),
        }
        let name = if depth == 0 {
            if dirs::home_dir().map(|h| path_key(&h) == key).unwrap_or(false) {
                format!("🏠 {}", fsutil::file_name(path))
            } else {
                path.display().to_string()
            }
        } else {
            fsutil::file_name(path)
        };
        ui.painter().text(
            Pos2::new(x0 + 34.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            egui::TextStyle::Body.resolve(ui.style()),
            col,
        );
        if is_cur && self.tree.scroll_pending {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        let ptr = resp.interact_pointer_pos();
        if resp.clicked() {
            if ptr.map(|p| arrow_rect.expand(3.0).contains(p)).unwrap_or(false) {
                self.toggle_tree(&key, path);
            } else {
                acts.push(Action::Navigate { p: self.active, path: path.to_path_buf() });
            }
        }
        if resp.double_clicked() {
            self.toggle_tree(&key, path);
        }
        resp.context_menu(|ui| {
            if ui.button(tr("Mở trong tab mới")).clicked() {
                acts.push(Action::NavigateNewTab { p: self.active, path: path.to_path_buf() });
            }
            if !self.cfg.single_panel && ui.button(tr("Mở ở khung kia")).clicked() {
                acts.push(Action::NavigateOther(path.to_path_buf()));
            }
            if ui.button(tr("Mở trong Explorer")).clicked() {
                let _ = open::that_detached(path);
            }
        });
        if expanded {
            if !self.tree.children.contains_key(&key) {
                let c = fsutil::list_subdirs(path, self.cfg.show_hidden);
                self.tree.children.insert(key.clone(), c);
            }
            let kids = self.tree.children.get(&key).cloned().unwrap_or_default();
            for k in kids {
                self.tree_node(ui, &k, depth + 1, cur_key, acts);
            }
        }
    }

    fn toggle_tree(&mut self, key: &str, _path: &Path) {
        if !self.tree.expanded.remove(key) {
            self.tree.expanded.insert(key.to_string());
            self.tree.children.remove(key); // đọc lại khi mở
        }
    }

    fn panels_ui(&mut self, ui: &mut egui::Ui, acts: &mut Vec<Action>) {
        let avail = ui.available_rect_before_wrap();
        // chế độ 1 khung: chỉ khung đang dùng, cao hết chiều dọc; khung ẩn không bị lệnh nào tác động
        if self.cfg.single_panel {
            let p = self.active;
            self.panel_rects[1 - p] = Rect::NOTHING;
            ui.scope_builder(egui::UiBuilder::new().max_rect(avail).id_salt(("panel", p)), |ui| {
                ui.set_clip_rect(avail.intersect(ui.clip_rect()));
                self.file_panel(ui, p, avail, acts);
            });
            ui.allocate_rect(avail, Sense::hover());
            return;
        }
        let split_h = 6.0;
        let h = avail.height() - split_h;
        let top_h = (h * self.cfg.split_frac).clamp(100.0_f32.min(h / 2.0), (h - 100.0).max(h / 2.0));
        let top_rect = Rect::from_min_size(avail.min, Vec2::new(avail.width(), top_h));
        let split_rect = Rect::from_min_size(Pos2::new(avail.min.x, top_rect.max.y), Vec2::new(avail.width(), split_h));
        let bot_rect = Rect::from_min_max(Pos2::new(avail.min.x, split_rect.max.y), avail.max);

        for (p, r) in [(0usize, top_rect), (1usize, bot_rect)] {
            ui.scope_builder(egui::UiBuilder::new().max_rect(r).id_salt(("panel", p)), |ui| {
                ui.set_clip_rect(r.intersect(ui.clip_rect()));
                self.file_panel(ui, p, r, acts);
            });
        }
        let sr = ui.interact(split_rect, ui.make_persistent_id("splitter"), Sense::drag());
        if sr.hovered() || sr.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if sr.dragged() && h > 0.0 {
            self.cfg.split_frac = (self.cfg.split_frac + sr.drag_delta().y / h).clamp(0.1, 0.9);
        }
        if sr.drag_stopped() {
            self.dirty = true;
        }
        if sr.double_clicked() {
            self.cfg.split_frac = 0.5;
        }
        let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.painter().hline(split_rect.x_range(), split_rect.center().y, stroke);
        ui.allocate_rect(avail, Sense::hover());
    }

    /// Trình xem trước của Windows và trình phát video giữ file mở. Đóng chúng trước khi xóa /
    /// di chuyển, nếu không Windows chỉ đánh dấu "chờ xóa": file vẫn còn đó nhưng không mở được.
    fn release_preview(&mut self) {
        self.host.close();
        self.video.close();
    }

    /// Chạy một tác vụ file ở nền. Bỏ qua những mục mà tác vụ trước còn đang xử lý
    /// (bấm nhanh hai lần, hoặc tác vụ trước bị treo). Trả về số mục thực sự được chạy.
    fn start_job(&mut self, kind: JobKind, sources: Vec<PathBuf>, mut dest: PathBuf, ow: Overwrite, ctx: &egui::Context) -> usize {
        let total = sources.len();
        let free: Vec<PathBuf> = sources.into_iter().filter(|s| !self.path_busy(kind, s)).collect();
        let n = free.len();
        // run_job coi "1 nguồn + đích chưa có" là đổi tên: khi chỉ còn 1 mục do lọc bớt thì đích vẫn là thư mục
        if n == 1
            && total > 1
            && matches!(kind, JobKind::Copy | JobKind::Move)
            && !dest.is_dir()
            && let Some(name) = free[0].file_name()
        {
            dest.push(name);
        }
        if n > 0 {
            self.release_preview();
            let rel = self.host.releaser();
            let origin = self.tab().current().map(|e| e.path.clone());
            self.jobs.push(fsutil::spawn_job(kind, free, dest, ow, ctx.clone(), origin, move || {
                // trình xem bị treo thì vẫn làm tiếp: file thường đã được đọc vào RAM, không bị giữ
                if kind != JobKind::Copy {
                    rel.wait(std::time::Duration::from_secs(3));
                }
            }));
        }
        if n < total {
            self.set_status(tf("Bỏ qua {} mục đang được tác vụ khác xử lý", &[&(total - n)]));
        }
        n
    }

    fn path_busy(&self, kind: JobKind, p: &Path) -> bool {
        self.jobs.iter().any(|j| j.blocks(kind, p))
    }

    /// Đang có việc xóa / di chuyển chạy nền: tạm không mở file trong khung xem trước
    fn file_job_running(&self) -> bool {
        self.jobs.iter().any(|j| j.kind != JobKind::Copy && !j.state.lock().unwrap().finished)
    }

    /// Khung duyệt file + dấu hiệu khung đang dùng. Vạch màu (phía trên / bên trái) có chỗ riêng,
    /// cách nội dung một khoảng, nên không đè lên nội dung.
    fn file_panel(&mut self, ui: &mut egui::Ui, p: usize, rect: Rect, acts: &mut Vec<Action>) {
        let is_active = self.active == p;
        if ui.rect_contains_pointer(rect) && ui.input(|i| i.pointer.any_pressed()) && !is_active {
            acts.push(Action::SetActive(p));
        }
        let mark = self.cfg.active_mark;
        let thick = self.cfg.active_mark_size.clamp(1.0, 10.0);
        let reserve = thick + 4.0; // vạch + khoảng cách tới nội dung
        let inner = match mark {
            1 => Rect::from_min_max(Pos2::new(rect.min.x, rect.min.y + reserve), rect.max),
            2 => Rect::from_min_max(Pos2::new(rect.min.x + reserve, rect.min.y), rect.max),
            _ => rect,
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            ui.set_clip_rect(inner.intersect(ui.clip_rect()));
            self.file_panel_body(ui, p, inner, acts);
        });
        if is_active {
            let col = c32(self.cfg.theme.panel_border);
            let pt = ui.painter().with_clip_rect(rect.expand(1.0));
            match mark {
                0 => {
                    pt.rect_stroke(rect.shrink(0.5), 2.0, Stroke::new(1.5, col), egui::StrokeKind::Inside);
                }
                1 => {
                    pt.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), thick)), 0.0, col);
                }
                2 => {
                    pt.rect_filled(Rect::from_min_size(rect.min, Vec2::new(thick, rect.height())), 0.0, col);
                }
                _ => {}
            }
        }
    }

    fn file_panel_body(&mut self, ui: &mut egui::Ui, p: usize, rect: Rect, acts: &mut Vec<Action>) {
        let is_active = self.active == p;
        let vis = ui.visuals().clone();
        let cur_path = self.panels[p].tab().path.clone();
        let cur_root = path_key(&fsutil::drive_root(&cur_path));
        let space = self.disk_space_cached(&fsutil::drive_root(&cur_path));

        // --- Thanh ổ đĩa
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for d in &self.drives {
                let label = d.display().to_string();
                let label = label.trim_end_matches(['\\', '/']);
                let label = if label.is_empty() { "/" } else { label };
                let sel = path_key(d) == cur_root;
                if ui.selectable_label(sel, label).clicked() {
                    acts.push(Action::Navigate { p, path: d.clone() });
                }
            }
            ui.separator();
            if let Some((free, total)) = space {
                ui.weak(tf("{} trống / {}", &[&fmt_size(free), &fmt_size(total)]));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.menu_button("★", |ui| {
                    if ui.button(tr("★ Thêm thư mục này")).clicked() {
                        acts.push(Action::SetActive(p));
                        acts.push(Action::AddHot);
                    }
                    ui.separator();
                    hotlist_menu(ui, &self.cfg.hotlist, p, acts);
                })
                .response
                .on_hover_text(tr("Thư mục yêu thích"));
                if ui.small_button("~").on_hover_text(tr("Thư mục người dùng")).clicked()
                    && let Some(h) = dirs::home_dir()
                {
                    acts.push(Action::Navigate { p, path: h });
                }
                if ui.small_button("..").on_hover_text(tr("Thư mục cha")).clicked() {
                    acts.push(Action::Up(p));
                }
                if ui.small_button("\\").on_hover_text(tr("Gốc ổ đĩa")).clicked() {
                    acts.push(Action::Navigate { p, path: fsutil::drive_root(&cur_path) });
                }
                if ui.small_button("<").on_hover_text(tr("Quay lại (Alt+←)")).clicked() {
                    acts.push(Action::History(p, -1));
                }
            });
        });

        // --- Thanh tab
        let panel = &mut self.panels[p];
        let n_tabs = panel.tabs.len();
        let active_tab = panel.active;
        let multiline = self.cfg.tabs_multiline;
        let mut draw_tabs = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            // kéo thả để đổi thứ tự tab: tab đang kéo lưu trong bộ nhớ egui
            let drag_id = egui::Id::unique(("tab_drag", p));
            let mut drag_src: Option<usize> = ui.data(|d| d.get_temp(drag_id)).flatten();
            let mut drag_end = false;
            let mut rects: Vec<Rect> = Vec::with_capacity(n_tabs);
            for (t, tab) in panel.tabs.iter_mut().enumerate() {
                let selected = t == active_tab;
                let mut text = tab.label();
                if text.chars().count() > 30 {
                    text = text.chars().take(28).collect::<String>() + "…";
                }
                if tab.locked {
                    text = format!("🔒{text}");
                }
                let mut rt = RichText::new(text);
                if selected {
                    rt = rt.strong();
                }
                let fill = match tab.color {
                    Some(c) => {
                        rt = rt.color(contrast(c));
                        c32(c)
                    }
                    None => {
                        if selected {
                            vis.extreme_bg_color
                        } else {
                            vis.widgets.inactive.weak_bg_fill
                        }
                    }
                };
                let stroke = if selected {
                    Stroke::new(2.0, if is_active { vis.selection.bg_fill } else { vis.widgets.active.bg_stroke.color })
                } else {
                    Stroke::new(1.0, vis.widgets.noninteractive.bg_stroke.color)
                };
                // Rê chuột chỉ đổi màu nền. Viền phải đặt qua style và giống nhau ở mọi trạng thái:
                // Button::stroke() không bù lề, làm tab đổi bề rộng khi rê chuột và đẩy các tab sau.
                let hover_fill = match tab.color {
                    Some(c) => fill.lerp_to_gamma(contrast(c), 0.2),
                    None => fill.lerp_to_gamma(vis.selection.bg_fill, 0.3),
                };
                let old_widgets = ui.visuals().widgets.clone();
                let w = &mut ui.visuals_mut().widgets;
                for v in [&mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
                    v.weak_bg_fill = hover_fill;
                    v.bg_stroke = stroke;
                    v.expansion = 0.0;
                }
                w.inactive.weak_bg_fill = fill;
                let r = ui.add(egui::Button::new(rt).min_size(Vec2::new(60.0, 20.0)));
                ui.visuals_mut().widgets = old_widgets;
                let r = r.interact(Sense::click_and_drag());
                rects.push(r.rect);
                if r.drag_started() && n_tabs > 1 {
                    drag_src = Some(t);
                }
                if drag_src == Some(t) {
                    if r.dragged() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    }
                    if r.drag_stopped() {
                        drag_end = true;
                    }
                }
                let r = if drag_src.is_some() { r } else { r.on_hover_text(tab.path.display().to_string()) };
                if r.clicked() {
                    acts.push(Action::SelectTab { p, t });
                }
                if r.middle_clicked() || (r.double_clicked() && n_tabs > 1) {
                    acts.push(Action::CloseTab { p, t });
                }
                r.context_menu(|ui| {
                    ui.label(RichText::new(tr("Màu tab")).strong());
                    tab_color_menu(ui, tab, acts);
                    ui.separator();
                    if ui.checkbox(&mut tab.locked, tr("Khóa tab")).changed() {
                        acts.push(Action::Dirty);
                    }
                    if ui.button(tr("Đổi tên tab…")).clicked() {
                        acts.push(Action::RenameTab { p, t });
                        ui.close();
                    }
                    if ui.button(tr("Nhân bản tab")).clicked() {
                        acts.push(Action::DuplicateTab { p, t });
                        ui.close();
                    }
                    if ui.button(tr("Đóng tab")).clicked() {
                        acts.push(Action::CloseTab { p, t });
                        ui.close();
                    }
                    if ui.button(tr("Đóng các tab khác")).clicked() {
                        acts.push(Action::CloseOtherTabs { p, t });
                        ui.close();
                    }
                });
            }
            if ui.small_button("+").on_hover_text(tr("Tab mới (Ctrl+T)")).clicked() {
                acts.push(Action::NewTab(p));
            }
            if let Some(src) = drag_src {
                // vị trí thả: cạnh trái/phải của tab gần con trỏ nhất (chạy được cả khi tab nhiều dòng)
                let target = ui.ctx().pointer_latest_pos().and_then(|ptr| {
                    let area = rects.iter().fold(Rect::NOTHING, |a, r| a.union(*r)).expand(24.0);
                    if !area.contains(ptr) {
                        return None; // kéo ra ngoài thanh tab: hủy
                    }
                    let (i, r) = rects.iter().enumerate().min_by(|a, b| {
                        let d = |r: &Rect| r.distance_sq_to_pos(ptr);
                        d(a.1).total_cmp(&d(b.1))
                    })?;
                    Some(if ptr.x < r.center().x { (i, r.left(), *r) } else { (i + 1, r.right(), *r) })
                });
                let useful = |idx: usize| idx != src && idx != src + 1;
                if let Some((idx, x, r)) = target
                    && useful(idx)
                {
                    let layer = egui::LayerId::new(egui::Order::Foreground, drag_id);
                    let col = vis.selection.bg_fill;
                    ui.ctx()
                        .layer_painter(layer)
                        .line_segment([Pos2::new(x - 1.0, r.top() - 2.0), Pos2::new(x - 1.0, r.bottom() + 2.0)], Stroke::new(3.0, col));
                }
                if let Some(r) = rects.get(src) {
                    // tab đang kéo: viền nổi bật
                    ui.painter().rect_stroke(*r, 3.0, Stroke::new(2.0, vis.selection.bg_fill), egui::StrokeKind::Inside);
                }
                if drag_end {
                    if let Some((idx, _, _)) = target
                        && useful(idx)
                    {
                        acts.push(Action::MoveTab { p, from: src, to: idx });
                    }
                    drag_src = None;
                } else if !ui.input(|i| i.pointer.any_down()) {
                    drag_src = None;
                }
            }
            ui.data_mut(|d| d.insert_temp(drag_id, drag_src));
        };
        if multiline {
            ui.horizontal_wrapped(|ui| draw_tabs(ui));
        } else {
            egui::ScrollArea::horizontal().id_salt(("tabs", p)).max_height(28.0).show(ui, |ui| {
                ui.horizontal(|ui| draw_tabs(ui));
            });
        }

        // --- Thanh đường dẫn
        let tab = panel.tab_mut();
        let th = self.cfg.theme.clone();
        let path_fill = c32(if is_active { th.path_active_bg } else { th.path_inactive_bg });
        let path_text_col = c32(if is_active { th.path_active_text } else { th.path_inactive_text });
        egui::Frame::NONE.fill(path_fill).inner_margin(egui::Margin::symmetric(4, 2)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(edit) = &mut tab.path_edit {
                let out = egui::TextEdit::singleline(edit).desired_width(f32::INFINITY).show(ui);
                let r = out.response;
                if !r.has_focus() && !r.lost_focus() {
                    // lần đầu: chọn hết đường dẫn để gõ đè lên, giống Explorer
                    r.request_focus();
                    let mut st = out.state;
                    let n = edit.chars().count();
                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                    st.store(ui.ctx(), r.id);
                }
                if r.lost_focus() {
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        let np = PathBuf::from(edit.trim().trim_matches('"'));
                        acts.push(Action::Navigate { p, path: np });
                    }
                    tab.path_edit = None;
                }
            } else {
                // dạng từng đoạn: bấm vào đoạn để chuyển tới, bấm chỗ trống để gõ đường dẫn
                let bar = ui.available_rect_before_wrap();
                let bar = Rect::from_min_size(bar.min, Vec2::new(bar.width(), ui.spacing().interact_size.y));
                let bg = ui.interact(bar, ui.make_persistent_id(("crumbbar", p)), Sense::click());
                let mut seg_clicked = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    if tab.loading.is_some() || tab.is_searching() {
                        ui.spinner();
                        ui.add_space(4.0);
                    }
                    let font = egui::TextStyle::Body.resolve(ui.style());
                    let segs: Vec<(String, PathBuf)> = breadcrumb_segments(&tab.path);
                    // bỏ bớt các đoạn đầu nếu quá dài
                    let sep_w = 18.0;
                    let width =
                        |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x) + 8.0 + sep_w;
                    let avail = ui.available_width() - 30.0;
                    let mut total: f32 = segs.iter().map(|(n, _)| width(n)).sum();
                    let mut start = 0;
                    while total > avail && start + 1 < segs.len() {
                        total -= width(&segs[start].0);
                        start += 1;
                    }
                    if start > 0 {
                        let r = ui.add(egui::Button::new(RichText::new("…").color(path_text_col)).frame(false));
                        if r.clicked() {
                            seg_clicked = true;
                            acts.push(Action::SetActive(p));
                            tab.path_edit = Some(tab.path.display().to_string());
                        }
                        ui.label(RichText::new(" › ").color(path_text_col));
                    }
                    let last = segs.len().saturating_sub(1);
                    for (k, (name, path)) in segs.iter().enumerate().skip(start) {
                        let label = name.trim_end_matches(['\\', '/']);
                        let mut rt = RichText::new(if label.is_empty() { name.as_str() } else { label }).color(path_text_col);
                        if k == last {
                            rt = rt.strong();
                        }
                        let r = ui.add(egui::Button::new(rt).frame(false)).on_hover_text(path.display().to_string());
                        if r.clicked() {
                            seg_clicked = true;
                            acts.push(Action::Navigate { p, path: path.clone() });
                        }
                        if k != last {
                            ui.label(RichText::new(" › ").color(path_text_col));
                        }
                    }
                });
                if bg.clicked() && !seg_clicked {
                    acts.push(Action::SetActive(p));
                    tab.path_edit = Some(tab.path.display().to_string());
                }
                bg.on_hover_text(tr("Bấm vào một thư mục để chuyển tới đó. Bấm chỗ trống để gõ đường dẫn (Ctrl+L)."));
            }
        });

        // --- Ô lọc cũ (đã chuyển xuống thanh trạng thái)
        if false {
            ui.horizontal(|ui| {
                ui.label(tr("Lọc:"));
                let r = ui.add(egui::TextEdit::singleline(&mut tab.filter).desired_width(f32::INFINITY));
                if r.changed() {
                    tab.rebuild_view(None);
                }
                if tab.filter.is_empty() && !r.has_focus() {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    tab.filter.clear();
                    tab.filter_open = false;
                    tab.rebuild_view(None);
                }
            });
        }

        // --- Tiêu đề cột
        let font = egui::TextStyle::Body.resolve(ui.style());
        let row_h = ui.fonts_mut(|f| f.row_height(&font)) + 5.0;
        tab.row_h = row_h;
        // Thanh cuộn riêng của danh sách file: độ rộng/màu tùy chỉnh, hình chữ nhật,
        // lùi vào trong để khung viền của khung đang dùng không đè lên
        let list_scroll = {
            let w = self.cfg.scrollbar_width.clamp(2.0, 20.0);
            // chỉ lùi vào khi có viền quanh khung (để viền không che), còn lại sát mép phải
            let margin = if self.cfg.active_mark == 0 { 3.0 } else { 0.0 };
            if self.cfg.solid_scrollbar {
                egui::style::ScrollStyle {
                    bar_width: w,
                    handle_min_length: 24.0,
                    bar_inner_margin: 2.0,
                    bar_outer_margin: margin,
                    foreground_color: true,
                    ..egui::style::ScrollStyle::solid()
                }
            } else {
                egui::style::ScrollStyle { bar_width: w.max(6.0), bar_outer_margin: margin, ..egui::style::ScrollStyle::floating() }
            }
        };
        // chừa chỗ cho thanh cuộn kiểu "luôn hiện" để nó không bị đẩy ra ngoài khung
        let sb_w = if list_scroll.floating { 0.0 } else { list_scroll.allocated_width() };
        let full_w = ui.available_width() - sb_w;
        let auto_date = ui.fonts_mut(|f| f.layout_no_wrap("00/00/0000 00:00".into(), font.clone(), Color32::WHITE).size().x) + 16.0;
        let cw = self.cfg.col_widths;
        let ext_w: f32 = if cw[0] > 0.0 { cw[0] } else { 60.0 };
        let size_w: f32 = if cw[1] > 0.0 { cw[1] } else { 85.0_f32.max(auto_date * 0.62) };
        let date_w: f32 = if cw[2] > 0.0 { cw[2] } else { auto_date };
        let name_w = (full_w - ext_w - size_w - date_w).max(80.0);
        let cols = [
            (tr("Tên"), SortKey::Name, name_w),
            (tr("Đuôi"), SortKey::Ext, ext_w),
            (tr("Kích thước"), SortKey::Size, size_w),
            (tr("Ngày sửa"), SortKey::Date, date_w),
        ];
        let (hrect, _) = ui.allocate_exact_size(Vec2::new(full_w + sb_w, row_h), Sense::hover());
        ui.painter().rect_filled(hrect, 0.0, c32(th.header_bg));
        let mut x = hrect.min.x;
        for (label, key, w) in cols {
            let r = Rect::from_min_size(Pos2::new(x, hrect.min.y), Vec2::new(w, row_h));
            let resp = ui.interact(r, ui.make_persistent_id(("hdr", p, label)), Sense::click());
            let arrow = if tab.sort == key { if tab.sort_desc { " ▼" } else { " ▲" } } else { "" };
            ui.painter().with_clip_rect(r).text(
                Pos2::new(r.min.x + 6.0, r.center().y),
                egui::Align2::LEFT_CENTER,
                format!("{label}{arrow}"),
                font.clone(),
                c32(th.header_text),
            );
            ui.painter().vline(r.max.x - 1.0, r.y_range(), vis.widgets.noninteractive.bg_stroke);
            if resp.clicked() {
                acts.push(Action::Sort { p, key });
            }
            x += w;
        }
        // tay nắm kéo đổi độ rộng cột (ở ranh giới giữa các cột)
        let bounds = [hrect.min.x + name_w, hrect.min.x + name_w + ext_w, hrect.min.x + name_w + ext_w + size_w];
        for (b, bx) in bounds.iter().enumerate() {
            let hr = Rect::from_center_size(Pos2::new(*bx, hrect.center().y), Vec2::new(8.0, row_h));
            let hresp = ui.interact(hr, ui.make_persistent_id(("colgrip", p, b)), Sense::click_and_drag());
            if hresp.hovered() || hresp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                ui.painter().vline(*bx - 1.0, hrect.y_range(), Stroke::new(2.0, c32(th.panel_border)));
            }
            if hresp.dragged() {
                let dx = hresp.drag_delta().x;
                let mut w = [ext_w, size_w, date_w];
                match b {
                    0 => w[0] -= dx,
                    1 => {
                        w[0] += dx;
                        w[1] -= dx;
                    }
                    _ => {
                        w[1] += dx;
                        w[2] -= dx;
                    }
                }
                let min = 30.0;
                if w.iter().all(|v| *v >= min) && full_w - w.iter().sum::<f32>() >= 80.0 {
                    acts.push(Action::ColWidths(w));
                }
            }
            if hresp.double_clicked() {
                acts.push(Action::ColWidths([0.0; 3]));
            }
            hresp.on_hover_text(tr("Kéo để đổi độ rộng cột. Bấm đúp để về mặc định."));
        }

        // --- Danh sách file
        let status_h = row_h + 10.0;
        let list_h = (ui.available_height() - status_h).max(row_h);
        let n = tab.view.len();
        let mut sa =
            egui::ScrollArea::vertical().id_salt(("list", p)).auto_shrink([false, false]).max_height(list_h).min_scrolled_height(list_h);
        if let Some(y) = tab.pending_scroll.take() {
            sa = sa.vertical_scroll_offset(y.max(0.0));
        }
        let sizes = self.sizes.lock().unwrap();
        let cfg = &self.cfg;
        let lvl = if is_active { 1.0 } else { th.inactive_brightness };
        ui.painter().rect_filled(
            Rect::from_min_size(ui.cursor().min, Vec2::new(full_w + sb_w, list_h)),
            0.0,
            c32(crate::themeui::dim(th.list_bg, lvl)),
        );
        let icons = &mut self.icons;
        let show_icons = cfg.show_icons;
        let drag_pos = if self.drag.is_some() { ui.ctx().pointer_latest_pos() } else { None };
        let drag_keys: HashSet<String> = self.drag.as_ref().map(|d| d.files.iter().map(|f| path_key(f)).collect()).unwrap_or_default();
        let mut drop_row: Option<PathBuf> = None;
        let native_menu = cfg.native_menu && cfg!(windows);
        let brackets = cfg.dir_brackets;
        let mut cursor_rect = Rect::NOTHING;
        let saved_visuals = ui.visuals().clone();
        let saved_scroll = ui.spacing().scroll;
        {
            let list_bg = c32(crate::themeui::dim(th.list_bg, lvl));
            let text = c32(th.text);
            let base = cfg.scrollbar_color.map(c32).unwrap_or_else(|| list_bg.lerp_to_gamma(text, 0.45));
            let hover = base.lerp_to_gamma(text, 0.35);
            let down = base.lerp_to_gamma(text, 0.6);
            ui.spacing_mut().scroll = list_scroll;
            let v = ui.visuals_mut();
            v.extreme_bg_color = list_bg; // rãnh thanh cuộn cùng màu nền danh sách
            for (w, c) in [(&mut v.widgets.inactive, base), (&mut v.widgets.hovered, hover), (&mut v.widgets.active, down)] {
                w.fg_stroke.color = c;
                w.corner_radius = egui::CornerRadius::ZERO;
            }
        }
        let out = {
            let tab_ref: &Tab = tab;
            ui.spacing_mut().item_spacing.y = 0.0;
            sa.show_rows(ui, row_h, n, |ui, range| {
                *ui.visuals_mut() = saved_visuals.clone();
                for row in range {
                    let Some(e) = tab_ref.entry_at(row) else { continue };
                    let (r, resp) = ui.allocate_exact_size(Vec2::new(full_w, row_h), Sense::click_and_drag());
                    let painter = ui.painter();
                    let drop_here = e.is_dir && drag_pos.is_some_and(|dp| r.contains(dp)) && !drag_keys.contains(&path_key(&e.path));
                    if drop_here {
                        drop_row = Some(e.path.clone());
                    }
                    let is_cur = row == tab_ref.cursor;
                    let selected = tab_ref.is_selected(e);
                    let hl = if cfg.highlights.is_empty() { None } else { cfg.highlights.get(&path_key(&e.path)).copied() };
                    if th.alt_rows && row % 2 == 1 {
                        painter.rect_filled(r, 0.0, c32(crate::themeui::dim(th.alt_bg, lvl)));
                    }
                    if let Some(c) = hl {
                        painter.rect_filled(r, 0.0, c32(c));
                    }
                    let rule = if hl.is_none() && !e.is_dir { cfg.rule_color(&e.ext) } else { None };
                    let mut base = match hl {
                        Some(c) => contrast(c),
                        None if e.is_dir => c32(th.dir_text),
                        None => rule.map(c32).unwrap_or(c32(th.text)),
                    };
                    if e.hidden && hl.is_none() {
                        base = base.gamma_multiply(0.55);
                    }
                    let look = crate::themeui::row_look(&th, is_active, is_cur, selected, base, rule.is_some() || hl.is_some());
                    if let Some(b) = look.bg {
                        painter.rect_filled(r, 0.0, b);
                    }
                    if let Some(f) = look.frame {
                        painter.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.5, f), egui::StrokeKind::Inside);
                    } else if !is_cur && resp.hovered() {
                        painter.rect_stroke(
                            r.shrink(0.5),
                            0.0,
                            Stroke::new(1.0, vis.widgets.hovered.bg_stroke.color),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let col = look.text;
                    let font = if selected { egui::FontId::new(font.size, font.family.clone()) } else { font.clone() };
                    let cy = r.center().y;
                    let mut x = r.min.x + 4.0;
                    // biểu tượng
                    let icon_rect = Rect::from_center_size(Pos2::new(x + 7.0, cy), Vec2::splat(16.0));
                    let tex = if show_icons && !e.is_parent { icons.get(&e.path, e.is_dir, &e.ext) } else { None };
                    if let Some(id) = tex {
                        painter.image(id, icon_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else if e.is_parent {
                        painter.text(
                            Pos2::new(x + 7.0, cy),
                            egui::Align2::CENTER_CENTER,
                            "⬆",
                            font.clone(),
                            Color32::from_rgb(40, 160, 60),
                        );
                    } else if e.is_dir {
                        paint_folder(painter, Pos2::new(x + 7.0, cy), false);
                    } else {
                        paint_file(painter, Pos2::new(x + 7.0, cy));
                    }
                    x += 20.0;
                    let name = if e.is_dir && !e.is_parent && brackets {
                        format!("[{}]", e.name)
                    } else if e.is_dir {
                        e.name.clone()
                    } else {
                        e.stem().to_string()
                    };
                    let name_rect = Rect::from_min_max(Pos2::new(x, r.min.y), Pos2::new(r.min.x + name_w - 4.0, r.max.y));
                    painter.with_clip_rect(name_rect).text(Pos2::new(x, cy), egui::Align2::LEFT_CENTER, name.clone(), font.clone(), col);
                    if selected {
                        // chữ đậm giả cho mục được chọn
                        painter.with_clip_rect(name_rect).text(
                            Pos2::new(x + 0.6, cy),
                            egui::Align2::LEFT_CENTER,
                            name.clone(),
                            font.clone(),
                            col,
                        );
                    }
                    let mut cx = r.min.x + name_w;
                    let ext_rect = Rect::from_min_size(Pos2::new(cx, r.min.y), Vec2::new(ext_w, row_h));
                    painter.with_clip_rect(ext_rect).text(Pos2::new(cx + 6.0, cy), egui::Align2::LEFT_CENTER, &e.ext, font.clone(), col);
                    cx += ext_w;
                    let size_txt = if e.is_parent {
                        String::new()
                    } else if e.is_dir {
                        match sizes.get(&path_key(&e.path)) {
                            Some(s) => fmt_size(*s),
                            None => "<DIR>".into(),
                        }
                    } else {
                        fmt_size(e.size)
                    };
                    painter.text(Pos2::new(cx + size_w - 8.0, cy), egui::Align2::RIGHT_CENTER, size_txt, font.clone(), col);
                    cx += size_w;
                    painter.with_clip_rect(Rect::from_min_max(Pos2::new(cx, r.min.y), Pos2::new(r.max.x, r.max.y))).text(
                        Pos2::new(cx + 6.0, cy),
                        egui::Align2::LEFT_CENTER,
                        fsutil::fmt_time(e.modified),
                        font.clone(),
                        col,
                    );

                    if drop_here {
                        painter.rect_stroke(r.shrink(1.0), 2.0, Stroke::new(2.0, Color32::from_rgb(40, 160, 60)), egui::StrokeKind::Inside);
                    }
                    let mods = ui.input(|i| i.modifiers);
                    if resp.drag_started() && !e.is_parent {
                        acts.push(Action::StartDrag { p, row });
                    }
                    if resp.clicked() {
                        acts.push(Action::Click { p, row, mods });
                    }
                    if resp.double_clicked() {
                        acts.push(Action::Open { p, row });
                    }
                    if is_cur {
                        cursor_rect = r;
                    }
                    let native = native_menu && !e.is_parent;
                    if e.is_parent {
                        // dòng ".." = chính thư mục hiện tại: chuột phải mở menu nền thư mục
                        if resp.secondary_clicked() {
                            acts.push(Action::SetActive(p));
                            if native_menu {
                                acts.push(Action::BackgroundMenu { p, keyboard: false });
                            }
                        }
                        if !native_menu {
                            resp.context_menu(|ui| background_menu(ui, p, cfg, acts));
                        }
                        continue;
                    }
                    if resp.secondary_clicked() {
                        if !selected {
                            acts.push(Action::RightClick { p, row });
                        } else {
                            acts.push(Action::SetActive(p));
                        }
                        if native {
                            acts.push(Action::NativeMenu { p, keyboard: false });
                        }
                    }
                    if !native {
                        resp.context_menu(|ui| file_context_menu(ui, p, e, cfg, acts));
                    }
                }
            })
        };
        *ui.visuals_mut() = saved_visuals;
        ui.spacing_mut().scroll = saved_scroll;
        drop(sizes);
        if drop_row.is_some() {
            self.drop_row = drop_row;
        }
        self.cursor_rects[p] = cursor_rect;
        self.panel_rects[p] = rect;
        let empty_click = self.cfg.empty_click;
        let tab = self.panels[p].tab_mut();
        tab.scroll_y = out.state.clamped_offset().y;
        tab.view_h = out.inner_rect.height();

        // --- Bấm vào chỗ trống bên dưới danh sách: lên thư mục cha
        let content_bottom = out.inner_rect.min.y + n as f32 * row_h - tab.scroll_y;
        if content_bottom < out.inner_rect.max.y - 2.0 {
            let empty = Rect::from_min_max(Pos2::new(out.inner_rect.min.x, content_bottom.max(out.inner_rect.min.y)), out.inner_rect.max);
            let er = ui.interact(empty, ui.make_persistent_id(("empty", p)), Sense::click());
            let go_up = match empty_click {
                1 => er.double_clicked(),
                2 => er.clicked(),
                _ => false,
            };
            if er.clicked() || er.double_clicked() {
                acts.push(Action::SetActive(p));
            }
            if go_up {
                acts.push(Action::Up(p));
            }
            if er.secondary_clicked() {
                acts.push(Action::SetActive(p));
                if native_menu {
                    acts.push(Action::BackgroundMenu { p, keyboard: false });
                }
            }
            if !native_menu {
                let cfg = &self.cfg;
                er.context_menu(|ui| background_menu(ui, p, cfg, acts));
            }
        }

        // --- Dòng trạng thái của khung
        let (files, dirs, total): (usize, usize, u64) = tab
            .entries
            .iter()
            .filter(|e| !e.is_parent)
            .fold((0, 0, 0), |a, e| if e.is_dir { (a.0, a.1 + 1, a.2) } else { (a.0 + 1, a.1, a.2 + e.size) });
        let (sel_n, sel_size): (usize, u64) =
            tab.entries.iter().filter(|e| tab.selected.contains(&path_key(&e.path))).fold((0, 0), |a, e| (a.0 + 1, a.1 + e.size));
        let shown = tab.view.iter().filter(|&&i| !tab.entries[i].is_parent).count();
        let mut filter_changed = false;
        let mut filter_clear = false;
        ui.horizontal(|ui| {
            // ô lọc: chỉ hiện khi đang lọc (gõ chữ trong danh sách) hoặc Ctrl+F
            if !tab.filter.is_empty() || tab.filter_open {
                egui::Frame::NONE.fill(c32(th.cursor_bg)).corner_radius(3.0).inner_margin(egui::Margin::symmetric(4, 0)).show(ui, |ui| {
                    ui.label(RichText::new(format!("🔎 {}", tr("Lọc:"))).color(c32(th.cursor_text)));
                    let r = ui.add(egui::TextEdit::singleline(&mut tab.filter).desired_width(160.0).hint_text("*.pdf"));
                    if tab.filter_open && tab.filter.is_empty() && !r.has_focus() {
                        r.request_focus();
                        tab.filter_open = false;
                    }
                    if r.changed() {
                        filter_changed = true;
                        if tab.filter.is_empty() && ui.input(|i| i.key_pressed(Key::Backspace)) {
                            self.bs_guard.arm(Instant::now());
                        }
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        filter_clear = true;
                    }
                    if ui.small_button("✖").on_hover_text(tr("Bỏ lọc (Esc)")).clicked() {
                        filter_clear = true;
                    }
                });
                ui.weak(tf("{} / {} mục khớp", &[&shown, &(files + dirs)]));
                ui.separator();
            }
            if let Some(q) = &tab.search {
                if tab.is_searching() {
                    ui.spinner();
                    ui.weak(tf("Đang tìm \"{}\"… {} kết quả", &[q, &(files + dirs)]));
                } else {
                    ui.weak(tf(
                        "Tìm thấy {} kết quả cho \"{}\" • Ctrl+Enter: tới thư mục chứa file • Backspace: thoát",
                        &[&(files + dirs), q],
                    ));
                }
            } else if let Some(err) = &tab.error {
                ui.colored_label(Color32::from_rgb(200, 60, 60), tf("Lỗi: {}", &[&err]));
            } else {
                ui.weak(tf(
                    "Đã chọn {} / {} mục ({} / {}) • {} thư mục, {} file",
                    &[&sel_n, &(files + dirs), &fmt_size(sel_size), &fmt_size(total), &dirs, &files],
                ));
            }
        });
        if filter_clear {
            tab.filter.clear();
            tab.filter_open = false;
            filter_changed = true;
        }
        if filter_changed {
            tab.rebuild_view(None);
        }
    }

    // -----------------------------------------------------------------------
    // Hộp thoại

    fn dialogs(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let Some(mut d) = self.dialog.take() else { return };
        let mut close = false;
        let focus = std::mem::take(&mut self.dialog_focus);
        let enter = ctx.input(|i| i.key_pressed(Key::Enter));
        let esc = ctx.input(|i| i.key_pressed(Key::Escape));
        let modal = egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_min_width(460.0);
            match &mut d {
                Dialog::Conflict { kind, sources, dest, names } => {
                    ui.heading(tr("File đã tồn tại"));
                    ui.label(tf("{} mục đã có trong \"{}\":", &[&names.len(), &fsutil::file_name(dest)]));
                    egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                        for n in names.iter() {
                            ui.label(format!("• {n}"));
                        }
                    });
                    if sources.len() > names.len() {
                        ui.weak(tf("{} mục còn lại không trùng sẽ được chép bình thường.", &[&(sources.len() - names.len())]));
                    }
                    ui.add_space(6.0);
                    let mut choice = None;
                    ui.horizontal(|ui| {
                        if ui.button(tr("Ghi đè")).clicked() {
                            choice = Some(Overwrite::Overwrite);
                        }
                        let skip = ui.button(RichText::new(tr("Bỏ qua file trùng")).strong());
                        if focus {
                            skip.request_focus();
                        }
                        if skip.clicked() || enter {
                            choice = Some(Overwrite::Skip);
                        }
                        if ui.button(tr("Tự đổi tên")).clicked() {
                            choice = Some(Overwrite::RenameNew);
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                        }
                    });
                    if let Some(ow) = choice {
                        self.start_job(*kind, sources.clone(), dest.clone(), ow, ctx);
                        close = true;
                    }
                }
                Dialog::CopyMove { kind, sources, dest, overwrite, from_drop } => {
                    let verb = if *kind == JobKind::Copy { tr("Sao chép") } else { tr("Di chuyển") };
                    ui.heading(verb);
                    if sources.len() == 1 {
                        ui.label(tf("{} \"{}\" tới:", &[&verb, &fsutil::file_name(&sources[0])]));
                    } else {
                        ui.label(tf("{} {} mục tới:", &[&verb, &sources.len()]));
                    }
                    let r = ui.add(egui::TextEdit::singleline(dest).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    ui.horizontal(|ui| {
                        ui.label(tr("Nếu đã tồn tại:"));
                        ui.radio_value(overwrite, Overwrite::Skip, tr("Bỏ qua"));
                        ui.radio_value(overwrite, Overwrite::Overwrite, tr("Ghi đè"));
                        ui.radio_value(overwrite, Overwrite::RenameNew, tr("Tự đổi tên"));
                    });
                    if *from_drop {
                        let mut no_ask = !self.cfg.confirm_drop;
                        if ui.checkbox(&mut no_ask, tr("Không hỏi lại khi sao chép / di chuyển (chỉ hỏi khi có file trùng)")).changed() {
                            self.cfg.confirm_drop = !no_ask;
                            self.dirty = true;
                        }
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(format!("  {verb}  ")).strong()).clicked() || (enter && r.lost_focus()) {
                            let dest_p = PathBuf::from(dest.trim().trim_matches('"'));
                            let dest_p = if dest_p.is_relative() { self.tab().path.join(dest_p) } else { dest_p };
                            self.start_job(*kind, sources.clone(), dest_p, *overwrite, ctx);
                            self.tab_mut().selected.clear();
                            close = true;
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Mkdir { name } => {
                    ui.heading(tr("Tạo thư mục mới"));
                    ui.label(tf("Trong: {}", &[&self.tab().path.display()]));
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    ui.weak(tr("Có thể nhập đường dẫn nhiều cấp, ví dụ: a\\b\\c"));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Tạo")).clicked() || (enter && r.lost_focus()) {
                            let p = self.tab().path.join(name.trim());
                            match std::fs::create_dir_all(&p) {
                                Ok(()) => {
                                    let first = Path::new(name.trim())
                                        .components()
                                        .next()
                                        .map(|c| c.as_os_str().to_string_lossy().into_owned());
                                    let hidden = self.cfg.show_hidden;
                                    let t = self.tab_mut();
                                    t.focus_after_load = first;
                                    t.reload(hidden, ctx);
                                }
                                Err(e) => self.set_status(tf("Không tạo được thư mục: {}", &[&e])),
                            }
                            close = true;
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Name { kind, path, is_dir, dir, name, clash, checking } => {
                    let copy = *kind == JobKind::Copy;
                    ui.heading(if copy { tr("Sao chép với tên mới") } else { tr("Đổi tên") });
                    if copy {
                        ui.label(tf("Vào: {}", &[&dir.display()]));
                    }
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                        if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), r.id) {
                            // đổi tên: chọn phần tên (không gồm đuôi).
                            // sao chép: con trỏ ở đầu, gõ ngay được số thứ tự
                            let end = name.rfind('.').filter(|&i| i > 0 && !*is_dir).unwrap_or(name.len());
                            let end = if copy { 0 } else { name[..end].chars().count() };
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(end),
                            )));
                            st.store(ui.ctx(), r.id);
                        }
                    }
                    if r.changed() {
                        *clash = None; // đang gõ tên khác
                        *checking = None;
                    }
                    let mut go = None;
                    // kết quả kiểm tra tên trùng từ luồng nền
                    if let Some(c) = checking {
                        match c.rx.try_recv() {
                            Ok(None) => {
                                go = Some((c.target.clone(), Overwrite::Skip));
                                *checking = None;
                            }
                            Ok(Some(found)) => {
                                *clash = Some(found);
                                *checking = None;
                                r.request_focus();
                            }
                            Err(std::sync::mpsc::TryRecvError::Empty) => {
                                // thường xong ngay: chỉ báo khi phải chờ lâu, để hộp thoại không nháy
                                if c.since.elapsed().as_millis() > 300 {
                                    ui.weak(tr("Đang kiểm tra tên trùng…"));
                                }
                                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                            }
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => *checking = None,
                        }
                    }
                    if let Some(c) = clash {
                        ui.add_space(4.0);
                        ui.colored_label(
                            Color32::from_rgb(200, 60, 60),
                            tf("Đã có mục tên \"{}\" trong thư mục này. Gõ tên khác, hoặc chọn:", &[&fsutil::file_name(&c.target)]),
                        );
                        ui.weak(tf("Mục đã có: {}", &[&c.old_info]));
                        ui.weak(if copy {
                            tf("Mục đang sao chép: {}", &[&c.new_info])
                        } else {
                            tf("Mục đang đổi tên: {}", &[&c.new_info])
                        });
                        ui.horizontal_wrapped(|ui| {
                            if let Some(f) = &c.free
                                && ui
                                    .button(if copy {
                                        tf("Dùng tên \"{}\"", &[&fsutil::file_name(f)])
                                    } else {
                                        tf("Đổi thành \"{}\"", &[&fsutil::file_name(f)])
                                    })
                                    .clicked()
                            {
                                go = Some((f.clone(), Overwrite::Skip));
                            }
                            if c.can_overwrite
                                && ui
                                    .button(RichText::new(tr("Ghi đè")).color(Color32::from_rgb(200, 60, 60)))
                                    .on_hover_text(tr("Thay file đã có bằng file này. Nội dung file cũ bị mất, không vào Thùng rác"))
                                    .clicked()
                            {
                                go = Some((c.target.clone(), Overwrite::Overwrite));
                            }
                        });
                        ui.add_space(4.0);
                    }
                    // dấu ":" khi chép sẽ tạo luồng dữ liệu ẩn thay vì file, "\\" sẽ chép sang thư mục khác
                    let bad = copy && name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']);
                    if bad {
                        ui.colored_label(Color32::from_rgb(200, 60, 60), tr("Tên không được chứa các ký tự \\ / : * ? \" < > |"));
                    }
                    ui.horizontal(|ui| {
                        let ok = ui.button(if copy { "  OK  " } else { tr("Đổi tên") }).clicked();
                        if (ok || (enter && r.lost_focus())) && checking.is_none() && go.is_none() {
                            let np = dir.join(name.trim());
                            if name.trim().is_empty() || (!copy && np == *path) {
                                close = true;
                            } else if bad {
                                r.request_focus();
                            } else {
                                // Enter lần nữa cũng chỉ kiểm tra lại, không ghi đè
                                *clash = None;
                                *checking = Some(NameCheck::start(*kind, path.clone(), np, ctx.clone()));
                            }
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                            go = None;
                        }
                    });
                    if let Some((np, ow)) = go {
                        if ow == Overwrite::Overwrite && self.path_busy(JobKind::Rename, &np) {
                            self.set_status(tf("Bỏ qua {} mục đang được tác vụ khác xử lý", &[&1]));
                        } else {
                            self.start_job(*kind, vec![path.clone()], np, ow, ctx);
                        }
                        close = true;
                    }
                }
                Dialog::Delete { sources, permanent } => {
                    ui.heading(if *permanent { tr("Xóa vĩnh viễn") } else { tr("Xóa vào Thùng rác") });
                    if sources.len() == 1 {
                        ui.label(tf("Xóa \"{}\"?", &[&fsutil::file_name(&sources[0])]));
                    } else {
                        ui.label(tf("Xóa {} mục đã chọn?", &[&sources.len()]));
                    }
                    ui.checkbox(permanent, tr("Xóa vĩnh viễn (không vào Thùng rác)"));
                    ui.horizontal(|ui| {
                        let b = ui.button(RichText::new(tr("  Xóa  ")).strong());
                        if focus {
                            b.request_focus();
                        }
                        if b.clicked() || enter {
                            let k = if *permanent { JobKind::DeleteForever } else { JobKind::Trash };
                            self.start_job(k, sources.clone(), PathBuf::new(), Overwrite::Skip, ctx);
                            self.tab_mut().selected.clear();
                            close = true;
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::NotRecycled { items } => {
                    ui.heading(tr("Không thể đưa vào Thùng rác"));
                    ui.label(tf("{} mục không đưa vào Thùng rác được: quá lớn so với dung lượng Thùng rác của ổ đĩa, hoặc ổ đĩa không có Thùng rác (USB, ổ mạng…).", &[&items.len()]));
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for (p, why) in items.iter() {
                            ui.label(p.display().to_string()).on_hover_text(why.as_str());
                        }
                    });
                    ui.label(RichText::new(tr("Bạn có muốn xóa vĩnh viễn các mục này không? Không thể khôi phục lại.")).strong());
                    ui.horizontal(|ui| {
                        if ui.button(RichText::new(tr("Xóa vĩnh viễn")).color(Color32::from_rgb(200, 60, 60))).clicked() {
                            let src: Vec<PathBuf> = items.iter().map(|(p, _)| p.clone()).collect();
                            self.start_job(JobKind::DeleteForever, src, PathBuf::new(), Overwrite::Skip, ctx);
                            close = true;
                        }
                        let b = ui.button(tr("Không xóa"));
                        if focus {
                            b.request_focus();
                        }
                        if b.clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::TabRename { p, t, name } => {
                    ui.heading(tr("Đổi tên tab"));
                    let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                    if focus {
                        r.request_focus();
                    }
                    ui.weak(tr("Để trống để dùng tên thư mục"));
                    ui.horizontal(|ui| {
                        if ui.button("OK").clicked() || (enter && r.lost_focus()) {
                            if let Some(tab) = self.panels[*p].tabs.get_mut(*t) {
                                tab.title = if name.trim().is_empty() { None } else { Some(name.trim().to_string()) };
                            }
                            acts.push(Action::Dirty);
                            close = true;
                        }
                        if ui.button(tr("Hủy")).clicked() {
                            close = true;
                        }
                    });
                }
                Dialog::Message(m) => {
                    ui.heading(tr("Thông báo"));
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        ui.label(m.as_str());
                    });
                    if ui.button("OK").clicked() || enter {
                        close = true;
                        self.job_errors = None;
                    }
                }
                Dialog::About => {
                    ui.heading("RCommander");
                    let mut info = tf("Phiên bản {}", &[&env!("CARGO_PKG_VERSION")]);
                    info.push_str(if cfg!(feature = "opengl") { " • OpenGL" } else { "" });
                    info.push_str(if config::is_portable() { " • Portable" } else { "" });
                    ui.label(RichText::new(info).strong());
                    if let Ok(exe) = std::env::current_exe() {
                        ui.label(tf("Chương trình: {}", &[&exe.display()]));
                    }
                    ui.label(tf("Cấu hình: {}", &[&config::config_path().display()]));
                    ui.hyperlink_to(tr("Xem các bản phát hành"), "https://github.com/tunght18189/rcommander/releases");
                    ui.add_space(6.0);
                    if ui.button("OK").clicked() || enter {
                        close = true;
                    }
                }
                Dialog::Keys => {
                    ui.heading(tr("Phím tắt"));
                    egui::Grid::new("keys").striped(true).show(ui, |ui| {
                        for (k, v) in KEYS {
                            ui.monospace(tr(k));
                            ui.label(tr(v));
                            ui.end_row();
                        }
                    });
                    if ui.button(tr("Đóng")).clicked() || enter {
                        close = true;
                    }
                }
            }
        });
        if modal.should_close() || esc {
            close = true;
        }
        if !close {
            self.dialog = Some(d);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut changed = false;
        egui::Window::new(tr("Cài đặt")).open(&mut open).default_size([1080.0, 780.0]).min_size([520.0, 300.0]).resizable(true).show(
            ctx,
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::General, tr("Chung"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Quick, tr("Thanh truy cập nhanh"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::OpenWith, tr("Mở bằng…"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Theme, tr("Màu sắc"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Colors, tr("Màu theo đuôi file"));
                    ui.selectable_value(&mut self.settings_tab, SettingsTab::Highlights, tr("File đã tô màu"));
                });
                ui.separator();
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| match self.settings_tab {
                    SettingsTab::General => {
                        changed |= ui.checkbox(&mut self.cfg.show_hidden, tr("Hiện file ẩn / hệ thống")).changed();
                        changed |= ui.checkbox(&mut self.cfg.confirm_delete, tr("Hỏi lại trước khi xóa")).changed();
                        changed |= ui
                            .checkbox(
                                &mut self.cfg.confirm_drop,
                                tr("Hỏi xác nhận khi sao chép / di chuyển: F5, F6, dán, kéo thả (tắt: chỉ hỏi khi có file trùng)"),
                            )
                            .changed();
                        changed |= ui.checkbox(&mut self.cfg.show_preview, tr("Khung xem trước  (Ctrl+Q)")).changed();
                        changed |= ui
                            .checkbox(
                                &mut self.cfg.shell_preview,
                                tr("Dùng trình xem trước của Windows cho PDF, Word, Excel… (giống Explorer)"),
                            )
                            .changed();
                        ui.horizontal(|ui| {
                            changed |=
                                ui.checkbox(&mut self.cfg.media_preview, tr("Phát video / nhạc ngay trong khung xem trước")).changed();
                            ui.add_enabled_ui(self.cfg.media_preview, |ui| {
                                changed |= ui.checkbox(&mut self.cfg.media_autoplay, tr("Tự phát khi chọn file")).changed();
                            });
                        });
                        changed |= ui.checkbox(&mut self.cfg.show_icons, tr("Icon file theo Windows")).changed();
                        changed |= ui.checkbox(&mut self.cfg.dir_brackets, tr("Tên thư mục trong dấu [ ]")).changed();
                        changed |= ui
                            .checkbox(&mut self.cfg.type_to_filter, tr("Gõ chữ trong danh sách để lọc (tắt: nhảy tới file theo tên)"))
                            .changed();
                        changed |= ui.checkbox(&mut self.cfg.tabs_multiline, tr("Tab xuống nhiều dòng khi mở nhiều tab")).changed();
                        changed |= ui
                            .checkbox(
                                &mut self.cfg.click_clears_selection,
                                tr("Bấm chuột (không giữ Ctrl/Shift) vào file khác thì bỏ chọn các file đang đánh dấu"),
                            )
                            .changed();
                        ui.horizontal(|ui| {
                            ui.label(tr("Bấm vào chỗ trống trong danh sách:"));
                            let names = [tr("Không làm gì"), tr("Bấm đúp: lên thư mục cha"), tr("Bấm một lần: lên thư mục cha")];
                            egui::ComboBox::from_id_salt("empty_click").selected_text(names[self.cfg.empty_click.min(2) as usize]).show_ui(
                                ui,
                                |ui| {
                                    for (k, n) in names.iter().enumerate() {
                                        changed |= ui.selectable_value(&mut self.cfg.empty_click, k as u8, *n).changed();
                                    }
                                },
                            );
                        });
                        changed |= ui
                            .checkbox(
                                &mut self.cfg.native_menu,
                                tr("Chuột phải hiện menu của Windows (Shift+chuột phải: thêm lệnh mở rộng)"),
                            )
                            .changed();
                        changed |= ui.checkbox(&mut self.cfg.tree_follow, tr("Cây thư mục tự theo thư mục hiện tại")).changed();
                        if ui.checkbox(&mut self.cfg.dark_mode, tr("Giao diện tối")).changed() {
                            self.cfg.theme = if self.cfg.dark_mode { config::Theme::dark() } else { config::Theme::light() };
                            apply_style(ctx, &self.cfg);
                            changed = true;
                        }
                        ui.horizontal(|ui| {
                            ui.label("Ngôn ngữ / Language:");
                            changed |= language_picker(ui, &mut self.cfg.language);
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr("Cỡ chữ:"));
                            if ui.add(egui::Slider::new(&mut self.cfg.font_size, 10.0..=22.0).step_by(1.0)).changed() {
                                apply_style(ctx, &self.cfg);
                                changed = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr("Đánh dấu khung đang dùng:"));
                            let names =
                                [tr("Viền quanh khung"), tr("Vạch màu phía trên"), tr("Vạch màu bên trái"), tr("Chỉ tô thanh đường dẫn")];
                            egui::ComboBox::from_id_salt("active_mark").selected_text(names[self.cfg.active_mark.min(3) as usize]).show_ui(
                                ui,
                                |ui| {
                                    for (i, n) in names.iter().enumerate() {
                                        changed |= ui.selectable_value(&mut self.cfg.active_mark, i as u8, *n).changed();
                                    }
                                },
                            );
                            if matches!(self.cfg.active_mark, 1 | 2) {
                                ui.label(tr("Độ dày:"));
                                changed |= ui
                                    .add(egui::Slider::new(&mut self.cfg.active_mark_size, 1.0..=10.0).step_by(1.0).suffix(" px"))
                                    .changed();
                            }
                            if self.cfg.active_mark != 3 {
                                ui.label(tr("Màu:"));
                                let hwnd = self.hwnd;
                                let config::Config { theme, recent_colors, custom_colors, .. } = &mut self.cfg;
                                let mut cx = colorpick::Ctx { recent: recent_colors, custom: custom_colors, hwnd };
                                if colorpick::field(ui, &mut theme.panel_border, Some([120, 180, 230]), &mut cx) {
                                    theme.sys.remove("panel_border");
                                    changed = true;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            changed |= ui
                                .checkbox(
                                    &mut self.cfg.solid_scrollbar,
                                    tr("Thanh cuộn danh sách file luôn hiện (tắt: chỉ hiện khi rê chuột)"),
                                )
                                .changed();
                            ui.label(tr("Độ rộng:"));
                            changed |=
                                ui.add(egui::Slider::new(&mut self.cfg.scrollbar_width, 2.0..=20.0).step_by(1.0).suffix(" px")).changed();
                            let mut own = self.cfg.scrollbar_color.is_some();
                            if ui.checkbox(&mut own, tr("Màu riêng:")).changed() {
                                self.cfg.scrollbar_color = own.then_some([0, 120, 215]);
                                changed = true;
                            }
                            if let Some(c) = self.cfg.scrollbar_color.as_mut() {
                                let hwnd = self.hwnd;
                                let mut cx =
                                    colorpick::Ctx { recent: &mut self.cfg.recent_colors, custom: &mut self.cfg.custom_colors, hwnd };
                                changed |= colorpick::field(ui, c, Some([0, 120, 215]), &mut cx);
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(tr("Trình soạn thảo (F4):"));
                            changed |= field(ui, &mut self.cfg.editor, 320.0).changed();
                            if ui.button("…").clicked()
                                && let Some(f) = pick_program()
                            {
                                self.cfg.editor = f.display().to_string();
                                changed = true;
                            }
                        });
                        ui.add_space(8.0);
                        ui.weak(tf("File cấu hình: {}", &[&config::config_path().display()]));
                        if config::is_portable() {
                            ui.weak(tr("Đang chạy bản portable: cấu hình lưu cạnh file .exe."));
                        } else {
                            ui.weak(tr("Mẹo: tạo một file tên \"portable\" (không đuôi) cạnh RCommander.exe để chạy kiểu portable."));
                        }
                    }
                    SettingsTab::Quick => {
                        ui.weak(tr("Loại Thư mục: bấm để mở trong khung đang chọn. Loại Ứng dụng: chạy chương trình."));
                        ui.weak(tr("Tham số: %f = file dưới con trỏ, %s = các file đánh dấu, %d = thư mục hiện tại."));
                        changed |= quick_editor(ui, &mut self.cfg.quick_items, "quick", true);
                        ui.horizontal(|ui| {
                            if ui.button(tr("+ Thư mục")).clicked() {
                                self.cfg.quick_items.push(QuickItem {
                                    name: tr("Thư mục").into(),
                                    path: self.panels[self.active].tab().path.display().to_string(),
                                    kind: QuickKind::Folder,
                                    args: String::new(),
                                    icon: None,
                                });
                                changed = true;
                            }
                            if ui.button(tr("+ Ứng dụng")).clicked() {
                                let f = pick_program();
                                self.cfg.quick_items.push(QuickItem {
                                    name: f
                                        .as_ref()
                                        .and_then(|f| f.file_stem())
                                        .map(|s| s.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| tr("Ứng dụng").into()),
                                    path: f.map(|f| f.display().to_string()).unwrap_or_default(),
                                    kind: QuickKind::App,
                                    args: "%s".into(),
                                    icon: None,
                                });
                                changed = true;
                            }
                        });
                        ui.separator();
                        ui.strong(tr("Thư mục yêu thích (Ctrl+D)"));
                        changed |= quick_editor(ui, &mut self.cfg.hotlist, "hot", false);
                    }
                    SettingsTab::OpenWith => {
                        ui.weak(tr("Các ứng dụng hiện trong menu chuột phải › Mở bằng. Đuôi file để trống = mọi file."));
                        let mut del = None;
                        egui::Grid::new("ow").num_columns(5).striped(true).show(ui, |ui| {
                            ui.strong(tr("Tên"));
                            ui.strong(tr("Chương trình"));
                            ui.strong(tr("Tham số"));
                            ui.strong(tr("Đuôi file (vd: jpg,png)"));
                            ui.end_row();
                            for (i, a) in self.cfg.open_with.iter_mut().enumerate() {
                                changed |= field(ui, &mut a.name, 150.0).changed();
                                ui.horizontal(|ui| {
                                    changed |= field(ui, &mut a.path, 360.0).changed();
                                    if ui.small_button("…").clicked()
                                        && let Some(f) = pick_program()
                                    {
                                        a.path = f.display().to_string();
                                        changed = true;
                                    }
                                });
                                changed |= field(ui, &mut a.args, 80.0).changed();
                                changed |= field(ui, &mut a.extensions, 180.0).changed();
                                if ui.small_button("✖").clicked() {
                                    del = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                        if let Some(i) = del {
                            self.cfg.open_with.remove(i);
                            changed = true;
                        }
                        if ui.button(tr("+ Thêm ứng dụng")).clicked() {
                            let f = pick_program();
                            self.cfg.open_with.push(OpenWithApp {
                                name: f
                                    .as_ref()
                                    .and_then(|f| f.file_stem())
                                    .map(|s| s.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| tr("Ứng dụng").into()),
                                path: f.map(|f| f.display().to_string()).unwrap_or_default(),
                                args: "%s".into(),
                                extensions: String::new(),
                            });
                            changed = true;
                        }
                    }
                    SettingsTab::Theme => {
                        let (ch, st) = crate::themeui::page(ui, &mut self.cfg, &mut self.theme_preview, self.hwnd);
                        if st {
                            apply_style(ctx, &self.cfg);
                        }
                        changed |= ch;
                    }
                    SettingsTab::Colors => {
                        ui.weak(tr("Tô màu chữ theo loại file trong danh sách."));
                        changed |= ui
                            .checkbox(&mut self.cfg.ext_colors, tr("Dùng màu chữ theo đuôi file (tắt: mọi file dùng màu chữ mặc định)"))
                            .changed();
                        let mut del = None;
                        egui::Grid::new("cr").num_columns(4).striped(true).show(ui, |ui| {
                            let wtext = config::Theme::windows().text;
                            let hwnd = self.hwnd;
                            let config::Config { color_rules, recent_colors, custom_colors, .. } = &mut self.cfg;
                            let mut cx = colorpick::Ctx { recent: recent_colors, custom: custom_colors, hwnd };
                            ui.strong(tr("Màu"));
                            ui.strong(tr("Tên"));
                            ui.strong(tr("Đuôi file (vd: jpg,png)"));
                            ui.label("");
                            ui.end_row();
                            for (i, r) in color_rules.iter_mut().enumerate() {
                                changed |= colorpick::field(ui, &mut r.color, Some(wtext), &mut cx);
                                changed |= field(ui, &mut r.name, 150.0).changed();
                                changed |= field(ui, &mut r.extensions, 380.0).changed();
                                if ui.small_button("✖").clicked() {
                                    del = Some(i);
                                }
                                ui.end_row();
                            }
                        });
                        if let Some(i) = del {
                            self.cfg.color_rules.remove(i);
                            changed = true;
                        }
                        if ui.button(tr("+ Thêm quy tắc")).clicked() {
                            self.cfg.color_rules.push(config::ColorRule {
                                name: tr("Mới").into(),
                                extensions: String::new(),
                                color: [0, 120, 200],
                            });
                            changed = true;
                        }
                    }
                    SettingsTab::Highlights => {
                        ui.weak(tr("Các file/thư mục bạn đã tô màu (chuột phải › Tô màu, hoặc Ctrl+1…8, Ctrl+0 để bỏ)."));
                        let mut del = None;
                        let mut goto = None;
                        let hwnd = self.hwnd;
                        let config::Config { highlights, recent_colors, custom_colors, .. } = &mut self.cfg;
                        let mut cx = colorpick::Ctx { recent: recent_colors, custom: custom_colors, hwnd };
                        for (k, c) in highlights.iter_mut() {
                            ui.horizontal(|ui| {
                                changed |= colorpick::field(ui, c, None, &mut cx);
                                if ui.link(k.as_str()).clicked() {
                                    goto = Some(k.clone());
                                }
                                if ui.small_button("✖").clicked() {
                                    del = Some(k.clone());
                                }
                            });
                        }
                        if let Some(k) = del {
                            self.cfg.highlights.remove(&k);
                            changed = true;
                        }
                        if let Some(k) = goto {
                            let p = PathBuf::from(&k);
                            if let Some(parent) = p.parent() {
                                let name = fsutil::file_name(&p);
                                let a = self.active;
                                self.navigate(a, parent.to_path_buf(), Some(name), ctx);
                            }
                        }
                        if !self.cfg.highlights.is_empty() && ui.button(tr("Xóa những mục không còn tồn tại")).clicked() {
                            self.cfg.highlights.retain(|k, _| Path::new(k).exists());
                            changed = true;
                        }
                    }
                });
            },
        );
        if changed {
            self.dirty = true;
        }
        if !open {
            self.settings_open = false;
            self.save_config();
        }
    }

    fn viewer_window(&mut self, ctx: &egui::Context, external: bool) {
        if !self.viewer_open {
            return;
        }
        let mut open = true;
        let screen = ctx.content_rect();
        egui::Window::new(tr("Xem (F3 / Esc để đóng)"))
            .open(&mut open)
            .default_rect(screen.shrink(40.0))
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.set_min_size(Vec2::new(300.0, 200.0));
                self.host_rect =
                    preview::show(ui, &mut self.pv, &mut self.cfg.preview_wrap, external, &mut self.preview_action, None, None);
            });
        if !open || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.viewer_open = false;
        }
    }

    /// Các mục RCommander chèn vào đầu menu chuột phải của Windows
    fn menu_entries(&self, files: &[PathBuf]) -> (Vec<winshell::MenuEntry>, Vec<Action>) {
        use winshell::MenuEntry as M;
        let mut table: Vec<Action> = Vec::new();
        let add = |table: &mut Vec<Action>, text: String, a: Action| {
            table.push(a);
            M::Item { id: (table.len() - 1) as u32, text }
        };
        let mut out = Vec::new();
        let single_dir = files.len() == 1 && files[0].is_dir();
        if single_dir {
            out.push(add(&mut table, tr("Mở trong tab mới").into(), Action::NavigateNewTab { p: self.active, path: files[0].clone() }));
            if !self.cfg.single_panel {
                out.push(add(&mut table, tr("Mở ở khung kia").into(), Action::NavigateOther(files[0].clone())));
            }
        }
        // ứng dụng
        let ext = files[0].extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut apps = Vec::new();
        for (i, a) in self.cfg.open_with.iter().enumerate() {
            if a.extensions.trim().is_empty() || config::ext_in_list(&ext, &a.extensions) {
                apps.push(add(&mut table, a.name.clone(), Action::OpenWith(i)));
            }
        }
        let quick_apps: Vec<(usize, &QuickItem)> =
            self.cfg.quick_items.iter().enumerate().filter(|(_, q)| q.kind == QuickKind::App).collect();
        if !quick_apps.is_empty() && !apps.is_empty() {
            apps.push(M::Separator);
        }
        for (i, q) in quick_apps {
            apps.push(add(&mut table, q.name.clone(), Action::QuickWithFiles { i, files: files.to_vec() }));
        }
        if !apps.is_empty() {
            apps.push(M::Separator);
        }
        apps.push(add(&mut table, tr("Sửa danh sách…").into(), Action::OpenSettings));
        out.push(M::Sub { text: tr("Mở bằng (RCommander)").into(), items: apps });
        // tô màu
        let mut hl = Vec::new();
        for (i, (name, c)) in PALETTE.iter().enumerate() {
            hl.push(add(&mut table, format!("{}\tCtrl+{}", tr(name), i + 1), Action::Highlight(Some(*c))));
        }
        hl.push(M::Separator);
        hl.push(add(&mut table, format!("{}\tCtrl+0", tr("Bỏ tô màu")), Action::Highlight(None)));
        out.push(M::Sub { text: tr("Tô màu đánh dấu").into(), items: hl });
        let (copy, mv) = if self.cfg.single_panel {
            (tr("Sao chép tới…"), tr("Di chuyển tới…"))
        } else {
            (tr("Sao chép sang khung kia"), tr("Di chuyển sang khung kia"))
        };
        out.push(add(&mut table, format!("{copy}\tF5"), Action::Copy));
        if files.len() == 1 {
            out.push(add(&mut table, format!("{}\tShift+F5", tr("Sao chép với tên mới…")), Action::CopyAs));
        }
        out.push(add(&mut table, format!("{mv}\tF6"), Action::Move));
        out.push(add(&mut table, format!("{}\tCtrl+Shift+C", tr("Chép đường dẫn")), Action::CopyPathText));
        (out, table)
    }

    /// Các mục RCommander chèn vào đầu menu nền thư mục
    fn background_entries(&self, p: usize) -> (Vec<winshell::MenuEntry>, Vec<Action>) {
        use winshell::MenuEntry as M;
        let mut table: Vec<Action> = Vec::new();
        let add = |table: &mut Vec<Action>, text: String, a: Action| {
            table.push(a);
            M::Item { id: (table.len() - 1) as u32, text }
        };
        let mut out = vec![
            add(&mut table, format!("{}\tCtrl+R", tr("Làm mới")), Action::Refresh),
            add(&mut table, format!("{}\tCtrl+V", tr("Dán")), Action::ClipPaste),
            add(&mut table, format!("{}\tF7", tr("Tạo thư mục")), Action::Mkdir),
            add(&mut table, tr("Mở CMD tại đây").into(), Action::OpenCmd),
        ];
        let mut sort = Vec::new();
        for (name, key) in [("Tên", SortKey::Name), ("Đuôi", SortKey::Ext), ("Kích thước", SortKey::Size), ("Ngày sửa", SortKey::Date)]
        {
            sort.push(add(&mut table, tr(name).into(), Action::Sort { p, key }));
        }
        out.push(M::Sub { text: tr("Sắp xếp theo").into(), items: sort });
        out.push(add(&mut table, format!("{}\tCtrl+D", tr("★ Thêm thư mục hiện tại")), Action::AddHot));
        out.push(add(&mut table, format!("{}\tCtrl+Shift+C", tr("Chép đường dẫn")), Action::CopyPathText));
        out.push(add(&mut table, tr("Thuộc tính thư mục").into(), Action::FolderProperties(p)));
        (out, table)
    }

    /// Menu nền dự phòng
    fn fallback_bg_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let Some((p, pos)) = self.fallback_bg else { return };
        let before = acts.len();
        let cfg = &self.cfg;
        let r = egui::Area::new(egui::Id::unique("fallback-bg")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| background_menu(ui, p, cfg, acts));
        });
        let clicked_outside =
            ctx.input(|i| i.pointer.any_pressed()) && !r.response.rect.contains(ctx.pointer_latest_pos().unwrap_or_default());
        if acts.len() > before || clicked_outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.fallback_bg = None;
        }
    }

    /// Menu dự phòng (của RCommander) khi không mở được menu Windows
    fn fallback_menu_ui(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let Some((p, pos)) = self.fallback_menu else { return };
        let Some(e) = self.panels[p].tab().current().cloned() else {
            self.fallback_menu = None;
            return;
        };
        let before = acts.len();
        let r = egui::Area::new(egui::Id::unique("fallback-menu")).order(egui::Order::Foreground).fixed_pos(pos).show(ctx, |ui| {
            egui::Frame::menu(ui.style()).show(ui, |ui| {
                file_context_menu(ui, p, &e, &self.cfg, acts);
            });
        });
        let clicked_outside =
            ctx.input(|i| i.pointer.any_pressed()) && !r.response.rect.contains(ctx.pointer_latest_pos().unwrap_or_default());
        if acts.len() > before || clicked_outside || ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.fallback_menu = None;
        }
    }

    /// Vị trí chuột hiện tại (theo hệ điều hành) – dùng khi thả file từ Explorer
    fn os_cursor_pos(&self, ctx: &egui::Context) -> Option<Pos2> {
        let h = self.hwnd?;
        let (x, y) = winshell::cursor_in_client(h)?;
        let ppp = ctx.pixels_per_point();
        Some(Pos2::new(x / ppp, y / ppp))
    }

    /// Mô tả việc sẽ xảy ra khi thả tại `pos`
    fn drop_hint(&self, pos: Option<Pos2>) -> Option<String> {
        let pos = pos?;
        if let Some((_, i)) = self.quick_rects.iter().find(|(r, _)| r.contains(pos)) {
            let q = &self.cfg.quick_items[*i];
            return Some(match q.kind {
                QuickKind::App => tf("Mở bằng {}", &[&q.name]),
                QuickKind::Folder => tf("Sao chép vào {}", &[&q.name]),
            });
        }
        if self.toolbar_rect.contains(pos) {
            return Some(tr("Thêm vào thanh công cụ").to_string());
        }
        if let Some(d) = &self.drop_row {
            return Some(tf("Sao chép vào {} (Shift: di chuyển)", &[&fsutil::file_name(d)]));
        }
        for (i, r) in self.panel_rects.iter().enumerate() {
            if r.contains(pos) {
                let dest = &self.panels[i].tab().path;
                return Some(tf("Sao chép vào {} (Shift: di chuyển)", &[&fsutil::file_name(dest)]));
            }
        }
        None
    }

    fn finish_drop(&mut self, pos: Pos2, files: Vec<PathBuf>, shift: bool, from_os: bool, acts: &mut Vec<Action>) {
        if files.is_empty() {
            return;
        }
        let kind = if shift { JobKind::Move } else { JobKind::Copy };
        if let Some((_, i)) = self.quick_rects.iter().find(|(r, _)| r.contains(pos)) {
            acts.push(Action::QuickWithFiles { i: *i, files });
            return;
        }
        if self.toolbar_rect.contains(pos) {
            acts.push(Action::DropOnToolbar(files));
            return;
        }
        if let Some(d) = self.drop_row.clone() {
            acts.push(Action::DropCopy { files, dest: d, kind });
            return;
        }
        for (i, r) in self.panel_rects.iter().enumerate() {
            if r.contains(pos) {
                let dest = self.panels[i].tab().path.clone();
                // kéo trong cùng một khung (không trúng thư mục nào) thì bỏ qua
                if !from_os && files.first().and_then(|f| f.parent()).is_some_and(|p| path_key(p) == path_key(&dest)) {
                    return;
                }
                acts.push(Action::DropCopy { files, dest, kind });
                return;
            }
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let hidden = self.cfg.show_hidden;
        let mut acts = Vec::new();

        #[cfg(windows)]
        if self.hwnd.is_none() {
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            if let Ok(h) = frame.window_handle()
                && let RawWindowHandle::Win32(w) = h.as_raw()
            {
                self.hwnd = Some(winshell::hwnd_from_raw(w.hwnd.get()));
            }
        }
        let _ = &frame;

        // thăm dò kết quả nền
        for (i, p) in self.panels.iter_mut().enumerate() {
            for t in p.tabs.iter_mut() {
                t.poll();
            }
            if !self.cfg.single_panel || i == self.active {
                p.tab_mut().auto_refresh(hidden, &ctx);
            }
        }
        self.pv.poll(&ctx);
        self.icons.enabled = self.cfg.show_icons && cfg!(windows);
        self.icons.set_scale(ctx.pixels_per_point());
        self.icons.poll(&ctx);
        if self.drives_checked.elapsed().as_secs() > 3 {
            self.drives = fsutil::drives();
            self.drives_checked = Instant::now();
        }
        self.drop_row = None;

        self.handle_keys(&ctx, &mut acts);

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui, &mut acts));
        let tb = egui::Panel::top("toolbar").show(ui, |ui| self.toolbar(ui, &mut acts));
        self.toolbar_rect = tb.response.rect;
        egui::Panel::bottom("fkeys").show(ui, |ui| self.fkey_bar(ui, &mut acts));
        if self.cfg.show_tree {
            let r = egui::Panel::left("tree")
                .resizable(true)
                .default_size(self.cfg.tree_width)
                .size_range(120.0..=600.0)
                .show(ui, |ui| self.tree_ui(ui, &mut acts));
            let w = r.response.rect.width();
            if (w - self.cfg.tree_width).abs() > 2.0 {
                self.cfg.tree_width = w;
                self.dirty = true;
            }
        }

        // file cần xem trước & có dùng trình xem của Windows không
        let target = self.tab().current().filter(|e| !e.is_parent && !e.is_dir).map(|e| (e.path.clone(), e.ext.clone()));
        // video / nhạc: phát ngay trong khung xem trước
        let media_path = match &target {
            Some((p, ext))
                if self.cfg.media_preview
                    && self.cfg.show_preview
                    && self.cfg.preview_files
                    && !self.viewer_open
                    && crate::video::is_media(ext)
                    && crate::video::VideoPlayer::supported()
                    && !self.video.failed_for(p) =>
            {
                Some(p.clone())
            }
            _ => None,
        };
        // F3 (cửa sổ lớn) luôn xem nội dung, kể cả khi tắt trong khung xem trước
        let external_path = match &target {
            Some((p, ext))
                if media_path.is_none()
                    && self.cfg.shell_preview
                    && ((self.cfg.show_preview && self.cfg.preview_files) || self.viewer_open)
                    && !preview::own_preview(ext)
                    && self.host.has_handler(ext)
                    && !self.host.failed_for(p) =>
            {
                Some(p.clone())
            }
            _ => None,
        };
        // tắt tự phát: chưa mở trình phát cho tới khi bấm ▶
        if self.media_started.as_ref() != media_path.as_ref() {
            self.media_started = None;
        }
        let media_idle = media_path.is_some() && !self.cfg.media_autoplay && self.media_started.is_none();
        let external = external_path.is_some();
        self.host_rect = None;
        self.video_rect = None;
        let mut vcmds: Vec<crate::video::VideoCmd> = Vec::new();

        if self.cfg.show_preview {
            let total_w = ctx.content_rect().width();
            let def_pw = if self.cfg.preview_width > 50.0 { self.cfg.preview_width } else { total_w * 0.5 };
            let r = egui::Panel::right("preview")
                .resizable(true)
                .default_size(def_pw)
                .size_range(200.0..=(total_w - 300.0).max(250.0))
                .show(ui, |ui| {
                    if !self.viewer_open {
                        let media = media_path.as_ref().map(|_| preview::MediaUi {
                            info: self.video.info(),
                            muted: &mut self.cfg.media_muted,
                            volume: &mut self.cfg.media_volume,
                            cmds: &mut vcmds,
                            idle: media_idle,
                            autoplay: &mut self.cfg.media_autoplay,
                        });
                        let mut show_files = self.cfg.preview_files;
                        let r = preview::show(
                            ui,
                            &mut self.pv,
                            &mut self.cfg.preview_wrap,
                            external,
                            &mut self.preview_action,
                            media,
                            Some(&mut show_files),
                        );
                        if show_files != self.cfg.preview_files {
                            self.cfg.preview_files = show_files;
                            self.dirty = true;
                        }
                        if media_path.is_some() {
                            self.video_rect = r;
                        } else {
                            self.host_rect = r;
                        }
                    } else {
                        ui.weak(tr("Đang xem trong cửa sổ lớn (F3)"));
                    }
                });
            let pw = r.response.rect.width();
            if (pw - self.preview_w).abs() > 2.0 {
                if self.preview_w > 0.0 {
                    self.cfg.preview_width = pw;
                    self.dirty = true;
                }
                self.preview_w = pw;
            }
        }
        egui::CentralPanel::default().show(ui, |ui| self.panels_ui(ui, &mut acts));

        self.dialogs(&ctx, &mut acts);
        self.settings_window(&ctx);
        self.viewer_window(&ctx, external);
        self.fallback_menu_ui(&ctx, &mut acts);
        self.fallback_bg_ui(&ctx, &mut acts);
        if self.refresh_at.is_some_and(|t| Instant::now() >= t) {
            self.refresh_at = None;
            acts.push(Action::Refresh);
        } else if self.refresh_at.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }

        // --- kéo file ra ngoài cửa sổ (Explorer, Desktop, Zalo, Outlook…)
        if self.drag.is_some()
            && let Some(h) = self.hwnd
            && let Some(pos) = self.os_cursor_pos(&ctx)
            && !ctx.content_rect().shrink(2.0).contains(pos)
            && ctx.input(|i| i.pointer.primary_down())
        {
            let d = self.drag.take().unwrap();
            if winshell::drag_out(h, &d.files).is_some() {
                self.refresh_at = Some(Instant::now() + std::time::Duration::from_millis(400));
            }
        }

        // --- kéo file trong chương trình
        if self.drag.is_some() {
            let pos = ctx.pointer_latest_pos();
            let released = ctx.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
            let n = self.drag.as_ref().map(|d| d.files.len()).unwrap_or(0);
            let hint = self.drop_hint(pos);
            if let Some(pos) = pos {
                egui::Area::new(egui::Id::unique("drag-label"))
                    .order(egui::Order::Tooltip)
                    .fixed_pos(pos + Vec2::new(14.0, 10.0))
                    .interactable(false)
                    .show(&ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                            ui.label(tf("📄 {} mục", &[&n]));
                            if let Some(h) = &hint {
                                ui.weak(h);
                            }
                        });
                    });
                ctx.set_cursor_icon(if hint.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::NoDrop });
            }
            if released {
                let d = self.drag.take().unwrap();
                if let Some(pos) = pos {
                    self.finish_drop(pos, d.files, ctx.input(|i| i.modifiers.shift), false, &mut acts);
                }
            }
        }

        // --- thả file từ Explorer
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !dropped.is_empty() {
            let pos = self.os_cursor_pos(&ctx).or(ctx.pointer_latest_pos());
            if let Some(pos) = pos {
                self.finish_drop(pos, dropped, ctx.input(|i| i.modifiers.shift), true, &mut acts);
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            let pos = self.os_cursor_pos(&ctx);
            let hint = pos.and_then(|p| self.drop_hint(Some(p)));
            if let Some(h) = hint {
                self.set_status(h);
            } else {
                self.set_status(tr("Thả lên thanh công cụ để thêm nút, thả vào khung file để sao chép"));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        // bấm trong danh sách thư mục ở khung xem trước
        if let Some(pa) = self.preview_action.take() {
            let p = self.active;
            match pa {
                preview::PreviewAction::OpenDir(d) => acts.push(Action::Navigate { p, path: d }),
                preview::PreviewAction::FocusFile(f) => {
                    if let Some(dir) = fsutil::parent_dir(&f) {
                        let name = fsutil::file_name(&f);
                        self.navigate(p, dir, Some(name), &ctx);
                    }
                }
            }
        }
        for a in acts {
            self.apply(a, &ctx);
        }

        // cập nhật khung xem trước theo mục dưới con trỏ của khung đang chọn
        let pv_target = self.tab().current().filter(|e| !e.is_parent).map(|e| e.path.clone());
        self.pv.request(pv_target, self.cfg.preview_files || self.viewer_open);

        // --- trình xem của Windows (Preview Handler)
        let blocked = self.dialog.is_some() || self.settings_open || ctx.any_popup_open() || self.drag.is_some();
        let ppp = ctx.pixels_per_point();
        let phys = self.host_rect.filter(|_| !blocked).map(|r| winshell::Rect {
            left: (r.min.x * ppp).round() as i32,
            top: (r.min.y * ppp).round() as i32,
            right: (r.max.x * ppp).round() as i32,
            bottom: (r.max.y * ppp).round() as i32,
        });
        let busy = self.file_job_running();
        let want = if self.host_rect.is_some() && !busy { external_path.as_deref() } else { None };
        self.host_path = want.map(|p| p.to_path_buf());
        if self.host.update(self.hwnd, want, phys) {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // --- video / nhạc
        for c in vcmds {
            use crate::video::VideoCmd;
            match c {
                VideoCmd::Toggle if media_idle => self.media_started = media_path.clone(),
                VideoCmd::Toggle => self.video.toggle(),
                VideoCmd::Autoplay => self.dirty = true,
                VideoCmd::Seek(s) => self.video.seek(s),
                VideoCmd::Mute(m) => {
                    self.video.set_mute(m);
                    self.dirty = true;
                }
                VideoCmd::Volume(v) => {
                    self.video.set_volume(v);
                    self.dirty = true;
                }
            }
        }
        let vphys = self.video_rect.filter(|_| !blocked).map(|r| winshell::Rect {
            left: (r.min.x * ppp).round() as i32,
            top: (r.min.y * ppp).round() as i32,
            right: (r.max.x * ppp).round() as i32,
            bottom: (r.max.y * ppp).round() as i32,
        });
        // bấm ▶ khi tắt tự phát → mở trình phát và phát luôn
        let auto = self.cfg.media_autoplay || self.media_started.is_some();
        let (muted, vol) = (self.cfg.media_muted, self.cfg.media_volume);
        let media_idle = media_path.is_some() && !self.cfg.media_autoplay && self.media_started.is_none();
        let vwant = if busy || media_idle { None } else { media_path.as_deref() };
        if self.video.update(self.hwnd, vwant, vphys, auto, muted, vol) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }

        // tiêu đề cửa sổ / taskbar = chỉ tên thư mục (tab) đang mở, giống Explorer
        let title = {
            let label = self.tab().label();

            if label.trim().is_empty() { self.tab().path.display().to_string() } else { label }
        };
        if title != self.win_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.win_title = title;
        }

        if self.dirty && self.last_save.elapsed().as_secs() >= 2 {
            self.save_config();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            self.save_config();
            if !self.host.shutdown() {
                // trình xem đang treo: hủy cửa sổ bình thường sẽ phải chờ nó, nên thoát thẳng
                self.video.close();
                std::process::exit(0);
            }
        }
        // để tự làm mới thư mục
        ctx.request_repaint_after(std::time::Duration::from_millis(1600));
    }

    #[cfg(not(feature = "opengl"))]
    fn on_exit(&mut self) {
        self.save_config();
    }

    #[cfg(feature = "opengl")]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_config();
    }
}

// ---------------------------------------------------------------------------

const KEYS: &[(&str, &str)] = &[
    ("Tab", "Chuyển giữa khung trên / dưới"),
    ("Enter / Double-click", "Mở thư mục hoặc file"),
    ("Backspace / Ctrl+PgUp", "Lên thư mục cha"),
    ("Alt+← / Alt+→", "Lùi / tiến lịch sử"),
    ("Insert / Space", "Đánh dấu (Space trên thư mục: tính dung lượng)"),
    ("Shift+↑↓, Ctrl+Click, Shift+Click", "Đánh dấu nhiều mục"),
    ("Ctrl+A / Ctrl+Shift+A / Ctrl+I", "Chọn hết / bỏ chọn / đảo chọn"),
    ("Gõ chữ", "Lọc danh sách (Backspace xóa bớt, Esc bỏ lọc). Dùng được *.pdf"),
    ("Ctrl+F", "Mở ô lọc"),
    ("Alt+F7 / Ctrl+Shift+F", "Tìm file trong thư mục hiện tại và thư mục con"),
    ("Ctrl+Enter", "Trong kết quả tìm kiếm: tới thư mục chứa file"),
    ("F2 / Shift+F6", "Đổi tên"),
    ("F3", "Xem file trong cửa sổ lớn"),
    ("F4", "Sửa bằng trình soạn thảo"),
    ("F5 / F6", "Sao chép / di chuyển sang khung kia"),
    ("Shift+F5", "Sao chép một mục sang khung kia với tên mới"),
    ("F7", "Tạo thư mục"),
    ("F8 / Del, Shift+Del", "Xóa vào Thùng rác, xóa vĩnh viễn"),
    ("Ctrl+C / Ctrl+X / Ctrl+V", "Chép / cắt / dán file (dùng chung với Explorer)"),
    ("Ctrl+Shift+C", "Chép đường dẫn"),
    ("Ctrl+1 … Ctrl+8, Ctrl+0", "Tô màu đánh dấu file, bỏ tô màu"),
    ("Ctrl+T / Ctrl+W / Ctrl+Tab", "Tab mới / đóng tab / tab kế"),
    ("Ctrl+D", "Thêm thư mục vào Yêu thích"),
    ("Ctrl+L", "Sửa đường dẫn"),
    ("Ctrl+U / Ctrl+=", "Đổi chỗ 2 khung / khung kia = khung này"),
    ("Ctrl+O", "Mở thư mục dưới con trỏ ở khung kia"),
    ("Ctrl+R", "Làm mới"),
    ("Ctrl+H", "Hiện / ẩn file ẩn"),
    ("Alt+Enter", "Thuộc tính (Properties)"),
    ("Ctrl+Q", "Bật/tắt khung xem trước"),
    ("Ctrl+Shift+Q", "Bật/tắt xem nội dung file trong khung xem trước"),
    ("F9", "Bật/tắt cây thư mục"),
    ("Ctrl+F9", "1 khung / 2 khung duyệt file"),
    ("Ctrl+Shift+T", "Mở lại tab vừa đóng"),
    ("Shift+F10", "Menu chuột phải của Windows"),
    ("Chuột phải vào chỗ trống / dòng ..", "Menu thư mục: Dán, New ▸, Mở CMD…"),
    ("Kéo file ra Explorer / Desktop / ứng dụng khác", "Sao chép, di chuyển hoặc đính kèm file"),
    ("Kéo file vào nút ứng dụng / khung kia", "Mở bằng ứng dụng, hoặc sao chép (Shift: di chuyển)"),
];

fn digit(k: Key) -> Option<usize> {
    use Key::*;
    Some(match k {
        Num0 => 0,
        Num1 => 1,
        Num2 => 2,
        Num3 => 3,
        Num4 => 4,
        Num5 => 5,
        Num6 => 6,
        Num7 => 7,
        Num8 => 8,
        Num9 => 9,
        _ => return None,
    })
}

fn is_our_key(k: Key, m: Modifiers) -> bool {
    use Key::*;
    let ctrl = m.ctrl || m.command;
    match k {
        ArrowUp | ArrowDown | PageUp | PageDown | Home | End | Enter | Backspace | Tab | Insert | Space | F2 | F3 | F4 | F5 | F6 | F7
        | F8 | Delete | Escape => true,
        ArrowLeft | ArrowRight => m.alt,
        A | I | T | W | R | H | U | F | D | O | Q | Equals | C | X | V | L | Backslash => ctrl,
        F9 => true,
        F10 => m.shift,
        _ => ctrl && digit(k).is_some(),
    }
}

fn language_picker(ui: &mut egui::Ui, lang: &mut String) -> bool {
    let mut changed = false;
    for (code, label) in [("auto", "Tự động / Auto"), ("vi", "Tiếng Việt"), ("en", "English")] {
        if ui.radio(lang == code, label).clicked() && lang != code {
            *lang = code.to_string();
            crate::i18n::apply(code);
            changed = true;
        }
    }
    changed
}

fn pick_program() -> Option<PathBuf> {
    let d = rfd::FileDialog::new().set_title(tr("Chọn chương trình"));
    let d = if cfg!(windows) {
        d.add_filter(tr("Chương trình"), &["exe", "bat", "cmd", "com", "lnk"]).add_filter(tr("Tất cả"), &["*"])
    } else {
        d
    };
    d.pick_file()
}

fn highlight_menu(ui: &mut egui::Ui, acts: &mut Vec<Action>) {
    for (i, (name, c)) in PALETTE.iter().enumerate() {
        let txt = RichText::new(format!("  {}   (Ctrl+{})", tr(name), i + 1)).color(contrast(*c)).background_color(c32(*c));
        if ui.button(txt).clicked() {
            acts.push(Action::Highlight(Some(*c)));
            ui.close();
        }
    }
    ui.separator();
    if ui.add(egui::Button::new(tr("Bỏ tô màu")).shortcut_text("Ctrl+0")).clicked() {
        acts.push(Action::Highlight(None));
        ui.close();
    }
}

fn tab_color_menu(ui: &mut egui::Ui, tab: &mut Tab, acts: &mut Vec<Action>) {
    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(200.0);
        for (name, c) in PALETTE.iter() {
            let (r, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
            ui.painter().rect_filled(r, 3.0, c32(*c));
            if tab.color == Some(*c) {
                ui.painter().rect_stroke(r, 3.0, Stroke::new(2.0, ui.visuals().strong_text_color()), egui::StrokeKind::Outside);
            }
            if resp.on_hover_text(tr(name)).clicked() {
                tab.color = Some(*c);
                acts.push(Action::Dirty);
            }
        }
    });
    ui.horizontal(|ui| {
        let mut c = tab.color.unwrap_or([200, 200, 200]);
        if ui.color_edit_button_srgb(&mut c).changed() {
            tab.color = Some(c);
            acts.push(Action::Dirty);
        }
        ui.label(tr("Màu khác"));
        if ui.button(tr("Không màu")).clicked() {
            tab.color = None;
            acts.push(Action::Dirty);
        }
    });
}

fn hotlist_menu(ui: &mut egui::Ui, hot: &[QuickItem], p: usize, acts: &mut Vec<Action>) {
    for (i, h) in hot.iter().enumerate() {
        let r = ui.button(format!("📁 {}", h.name)).on_hover_text(&h.path);
        if r.clicked() {
            acts.push(Action::Navigate { p, path: PathBuf::from(&h.path) });
            ui.close();
        }
        r.context_menu(|ui| {
            if ui.button(tr("Xóa khỏi Yêu thích")).clicked() {
                acts.push(Action::RemoveHot(i));
                ui.close();
            }
        });
    }
}

fn file_context_menu(ui: &mut egui::Ui, p: usize, e: &fsutil::Entry, cfg: &Config, acts: &mut Vec<Action>) {
    ui.set_min_width(200.0);
    if e.is_dir {
        if ui.button(tr("Mở")).clicked() {
            acts.push(Action::Navigate { p, path: e.path.clone() });
            ui.close();
        }
        if ui.button(tr("Mở trong tab mới")).clicked() {
            acts.push(Action::NavigateNewTab { p, path: e.path.clone() });
            ui.close();
        }
        if !cfg.single_panel && ui.add(egui::Button::new(tr("Mở ở khung kia")).shortcut_text("Ctrl+O")).clicked() {
            acts.push(Action::NavigateOther(e.path.clone()));
            ui.close();
        }
    } else if ui.button(tr("Mở (ứng dụng mặc định)")).clicked() {
        acts.push(Action::OpenDefault);
        ui.close();
    }
    let apps: Vec<(usize, &OpenWithApp)> = cfg
        .open_with
        .iter()
        .enumerate()
        .filter(|(_, a)| a.extensions.trim().is_empty() || config::ext_in_list(&e.ext, &a.extensions))
        .collect();
    let quick: Vec<(usize, &QuickItem)> = cfg.quick_items.iter().enumerate().filter(|(_, q)| q.kind == QuickKind::App).collect();
    if !apps.is_empty() || !quick.is_empty() {
        ui.menu_button(tr("Mở bằng"), |ui| {
            for (i, a) in apps {
                if ui.button(&a.name).clicked() {
                    acts.push(Action::OpenWith(i));
                    ui.close();
                }
            }
            if !quick.is_empty() {
                ui.separator();
            }
            for (i, q) in quick {
                if ui.button(&q.name).clicked() {
                    acts.push(Action::Quick(i));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button(tr("Sửa danh sách…")).clicked() {
                acts.push(Action::OpenSettings);
                ui.close();
            }
        });
    }
    ui.separator();
    ui.menu_button(tr("Tô màu đánh dấu"), |ui| highlight_menu(ui, acts));
    ui.separator();
    if ui.add(egui::Button::new(tr("Chép")).shortcut_text("Ctrl+C")).clicked() {
        acts.push(Action::ClipCopy(false));
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Cắt")).shortcut_text("Ctrl+X")).clicked() {
        acts.push(Action::ClipCopy(true));
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Dán")).shortcut_text("Ctrl+V")).clicked() {
        acts.push(Action::ClipPaste);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Chép đường dẫn")).shortcut_text("Ctrl+Shift+C")).clicked() {
        acts.push(Action::CopyPathText);
        ui.close();
    }
    ui.separator();
    if ui.add(egui::Button::new(tr("Đổi tên")).shortcut_text("F2")).clicked() {
        acts.push(Action::Rename);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Xóa")).shortcut_text("Del")).clicked() {
        acts.push(Action::Delete(false));
        ui.close();
    }
    ui.separator();
    if ui.button(tr("Hiện trong Explorer")).clicked() {
        acts.push(Action::ShowInExplorer);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Thuộc tính")).shortcut_text("Alt+Enter")).clicked() {
        acts.push(Action::Properties);
        ui.close();
    }
}

fn quick_editor(ui: &mut egui::Ui, items: &mut Vec<QuickItem>, id: &str, show_kind: bool) -> bool {
    let mut changed = false;
    let mut del = None;
    let mut swap = None;
    let n = items.len();
    egui::Grid::new(id).num_columns(7).striped(true).show(ui, |ui| {
        ui.strong(tr("Icon"));
        ui.strong(tr("Tên"));
        if show_kind {
            ui.strong(tr("Loại"));
        } else {
            ui.label("");
        }
        ui.strong(tr("Đường dẫn / chương trình"));
        ui.strong(if show_kind { tr("Tham số") } else { "" });
        ui.label("");
        ui.end_row();
        for (i, q) in items.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                let mut ic = q.icon.clone().unwrap_or_default();
                let r = ui
                    .add_sized([80.0, ui.spacing().interact_size.y], egui::TextEdit::singleline(&mut ic).hint_text(tr("mặc định")))
                    .on_hover_text(tr("Dán một emoji (vd: ⭐) hoặc đường dẫn file .ico/.png/.exe/.dll. Để trống = icon mặc định."));
                if r.changed() {
                    q.icon = if ic.trim().is_empty() { None } else { Some(ic) };
                    changed = true;
                }
                if ui.small_button("…").on_hover_text(tr("Chọn icon từ file… (.ico, .png, .exe, .dll)")).clicked()
                    && let Some(f) = pick_icon_file()
                {
                    q.icon = Some(f.display().to_string());
                    changed = true;
                }
            });
            changed |= field(ui, &mut q.name, 150.0).changed();
            if show_kind {
                egui::ComboBox::from_id_salt((id, i))
                    .selected_text(if q.kind == QuickKind::Folder { tr("Thư mục") } else { tr("Ứng dụng") })
                    .width(80.0)
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut q.kind, QuickKind::Folder, tr("Thư mục")).changed();
                        changed |= ui.selectable_value(&mut q.kind, QuickKind::App, tr("Ứng dụng")).changed();
                    });
            } else {
                ui.label("");
            }
            ui.horizontal(|ui| {
                changed |= field(ui, &mut q.path, 340.0).changed();
                if ui.small_button("…").clicked() {
                    let pick = if q.kind == QuickKind::Folder { rfd::FileDialog::new().pick_folder() } else { pick_program() };
                    if let Some(f) = pick {
                        q.path = f.display().to_string();
                        changed = true;
                    }
                }
            });
            if show_kind && q.kind == QuickKind::App {
                ui.horizontal(|ui| {
                    let mut open_sel = q.args.contains("%s") || q.args.contains("%f");
                    if ui
                        .checkbox(&mut open_sel, tr("Mở file đang chọn"))
                        .on_hover_text(tr("Bấm nút sẽ mở các file đang chọn bằng ứng dụng này"))
                        .changed()
                    {
                        q.args = platform::set_open_files(&q.args, open_sel);
                        changed = true;
                    }
                    changed |= field(ui, &mut q.args, 90.0).changed();
                });
            } else {
                ui.label("");
            }
            ui.horizontal(|ui| {
                if ui.small_button("▲").clicked() && i > 0 {
                    swap = Some((i, i - 1));
                }
                if ui.small_button("▼").clicked() && i + 1 < n {
                    swap = Some((i, i + 1));
                }
                if ui.small_button("✖").clicked() {
                    del = Some(i);
                }
            });
            ui.end_row();
        }
    });
    if let Some((a, b)) = swap {
        items.swap(a, b);
        changed = true;
    }
    if let Some(i) = del {
        items.remove(i);
        changed = true;
    }
    changed
}

fn paint_triangle(p: &egui::Painter, r: Rect, open: bool, col: Color32) {
    let c = r.center();
    let s = 3.5;
    let pts = if open {
        vec![Pos2::new(c.x - s, c.y - s * 0.6), Pos2::new(c.x + s, c.y - s * 0.6), Pos2::new(c.x, c.y + s * 0.8)]
    } else {
        vec![Pos2::new(c.x - s * 0.6, c.y - s), Pos2::new(c.x + s * 0.8, c.y), Pos2::new(c.x - s * 0.6, c.y + s)]
    };
    p.add(egui::Shape::convex_polygon(pts, col.gamma_multiply(0.7), Stroke::NONE));
}

fn paint_folder(p: &egui::Painter, c: Pos2, drive: bool) {
    let body = Rect::from_center_size(Pos2::new(c.x, c.y + 1.0), Vec2::new(14.0, 10.0));
    let (fill, edge) = if drive {
        (Color32::from_rgb(150, 160, 175), Color32::from_rgb(90, 100, 115))
    } else {
        (Color32::from_rgb(250, 200, 80), Color32::from_rgb(200, 150, 40))
    };
    if !drive {
        let tab = Rect::from_min_size(Pos2::new(body.min.x, body.min.y - 2.5), Vec2::new(6.0, 3.0));
        p.rect_filled(tab, 1.0, edge);
    }
    p.rect_filled(body, 1.5, fill);
    p.rect_stroke(body, 1.5, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

fn paint_file(p: &egui::Painter, c: Pos2) {
    let r = Rect::from_center_size(c, Vec2::new(10.0, 13.0));
    p.rect_filled(r, 1.0, Color32::from_rgb(245, 245, 245));
    p.rect_stroke(r, 1.0, Stroke::new(1.0, Color32::from_rgb(130, 130, 130)), egui::StrokeKind::Inside);
    for i in 0..3 {
        let y = r.min.y + 4.0 + i as f32 * 2.5;
        p.hline(r.min.x + 2.0..=r.max.x - 2.0, y, Stroke::new(0.8, Color32::from_rgb(170, 170, 170)));
    }
}

fn setup_fonts(ctx: &egui::Context) {
    let (ui_font, mono) = platform::system_ui_fonts();
    if let Some(b) = ui_font {
        ctx.add_font(egui::epaint::text::FontInsert::new(
            "system-ui",
            egui::FontData::from_owned(b),
            vec![egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Proportional,
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    }
    if let Some(b) = mono {
        ctx.add_font(egui::epaint::text::FontInsert::new(
            "system-mono",
            egui::FontData::from_owned(b),
            vec![egui::epaint::text::InsertFontFamily {
                family: egui::FontFamily::Monospace,
                priority: egui::epaint::text::FontPriority::Highest,
            }],
        ));
    }
}

fn apply_style(ctx: &egui::Context, cfg: &Config) {
    ctx.set_visuals(if cfg.dark_mode { egui::Visuals::dark() } else { egui::Visuals::light() });
    let fs = cfg.font_size;
    ctx.global_style_mut(|s| {
        use egui::{FontFamily, FontId, TextStyle};
        s.text_styles = [
            (TextStyle::Small, FontId::new(fs - 3.0, FontFamily::Proportional)),
            (TextStyle::Body, FontId::new(fs, FontFamily::Proportional)),
            (TextStyle::Button, FontId::new(fs, FontFamily::Proportional)),
            (TextStyle::Heading, FontId::new(fs + 5.0, FontFamily::Proportional)),
            (TextStyle::Monospace, FontId::new(fs - 1.0, FontFamily::Monospace)),
        ]
        .into();
        s.spacing.button_padding = Vec2::new(6.0, 2.0);
        // thanh cuộn chung (cây thư mục, xem trước, hộp thoại): luôn hiện rõ.
        // Thanh cuộn của danh sách file chỉnh riêng trong file_panel.
        s.spacing.scroll = egui::style::ScrollStyle {
            bar_width: 12.0,
            handle_min_length: 28.0,
            bar_inner_margin: 2.0,
            foreground_color: true,
            ..egui::style::ScrollStyle::solid()
        };
    });
}

/// Emoji gợi ý làm icon cho nút trên thanh công cụ
const ICON_EMOJIS: &[&str] = &[
    "📁", "📂", "🗂", "💼", "🏠", "⭐", "❤", "📌", "📄", "📝", "📊", "📈", "🧾", "📑", "📦", "🗜", "🖼", "🎵", "🎬", "💻", "🖥", "⚙", "🔧",
    "🛠", "🌐", "✉", "💬", "📞", "📅", "🔒", "☁", "🖨", "🧮", "🚀", "✅", "🔴", "🟢", "🔵", "🟡", "🟣",
];

/// Icon là emoji/ký tự ngắn (không phải đường dẫn file)
fn is_emoji_icon(s: &str) -> bool {
    s.chars().count() <= 4 && !s.contains(['\\', '/', '.', ':'])
}

fn pick_icon_file() -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(tr("Chọn icon"))
        .add_filter(tr("Icon / ảnh / chương trình"), &["ico", "png", "jpg", "jpeg", "bmp", "gif", "webp", "exe", "dll", "lnk"])
        .add_filter(tr("Tất cả"), &["*"])
        .pick_file()
}

/// Nạp icon tùy chọn: ảnh (.ico, .png…) đọc trực tiếp, chương trình (.exe, .dll, .lnk) lấy icon của Windows
fn custom_icon(
    cache: &mut HashMap<String, Option<egui::TextureHandle>>,
    icons: &mut IconCache,
    ctx: &egui::Context,
    spec: &str,
) -> Option<egui::TextureId> {
    let path = PathBuf::from(spec.trim_matches('"'));
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "exe" | "dll" | "lnk" | "cpl" | "scr") {
        return icons.get(&path, false, &ext);
    }
    let tex = cache.entry(spec.to_string()).or_insert_with(|| {
        let img = image::ImageReader::open(&path).ok()?.with_guessed_format().ok()?.decode().ok()?;
        let img = img.resize(64, 64, image::imageops::FilterType::Lanczos3).to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        Some(ctx.load_texture(format!("qicon:{spec}"), ci, egui::TextureOptions::LINEAR))
    });
    tex.as_ref().map(|t| t.id())
}

/// Ô nhập chữ đang được chọn: tự đổi Ctrl+C / Ctrl+X / Ctrl+V (và Ctrl+Insert, Shift+Insert)
/// thành sự kiện chép/cắt/dán của egui, vì chương trình đã tắt việc egui tự làm điều này.
fn text_edit_clipboard(ctx: &egui::Context) {
    ctx.input_mut(|i| {
        let mut extra = Vec::new();
        i.events.retain(|e| {
            if let egui::Event::Key { key, pressed: true, modifiers, .. } = e {
                let cmd = modifiers.command_only() || (modifiers.ctrl && !modifiers.alt && !modifiers.shift);
                let ev = match key {
                    Key::C if cmd => Some(egui::Event::Copy),
                    Key::X if cmd => Some(egui::Event::Cut),
                    Key::Insert if modifiers.ctrl => Some(egui::Event::Copy),
                    Key::V if cmd => clipboard_text().map(egui::Event::Paste),
                    Key::Insert if modifiers.shift => clipboard_text().map(egui::Event::Paste),
                    _ => None,
                };
                if let Some(ev) = ev {
                    extra.push(ev);
                    return false;
                }
            }
            true
        });
        i.events.extend(extra);
    });
}

fn clipboard_text() -> Option<String> {
    let t = arboard::Clipboard::new().ok()?.get_text().ok()?;
    let t = t.replace("\r\n", "\n");
    (!t.is_empty()).then_some(t)
}

/// Ô nhập chữ có độ rộng cố định (trong bảng lưới, `desired_width` có thể bị co lại)
fn field(ui: &mut egui::Ui, text: &mut String, width: f32) -> egui::Response {
    let tip = text.clone();
    let r = ui.add_sized([width, ui.spacing().interact_size.y], egui::TextEdit::singleline(text));
    if tip.chars().count() > 12 { r.on_hover_text(tip) } else { r }
}

/// Kiểu nút phẳng (giống thanh công cụ Double Commander): không nền, không viền khi bình thường;
/// rê chuột thì hiện nền nhạt + viền mảnh; bấm thì đậm hơn.
fn flat_style(ui: &mut egui::Ui) {
    let sel = ui.visuals().selection.bg_fill;
    let text = ui.visuals().text_color();
    let st = ui.style_mut();
    st.spacing.button_padding = Vec2::new(6.0, 3.0);
    let w = &mut st.visuals.widgets;
    for v in [&mut w.inactive, &mut w.noninteractive] {
        v.weak_bg_fill = Color32::TRANSPARENT;
        v.bg_fill = Color32::TRANSPARENT;
        v.bg_stroke = Stroke::NONE;
        v.corner_radius = egui::CornerRadius::same(2);
        v.expansion = 0.0;
    }
    w.hovered.weak_bg_fill = sel.gamma_multiply(0.3);
    w.hovered.bg_fill = sel.gamma_multiply(0.3);
    w.hovered.bg_stroke = Stroke::new(1.0, sel);
    w.hovered.corner_radius = egui::CornerRadius::same(2);
    w.hovered.expansion = 0.0;
    w.hovered.fg_stroke.color = text;
    for v in [&mut w.active, &mut w.open] {
        v.weak_bg_fill = sel.gamma_multiply(0.6);
        v.bg_fill = sel.gamma_multiply(0.6);
        v.bg_stroke = Stroke::new(1.0, sel);
        v.corner_radius = egui::CornerRadius::same(2);
        v.expansion = 0.0;
        v.fg_stroke.color = text;
    }
    // nút bật/tắt đang bật (Cây, Xem trước): nền nhạt + viền, chữ thường
    st.visuals.selection.bg_fill = sel.gamma_multiply(0.45);
    st.visuals.selection.stroke.color = text;
}

/// Các đoạn của thanh địa chỉ. Với ổ mạng: \\server › share › thư mục…
fn breadcrumb_segments(path: &Path) -> Vec<(String, PathBuf)> {
    if let Some((server, share, rest)) = fsutil::unc_parts(path) {
        let mut v = vec![(format!("\\\\{server}"), PathBuf::from(format!("\\\\{server}")))];
        if let Some(sh) = share {
            let mut cur = format!("\\\\{server}\\{sh}");
            v.push((sh.clone(), PathBuf::from(format!("{cur}\\"))));
            for r in rest {
                cur.push('\\');
                cur.push_str(&r);
                v.push((r, PathBuf::from(&cur)));
            }
        }
        return v;
    }
    let mut segs: Vec<(String, PathBuf)> = path
        .ancestors()
        .map(|a| {
            let n = a.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| a.display().to_string());
            (n, a.to_path_buf())
        })
        .collect();
    segs.reverse();
    segs
}

/// Menu nền thư mục của RCommander (dùng khi không có / không mở được menu Windows)
fn background_menu(ui: &mut egui::Ui, p: usize, _cfg: &Config, acts: &mut Vec<Action>) {
    ui.set_min_width(220.0);
    if ui.add(egui::Button::new(tr("Làm mới")).shortcut_text("Ctrl+R")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::Refresh);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Dán")).shortcut_text("Ctrl+V")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::ClipPaste);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Tạo thư mục")).shortcut_text("F7")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::Mkdir);
        ui.close();
    }
    if ui.button(tr("Mở CMD tại đây")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::OpenCmd);
        ui.close();
    }
    ui.menu_button(tr("Sắp xếp theo"), |ui| {
        for (name, key) in [("Tên", SortKey::Name), ("Đuôi", SortKey::Ext), ("Kích thước", SortKey::Size), ("Ngày sửa", SortKey::Date)]
        {
            if ui.button(tr(name)).clicked() {
                acts.push(Action::Sort { p, key });
                ui.close();
            }
        }
    });
    ui.separator();
    if ui.add(egui::Button::new(tr("★ Thêm thư mục hiện tại")).shortcut_text("Ctrl+D")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::AddHot);
        ui.close();
    }
    if ui.add(egui::Button::new(tr("Chép đường dẫn")).shortcut_text("Ctrl+Shift+C")).clicked() {
        acts.push(Action::SetActive(p));
        acts.push(Action::CopyPathText);
        ui.close();
    }
    if ui.button(tr("Thuộc tính thư mục")).clicked() {
        acts.push(Action::FolderProperties(p));
        ui.close();
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    /// Đi qua đúng luồng phím của app: egui nhận sự kiện -> handle_keys
    #[test]
    fn backspace_after_filter() {
        let ctx = egui::Context::default();
        let mut app = App::new(&eframe::CreationContext::_new_kittest(ctx.clone()));
        let press = |app: &mut App, pressed: bool| {
            let mut acts = Vec::new();
            let key = egui::Event::Key { key: Key::Backspace, physical_key: None, pressed, repeat: false, modifiers: Modifiers::default() };
            let input = egui::RawInput { events: vec![key], ..Default::default() };
            let mut out = ctx.run_ui(input, |ui| app.handle_keys(ui.ctx(), &mut acts));
            out.textures_delta.clear();
            acts.iter().any(|a| matches!(a, Action::Up(_)))
        };
        // bấm dồn: 3 lần xóa chữ, 5 lần thừa
        app.tab_mut().filter = "abc".into();
        for i in 0..8 {
            assert!(!press(&mut app, true), "lần bấm {i} nhảy ra thư mục cha");
            press(&mut app, false);
        }
        assert!(app.tab().filter.is_empty());
        // giữ phím: không có sự kiện nhả giữa các lần lặp
        app.tab_mut().filter = "abc".into();
        for i in 0..8 {
            assert!(!press(&mut app, true), "lần lặp {i} nhảy ra thư mục cha");
        }
        press(&mut app, false);
        // không lọc: lên thư mục cha ngay
        app.bs_guard = BackspaceGuard::default();
        assert!(press(&mut app, true));
    }
}
