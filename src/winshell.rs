//! Tích hợp Windows Shell:
//! - Preview Handler (cùng cơ chế với khung xem trước của File Explorer: PDF, Word, Excel, PowerPoint, Outlook…)
//! - Icon file theo ứng dụng mặc định (SHGetFileInfo)
//! - Ảnh thu nhỏ (thumbnail) cho video, PDF… (IShellItemImageFactory)
//!
//! Trên hệ điều hành khác, các hàm trả về None / không làm gì.

use std::path::{Path, PathBuf};

/// Ảnh RGBA (chưa nhân alpha)
pub struct Rgba {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Các đuôi file có icon riêng cho từng file (không dùng chung theo đuôi)
pub fn icon_is_per_file(ext: &str) -> bool {
    matches!(ext, "exe" | "ico" | "lnk" | "url" | "cur" | "ani" | "scr" | "msc" | "appref-ms" | "cpl")
}

// ===========================================================================
#[cfg(windows)]
mod imp {
    use super::Rgba;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::time::Instant;
    use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{GUID, HSTRING, Interface, PCWSTR, PWSTR, w};

    const PREVIEW_HANDLER_IID: PCWSTR = w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}");

    pub fn com_init() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
    }

    /// Tìm CLSID của Preview Handler đăng ký cho một đuôi file (".pdf")
    pub fn preview_handler_for(ext: &str) -> Option<GUID> {
        let ext = HSTRING::from(format!(".{ext}"));
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_INIT_DEFAULTTOSTAR | ASSOCF_NOTRUNCATE,
                ASSOCSTR_SHELLEXTENSION,
                &ext,
                PREVIEW_HANDLER_IID,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
        };
        if hr.is_err() {
            return None;
        }
        unsafe { CLSIDFromString(PCWSTR(buf.as_ptr())).ok() }
    }

    struct Active {
        handler: IPreviewHandler,
        path: PathBuf,
        rect: RECT,
        opened: Instant,
    }

    /// Nhúng Preview Handler của Windows vào cửa sổ chính
    pub struct PreviewHost {
        cache: HashMap<String, Option<GUID>>,
        active: Option<Active>,
        failed: Option<PathBuf>,
        pending: Option<(PathBuf, Instant)>,
        hidden: bool,
    }

    impl PreviewHost {
        pub fn new() -> Self {
            Self { cache: HashMap::new(), active: None, failed: None, pending: None, hidden: false }
        }

        pub fn has_handler(&mut self, ext: &str) -> bool {
            if ext.is_empty() {
                return false;
            }
            self.cache.entry(ext.to_string()).or_insert_with(|| preview_handler_for(ext)).is_some()
        }

        pub fn failed_for(&self, p: &Path) -> bool {
            self.failed.as_deref() == Some(p)
        }

        pub fn is_showing(&self, p: &Path) -> bool {
            self.active.as_ref().is_some_and(|a| a.path == p)
        }

        pub fn close(&mut self) {
            if let Some(a) = self.active.take() {
                unsafe {
                    let _ = a.handler.Unload();
                }
            }
        }

        /// Gọi mỗi khung hình.
        /// `want`: file cần xem bằng Preview Handler (None = không cần).
        /// `rect`: vùng hiển thị tính bằng pixel vật lý trong cửa sổ; None = đang bị che, tạm ẩn.
        /// Trả về true nếu cần vẽ lại sớm (đang chờ mở).
        pub fn update(&mut self, hwnd: Option<HWND>, want: Option<&Path>, rect: Option<RECT>) -> bool {
            let Some(hwnd) = hwnd else { return false };
            let Some(want) = want else {
                self.close();
                self.pending = None;
                return false;
            };
            if !self.is_showing(want) {
                if self.active.is_some() {
                    self.close();
                }
                if self.failed_for(want) {
                    return false;
                }
                // chờ con trỏ dừng lại một chút rồi mới mở (tránh chậm khi cuộn nhanh)
                match &self.pending {
                    Some((p, t)) if p == want => {
                        if t.elapsed().as_millis() < 250 {
                            return true;
                        }
                    }
                    _ => {
                        self.pending = Some((want.to_path_buf(), Instant::now()));
                        return true;
                    }
                }
                self.pending = None;
                let Some(r) = rect else { return true };
                match self.open(hwnd, want, r) {
                    Ok(a) => {
                        self.active = Some(a);
                        self.hidden = false;
                        unsafe {
                            let _ = SetFocus(Some(hwnd));
                        }
                    }
                    Err(_) => {
                        self.failed = Some(want.to_path_buf());
                    }
                }
                return false;
            }
            // đang hiển thị: cập nhật vị trí / ẩn
            let mut again = false;
            if let Some(a) = &mut self.active {
                // một số trình xem (Office…) giành focus bàn phím sau khi mở: lấy lại trong 1,5 giây đầu
                if a.opened.elapsed().as_millis() < 1500 {
                    unsafe {
                        if GetForegroundWindow() == hwnd {
                            let _ = SetFocus(Some(hwnd));
                        }
                    }
                    again = true;
                }
                let target = rect.unwrap_or(RECT { left: -32000, top: -32000, right: -31990, bottom: -31990 });
                let hide = rect.is_none();
                if target != a.rect || hide != self.hidden {
                    unsafe {
                        let _ = a.handler.SetRect(&target);
                    }
                    a.rect = target;
                    self.hidden = hide;
                }
            }
            again
        }

        fn open(&mut self, hwnd: HWND, path: &Path, rect: RECT) -> windows::core::Result<Active> {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let clsid = self
                .cache
                .get(&ext)
                .copied()
                .flatten()
                .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let handler: IPreviewHandler = unsafe {
                CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER)
                    .or_else(|_| CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER))?
            };
            let wpath = HSTRING::from(path.as_os_str());
            let mut ok = false;
            if let Ok(init) = handler.cast::<IInitializeWithStream>() {
                let stream = unsafe {
                    SHCreateStreamOnFileEx(&wpath, (STGM_READ.0 | STGM_SHARE_DENY_NONE.0) as u32, 0, false, None)
                };
                if let Ok(s) = stream {
                    ok = unsafe { init.Initialize(&s, STGM_READ.0 as u32) }.is_ok();
                }
            }
            if !ok && let Ok(init) = handler.cast::<IInitializeWithItem>() {
                let item: windows::core::Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&wpath, None) };
                if let Ok(item) = item {
                    ok = unsafe { init.Initialize(&item, STGM_READ.0 as u32) }.is_ok();
                }
            }
            if !ok && let Ok(init) = handler.cast::<IInitializeWithFile>() {
                ok = unsafe { init.Initialize(&wpath, STGM_READ.0 as u32) }.is_ok();
            }
            if !ok {
                return Err(windows::Win32::Foundation::E_NOINTERFACE.into());
            }
            unsafe {
                handler.SetWindow(hwnd, &rect)?;
                handler.DoPreview()?;
            }
            Ok(Active { handler, path: path.to_path_buf(), rect, opened: Instant::now() })
        }
    }

    impl Drop for PreviewHost {
        fn drop(&mut self) {
            self.close();
        }
    }

    // -----------------------------------------------------------------------

    unsafe fn bitmap_to_rgba(hbm: HBITMAP, premultiplied: bool) -> Option<Rgba> {
        unsafe {
            let mut bm = BITMAP::default();
            if GetObjectW(hbm.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _)) == 0 {
                return None;
            }
            let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
            if w <= 0 || h <= 0 {
                return None;
            }
            let mut bi = BITMAPINFO::default();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut px = vec![0u8; (w * h * 4) as usize];
            let dc = GetDC(None);
            let n = GetDIBits(dc, hbm, 0, h as u32, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
            ReleaseDC(None, dc);
            if n == 0 {
                return None;
            }
            let has_alpha = px.chunks_exact(4).any(|c| c[3] != 0);
            for c in px.chunks_exact_mut(4) {
                c.swap(0, 2); // BGRA -> RGBA
                if !has_alpha {
                    c[3] = 255;
                } else if premultiplied && c[3] > 0 && c[3] < 255 {
                    let a = c[3] as u32;
                    for k in 0..3 {
                        c[k] = ((c[k] as u32 * 255 + a / 2) / a).min(255) as u8;
                    }
                }
            }
            Some(Rgba { w: w as u32, h: h as u32, px })
        }
    }

    unsafe fn icon_to_rgba(hicon: HICON) -> Option<Rgba> {
        unsafe {
            let mut info = ICONINFO::default();
            GetIconInfo(hicon, &mut info).ok()?;
            let mut out = if !info.hbmColor.is_invalid() { bitmap_to_rgba(info.hbmColor, false) } else { None };
            // icon cũ không có kênh alpha: dùng mask
            if let Some(img) = &mut out
                && img.px.chunks_exact(4).all(|c| c[3] == 255)
                && let Some(mask) = bitmap_to_rgba(info.hbmMask, false)
                && mask.w == img.w
            {
                for (c, m) in img.px.chunks_exact_mut(4).zip(mask.px.chunks_exact(4)) {
                    c[3] = if m[0] > 128 { 0 } else { 255 };
                }
            }
            if !info.hbmColor.is_invalid() {
                let _ = DeleteObject(info.hbmColor.into());
            }
            if !info.hbmMask.is_invalid() {
                let _ = DeleteObject(info.hbmMask.into());
            }
            out
        }
    }

    /// Icon của file. `generic` = chỉ dựa vào đuôi file (không đọc file thật, nhanh, an toàn với ổ mạng)
    pub fn file_icon(path: &Path, is_dir: bool, generic: bool, large: bool) -> Option<Rgba> {
        let wpath = HSTRING::from(path.as_os_str());
        let mut sfi = SHFILEINFOW::default();
        let mut flags = SHGFI_ICON | if large { SHGFI_LARGEICON } else { SHGFI_SMALLICON };
        let attrs: FILE_FLAGS_AND_ATTRIBUTES = if is_dir { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL };
        if generic {
            flags |= SHGFI_USEFILEATTRIBUTES;
        }
        unsafe {
            let r = SHGetFileInfoW(&wpath, attrs, Some(&mut sfi), std::mem::size_of::<SHFILEINFOW>() as u32, flags);
            if r == 0 || sfi.hIcon.is_invalid() {
                return None;
            }
            let img = icon_to_rgba(sfi.hIcon);
            let _ = DestroyIcon(sfi.hIcon);
            img
        }
    }

    /// Ảnh thu nhỏ do Windows tạo (video, PDF, ảnh RAW…). Chỉ lấy thumbnail thật, không lấy icon.
    pub fn thumbnail(path: &Path, size: i32) -> Option<Rgba> {
        unsafe {
            let wpath = HSTRING::from(path.as_os_str());
            let f: IShellItemImageFactory = SHCreateItemFromParsingName(&wpath, None).ok()?;
            let hbm = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_RESIZETOFIT | SIIGBF_THUMBNAILONLY).ok()?;
            let img = bitmap_to_rgba(hbm, true);
            let _ = DeleteObject(hbm.into());
            img
        }
    }

    /// Vị trí con trỏ chuột trong vùng client của cửa sổ (pixel vật lý)
    pub fn cursor_in_client(hwnd: HWND) -> Option<(f32, f32)> {
        unsafe {
            let mut p = POINT::default();
            GetCursorPos(&mut p).ok()?;
            if !ScreenToClient(hwnd, &mut p).as_bool() {
                return None;
            }
            Some((p.x as f32, p.y as f32))
        }
    }

    /// Mở file / chạy chương trình qua Shell (hỗ trợ cả .lnk, .bat, đường dẫn không đầy đủ như "notepad.exe")
    pub fn shell_execute(program: &str, args: &str, cwd: &Path) -> Result<(), String> {
        unsafe {
            let prog = HSTRING::from(program);
            let a = HSTRING::from(args);
            let d = HSTRING::from(cwd.as_os_str());
            let r = ShellExecuteW(None, w!("open"), &prog, &a, &d, SW_SHOWNORMAL);
            if r.0 as isize > 32 { Ok(()) } else { Err(format!("ShellExecute lỗi {}", r.0 as isize)) }
        }
    }

    pub fn hwnd_from_raw(h: isize) -> HWND {
        HWND(h as *mut _)
    }

    pub use windows::Win32::Foundation::{HWND as Hwnd, RECT as Rect};
}

