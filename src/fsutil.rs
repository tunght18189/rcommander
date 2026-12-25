//! Đọc thư mục, ổ đĩa, và các tác vụ sao chép / di chuyển / xóa chạy nền.

use crate::i18n::tf;
use eframe::egui;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_parent: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    /// đuôi file, chữ thường, không có dấu chấm
    pub ext: String,
    pub hidden: bool,
}

impl Entry {
    /// Tên không kèm đuôi (giống cột Name của Double Commander)
    pub fn stem(&self) -> &str {
        if self.is_dir || self.ext.is_empty() {
            &self.name
        } else {
            let n = self.name.len() - self.ext.len() - 1;
            &self.name[..n]
        }
    }
}

/// Khóa so sánh đường dẫn (Windows không phân biệt hoa thường)
pub fn path_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.trim_end_matches(['\\', '/']);
    let s = if s.is_empty() { "/" } else { s };
    if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
}

/// Tách đường dẫn mạng UNC: \\server\share\a\b -> (server, Some(share), [a, b])
pub fn unc_parts(p: &Path) -> Option<(String, Option<String>, Vec<String>)> {
    let s = p.to_string_lossy();
    let rest = s.strip_prefix("\\\\").or_else(|| s.strip_prefix("//"))?;
    let mut it = rest.split(['\\', '/']).filter(|x| !x.is_empty());
    let server = it.next()?.to_string();
    let share = it.next().map(|x| x.to_string());
    Some((server, share, it.map(|x| x.to_string()).collect()))
}

/// Đường dẫn chỉ có tên máy chủ (\\192.168.33.2) – không phải thư mục, cần liệt kê các thư mục chia sẻ
pub fn unc_server(p: &Path) -> Option<String> {
    match unc_parts(p) {
        Some((server, None, _)) => Some(server),
        _ => None,
    }
}

/// Thư mục cha, kể cả với ổ mạng: \\server\share -> \\server
pub fn parent_dir(p: &Path) -> Option<PathBuf> {
    if let Some((server, share, mut rest)) = unc_parts(p) {
        let share = share?; // \\server: không có cha
        if rest.pop().is_none() {
            return Some(PathBuf::from(format!("\\\\{server}")));
        }
        let mut s = format!("\\\\{server}\\{share}");
        if rest.is_empty() {
            s.push('\\');
        }
        for r in rest {
            s.push('\\');
            s.push_str(&r);
        }
        return Some(PathBuf::from(s));
    }
    p.parent().map(|x| x.to_path_buf())
}

pub fn is_network(p: &Path) -> bool {
    let s = p.to_string_lossy();
    s.starts_with("\\\\") || s.starts_with("//")
}

fn ext_of(name: &str) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 && i + 1 < name.len() => name[i + 1..].to_lowercase(),
        _ => String::new(),
    }
}

#[cfg(windows)]
fn is_hidden(_name: &str, md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    md.file_attributes() & (HIDDEN | SYSTEM) != 0
}

#[cfg(not(windows))]
fn is_hidden(name: &str, _md: &fs::Metadata) -> bool {
    name.starts_with('.')
}

pub fn list_dir(path: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    // \\server: liệt kê các thư mục chia sẻ (giống Explorer)
    if let Some(server) = unc_server(path) {
        return list_shares(&server, show_hidden);
    }
    let mut out = Vec::new();
    if let Some(parent) = parent_dir(path) {
        out.push(Entry {
            name: "..".into(),
            path: parent.to_path_buf(),
            is_dir: true,
            is_parent: true,
            size: 0,
            modified: None,
            ext: String::new(),
            hidden: false,
        });
    }
    for de in fs::read_dir(path)? {
        let Ok(de) = de else { continue };
        let name = de.file_name().to_string_lossy().into_owned();
        let Ok(mut md) = de.metadata() else { continue };
        if md.file_type().is_symlink()
            && let Ok(m2) = fs::metadata(de.path())
        {
            md = m2;
        }
        let hidden = is_hidden(&name, &md);
        if hidden && !show_hidden {
            continue;
        }
        let is_dir = md.is_dir();
        out.push(Entry {
            ext: if is_dir { String::new() } else { ext_of(&name) },
            path: de.path(),
            name,
            is_dir,
            is_parent: false,
            size: if is_dir { 0 } else { md.len() },
            modified: md.modified().ok(),
            hidden,
        });
    }
    Ok(out)
}

