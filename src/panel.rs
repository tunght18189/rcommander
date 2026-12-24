//! Dữ liệu của tab và khung duyệt file (không chứa mã vẽ giao diện)

use crate::config::{Rgb, TabSave};
use crate::fsutil::{self, Entry, path_key};
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

/// Bấm dồn hoặc giữ Backspace để xóa bộ lọc: các lần bấm thừa sau ký tự cuối không được hiểu là
/// "lên thư mục cha". Phải ngừng bấm một lúc thì Backspace mới có tác dụng đó trở lại.
#[derive(Default)]
pub struct BackspaceGuard(Option<Instant>);

impl BackspaceGuard {
    const PAUSE: Duration = Duration::from_millis(1500);

    /// Vừa xóa ký tự lọc cuối cùng
    pub fn arm(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// true = bỏ qua lần Backspace này. `repeat`: phím đang được giữ (hệ điều hành tự lặp).
    pub fn swallow(&mut self, repeat: bool, now: Instant) -> bool {
        let Some(last) = self.0 else { return false };
        let skip = repeat || now.duration_since(last) < Self::PAUSE;
        self.0 = skip.then_some(now);
        skip
    }
}

/// Tin nhắn từ luồng tìm kiếm
pub enum SearchMsg {
    Found(Vec<Entry>),
    Done,
}

/// So khớp tên với mẫu lọc: có * hoặc ? thì là ký tự đại diện (vd: *.pdf), không có thì là "chứa chuỗi".
/// Nhiều mẫu cách nhau bởi dấu ; (vd: *.doc*;*.xls*)
pub fn name_matches(name: &str, pattern: &str) -> bool {
    let name = name.to_lowercase();
    pattern
        .split(';')
        .map(|p| p.trim().to_lowercase())
        .filter(|p| !p.is_empty())
        .any(|p| if p.contains('*') || p.contains('?') { glob(&name, &p) } else { name.contains(&p) })
}

fn glob(s: &str, p: &str) -> bool {
    let s: Vec<char> = s.chars().collect();
    let p: Vec<char> = p.chars().collect();
    let (mut si, mut pi) = (0usize, 0usize);
    let (mut star, mut mark) = (None, 0usize);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) {
            si += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum SortKey {
    Name,
    Ext,
    Size,
    Date,
}

type LoadResult = std::io::Result<Vec<Entry>>;

pub struct Tab {
    pub path: PathBuf,
    pub entries: Vec<Entry>,
    /// chỉ số các mục hiển thị (sau khi lọc)
    pub view: Vec<usize>,
    pub cursor: usize,
    pub selected: HashSet<String>,
    pub sort: SortKey,
    pub sort_desc: bool,
    pub color: Option<Rgb>,
    pub title: Option<String>,
    pub locked: bool,
    pub filter: String,
    pub filter_open: bool,
    pub history: Vec<PathBuf>,
    pub hist_pos: usize,
    pub error: Option<String>,
    pub loading: Option<Receiver<LoadResult>>,
    /// tên mục cần đặt con trỏ sau khi tải xong (vd: thư mục vừa thoát ra)
    pub focus_after_load: Option<String>,
    pub scroll_y: f32,
    pub view_h: f32,
    pub pending_scroll: Option<f32>,
    pub last_mtime: Option<SystemTime>,
    pub last_check: Instant,
    pub path_edit: Option<String>,
    pub anchor: Option<usize>,
    pub row_h: f32,
    /// Tab đang hiện kết quả tìm kiếm (từ khóa)
    pub search: Option<String>,
    pub search_rx: Option<Receiver<SearchMsg>>,
    pub search_cancel: Option<Arc<AtomicBool>>,
}

impl Tab {
    pub fn new(path: PathBuf) -> Self {
        Self {
            history: vec![path.clone()],
            path,
            entries: Vec::new(),
            view: Vec::new(),
            cursor: 0,
            selected: HashSet::new(),
            sort: SortKey::Name,
            sort_desc: false,
            color: None,
            title: None,
            locked: false,
            filter: String::new(),
            filter_open: false,
            hist_pos: 0,
            error: None,
            loading: None,
            focus_after_load: None,
            scroll_y: 0.0,
            view_h: 300.0,
            pending_scroll: None,
            last_mtime: None,
            last_check: Instant::now(),
            path_edit: None,
            anchor: None,
            row_h: ROW_H_HINT,
            search: None,
            search_rx: None,
            search_cancel: None,
        }
    }

    pub fn from_save(s: &TabSave) -> Self {
        let mut t = Self::new(PathBuf::from(&s.path));
        t.color = s.color;
        t.title = s.title.clone();
        t.locked = s.locked;
        if let Some(k) = s.sort {
            t.sort = k;
        }
        t.sort_desc = s.sort_desc;
        t.focus_after_load = s.cursor.clone();
        if !s.history.is_empty() {
            t.history = s.history.iter().map(PathBuf::from).collect();
            t.hist_pos = t.history.iter().rposition(|h| path_key(h) == path_key(&t.path)).unwrap_or_else(|| {
                t.history.push(t.path.clone());
                t.history.len() - 1
            });
        }
        t
    }

    pub fn to_save(&self) -> TabSave {
        TabSave {
            path: self.path.to_string_lossy().into_owned(),
            title: self.title.clone(),
            color: self.color,
            locked: self.locked,
            sort: Some(self.sort),
            sort_desc: self.sort_desc,
            cursor: self.current().filter(|e| !e.is_parent).map(|e| e.name.clone()).or_else(|| self.focus_after_load.clone()),
            history: {
                let start = self.history.len().saturating_sub(30);
                self.history[start..].iter().map(|p| p.to_string_lossy().into_owned()).collect()
            },
        }
    }

    pub fn label(&self) -> String {
        if let Some(q) = &self.search {
            return format!("🔍 {q}");
        }
        if let Some(t) = &self.title
            && !t.is_empty()
        {
            return t.clone();
        }
        // ổ mạng: \\server -> "server", \\server\share -> "share"
        if let Some((server, share, rest)) = fsutil::unc_parts(&self.path) {
            return rest.last().cloned().or(share).unwrap_or(server);
        }
        let n = fsutil::file_name(&self.path);
        if n.is_empty() { self.path.to_string_lossy().into_owned() } else { n }
    }

    /// Bắt đầu đọc thư mục ở luồng nền
    pub fn reload(&mut self, show_hidden: bool, ctx: &egui::Context) {
        if self.search.is_some() {
            self.start_search(show_hidden, ctx);
            return;
        }
        // ghi mốc thời gian trước khi đọc: thư mục đổi trong lúc đọc thì lần kiểm tra sau sẽ đọc lại
        // (ghi sau khi đọc thì thay đổi đó bị bỏ sót, danh sách giữ file đã mất)
        self.last_mtime = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        let (tx, rx) = channel();
        let p = self.path.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = fsutil::list_dir(&p, show_hidden);
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.loading = Some(rx);
        self.last_check = Instant::now();
    }

    /// Bắt đầu tìm kiếm (theo tên, cả thư mục con) từ thư mục hiện tại
    pub fn start_search(&mut self, show_hidden: bool, ctx: &egui::Context) {
        self.stop_search();
        let Some(q) = self.search.clone() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        self.search_cancel = Some(cancel.clone());
        let (tx, rx) = channel();
        self.search_rx = Some(rx);
        self.entries.clear();
        self.entries.push(Entry {
            name: "..".into(),
            path: self.path.clone(),
            is_dir: true,
            is_parent: true,
            size: 0,
            modified: None,
            ext: String::new(),
            hidden: false,
        });
        self.selected.clear();
        self.error = None;
        self.cursor = 0;
        self.rebuild_view(None);
        let root = self.path.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut stack = vec![root.clone()];
            let mut batch = Vec::new();
            let mut last = Instant::now();
            while let Some(d) = stack.pop() {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(list) = fsutil::list_dir(&d, show_hidden) else { continue };
                for mut e in list.into_iter().filter(|e| !e.is_parent) {
                    if e.is_dir {
                        stack.push(e.path.clone());
                    }
                    if name_matches(&e.name, &q) {
                        // hiện đường dẫn tương đối so với thư mục gốc
                        if let Ok(rel) = e.path.strip_prefix(&root) {
                            e.name = rel.to_string_lossy().into_owned();
                        }
                        batch.push(e);
                    }
                }
                if !batch.is_empty() && (batch.len() >= 500 || last.elapsed().as_millis() > 150) {
                    if tx.send(SearchMsg::Found(std::mem::take(&mut batch))).is_err() {
                        return;
                    }
                    last = Instant::now();
                    ctx.request_repaint();
                }
            }
            if !batch.is_empty() {
                let _ = tx.send(SearchMsg::Found(batch));
            }
            let _ = tx.send(SearchMsg::Done);
            ctx.request_repaint();
        });
    }

