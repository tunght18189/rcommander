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

/// Mục do RCommander thêm vào menu chuột phải của Windows
#[cfg_attr(not(windows), allow(dead_code))]
pub enum MenuEntry {
    Item { id: u32, text: String },
    Sub { text: String, items: Vec<MenuEntry> },
    Separator,
}

/// Kết quả của menu chuột phải
#[cfg_attr(not(windows), allow(dead_code))]
pub enum MenuOutcome {
    /// Người dùng chọn một mục của RCommander
    Ours(u32),
    /// Lệnh "Đổi tên" của Windows: RCommander tự xử lý
    Rename,
    /// Lệnh "Mở" trên thư mục: mở trong khung thay vì Explorer
    OpenFolder,
    /// Windows đã thực hiện lệnh (vd: xóa, nén, gửi…) – nên làm mới danh sách
    Invoked,
    Cancelled,
    /// Không tạo được menu của Windows
    Failed,
}

/// Các đuôi file có icon riêng cho từng file (không dùng chung theo đuôi)
pub fn icon_is_per_file(ext: &str) -> bool {
    matches!(ext, "exe" | "dll" | "ico" | "lnk" | "url" | "cur" | "ani" | "scr" | "msc" | "appref-ms" | "cpl")
}

// ===========================================================================
#[cfg(windows)]
mod imp {
    use super::Rgba;
    use std::collections::HashMap;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Condvar, Mutex};
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, SetFocus};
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

    /// Nhúng Preview Handler của Windows vào cửa sổ chính.
    ///
    /// Mọi lệnh COM và cửa sổ của trình xem nằm trong một luồng riêng: trình xem chạy ở tiến trình khác
    /// (WINWORD, EXCEL, prevhost…), khi nó bận thì mỗi lệnh có thể chờ rất lâu. Luồng giao diện chỉ ghi
    /// yêu cầu vào `HostState` rồi đi tiếp, không bao giờ chờ trình xem.
    pub struct PreviewHost {
        cache: HashMap<String, Option<GUID>>,
        shared: Arc<HostShared>,
        started: bool,
    }

    #[derive(Default)]
    struct HostShared {
        state: Mutex<HostState>,
        released: Condvar,
    }

    #[derive(Default)]
    struct HostState {
        // --- yêu cầu từ giao diện
        main: isize,
        want: Option<PathBuf>,
        want_since: Option<Instant>,
        rect: Option<RECT>,
        quit: bool,
        /// Tăng mỗi khi yêu cầu thay đổi
        rev: u64,
        // --- trạng thái do luồng xem trước ghi
        tid: u32,
        container: isize,
        /// Đang mở (hoặc đang hiển thị) một file
        holding: bool,
        showing: Option<PathBuf>,
        failed: Option<PathBuf>,
        busy_since: Option<Instant>,
    }

    impl HostState {
        /// Trình xem không trả lời đã lâu: coi như hỏng, dùng khung xem trước có sẵn của RCommander
        fn stuck(&self) -> bool {
            self.busy_since.is_some_and(|t| t.elapsed() > Duration::from_secs(8))
        }
    }

    /// Để tác vụ nền chờ trình xem nhả file
    pub struct Releaser(Arc<HostShared>);

    impl Releaser {
        /// Chờ tối đa `max`. Trả về false nếu trình xem vẫn chưa nhả.
        pub fn wait(&self, max: Duration) -> bool {
            let g = self.0.state.lock().unwrap();
            let (g, _) = self.0.released.wait_timeout_while(g, max, |s| s.holding).unwrap();
            !g.holding
        }
    }

    /// Phần chạy trong luồng xem trước
    struct Worker {
        shared: Arc<HostShared>,
        active: Option<Active>,
        hidden: bool,
        /// Cửa sổ con làm "khung chứa" cho trình xem (giống Explorer).
        /// Trình xem luôn được đặt ở (0,0) của khung chứa này.
        container: Option<HWND>,
    }

    /// Kích thước của rect, đặt tại gốc (0,0)
    fn local(r: &RECT) -> RECT {
        RECT { left: 0, top: 0, right: (r.right - r.left).max(1), bottom: (r.bottom - r.top).max(1) }
    }

    unsafe extern "system" fn container_wndproc(
        hwnd: HWND,
        msg: u32,
        wp: windows::Win32::Foundation::WPARAM,
        lp: windows::Win32::Foundation::LPARAM,
    ) -> windows::Win32::Foundation::LRESULT {
        const WM_ERASEBKGND: u32 = 0x0014;
        if msg == WM_ERASEBKGND {
            // tô nền trắng để không thấy rác khi trình xem đang tải
            unsafe {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let hdc = HDC(wp.0 as *mut _);
                let _ = FillRect(hdc, &rc, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            }
            return windows::Win32::Foundation::LRESULT(1);
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    impl PreviewHost {
        pub fn new() -> Self {
            Self { cache: HashMap::new(), shared: Arc::default(), started: false }
        }

        pub fn has_handler(&mut self, ext: &str) -> bool {
            if ext.is_empty() {
                return false;
            }
            self.cache.entry(ext.to_string()).or_insert_with(|| preview_handler_for(ext)).is_some()
        }

        pub fn failed_for(&self, p: &Path) -> bool {
            let s = self.shared.state.lock().unwrap();
            s.failed.as_deref() == Some(p) || s.stuck()
        }

        /// Yêu cầu đóng trình xem (không chờ). Cần chờ thì dùng `releaser()` ở luồng nền.
        pub fn close(&mut self) {
            self.request(None, None);
        }

        pub fn releaser(&self) -> Releaser {
            Releaser(self.shared.clone())
        }

        /// Gọi khi thoát chương trình. Trả về false nếu trình xem đang treo, chưa đóng được.
        pub fn shutdown(&mut self) -> bool {
            self.shared.state.lock().unwrap().quit = true;
            self.close();
            self.releaser().wait(Duration::from_millis(1500))
        }

        fn request(&self, want: Option<&Path>, rect: Option<RECT>) {
            let mut s = self.shared.state.lock().unwrap();
            if s.want.as_deref() != want {
                s.want = want.map(Path::to_path_buf);
                s.want_since = Some(Instant::now());
            } else if s.rect == rect && !s.quit {
                return;
            }
            s.rect = rect;
            s.rev += 1;
            unsafe {
                // luồng xem trước đang bận thì tự nó chưa ẩn được khung chứa
                if rect.is_none() && s.busy_since.is_some() && s.container != 0 {
                    let _ = ShowWindowAsync(HWND(s.container as *mut _), SW_HIDE);
                }
                if s.tid != 0 {
                    let _ = PostThreadMessageW(s.tid, WM_NULL, Default::default(), Default::default());
                }
            }
        }

        /// Gọi mỗi khung hình.
        /// `want`: file cần xem bằng Preview Handler (None = không cần).
        /// `rect`: vùng hiển thị tính bằng pixel vật lý trong cửa sổ; None = đang bị che, tạm ẩn.
        /// Trả về true nếu cần vẽ lại sớm (đang chờ mở).
        pub fn update(&mut self, hwnd: Option<HWND>, want: Option<&Path>, rect: Option<RECT>) -> bool {
            let Some(hwnd) = hwnd else { return false };
            if !self.started {
                if want.is_none() {
                    return false;
                }
                self.shared.state.lock().unwrap().main = hwnd.0 as isize;
                let shared = self.shared.clone();
                std::thread::spawn(move || Worker { shared, active: None, hidden: false, container: None }.run());
                self.started = true;
            }
            self.request(want, if want.is_some() { rect } else { None });
            let s = self.shared.state.lock().unwrap();
            want.is_some() && s.showing.as_deref() != want && s.failed.as_deref() != want
        }
    }

    impl Worker {
        fn run(mut self) {
            unsafe {
                let _ = windows::Win32::System::Ole::OleInitialize(None);
                let mut msg = MSG::default();
                // tạo hàng đợi thông điệp trước khi công bố mã luồng
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                self.shared.state.lock().unwrap().tid = windows::Win32::System::Threading::GetCurrentThreadId();
                loop {
                    while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let (main, want, since, rect, quit, rev) = {
                        let mut s = self.shared.state.lock().unwrap();
                        s.busy_since = Some(Instant::now());
                        (HWND(s.main as *mut _), s.want.clone(), s.want_since, s.rect, s.quit, s.rev)
                    };
                    let mut wait = self.step(main, want.as_deref(), since, rect);
                    {
                        let mut s = self.shared.state.lock().unwrap();
                        s.busy_since = None;
                        s.container = self.container.map_or(0, |c| c.0 as isize);
                        // yêu cầu đổi trong lúc đang bận: làm tiếp ngay
                        if s.rev != rev {
                            wait = 0;
                        }
                    }
                    if quit {
                        return;
                    }
                    MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
        }

        /// Đưa trình xem về đúng trạng thái giao diện yêu cầu. Trả về số ms chờ tới lượt sau.
        fn step(&mut self, main: HWND, want: Option<&Path>, since: Option<Instant>, rect: Option<RECT>) -> u32 {
            const IDLE: u32 = 1000;
            if self.active.as_ref().is_some_and(|a| Some(a.path.as_path()) != want) {
                self.close();
            }
            let Some(want) = want else { return IDLE };
            if self.active.is_none() {
                // chờ con trỏ dừng lại một chút rồi mới mở (tránh chậm khi cuộn nhanh)
                let waited = since.map_or(0, |t| t.elapsed().as_millis() as u32);
                if waited < 250 {
                    return 250 - waited;
                }
                let Some(r) = rect else { return IDLE };
                {
                    let mut s = self.shared.state.lock().unwrap();
                    if s.failed.as_deref() == Some(want) {
                        return IDLE;
                    }
                    if s.want.as_deref() != Some(want) {
                        return 0;
                    }
                    s.holding = true;
                }
                match self.open(main, want, r) {
                    Ok(a) => {
                        self.active = Some(a);
                        self.hidden = false;
                        self.shared.state.lock().unwrap().showing = Some(want.to_path_buf());
                    }
                    Err(_) => {
                        self.shared.state.lock().unwrap().failed = Some(want.to_path_buf());
                        self.close();
                        return IDLE;
                    }
                }
            }
            // đang hiển thị: cập nhật vị trí / ẩn
            let Some(a) = &mut self.active else { return IDLE };
            let hide = rect.is_none();
            if (hide != self.hidden || rect.is_some_and(|r| r != a.rect))
                && let Some(c) = self.container
            {
                unsafe {
                    if let Some(r) = rect {
                        let _ = MoveWindow(c, r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), true);
                        let _ = ShowWindow(c, SW_SHOWNA);
                        let _ = a.handler.SetRect(&local(&r));
                        a.rect = r;
                    } else {
                        let _ = ShowWindow(c, SW_HIDE);
                    }
                }
                self.hidden = hide;
            }
            // một số trình xem (Office…) giành focus bàn phím sau khi mở: lấy lại trong 1,5 giây đầu
            if a.opened.elapsed().as_millis() < 1500 {
                unsafe {
                    if GetForegroundWindow() == main && GetFocus() != main {
                        let _ = SetFocus(Some(main));
                    }
                }
                return 60;
            }
            IDLE
        }

        fn close(&mut self) {
            if let Some(a) = self.active.take() {
                unsafe {
                    let _ = a.handler.Unload();
                }
            }
            {
                let mut s = self.shared.state.lock().unwrap();
                s.holding = false;
                s.showing = None;
            }
            self.shared.released.notify_all();
            if let Some(c) = self.container {
                unsafe {
                    let _ = ShowWindow(c, SW_HIDE);
                }
            }
        }

        /// Tạo (một lần) cửa sổ con làm khung chứa, rồi đặt nó đúng vị trí của khung xem trước
        fn container_at(&mut self, main: HWND, r: &RECT) -> Option<HWND> {
            unsafe {
                if self.container.is_some_and(|c| !IsWindow(Some(c)).as_bool()) {
                    self.container = None;
                }
                if self.container.is_none() {
                    let class = w!("RCommanderPreviewContainer");
                    let wc = WNDCLASSW { lpfnWndProc: Some(container_wndproc), lpszClassName: class, ..Default::default() };
                    RegisterClassW(&wc);
                    let h = CreateWindowExW(
                        Default::default(),
                        class,
                        w!(""),
                        WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
                        r.left,
                        r.top,
                        (r.right - r.left).max(1),
                        (r.bottom - r.top).max(1),
                        Some(main),
                        None,
                        None,
                        None,
                    )
                    .ok()?;
                    self.container = Some(h);
                }
                let c = self.container?;
                let _ = MoveWindow(c, r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), true);
                let _ = ShowWindow(c, SW_SHOWNA);
                Some(c)
            }
        }

        fn open(&mut self, hwnd: HWND, path: &Path, rect: RECT) -> windows::core::Result<Active> {
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let clsid = preview_handler_for(&ext).ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
            let handler: IPreviewHandler = unsafe {
                CoCreateInstance(&clsid, None, CLSCTX_LOCAL_SERVER).or_else(|_| CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER))?
            };
            let wpath = HSTRING::from(path.as_os_str());
            let mut ok = false;
            if let Ok(init) = handler.cast::<IInitializeWithStream>() {
                // Đọc file vào RAM rồi đưa stream trong bộ nhớ: RCommander không giữ handle nào tới file.
                // (Trước đây dùng stream mở thẳng file: nếu trình xem không nhả tham chiếu, handle bị giữ
                // tới khi tắt app → xóa "thành công" nhưng file vẫn còn ở trạng thái chờ xóa.)
                let stream = mem_stream(path);
                if let Some(s) = stream {
                    ok = unsafe { init.Initialize(&s, STGM_READ.0) }.is_ok();
                }
            }
            if !ok && let Ok(init) = handler.cast::<IInitializeWithItem>() {
                let item: windows::core::Result<IShellItem> = unsafe { SHCreateItemFromParsingName(&wpath, None) };
                if let Ok(item) = item {
                    ok = unsafe { init.Initialize(&item, STGM_READ.0) }.is_ok();
                }
            }
            if !ok && let Ok(init) = handler.cast::<IInitializeWithFile>() {
                ok = unsafe { init.Initialize(&wpath, STGM_READ.0) }.is_ok();
            }
            if !ok {
                return Err(windows::Win32::Foundation::E_NOINTERFACE.into());
            }
            let lr = local(&rect);
            let shown = match self.container_at(hwnd, &rect) {
                Some(container) => unsafe { handler.SetWindow(container, &lr).and_then(|_| handler.DoPreview()) },
                None => Err(windows::Win32::Foundation::E_FAIL.into()),
            };
            if let Err(e) = shown {
                // file hỏng / trình xem lỗi: vẫn phải Unload để trình xem nhả file
                unsafe {
                    let _ = handler.Unload();
                }
                return Err(e);
            }
            // một số trình xem chỉ nhận kích thước sau khi DoPreview
            unsafe {
                let _ = handler.SetRect(&lr);
            }
            Ok(Active { handler, path: path.to_path_buf(), rect, opened: Instant::now() })
        }
    }

    /// Stream trong bộ nhớ chứa nội dung file (tối đa 64 MB; lớn hơn thì để trình xem tự mở file).
    /// File chỉ mở trong lúc đọc rồi đóng ngay.
    fn mem_stream(path: &Path) -> Option<IStream> {
        const MAX: u64 = 64 << 20;
        if std::fs::metadata(path).ok()?.len() > MAX {
            return None;
        }
        let data = std::fs::read(path).ok()?;
        unsafe { SHCreateMemStream(Some(&data)) }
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
            let has_alpha = px.as_chunks::<4>().0.iter().any(|c| c[3] != 0);
            for c in px.as_chunks_mut::<4>().0.iter_mut() {
                c.swap(0, 2); // BGRA -> RGBA
                if !has_alpha {
                    c[3] = 255;
                } else if premultiplied && c[3] > 0 && c[3] < 255 {
                    let a = c[3] as u32;
                    for v in &mut c[..3] {
                        *v = ((*v as u32 * 255 + a / 2) / a).min(255) as u8;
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
                && img.px.as_chunks::<4>().0.iter().all(|c| c[3] == 255)
                && let Some(mask) = bitmap_to_rgba(info.hbmMask, false)
                && mask.w == img.w
            {
                for (c, m) in img.px.as_chunks_mut::<4>().0.iter_mut().zip(mask.px.as_chunks::<4>().0) {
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

    // -----------------------------------------------------------------------
    // Menu chuột phải của Windows (IContextMenu) + kéo file ra ngoài (SHDoDragDrop)

    use super::{MenuEntry, MenuOutcome};
    use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::Ole::{DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::core::PCSTR;

    const SHELL_FIRST: u32 = 1;
    const SHELL_LAST: u32 = 0x7FFF;
    const OURS_FIRST: u32 = 0x8000;

    thread_local! {
        static MENU_CM: std::cell::RefCell<Option<IContextMenu>> = const { std::cell::RefCell::new(None) };
        static MENU_HWND: std::cell::Cell<Option<isize>> = const { std::cell::Cell::new(None) };
    }

    /// Cửa sổ ẩn nhận các thông điệp của menu (để menu con "Send to", "Open with", icon… hoạt động)
    unsafe extern "system" fn menu_wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        const WM_DRAWITEM: u32 = 0x002B;
        const WM_MEASUREITEM: u32 = 0x002C;
        const WM_MENUCHAR: u32 = 0x0120;
        const WM_MENUSELECT: u32 = 0x011F;
        if matches!(msg, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR | WM_MENUSELECT) {
            let r = MENU_CM.with(|c| {
                let cm = c.borrow();
                let cm = cm.as_ref()?;
                if let Ok(cm3) = cm.cast::<IContextMenu3>() {
                    let mut res = LRESULT(0);
                    if unsafe { cm3.HandleMenuMsg2(msg, wp, lp, Some(&mut res)) }.is_ok() {
                        return Some(res);
                    }
                }
                if let Ok(cm2) = cm.cast::<IContextMenu2>()
                    && unsafe { cm2.HandleMenuMsg(msg, wp, lp) }.is_ok()
                {
                    return Some(LRESULT(0));
                }
                None
            });
            if let Some(r) = r {
                return r;
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    fn menu_owner() -> Option<HWND> {
        if let Some(h) = MENU_HWND.with(|c| c.get()) {
            return Some(HWND(h as *mut _));
        }
        unsafe {
            let class = w!("RCommanderMenuHost");
            let wc = WNDCLASSW { lpfnWndProc: Some(menu_wndproc), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(Default::default(), class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, None, None).ok()?;
            MENU_HWND.with(|c| c.set(Some(h.0 as isize)));
            Some(h)
        }
    }

    /// Danh sách PIDL tuyệt đối (tự giải phóng)
    struct Pidls(Vec<*mut ITEMIDLIST>);
    impl Drop for Pidls {
        fn drop(&mut self) {
            for p in &self.0 {
                unsafe { ILFree(Some(*p as *const _)) };
            }
        }
    }

    fn shell_items(files: &[PathBuf]) -> Option<(IShellItemArray, Pidls)> {
        let mut pidls = Pidls(Vec::new());
        for f in files {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let w = HSTRING::from(f.as_os_str());
            unsafe { SHParseDisplayName(&w, None, &mut pidl, 0, None).ok()? };
            pidls.0.push(pidl);
        }
        if pidls.0.is_empty() {
            return None;
        }
        let list: Vec<*const ITEMIDLIST> = pidls.0.iter().map(|p| *p as *const _).collect();
        let arr = unsafe { SHCreateShellItemArrayFromIDLists(&list).ok()? };
        Some((arr, pidls))
    }

    fn append_entries(menu: HMENU, entries: &[MenuEntry]) {
        unsafe {
            for e in entries {
                match e {
                    MenuEntry::Item { id, text } => {
                        let _ = AppendMenuW(menu, MF_STRING, (OURS_FIRST + id) as usize, &HSTRING::from(text.as_str()));
                    }
                    MenuEntry::Separator => {
                        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                    }
                    MenuEntry::Sub { text, items } => {
                        if let Ok(sub) = CreatePopupMenu() {
                            append_entries(sub, items);
                            let _ = AppendMenuW(menu, MF_POPUP, sub.0 as usize, &HSTRING::from(text.as_str()));
                        }
                    }
                }
            }
        }
    }

    /// Hiện menu chuột phải của Windows cho các file (cùng thư mục), có thêm các mục của RCommander ở đầu.
    /// `at`: vị trí trên màn hình (pixel); None = vị trí chuột.
    pub fn show_context_menu(main: HWND, files: &[PathBuf], extra: &[MenuEntry], at: Option<(i32, i32)>, extended: bool) -> MenuOutcome {
        let Some((arr, _pidls)) = shell_items(files) else { return MenuOutcome::Failed };
        let cm: IContextMenu = match unsafe { arr.BindToHandler(None, &BHID_SFUIObject) } {
            Ok(c) => c,
            Err(_) => return MenuOutcome::Failed,
        };
        let dir = files[0].parent().map(|d| d.to_path_buf()).unwrap_or_default();
        run_menu(main, cm, extra, at, extended, files, &dir, false)
    }

    /// Menu nền của thư mục (chuột phải vào chỗ trống): New ▸, Paste, Open in Terminal, Properties…
    pub fn show_background_menu(main: HWND, folder: &Path, extra: &[MenuEntry], at: Option<(i32, i32)>, extended: bool) -> MenuOutcome {
        let Some(cm) = background_cm(main, folder) else { return MenuOutcome::Failed };
        run_menu(main, cm, extra, at, extended, &[folder.to_path_buf()], folder, true)
    }

    fn background_cm(main: HWND, folder: &Path) -> Option<IContextMenu> {
        let (arr, _pidls) = shell_items(&[folder.to_path_buf()])?;
        unsafe {
            let item: IShellItem = arr.GetItemAt(0).ok()?;
            let sf: IShellFolder = item.BindToHandler(None, &BHID_SFObject).ok()?;
            sf.CreateViewObject(main).ok()
        }
    }

    /// Dán bằng lệnh Paste của Windows vào thư mục (hỗ trợ cả file chép từ Remote Desktop, file ảo…)
    pub fn shell_paste(main: HWND, folder: &Path) -> bool {
        let Some(cm) = background_cm(main, folder) else { return false };
        unsafe {
            let Ok(menu) = CreatePopupMenu() else { return false };
            let _ = cm.QueryContextMenu(menu, 0, SHELL_FIRST, SHELL_LAST, CMF_NORMAL);
            let dir = HSTRING::from(folder.as_os_str());
            let info = CMINVOKECOMMANDINFOEX {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                fMask: 0x4000, // CMIC_MASK_UNICODE
                hwnd: main,
                lpVerb: PCSTR(c"paste".as_ptr().cast()),
                lpVerbW: w!("paste"),
                lpDirectoryW: PCWSTR(dir.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let ok = cm.InvokeCommand(&info as *const _ as *const CMINVOKECOMMANDINFO).is_ok();
            let _ = DestroyMenu(menu);
            ok
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_menu(
        main: HWND,
        cm: IContextMenu,
        extra: &[MenuEntry],
        at: Option<(i32, i32)>,
        extended: bool,
        files: &[PathBuf],
        dir: &Path,
        background: bool,
    ) -> MenuOutcome {
        let Some(owner) = menu_owner() else { return MenuOutcome::Failed };
        let Ok(menu) = (unsafe { CreatePopupMenu() }) else { return MenuOutcome::Failed };
        append_entries(menu, extra);
        if !extra.is_empty() {
            unsafe {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
        }
        let flags = CMF_NORMAL | CMF_EXPLORE | if background { 0 } else { CMF_CANRENAME } | if extended { CMF_EXTENDEDVERBS } else { 0 };
        let idx = unsafe { GetMenuItemCount(Some(menu)) }.max(0) as u32;
        if unsafe { cm.QueryContextMenu(menu, idx, SHELL_FIRST, SHELL_LAST, flags) }.is_err() {
            unsafe {
                let _ = DestroyMenu(menu);
            }
            return MenuOutcome::Failed;
        }
        let (x, y) = at.unwrap_or_else(|| {
            let mut p = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut p);
            }
            (p.x, p.y)
        });
        MENU_CM.with(|c| *c.borrow_mut() = Some(cm.clone()));
        let cmd = unsafe {
            let _ = SetForegroundWindow(owner);
            let r = TrackPopupMenuEx(menu, TPM_RETURNCMD.0 | TPM_RIGHTBUTTON.0, x, y, owner, None);
            let _ = PostMessageW(Some(owner), 0, WPARAM(0), LPARAM(0)); // WM_NULL
            r.0 as u32
        };
        MENU_CM.with(|c| *c.borrow_mut() = None);
        let out = if cmd == 0 {
            MenuOutcome::Cancelled
        } else if cmd >= OURS_FIRST {
            MenuOutcome::Ours(cmd - OURS_FIRST)
        } else {
            let off = (cmd - SHELL_FIRST) as usize;
            let mut buf = [0u16; 64];
            let verb = unsafe {
                cm.GetCommandString(off, GCS_VERBW, None, windows::core::PSTR(buf.as_mut_ptr() as *mut u8), buf.len() as u32)
                    .ok()
                    .map(|_| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]).to_lowercase())
                    .unwrap_or_default()
            };
            let all_dirs = files.iter().all(|f| f.is_dir());
            if verb == "rename" && !background {
                MenuOutcome::Rename
            } else if !background && all_dirs && files.len() == 1 && (verb == "open" || verb == "explore") {
                MenuOutcome::OpenFolder
            } else {
                let dir = HSTRING::from(dir.as_os_str());
                let mut info = CMINVOKECOMMANDINFOEX {
                    cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: 0x4000 /* CMIC_MASK_UNICODE */ | CMIC_MASK_PTINVOKE,
                    hwnd: main,
                    lpVerb: PCSTR(off as *const u8),
                    lpVerbW: PCWSTR(off as *const u16),
                    lpDirectoryW: PCWSTR(dir.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ptInvoke: POINT { x, y },
                    ..Default::default()
                };
                unsafe {
                    if GetKeyState(0x10) < 0 {
                        info.fMask |= CMIC_MASK_SHIFT_DOWN;
                    }
                    if GetKeyState(0x11) < 0 {
                        info.fMask |= CMIC_MASK_CONTROL_DOWN;
                    }
                    let _ = cm.InvokeCommand(&info as *const _ as *const CMINVOKECOMMANDINFO);
                }
                MenuOutcome::Invoked
            }
        };
        unsafe {
            let _ = DestroyMenu(menu);
            let _ = SetForegroundWindow(main);
            // menu đã "nuốt" sự kiện nhả chuột phải: báo lại cho cửa sổ chính
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(main, &mut p);
            let lp = LPARAM(((p.y as u16 as isize) << 16) | (p.x as u16 as isize));
            let _ = PostMessageW(Some(main), 0x0205 /* WM_RBUTTONUP */, WPARAM(0), lp);
        }
        out
    }

    /// Kéo file ra cửa sổ khác (Explorer, Desktop, email, chat…). Trả về hiệu ứng: 1 = chép, 2 = di chuyển, 4 = shortcut.
    pub fn drag_out(main: HWND, files: &[PathBuf]) -> Option<u32> {
        let (arr, _pidls) = shell_items(files)?;
        let data: IDataObject = unsafe { arr.BindToHandler(None, &BHID_DataObject).ok()? };
        let effects: DROPEFFECT = DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0);
        let r = unsafe { SHDoDragDrop(Some(main), &data, None::<&IDropSource>, effects) };
        // OLE đã "nuốt" sự kiện nhả chuột: báo lại cho cửa sổ để egui không tưởng chuột vẫn đang giữ
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = ScreenToClient(main, &mut p);
            let lp = LPARAM(((p.y as u16 as isize) << 16) | (p.x as u16 as isize));
            let _ = PostMessageW(Some(main), 0x0202 /* WM_LBUTTONUP */, WPARAM(0), lp);
        }
        r.ok().map(|e| e.0)
    }

    /// Chuyển tọa độ trong cửa sổ (pixel vật lý) sang tọa độ màn hình
    pub fn client_to_screen(h: HWND, x: i32, y: i32) -> (i32, i32) {
        let mut p = POINT { x, y };
        unsafe {
            let _ = ClientToScreen(h, &mut p);
        }
        (p.x, p.y)
    }

    /// Hộp thoại chọn màu của Windows. `custom`: 16 màu tùy chỉnh (giữ lại giữa các lần mở)
    pub fn choose_color(owner: HWND, init: [u8; 3], custom: &mut [u32; 16]) -> Option<[u8; 3]> {
        use windows::Win32::Foundation::COLORREF;
        use windows::Win32::UI::Controls::Dialogs::*;
        let mut cust: [COLORREF; 16] = [COLORREF(0); 16];
        for (i, v) in custom.iter().enumerate() {
            cust[i] = COLORREF(*v);
        }
        let mut cc = CHOOSECOLORW {
            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
            hwndOwner: owner,
            rgbResult: COLORREF(init[0] as u32 | (init[1] as u32) << 8 | (init[2] as u32) << 16),
            lpCustColors: cust.as_mut_ptr(),
            Flags: CC_RGBINIT | CC_FULLOPEN,
            ..Default::default()
        };
        let ok = unsafe { ChooseColorW(&mut cc) }.as_bool();
        for (i, v) in cust.iter().enumerate() {
            custom[i] = v.0;
        }
        ok.then(|| {
            let v = cc.rgbResult.0;
            [(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8]
        })
    }

    /// Màu hệ thống của Windows (COLOR_WINDOW = 5, COLOR_WINDOWTEXT = 8, COLOR_HIGHLIGHT = 13…)
    pub fn sys_color(index: i32) -> Option<[u8; 3]> {
        let v = unsafe { GetSysColor(SYS_COLOR_INDEX(index)) };
        Some([(v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8])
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

    pub struct Releaser;
    impl Releaser {
        pub fn wait(&self, _max: std::time::Duration) -> bool {
            true
        }
    }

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
        pub fn releaser(&self) -> Releaser {
            Releaser
        }
        pub fn shutdown(&mut self) -> bool {
            true
        }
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
    pub fn show_context_menu(
        _m: Hwnd,
        _f: &[std::path::PathBuf],
        _e: &[super::MenuEntry],
        _at: Option<(i32, i32)>,
        _x: bool,
    ) -> super::MenuOutcome {
        super::MenuOutcome::Failed
    }
    pub fn drag_out(_m: Hwnd, _f: &[std::path::PathBuf]) -> Option<u32> {
        None
    }
    pub fn show_background_menu(_m: Hwnd, _f: &Path, _e: &[super::MenuEntry], _at: Option<(i32, i32)>, _x: bool) -> super::MenuOutcome {
        super::MenuOutcome::Failed
    }
    pub fn shell_paste(_m: Hwnd, _f: &Path) -> bool {
        false
    }
    pub fn client_to_screen(_h: Hwnd, x: i32, y: i32) -> (i32, i32) {
        (x, y)
    }
    pub fn choose_color(_h: Hwnd, _i: [u8; 3], _c: &mut [u32; 16]) -> Option<[u8; 3]> {
        None
    }
    pub fn sys_color(_i: i32) -> Option<[u8; 3]> {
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

#[cfg(all(test, windows))]
mod preview_tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    /// Mở trình xem PDF thật trong một cửa sổ ẩn, rồi đóng và đổi tên file.
    /// Cần máy có trình xem PDF nên không chạy mặc định: `cargo test preview_thread -- --ignored`
    #[test]
    #[ignore]
    fn preview_thread() {
        let f = std::env::temp_dir().join(format!("rc_pv_{}.pdf", std::process::id()));
        std::fs::write(
            &f,
            "%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF",
        )
        .unwrap();
        let main = unsafe {
            CreateWindowExW(Default::default(), w!("STATIC"), w!(""), WS_OVERLAPPEDWINDOW, 0, 0, 400, 400, None, None, None, None).unwrap()
        };
        let mut host = PreviewHost::new();
        assert!(host.has_handler("pdf"), "máy không có trình xem PDF");
        let rect = Some(Rect { left: 0, top: 0, right: 300, bottom: 300 });
        let (start, mut slowest) = (Instant::now(), Duration::ZERO);
        loop {
            let t = Instant::now();
            let again = host.update(Some(main), Some(&f), rect);
            slowest = slowest.max(t.elapsed());
            if !again || start.elapsed() > Duration::from_secs(20) {
                break;
            }
            unsafe {
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let opened = start.elapsed();
        assert!(!host.failed_for(&f), "trình xem báo lỗi");
        let t = Instant::now();
        host.close();
        slowest = slowest.max(t.elapsed());
        let released = host.releaser().wait(Duration::from_secs(3));
        println!("mở {opened:?}, lệnh chậm nhất trên luồng giao diện {slowest:?}, nhả sau {:?}", t.elapsed());
        assert!(released);
        let g = f.with_extension("moved.pdf");
        std::fs::rename(&f, &g).unwrap();
        std::fs::remove_file(&g).unwrap();
        assert!(slowest < Duration::from_millis(50));
        assert!(host.shutdown());
    }
}