/// Các thư mục chia sẻ của một máy chủ mạng (NAS, máy tính khác trong mạng LAN)
#[cfg(windows)]
pub fn list_shares(server: &str, show_hidden: bool) -> io::Result<Vec<Entry>> {
    use windows_sys::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NetApiBufferFree};
    use windows_sys::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_SPECIAL};
    let w: Vec<u16> = format!("\\\\{server}").encode_utf16().chain(Some(0)).collect();
    let mut buf: *mut u8 = std::ptr::null_mut();
    let mut read = 0u32;
    let mut total = 0u32;
    let r = unsafe { NetShareEnum(w.as_ptr(), 1, &mut buf, MAX_PREFERRED_LENGTH, &mut read, &mut total, std::ptr::null_mut()) };
    if r != 0 {
        return Err(io::Error::from_raw_os_error(r as i32));
    }
    let mut out = Vec::new();
    if !buf.is_null() {
        let items = unsafe { std::slice::from_raw_parts(buf as *const SHARE_INFO_1, read as usize) };
        for it in items {
            if it.shi1_type & 0xFF != STYPE_DISKTREE {
                continue; // bỏ máy in, IPC$…
            }
            let name = unsafe {
                let mut n = 0;
                while *it.shi1_netname.add(n) != 0 {
                    n += 1;
                }
                String::from_utf16_lossy(std::slice::from_raw_parts(it.shi1_netname, n))
            };
            let hidden = it.shi1_type & STYPE_SPECIAL != 0 || name.ends_with('$');
            if hidden && !show_hidden {
                continue;
            }
            out.push(Entry {
                path: PathBuf::from(format!("\\\\{server}\\{name}")),
                name,
                is_dir: true,
                is_parent: false,
                size: 0,
                modified: None,
                ext: String::new(),
                hidden,
            });
        }
        unsafe { NetApiBufferFree(buf as *const _) };
    }
    Ok(out)
}

#[cfg(not(windows))]
pub fn list_shares(_server: &str, _show_hidden: bool) -> io::Result<Vec<Entry>> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "chỉ hỗ trợ trên Windows"))
}

/// Danh sách thư mục con (cho cây thư mục)
pub fn list_subdirs(path: &Path, show_hidden: bool) -> Vec<PathBuf> {
    if unc_server(path).is_some() {
        return list_shares(&unc_server(path).unwrap(), show_hidden).map(|v| v.into_iter().map(|e| e.path).collect()).unwrap_or_default();
    }
    let mut v: Vec<PathBuf> = match fs::read_dir(path) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .filter(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                match fs::metadata(e.path()) {
                    Ok(md) => md.is_dir() && (show_hidden || !is_hidden(&name, &md)),
                    Err(_) => false,
                }
            })
            .map(|e| e.path())
            .collect(),
        Err(_) => Vec::new(),
    };
    v.sort_by_key(|p| file_name(p).to_lowercase());
    v
}

pub fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned())
}

#[cfg(windows)]
pub fn drives() -> Vec<PathBuf> {
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    (0..26).filter(|i| mask & (1 << i) != 0).map(|i| PathBuf::from(format!("{}:\\", (b'A' + i as u8) as char))).collect()
}

#[cfg(not(windows))]
pub fn drives() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

/// (dung lượng trống, tổng dung lượng)
#[cfg(windows)]
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free = 0u64;
    let mut total = 0u64;
    let ok =
        unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(w.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (ok != 0).then_some((free, total))
}

#[cfg(not(windows))]
pub fn disk_space(_path: &Path) -> Option<(u64, u64)> {
    None
}

/// Gốc ổ đĩa của một đường dẫn ("F:\" hoặc "\\server\share")
pub fn drive_root(p: &Path) -> PathBuf {
    p.ancestors().last().map(|a| a.to_path_buf()).unwrap_or_else(|| p.to_path_buf())
}

