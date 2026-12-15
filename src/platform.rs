//! Tích hợp hệ điều hành: clipboard file (tương thích Explorer), hộp thoại Properties,
//! chạy chương trình.

use std::path::{Path, PathBuf};

/// Chạy chương trình với chuỗi tham số (đã thay %f, %s, %d)
pub fn launch(program: &str, args: &str, cwd: &Path) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        // ShellExecute chạy được cả .exe, .lnk, .bat và tên ngắn như "notepad.exe"
        crate::winshell::shell_execute(program, args, cwd).map_err(std::io::Error::other)
    }
    #[cfg(not(windows))]
    {
        launch_cmd(program, args, cwd)
    }
}

#[allow(dead_code)]
fn launch_cmd(program: &str, args: &str, cwd: &Path) -> std::io::Result<()> {
    let mut cmd = std::process::Command::new(program);
    cmd.current_dir(cwd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if !args.trim().is_empty() {
            cmd.raw_arg(args);
        }
    }
    #[cfg(not(windows))]
    {
        for a in split_args(args) {
            cmd.arg(a);
        }
    }
    cmd.spawn().map(|_| ())
}

#[cfg(not(windows))]
fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut q = false;
    for c in s.chars() {
        match c {
            '"' => q = !q,
            ' ' if !q => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Tìm đường dẫn đầy đủ của chương trình (vd: "notepad.exe" -> C:\Windows\System32\notepad.exe)
pub fn resolve_program(prog: &str) -> PathBuf {
    let p = PathBuf::from(prog.trim().trim_matches('"'));
    if p.is_absolute() || p.exists() {
        return p;
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    if let Ok(w) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(&w).join("System32"));
        dirs.push(PathBuf::from(w));
    }
    for d in dirs {
        let c = d.join(&p);
        if c.exists() {
            return c;
        }
        if p.extension().is_none() {
            let c = d.join(format!("{}.exe", p.display()));
            if c.exists() {
                return c;
            }
        }
    }
    p
}

/// Nút ứng dụng có mở các file đang chọn không (tham số có %s hoặc %f)
pub fn opens_files(args: &str) -> bool {
    args.contains("%s") || args.contains("%f")
}

/// Bỏ các tham số file (%s, %f) – để chỉ chạy ứng dụng
pub fn strip_file_args(args: &str) -> String {
    args.replace("\"%f\"", "").replace("%s", "").replace("%f", "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Bật/tắt chế độ mở file đang chọn, giữ nguyên các tham số khác
pub fn set_open_files(args: &str, on: bool) -> String {
    let base = strip_file_args(args);
    if on { format!("{base} %s").trim().to_string() } else { base }
}

/// Thay %f (file dưới con trỏ), %s (các file đánh dấu), %d (thư mục hiện tại)
pub fn expand_args(args: &str, cur: Option<&Path>, sel: &[PathBuf], dir: &Path) -> String {
    let f = cur.map(|p| p.display().to_string()).unwrap_or_default();
    let s = sel.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join(" ");
    args.replace("%f", &f)
        .replace("%s", &s)
        .replace("%d", &dir.display().to_string())
}

pub fn show_in_explorer(p: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", p.display()))
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = open::that(p.parent().unwrap_or(p));
    }
}

#[cfg(windows)]
fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(Some(0)).collect()
}

/// Hộp thoại Properties của Windows
pub fn properties(p: &Path) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::Shell::*;
        let file = wide(p.as_os_str());
        let verb = wide(std::ffi::OsStr::new("properties"));
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_INVOKEIDLIST;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.nShow = 1;
        ShellExecuteExW(&mut info);
    }
    #[cfg(not(windows))]
    {
        let _ = p;
    }
}