#[cfg(windows)]
pub use imp::*;

// ===========================================================================
// Hệ điều hành khác: không có các tính năng này

#[cfg(not(windows))]
mod imp {
    use super::Rgba;
    use std::path::Path;

    #[derive(Clone, Copy)]
    pub struct Hwnd;
    #[derive(Clone, Copy, PartialEq)]
    pub struct Rect {
        pub left: i32,
        pub top: i32,
        pub right: i32,
        pub bottom: i32,
    }

    pub fn com_init() {}

    pub struct PreviewHost;
    impl PreviewHost {
        pub fn new() -> Self {
            Self
        }
        pub fn has_handler(&mut self, _ext: &str) -> bool {
            false
        }
        pub fn failed_for(&self, _p: &Path) -> bool {
            true
        }
        pub fn close(&mut self) {}
        pub fn update(&mut self, _h: Option<Hwnd>, _w: Option<&Path>, _r: Option<Rect>) -> bool {
            false
        }
    }

    pub fn file_icon(_p: &Path, _d: bool, _g: bool, _l: bool) -> Option<Rgba> {
        None
    }
    pub fn thumbnail(_p: &Path, _s: i32) -> Option<Rgba> {
        None
    }
    pub fn cursor_in_client(_h: Hwnd) -> Option<(f32, f32)> {
        None
    }
}