pub fn fmt_size(n: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if n < 1024 {
        return format!("{n} B");
    }
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    format!("{v:.1} {}", U[i])
}

pub fn fmt_bytes_grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(c);
    }
    out
}

pub fn fmt_time(t: Option<SystemTime>) -> String {
    match t {
        Some(t) => {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format("%d/%m/%Y %H:%M").to_string()
        }
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------
// Tính dung lượng thư mục (Space trên thư mục)

pub type SizeCache = Arc<Mutex<HashMap<String, u64>>>;

pub fn dir_size(p: &Path, cancel: &AtomicBool) -> u64 {
    let mut total = 0;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(md) = e.metadata() {
                total += md.len();
            }
        }
    }
    total
}

pub fn spawn_dir_size(p: PathBuf, cache: SizeCache, ctx: egui::Context) {
    std::thread::spawn(move || {
        let never = AtomicBool::new(false);
        let s = dir_size(&p, &never);
        cache.lock().unwrap().insert(path_key(&p), s);
        ctx.request_repaint();
    });
}

// ---------------------------------------------------------------------------
// Tác vụ chạy nền

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobKind {
    Copy,
    Move,
    /// Đổi tên 1 mục; đích là đường dẫn mới
    Rename,
    Trash,
    DeleteForever,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Overwrite {
    Overwrite,
    Skip,
    RenameNew,
}

#[derive(Default)]
pub struct JobState {
    pub total_bytes: u64,
    pub done_bytes: u64,
    pub total_files: u64,
    pub done_files: u64,
    pub current: String,
    pub finished: bool,
    pub errors: Vec<String>,
    /// Các file/thư mục được tạo ở cấp trên cùng của đích (để chọn chúng sau khi chép xong)
    pub created: Vec<PathBuf>,
    /// Các nguồn không còn ở chỗ cũ sau khi xóa / di chuyển
    pub gone: Vec<PathBuf>,
    /// Các mục không đưa vào Thùng rác được (quá lớn so với Thùng rác của ổ, ổ không có Thùng rác…)
    /// kèm lý do – sẽ hỏi người dùng có xóa vĩnh viễn không, giống Explorer
    pub not_recycled: Vec<(PathBuf, String)>,
}

pub struct Job {
    pub kind: JobKind,
    pub title: String,
    pub sources: Vec<PathBuf>,
    pub state: Mutex<JobState>,
    pub cancel: AtomicBool,
    /// Mục dưới con trỏ lúc bắt đầu: xong việc mà con trỏ đã sang mục khác thì không kéo nó về
    pub origin: Option<PathBuf>,
}

/// Hai đường dẫn trùng nhau, hoặc cái này nằm trong cái kia
fn paths_overlap(a: &Path, b: &Path) -> bool {
    let (a, b) = (path_key(a), path_key(b));
    let inside = |x: &str, y: &str| x.strip_prefix(y).is_some_and(|r| r.starts_with(['\\', '/']));
    a == b || inside(&a, &b) || inside(&b, &a)
}

impl Job {
    /// Tác vụ này chưa xong và đang dùng `p`, nên không được chạy thêm `kind` trên `p`.
    /// Hai lần sao chép cùng một nguồn thì không cản trở nhau.
    pub fn blocks(&self, kind: JobKind, p: &Path) -> bool {
        !(self.kind == JobKind::Copy && kind == JobKind::Copy)
            && !self.state.lock().unwrap().finished
            && self.sources.iter().any(|s| paths_overlap(s, p))
    }

    pub fn progress(&self) -> f32 {
        let s = self.state.lock().unwrap();
        if s.total_bytes > 0 {
            s.done_bytes as f32 / s.total_bytes as f32
        } else if s.total_files > 0 {
            s.done_files as f32 / s.total_files as f32
        } else {
            0.0
        }
    }
}

/// `before` chạy ở luồng nền trước khi đụng tới file (vd: chờ trình xem trước nhả file)
pub fn spawn_job(
    kind: JobKind,
    sources: Vec<PathBuf>,
    dest: PathBuf,
    overwrite: Overwrite,
    ctx: egui::Context,
    origin: Option<PathBuf>,
    before: impl FnOnce() + Send + 'static,
) -> Arc<Job> {
    let title = match kind {
        JobKind::Copy => tf("Sao chép {} mục → {}", &[&sources.len(), &dest.display()]),
        JobKind::Move => tf("Di chuyển {} mục → {}", &[&sources.len(), &dest.display()]),
        JobKind::Rename => tf("Đổi tên → {}", &[&file_name(&dest)]),
        JobKind::Trash => tf("Xóa vào Thùng rác {} mục", &[&sources.len()]),
        JobKind::DeleteForever => tf("Xóa vĩnh viễn {} mục", &[&sources.len()]),
    };
    let job = Arc::new(Job { kind, title, sources: sources.clone(), state: Mutex::default(), cancel: AtomicBool::new(false), origin });
    let j = job.clone();
    std::thread::spawn(move || {
        before();
        run_job(&j, &sources, &dest, overwrite, &ctx);
        let gone = match kind {
            JobKind::Copy | JobKind::Rename => Vec::new(),
            _ => sources.into_iter().filter(|s| fs::symlink_metadata(s).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)).collect(),
        };
        {
            let mut st = j.state.lock().unwrap();
            st.gone = gone;
            st.finished = true;
        }
        ctx.request_repaint();
    });
    job
}