/// Đưa danh sách file vào clipboard (CF_HDROP) để dán được trong Explorer
#[cfg(windows)]
pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> bool {
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::UI::Shell::DROPFILES;
    const CF_HDROP: u32 = 15;
    let mut list: Vec<u16> = Vec::new();
    for p in paths {
        let w = wide(p.as_os_str());
        list.extend_from_slice(&w);
    }
    list.push(0);
    let header = std::mem::size_of::<DROPFILES>();
    let bytes = header + list.len() * 2;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if h.is_null() {
            CloseClipboard();
            return false;
        }
        let ptr = GlobalLock(h) as *mut u8;
        let df = DROPFILES {
            pFiles: header as u32,
            fWide: 1,
            ..Default::default()
        };
        std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, ptr, header);
        std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, ptr.add(header), list.len() * 2);
        GlobalUnlock(h);
        SetClipboardData(CF_HDROP, h);

        // "Preferred DropEffect": 2 = di chuyển (cut), 5 = sao chép
        let name = wide(std::ffi::OsStr::new("Preferred DropEffect"));
        let fmt = RegisterClipboardFormatW(name.as_ptr());
        if fmt != 0 {
            let h2 = GlobalAlloc(GMEM_MOVEABLE, 4);
            if !h2.is_null() {
                let p2 = GlobalLock(h2) as *mut u32;
                *p2 = if cut { 2 } else { 5 };
                GlobalUnlock(h2);
                SetClipboardData(fmt, h2);
            }
        }
        CloseClipboard();
    }
    true
}

/// Đọc danh sách file từ clipboard. Trả về (danh sách, là_cắt)
#[cfg(windows)]
pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::DataExchange::*;
    use windows_sys::Win32::System::Memory::*;
    use windows_sys::Win32::UI::Shell::DragQueryFileW;
    const CF_HDROP: u32 = 15;
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP) == 0 {
            return None;
        }
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_HDROP);
        let mut out = Vec::new();
        if !h.is_null() {
            let n = DragQueryFileW(h, 0xFFFF_FFFF, std::ptr::null_mut(), 0);
            for i in 0..n {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(h, i, buf.as_mut_ptr(), (len + 1) as u32);
                buf.truncate(len);
                out.push(PathBuf::from(std::ffi::OsString::from_wide(&buf)));
            }
        }
        let mut cut = false;
        let name = wide(std::ffi::OsStr::new("Preferred DropEffect"));
        let fmt = RegisterClipboardFormatW(name.as_ptr());
        if fmt != 0 && IsClipboardFormatAvailable(fmt) != 0 {
            let h2 = GetClipboardData(fmt);
            if !h2.is_null() {
                let p = GlobalLock(h2) as *const u32;
                if !p.is_null() {
                    cut = *p & 2 != 0;
                    GlobalUnlock(h2);
                }
            }
        }
        CloseClipboard();
        Some((out, cut))
    }
}

// Trên hệ điều hành khác dùng clipboard nội bộ
#[cfg(not(windows))]
static INTERNAL: std::sync::Mutex<Option<(Vec<PathBuf>, bool)>> = std::sync::Mutex::new(None);

#[cfg(not(windows))]
pub fn clipboard_set_files(paths: &[PathBuf], cut: bool) -> bool {
    *INTERNAL.lock().unwrap() = Some((paths.to_vec(), cut));
    true
}

#[cfg(not(windows))]
pub fn clipboard_get_files() -> Option<(Vec<PathBuf>, bool)> {
    INTERNAL.lock().unwrap().clone()
}

/// Đường dẫn font hệ thống hỗ trợ tiếng Việt
pub fn system_ui_fonts() -> (Option<Vec<u8>>, Option<Vec<u8>>) {
    let read = |cands: &[&str]| cands.iter().find_map(|p| std::fs::read(p).ok());
    if cfg!(windows) {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let ui = read(&[&format!("{windir}\\Fonts\\segoeui.ttf"), &format!("{windir}\\Fonts\\tahoma.ttf")]);
        let mono = read(&[&format!("{windir}\\Fonts\\consola.ttf"), &format!("{windir}\\Fonts\\cour.ttf")]);
        (ui, mono)
    } else {
        let ui = read(&[
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        ]);
        let mono = read(&["/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf"]);
        (ui, mono)
    }
}