    pub fn stop_search(&mut self) {
        if let Some(c) = self.search_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.search_rx = None;
    }

    pub fn is_searching(&self) -> bool {
        self.search_rx.is_some()
    }

    /// Thoát chế độ tìm kiếm, trở về danh sách thư mục bình thường
    pub fn exit_search(&mut self, show_hidden: bool, ctx: &egui::Context) {
        self.stop_search();
        self.search = None;
        self.reload(show_hidden, ctx);
    }

    /// Kiểm tra kết quả đọc thư mục. Trả về true nếu vừa tải xong.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.search_rx {
            let mut got = false;
            let mut done = false;
            while let Ok(m) = rx.try_recv() {
                match m {
                    SearchMsg::Found(v) => {
                        self.entries.extend(v);
                        got = true;
                    }
                    SearchMsg::Done => done = true,
                }
            }
            if done {
                self.search_rx = None;
                self.search_cancel = None;
            }
            if got {
                let keep = self.current().map(|e| e.path.clone());
                self.sort_entries();
                self.rebuild_view(None);
                if let Some(k) = keep
                    && let Some(pos) = self.view.iter().position(|&i| self.entries[i].path == k)
                {
                    self.cursor = pos;
                }
            }
            return got;
        }
        let Some(rx) = &self.loading else { return false };
        let Ok(r) = rx.try_recv() else { return false };
        self.loading = None;
        let keep = self.current().map(|e| e.name.clone());
        match r {
            Ok(entries) => {
                self.entries = entries;
                self.error = None;
            }
            Err(e) => {
                self.entries.clear();
                if let Some(p) = fsutil::parent_dir(&self.path) {
                    self.entries.push(Entry {
                        name: "..".into(),
                        path: p.to_path_buf(),
                        is_dir: true,
                        is_parent: true,
                        size: 0,
                        modified: None,
                        ext: String::new(),
                        hidden: false,
                    });
                }
                self.error = Some(e.to_string());
            }
        }
        // bỏ những mục đã chọn không còn tồn tại
        let names: HashSet<String> = self.entries.iter().map(|e| path_key(&e.path)).collect();
        self.selected.retain(|k| names.contains(k));
        self.sort_entries();
        let target = self.focus_after_load.take().or(keep);
        self.rebuild_view(target.as_deref());
        true
    }

    /// Bỏ ngay các mục vừa bị xóa / chuyển đi, không đợi đọc lại thư mục, để lệnh bấm tiếp theo
    /// không nhắm vào file đã mất. Con trỏ đứng yên, hoặc sang mục còn lại kế tiếp nếu mục của nó đã mất.
    pub fn remove_gone(&mut self, gone: &HashSet<String>) {
        let is_gone = |e: &Entry| !e.is_parent && gone.contains(&path_key(&e.path));
        if !self.entries.iter().any(is_gone) {
            return;
        }
        let c = self.cursor.min(self.view.len());
        let (before, after) = self.view.split_at(c);
        let keep = after.iter().chain(before.iter().rev()).map(|&i| &self.entries[i]).find(|e| !is_gone(e)).map(|e| e.path.clone());
        self.entries.retain(|e| !is_gone(e));
        self.selected.retain(|k| !gone.contains(k));
        self.anchor = None;
        self.rebuild_view(None);
        if let Some(pos) = keep.and_then(|k| self.view.iter().position(|&i| self.entries[i].path == k)) {
            self.cursor = pos;
        }
    }

    /// Cập nhật tên ngay sau khi đổi tên xong (thứ tự sẽ đúng lại khi đọc lại thư mục)
    pub fn apply_rename(&mut self, from: &Path, to: &Path) {
        let k = path_key(from);
        if let Some(e) = self.entries.iter_mut().find(|e| !e.is_parent && path_key(&e.path) == k) {
            e.name = fsutil::file_name(to);
            e.path = to.to_path_buf();
            if self.selected.remove(&k) {
                self.selected.insert(path_key(to));
            }
        }
    }

    pub fn sort_entries(&mut self) {
        let key = self.sort;
        let desc = self.sort_desc;
        self.entries.sort_by(|a, b| {
            use std::cmp::Ordering;
            if a.is_parent != b.is_parent {
                return if a.is_parent { Ordering::Less } else { Ordering::Greater };
            }
            if a.is_dir != b.is_dir {
                return if a.is_dir { Ordering::Less } else { Ordering::Greater };
            }
            let o = match key {
                SortKey::Name => natural_cmp(&a.name, &b.name),
                SortKey::Ext => a.ext.cmp(&b.ext).then_with(|| natural_cmp(&a.name, &b.name)),
                SortKey::Size => a.size.cmp(&b.size).then_with(|| natural_cmp(&a.name, &b.name)),
                SortKey::Date => a.modified.cmp(&b.modified).then_with(|| natural_cmp(&a.name, &b.name)),
            };
            if desc { o.reverse() } else { o }
        });
    }

    pub fn rebuild_view(&mut self, focus_name: Option<&str>) {
        let f = self.filter.to_lowercase();
        self.view = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_parent || f.is_empty() || name_matches(&e.name, &f))
            .map(|(i, _)| i)
            .collect();
        if let Some(n) = focus_name
            && let Some(pos) = self.view.iter().position(|&i| self.entries[i].name.eq_ignore_ascii_case(n))
        {
            self.cursor = pos;
            self.ensure_visible();
        }
        if self.cursor >= self.view.len() {
            self.cursor = self.view.len().saturating_sub(1);
        }
    }

    pub fn current(&self) -> Option<&Entry> {
        self.view.get(self.cursor).map(|&i| &self.entries[i])
    }

    pub fn entry_at(&self, row: usize) -> Option<&Entry> {
        self.view.get(row).map(|&i| &self.entries[i])
    }

    pub fn is_selected(&self, e: &Entry) -> bool {
        self.selected.contains(&path_key(&e.path))
    }

    /// Các mục được đánh dấu; nếu không có thì là mục dưới con trỏ (trừ "..")
    pub fn targets(&self) -> Vec<PathBuf> {
        let sel: Vec<PathBuf> =
            self.view.iter().map(|&i| &self.entries[i]).filter(|e| !e.is_parent && self.is_selected(e)).map(|e| e.path.clone()).collect();
        if !sel.is_empty() {
            return sel;
        }
        match self.current() {
            Some(e) if !e.is_parent => vec![e.path.clone()],
            _ => Vec::new(),
        }
    }

    pub fn toggle_select(&mut self, row: usize) {
        if let Some(e) = self.entry_at(row)
            && !e.is_parent
        {
            let k = path_key(&e.path);
            if !self.selected.remove(&k) {
                self.selected.insert(k);
            }
        }
    }

    pub fn select_range(&mut self, a: usize, b: usize, on: bool) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        for r in lo..=hi {
            if let Some(e) = self.entry_at(r)
                && !e.is_parent
            {
                let k = path_key(&e.path);
                if on {
                    self.selected.insert(k);
                } else {
                    self.selected.remove(&k);
                }
            }
        }
    }

    pub fn select_all(&mut self, on: bool) {
        if on {
            let n = self.view.len();
            if n > 0 {
                self.select_range(0, n - 1, true);
            }
        } else {
            self.selected.clear();
        }
    }

    pub fn invert_selection(&mut self) {
        for r in 0..self.view.len() {
            self.toggle_select(r);
        }
    }

    pub fn set_cursor(&mut self, row: usize) {
        if self.view.is_empty() {
            self.cursor = 0;
            return;
        }
        self.cursor = row.min(self.view.len() - 1);
        self.ensure_visible();
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let n = self.view.len() as isize;
        if n == 0 {
            return;
        }
        let c = (self.cursor as isize + delta).clamp(0, n - 1);
        self.set_cursor(c as usize);
    }

    pub fn page_rows(&self) -> isize {
        ((self.view_h / self.row_h) as isize - 1).max(1)
    }

    pub fn ensure_visible(&mut self) {
        let row_h = self.row_h;
        let top = self.cursor as f32 * row_h;
        let bottom = top + row_h;
        if top < self.scroll_y {
            self.pending_scroll = Some(top);
        } else if bottom > self.scroll_y + self.view_h {
            self.pending_scroll = Some(bottom - self.view_h);
        }
    }

    /// Chuyển đến thư mục mới (có lưu lịch sử)
    pub fn go(&mut self, path: PathBuf, focus: Option<String>, show_hidden: bool, ctx: &egui::Context) {
        let path = normalize(&path);
        if self.search.is_some() {
            self.stop_search();
            self.search = None;
        }
        if path_key(&path) != path_key(&self.path) {
            self.history.truncate(self.hist_pos + 1);
            self.history.push(path.clone());
            if self.history.len() > 100 {
                self.history.remove(0);
            }
            self.hist_pos = self.history.len() - 1;
            self.selected.clear();
            self.filter.clear();
            self.filter_open = false;
            self.cursor = 0;
            self.scroll_y = 0.0;
            self.pending_scroll = Some(0.0);
        }
        self.path = path;
        self.focus_after_load = focus;
        self.reload(show_hidden, ctx);
    }

    pub fn go_history(&mut self, delta: isize, show_hidden: bool, ctx: &egui::Context) {
        let np = self.hist_pos as isize + delta;
        if np < 0 || np as usize >= self.history.len() {
            return;
        }
        self.hist_pos = np as usize;
        self.stop_search();
        self.search = None;
        self.path = self.history[self.hist_pos].clone();
        self.selected.clear();
        self.cursor = 0;
        self.pending_scroll = Some(0.0);
        self.reload(show_hidden, ctx);
    }

    /// Tự làm mới khi nội dung thư mục thay đổi (chỉ với ổ cục bộ)
    pub fn auto_refresh(&mut self, show_hidden: bool, ctx: &egui::Context) {
        if self.search.is_some() {
            return;
        }
        if self.loading.is_some() || self.last_check.elapsed().as_millis() < 1500 {
            return;
        }
        self.last_check = Instant::now();
        if fsutil::is_network(&self.path) {
            return;
        }
        let m = std::fs::metadata(&self.path).and_then(|m| m.modified()).ok();
        if m != self.last_mtime {
            self.reload(show_hidden, ctx);
        }
    }
}