fn err(job: &Job, msg: String) {
    job.state.lock().unwrap().errors.push(msg);
}

/// File đang bị chương trình khác mở (trình xem trước, Explorer, phần mềm diệt virus…):
/// thử lại vài lần trong khoảng 2 giây trước khi báo lỗi. Chỉ thử lại khi lỗi là do bị khóa.
fn retry_locked<T>(p: &Path, mut f: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    let mut last = String::new();
    for i in 0..8 {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) => {
                let locked = is_locked_error(&e);
                last = e;
                if !locked {
                    break;
                }
            }
        }
        if fs::symlink_metadata(p).is_err() {
            break; // nguồn không còn nữa – không thử lại
        }
        std::thread::sleep(std::time::Duration::from_millis(if i < 3 { 120 } else { 300 }));
    }
    Err(last)
}

/// Lỗi "file đang được dùng" (ERROR_SHARING_VIOLATION 32, ERROR_LOCK_VIOLATION 33, truy cập bị từ chối 5)
fn is_locked_error(e: &str) -> bool {
    ["os error 32", "os error 33", "os error 5)", "0x80070020", "0x80070021", "0x80070005"].iter().any(|k| e.contains(k))
}

/// io::Error → chuỗi giữ mã lỗi hệ thống để nhận biết lỗi bị khóa
fn io_err(e: std::io::Error) -> String {
    e.to_string()
}

fn locked_msg(p: &Path) -> String {
    tf("{}: file đang được chương trình khác mở, hãy đóng chương trình đó rồi thử lại", &[&p.display()])
}

/// Đổi tên / sao chép `s` thành `t` thì có đụng một mục đã có không.
/// Đổi tên mà chỉ đổi chữ hoa/thường thì không tính.
pub fn name_clash(kind: JobKind, s: &Path, t: &Path) -> bool {
    (kind == JobKind::Copy || path_key(s) != path_key(t)) && fs::symlink_metadata(t).is_ok()
}

/// Đổi tên một mục. Chỉ ghi đè khi `ow` = Overwrite và cả hai đều là file
/// (fs::rename trên Windows ghi đè mà không hỏi).
fn rename_item(s: &Path, t: &Path, ow: Overwrite) -> Result<(), String> {
    let clash = name_clash(JobKind::Rename, s, t);
    if clash && (ow != Overwrite::Overwrite || s.is_dir() || t.is_dir()) {
        return Err(tf("Không đổi tên được: {}", &[&tf("đã có mục tên \"{}\"", &[&file_name(t)])]));
    }
    retry_locked(s, || fs::rename(s, t).map_err(io_err)).map_err(|e| match is_locked_error(&e) {
        true if clash => {
            tf("Không ghi đè được \"{}\": một trong hai file đang được chương trình khác mở, hoặc file cũ là chỉ đọc", &[&file_name(t)])
        }
        true => locked_msg(s),
        false => tf("Không đổi tên được: {}", &[&e]),
    })
}