#[cfg(not(windows))]
pub use imp::*;

// ===========================================================================
// Bộ nạp icon chạy nền (dùng chung cho mọi hệ điều hành)

use eframe::egui;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

pub struct IconCache {
    tx: Sender<(String, PathBuf, bool, bool)>,
    rx: Receiver<(String, Option<Rgba>)>,
    map: HashMap<String, Option<egui::TextureHandle>>,
    pub enabled: bool,
    large: bool,
}

impl IconCache {
    pub fn new(ctx: &egui::Context) -> Self {
        let (tx, wrx) = channel::<(String, PathBuf, bool, bool)>();
        let (wtx, rx) = channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            com_init();
            while let Ok((key, path, is_dir, generic)) = wrx.recv() {
                let large = key.ends_with("|L");
                let img = file_icon(&path, is_dir, generic, large);
                if wtx.send((key, img)).is_err() {
                    break;
                }
                ctx2.request_repaint();
            }
        });
        Self { tx, rx, map: HashMap::new(), enabled: cfg!(windows), large: false }
    }

    pub fn set_scale(&mut self, pixels_per_point: f32) {
        let large = pixels_per_point >= 1.5;
        if large != self.large {
            self.large = large;
            self.map.clear();
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok((key, img)) = self.rx.try_recv() {
            let tex = img.map(|i| {
                let ci = egui::ColorImage::from_rgba_unmultiplied([i.w as usize, i.h as usize], &i.px);
                ctx.load_texture(format!("icon:{key}"), ci, egui::TextureOptions::LINEAR)
            });
            self.map.insert(key, tex);
        }
    }

    /// Lấy icon (nếu đã có); nếu chưa thì xếp hàng nạp ở luồng nền
    pub fn get(&mut self, path: &Path, is_dir: bool, ext: &str) -> Option<egui::TextureId> {
        if !self.enabled {
            return None;
        }
        let per_file = !is_dir && icon_is_per_file(ext) && !crate::fsutil::is_network(path);
        let (key, src, generic) = if is_dir {
            ("<dir>".to_string(), PathBuf::from("folder"), true)
        } else if per_file {
            (crate::fsutil::path_key(path), path.to_path_buf(), false)
        } else {
            (format!(".{ext}"), PathBuf::from(format!("file.{ext}")), true)
        };
        let key = if self.large { format!("{key}|L") } else { key };
        match self.map.get(&key) {
            Some(t) => t.as_ref().map(|t| t.id()),
            None => {
                self.map.insert(key.clone(), None);
                // đánh dấu "đang nạp": thay None bằng giá trị thật khi có kết quả
                let _ = self.tx.send((key, src, is_dir, generic));
                None
            }
        }
    }

    /// Icon riêng cho ổ đĩa / thư mục thật (cây thư mục)
    pub fn get_path(&mut self, path: &Path) -> Option<egui::TextureId> {
        if !self.enabled {
            return None;
        }
        let key = format!("{}|path{}", crate::fsutil::path_key(path), if self.large { "|L" } else { "" });
        match self.map.get(&key) {
            Some(t) => t.as_ref().map(|t| t.id()),
            None => {
                self.map.insert(key.clone(), None);
                let _ = self.tx.send((key, path.to_path_buf(), true, false));
                None
            }
        }
    }
}