pub const ROW_H_HINT: f32 = 20.0;

pub fn normalize(p: &Path) -> PathBuf {
    // đường dẫn mạng: giữ dạng \\server hoặc \\server\share\...
    if let Some((server, share, rest)) = fsutil::unc_parts(p) {
        let mut s = format!("\\\\{server}");
        if let Some(sh) = share {
            s.push('\\');
            s.push_str(&sh);
            let mut parts: Vec<String> = Vec::new();
            for r in rest {
                match r.as_str() {
                    "." => {}
                    ".." => {
                        parts.pop();
                    }
                    _ => parts.push(r),
                }
            }
            if parts.is_empty() {
                s.push('\\');
            }
            for r in parts {
                s.push('\\');
                s.push_str(&r);
            }
        }
        return PathBuf::from(s);
    }
    let s = p.to_string_lossy();
    // "C:" -> "C:\"
    if cfg!(windows) && s.len() == 2 && s.ends_with(':') {
        return PathBuf::from(format!("{s}\\"));
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() { p.to_path_buf() } else { out }
}

/// So sánh tự nhiên: "file2" < "file10"
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = ai.peek().copied().filter(|c| c.is_ascii_digit()) {
                    na.push(c);
                    ai.next();
                }
                let mut nb = String::new();
                while let Some(c) = bi.peek().copied().filter(|c| c.is_ascii_digit()) {
                    nb.push(c);
                    bi.next();
                }
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                ai.next();
                bi.next();
            }
        }
    }
}