fn run_job(job: &Job, sources: &[PathBuf], dest: &Path, ow: Overwrite, ctx: &egui::Context) {
    match job.kind {
        JobKind::Rename => {
            job.state.lock().unwrap().total_files = 1;
            for s in sources {
                match rename_item(s, dest, ow) {
                    Ok(()) => job.state.lock().unwrap().created.push(dest.to_path_buf()),
                    Err(e) => err(job, e),
                }
            }
        }
        JobKind::Trash => {
            job.state.lock().unwrap().total_files = sources.len() as u64;
            for s in sources {
                if job.cancel.load(Ordering::Relaxed) {
                    break;
                }
                job.state.lock().unwrap().current = s.display().to_string();
                if let Err(e) = retry_locked(s, || trash::delete(s).map_err(|e| e.to_string())) {
                    if is_locked_error(&e) {
                        err(job, locked_msg(s));
                    } else if fs::symlink_metadata(s).is_ok() {
                        job.state.lock().unwrap().not_recycled.push((s.clone(), e.to_string()));
                    } else {
                        err(job, format!("{}: {e}", s.display()));
                    }
                }
                job.state.lock().unwrap().done_files += 1;
                ctx.request_repaint();
            }
        }
        JobKind::DeleteForever => {
            job.state.lock().unwrap().total_files = sources.len() as u64;
            for s in sources {
                if job.cancel.load(Ordering::Relaxed) {
                    break;
                }
                job.state.lock().unwrap().current = s.display().to_string();
                let r = retry_locked(s, || {
                    if fs::symlink_metadata(s).map(|m| m.is_dir()).unwrap_or(false) { fs::remove_dir_all(s) } else { fs::remove_file(s) }
                        .map_err(io_err)
                });
                if let Err(e) = r {
                    err(job, format!("{}: {e}", s.display()));
                }
                job.state.lock().unwrap().done_files += 1;
                ctx.request_repaint();
            }
        }
        JobKind::Copy | JobKind::Move => {
            // Nếu chỉ có 1 nguồn và đích không phải thư mục có sẵn => đích là tên mới
            let dest_is_dir = dest.is_dir();
            let single_rename = sources.len() == 1 && !dest_is_dir;
            let targets: Vec<(PathBuf, PathBuf)> = sources
                .iter()
                .map(|s| {
                    let t = if single_rename { dest.to_path_buf() } else { dest.join(s.file_name().unwrap_or_default()) };
                    (s.clone(), t)
                })
                .collect();

            // Thử đổi tên trực tiếp khi di chuyển (cùng ổ đĩa) – rất nhanh
            let mut remaining = Vec::new();
            for (s, t) in targets {
                // chép vào chính thư mục chứa nó: chỉ được khi chọn "Tự đổi tên" (tạo bản sao)
                if path_key(&s) == path_key(&t) && !(ow == Overwrite::RenameNew && job.kind == JobKind::Copy) {
                    err(job, tf("Nguồn và đích trùng nhau: {}", &[&s.display()]));
                    continue;
                }
                if s.is_dir() && path_key(&t).starts_with(&(path_key(&s) + std::path::MAIN_SEPARATOR_STR)) {
                    err(job, tf("Không thể chép thư mục vào chính nó: {}", &[&s.display()]));
                    continue;
                }
                let Some(t) = resolve_target(job, &t, ow) else { continue };
                // đích là thư mục đã có: phải gộp nội dung, không đổi tên trực tiếp được
                if job.kind == JobKind::Move && !t.is_dir() {
                    match retry_locked(&s, || fs::rename(&s, &t).map_err(io_err)) {
                        Ok(()) => {
                            let mut st = job.state.lock().unwrap();
                            st.created.push(t);
                            st.done_files += 1;
                            continue;
                        }
                        // Cùng ổ mà bị khóa: dừng ở đây. Nếu chép rồi xóa thì bước xóa cũng thất bại,
                        // để lại file ở cả hai nơi (thư mục thì có thể bị xóa dở dang).
                        Err(e) if is_locked_error(&e) && path_key(&drive_root(&s)) == path_key(&drive_root(&t)) => {
                            err(job, locked_msg(&s));
                            continue;
                        }
                        Err(_) => {}
                    }
                }
                job.state.lock().unwrap().created.push(t.clone());
                remaining.push((s, t));
            }
            // Tính tổng dung lượng
            {
                let mut tot = 0;
                let mut files = 0;
                for (s, _) in &remaining {
                    let (b, f) = tree_size(s);
                    tot += b;
                    files += f;
                }
                let mut st = job.state.lock().unwrap();
                st.total_bytes = tot;
                st.total_files += files;
            }
            for (s, t) in remaining {
                if job.cancel.load(Ordering::Relaxed) {
                    break;
                }
                let ok = copy_tree(job, &s, &t, ow, ctx);
                if ok && job.kind == JobKind::Move && !job.cancel.load(Ordering::Relaxed) {
                    let r = retry_locked(&s, || if s.is_dir() { fs::remove_dir_all(&s) } else { fs::remove_file(&s) }.map_err(io_err));
                    if let Err(e) = r {
                        err(job, tf("Không xóa được nguồn {}: {}", &[&s.display(), &e]));
                    }
                }
            }
        }
    }
}

fn tree_size(p: &Path) -> (u64, u64) {
    match fs::symlink_metadata(p) {
        Ok(md) if md.is_dir() => {
            let mut b = 0;
            let mut f = 0;
            if let Ok(rd) = fs::read_dir(p) {
                for e in rd.flatten() {
                    let (bb, ff) = tree_size(&e.path());
                    b += bb;
                    f += ff;
                }
            }
            (b, f)
        }
        Ok(md) => (md.len(), 1),
        Err(_) => (0, 0),
    }
}

/// Tên còn trống dạng "tên (1).đuôi" cạnh `t`. Thư mục thì không tách đuôi.
pub fn free_name(t: &Path, is_dir: bool) -> Option<PathBuf> {
    let parent = t.parent().unwrap_or(Path::new(""));
    let (stem, ext) = if is_dir {
        (file_name(t), String::new())
    } else {
        (
            t.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            t.extension().map(|s| format!(".{}", s.to_string_lossy())).unwrap_or_default(),
        )
    };
    (1..10000).map(|i| parent.join(format!("{stem} ({i}){ext}"))).find(|p| !p.exists())
}

/// Xử lý khi file đích đã tồn tại
fn resolve_target(job: &Job, t: &Path, ow: Overwrite) -> Option<PathBuf> {
    if !t.exists() {
        return Some(t.to_path_buf());
    }
    match ow {
        Overwrite::Overwrite => Some(t.to_path_buf()),
        Overwrite::Skip => {
            if t.is_dir() {
                // thư mục: gộp nội dung
                Some(t.to_path_buf())
            } else {
                err(job, tf("Bỏ qua (đã tồn tại): {}", &[&t.display()]));
                None
            }
        }
        Overwrite::RenameNew => free_name(t, false),
    }
}

fn copy_tree(job: &Job, s: &Path, t: &Path, ow: Overwrite, ctx: &egui::Context) -> bool {
    let md = match fs::metadata(s) {
        Ok(m) => m,
        Err(e) => {
            err(job, format!("{}: {e}", s.display()));
            return false;
        }
    };
    if md.is_dir() {
        if let Err(e) = fs::create_dir_all(t) {
            err(job, tf("Tạo thư mục {}: {}", &[&t.display(), &e]));
            return false;
        }
        let mut ok = true;
        match fs::read_dir(s) {
            Ok(rd) => {
                for e in rd.flatten() {
                    if job.cancel.load(Ordering::Relaxed) {
                        return false;
                    }
                    let tt = t.join(e.file_name());
                    let Some(tt) = resolve_target(job, &tt, ow) else {
                        ok = false;
                        continue;
                    };
                    ok &= copy_tree(job, &e.path(), &tt, ow, ctx);
                }
            }
            Err(e) => {
                err(job, format!("{}: {e}", s.display()));
                ok = false;
            }
        }
        ok
    } else {
        job.state.lock().unwrap().current = s.display().to_string();
        match copy_file(job, s, t, ctx) {
            Ok(()) => {
                let _ = fs::set_permissions(t, md.permissions());
                if let Ok(m) = md.modified() {
                    let _ = fs::File::options().write(true).open(t).and_then(|f| f.set_modified(m));
                }
                job.state.lock().unwrap().done_files += 1;
                true
            }
            Err(e) => {
                err(job, format!("{}: {e}", s.display()));
                let _ = fs::remove_file(t);
                false
            }
        }
    }
}