pub struct Panel {
    pub tabs: Vec<Tab>,
    pub active: usize,
}

impl Panel {
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

#[cfg(test)]
mod fast_ops_tests {
    use super::*;

    fn tab(names: &[&str]) -> Tab {
        let dir = Path::new("root");
        let mut t = Tab::new(dir.to_path_buf());
        t.entries = names
            .iter()
            .map(|n| Entry {
                name: n.to_string(),
                path: if *n == ".." { PathBuf::new() } else { dir.join(n) },
                is_dir: *n == "..",
                is_parent: *n == "..",
                size: 0,
                modified: None,
                ext: String::new(),
                hidden: false,
            })
            .collect();
        t.rebuild_view(None);
        t
    }

    fn gone(names: &[&str]) -> HashSet<String> {
        names.iter().map(|n| path_key(&Path::new("root").join(n))).collect()
    }

    #[test]
    fn cursor_after_remove() {
        let cur = |t: &Tab| t.current().unwrap().name.clone();
        let all = ["..", "a", "b", "c", "d"];
        // người dùng đã sang "c" trong lúc "a" đang được chuyển đi: con trỏ vẫn ở "c"
        let mut t = tab(&all);
        t.cursor = 3;
        t.remove_gone(&gone(&["a"]));
        assert_eq!(cur(&t), "c");
        // mục dưới con trỏ mất: sang mục còn lại kế tiếp
        let mut t = tab(&all);
        t.cursor = 2;
        t.selected = gone(&["b", "c", "d"]);
        t.remove_gone(&gone(&["b", "c"]));
        assert_eq!(cur(&t), "d");
        assert_eq!(t.selected, gone(&["d"]));
        // mất các mục cuối: lùi lên trên
        let mut t = tab(&all);
        t.cursor = 4;
        t.remove_gone(&gone(&["c", "d"]));
        assert_eq!(cur(&t), "b");
        // mất hết: còn ".."
        let mut t = tab(&all);
        t.cursor = 1;
        t.remove_gone(&gone(&["a", "b", "c", "d"]));
        assert_eq!(cur(&t), "..");
    }

    #[test]
    fn rename_in_place() {
        let mut t = tab(&["..", "a", "b"]);
        t.cursor = 1;
        t.selected = gone(&["a"]);
        t.apply_rename(&Path::new("root").join("a"), &Path::new("root").join("z"));
        assert_eq!(t.current().unwrap().name, "z");
        assert_eq!(t.targets(), vec![Path::new("root").join("z")]);
    }
}

#[cfg(test)]
mod backspace_tests {
    use super::*;

    #[test]
    fn backspace_guard() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut g = BackspaceGuard::default();
        assert!(!g.swallow(false, t), "không lọc: Backspace lên thư mục cha ngay");
        g.arm(t);
        // bấm dồn: mỗi lần bấm thừa lại tính giờ từ đầu
        assert!(g.swallow(false, at(300)));
        assert!(g.swallow(false, at(1700)));
        // ngừng rồi bấm lại: hoạt động bình thường, kể cả khi giữ phím sau đó
        assert!(!g.swallow(false, at(3300)));
        assert!(!g.swallow(true, at(3350)));
        // giữ phím: độ trễ trước khi lặp có thể dài hơn PAUSE
        g.arm(t);
        assert!(g.swallow(true, at(2000)));
    }
}