fn copy_file(job: &Job, s: &Path, t: &Path, ctx: &egui::Context) -> io::Result<()> {
    let mut r = fs::File::open(s)?;
    let mut w = fs::File::create(t)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut last = std::time::Instant::now();
    loop {
        if job.cancel.load(Ordering::Relaxed) {
            return Err(io::Error::other(crate::i18n::t("Đã hủy")));
        }
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        w.write_all(&buf[..n])?;
        job.state.lock().unwrap().done_bytes += n as u64;
        if last.elapsed().as_millis() > 100 {
            ctx.request_repaint();
            last = std::time::Instant::now();
        }
    }
    w.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unc_paths() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(unc_server(&p(r"\\192.168.33.2")), Some("192.168.33.2".into()));
        assert_eq!(unc_server(&p(r"\\192.168.33.2\")), Some("192.168.33.2".into()));
        assert_eq!(unc_server(&p(r"\\192.168.33.2\Docs")), None);
        assert_eq!(parent_dir(&p(r"\\192.168.33.2\0303-Intl_Trading_Docs")), Some(p(r"\\192.168.33.2")));
        assert_eq!(parent_dir(&p(r"\\192.168.33.2\0303-Intl_Trading_Docs\")), Some(p(r"\\192.168.33.2")));
        assert_eq!(parent_dir(&p(r"\\nas\Docs\GKF")), Some(p(r"\\nas\Docs\")));
        assert_eq!(parent_dir(&p(r"\\nas\Docs\GKF\2026")), Some(p(r"\\nas\Docs\GKF")));
        assert_eq!(parent_dir(&p(r"\\nas")), None);
    }
}

#[cfg(test)]
mod job_tests {
    use super::*;

    #[test]
    fn duplicate_jobs_blocked() {
        let d = Path::new("root").join("Dir");
        let job = |kind| Job {
            kind,
            title: String::new(),
            sources: vec![d.join("a.pdf"), d.join("sub")],
            state: Mutex::default(),
            cancel: AtomicBool::new(false),
            origin: None,
        };
        let mv = job(JobKind::Move);
        assert!(mv.blocks(JobKind::Move, &d.join("a.pdf")));
        assert!(mv.blocks(JobKind::Copy, &d.join("a.pdf")));
        assert!(mv.blocks(JobKind::Trash, &d)); // thư mục chứa file đang xử lý
        assert!(mv.blocks(JobKind::Trash, &d.join("sub").join("x.txt")));
        assert!(!mv.blocks(JobKind::Move, &d.join("a.pdf.bak")));
        assert!(!mv.blocks(JobKind::Move, &d.join("sub2")));
        let cp = job(JobKind::Copy);
        assert!(!cp.blocks(JobKind::Copy, &d.join("a.pdf")));
        assert!(cp.blocks(JobKind::DeleteForever, &d.join("a.pdf")));
        mv.state.lock().unwrap().finished = true;
        assert!(!mv.blocks(JobKind::Move, &d.join("a.pdf")));
    }
}

#[cfg(test)]
mod rename_tests {
    use super::*;

    #[test]
    fn rename_keeps_existing() {
        let d = std::env::temp_dir().join(format!("rc_rename_{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (a, b, c) = (d.join("a.txt"), d.join("b.txt"), d.join("c.txt"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert!(rename_item(&a, &b, Overwrite::Skip).is_err());
        assert_eq!(fs::read_to_string(&b).unwrap(), "b");
        assert!(rename_item(&a, &c, Overwrite::Skip).is_ok());
        assert!(!a.exists() && c.exists());
        // chỉ đổi chữ hoa/thường
        assert!(rename_item(&c, &d.join("C.txt"), Overwrite::Skip).is_ok());
        let names: Vec<_> = fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(names.iter().any(|n| n == "C.txt"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn rename_overwrite_and_free_name() {
        let d = std::env::temp_dir().join(format!("rc_rename_ow_{}", std::process::id()));
        fs::create_dir_all(d.join("v1.2")).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        fs::write(&a, "a").unwrap();
        fs::write(&b, "b").unwrap();
        assert!(
            name_clash(JobKind::Rename, &a, &b)
                && !name_clash(JobKind::Rename, &a, &d.join("A.txt"))
                && !name_clash(JobKind::Rename, &a, &d.join("x.txt"))
        );
        assert_eq!(free_name(&b, false).unwrap(), d.join("b (1).txt"));
        assert_eq!(free_name(&d.join("v1.2"), true).unwrap(), d.join("v1.2 (1)"));
        // không bao giờ ghi đè lên thư mục, hay lấy thư mục ghi đè file
        assert!(rename_item(&a, &d.join("v1.2"), Overwrite::Overwrite).is_err());
        assert!(rename_item(&d.join("v1.2"), &b, Overwrite::Overwrite).is_err());
        assert!(rename_item(&a, &b, Overwrite::Overwrite).is_ok());
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).unwrap(), "a");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Shift+F5: chép một file sang thư mục khác với tên mới, file gốc giữ nguyên
    #[test]
    fn copy_with_new_name() {
        let d = std::env::temp_dir().join(format!("rc_copyas_{}", std::process::id()));
        let to = d.join("to");
        fs::create_dir_all(&to).unwrap();
        let (a, t) = (d.join("a.pdf"), to.join("59. a.pdf"));
        fs::write(&a, "a").unwrap();
        assert!(!name_clash(JobKind::Copy, &a, &t));
        let job = Job {
            kind: JobKind::Copy,
            title: String::new(),
            sources: vec![a.clone()],
            state: Mutex::default(),
            cancel: AtomicBool::new(false),
            origin: None,
        };
        run_job(&job, std::slice::from_ref(&a), &t, Overwrite::Skip, &egui::Context::default());
        assert!(job.state.lock().unwrap().errors.is_empty());
        assert_eq!(fs::read_to_string(&t).unwrap(), "a");
        assert!(a.exists() && !to.join("a.pdf").exists());
        // đã có tên đó, hoặc giữ nguyên tên trong cùng thư mục: phải hỏi
        assert!(name_clash(JobKind::Copy, &a, &t) && name_clash(JobKind::Copy, &a, &a));
        fs::remove_dir_all(&d).unwrap();
    }

    /// File bị khóa khi di chuyển trong cùng ổ: báo lỗi, không để lại bản sao ở đích
    #[cfg(windows)]
    #[test]
    fn locked_move_leaves_no_copy() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("rc_lock_{}", std::process::id()));
        let to = d.join("to");
        fs::create_dir_all(&to).unwrap();
        let a = d.join("a.txt");
        fs::write(&a, "a").unwrap();
        let hold = fs::OpenOptions::new().read(true).share_mode(1).open(&a).unwrap(); // chỉ cho đọc chung
        let job = Job {
            kind: JobKind::Move,
            title: String::new(),
            sources: vec![a.clone()],
            state: Mutex::default(),
            cancel: AtomicBool::new(false),
            origin: None,
        };
        run_job(&job, std::slice::from_ref(&a), &to, Overwrite::Skip, &egui::Context::default());
        drop(hold);
        assert_eq!(job.state.lock().unwrap().errors.len(), 1);
        assert!(a.exists() && !to.join("a.txt").exists());
        fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
mod lock_tests {
    #[test]
    fn locked_detection() {
        let e = std::io::Error::from_raw_os_error(32).to_string();
        assert!(super::is_locked_error(&e), "{e}");
        // khác ổ đĩa (ERROR_NOT_SAME_DEVICE 17 / EXDEV 18) – không thử lại
        assert!(!super::is_locked_error(&std::io::Error::from_raw_os_error(17).to_string()));
        assert!(!super::is_locked_error(&std::io::Error::from_raw_os_error(18).to_string()));
        assert!(super::is_locked_error("windows error: x (0x80070020)"));
    }
}
