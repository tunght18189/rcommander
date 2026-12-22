//! Phát video / nhạc ngay trong khung xem trước.
//! Windows: dùng Media Foundation (MFPlay) có sẵn trong Windows, vẽ video vào một cửa sổ con
//! đặt đúng vị trí khung xem trước; các nút điều khiển do egui vẽ bên dưới.

pub const VIDEO_EXT: &[&str] =
    &["mp4", "m4v", "mov", "wmv", "asf", "avi", "mkv", "webm", "3gp", "3g2", "mpg", "mpeg", "ts", "m2ts", "mts", "flv"];
pub const AUDIO_EXT: &[&str] = &["mp3", "wav", "wma", "m4a", "aac", "flac", "opus"];

pub fn is_media(ext: &str) -> bool {
    VIDEO_EXT.contains(&ext) || AUDIO_EXT.contains(&ext)
}

/// Trạng thái để vẽ thanh điều khiển
#[derive(Clone, Copy, Default, Debug)]
pub struct VideoInfo {
    pub playing: bool,
    /// giây
    pub pos: f64,
    /// giây; 0 = chưa biết
    pub dur: f64,
    /// None = chưa biết (đang mở)
    pub has_video: Option<bool>,
}

/// Lệnh từ thanh điều khiển
pub enum VideoCmd {
    Toggle,
    Seek(f64),
    Mute(bool),
    Volume(f32),
    /// đổi tùy chọn tự phát (chỉ để lưu cài đặt)
    Autoplay,
}

#[cfg(windows)]
mod imp {
    use super::VideoInfo;
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Instant;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{BOOL, HSTRING, Interface, w};

    thread_local! {
        /// trình phát hiện tại – để cửa sổ con vẽ lại video khi WM_PAINT
        static CUR: RefCell<Option<IMFPMediaPlayer>> = const { RefCell::new(None) };
    }
    /// người dùng bấm vào khung video (bật/tắt phát)
    static CLICKED: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_PAINT => unsafe {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let drawn = CUR.with(|c| c.borrow().as_ref().is_some_and(|p| p.UpdateVideo().is_ok()));
                if !drawn {
                    let mut rc = RECT::default();
                    let _ = GetClientRect(hwnd, &mut rc);
                    let _ = FillRect(hdc, &rc, HBRUSH(GetStockObject(BLACK_BRUSH).0));
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            },
            WM_SIZE => {
                CUR.with(|c| {
                    if let Some(p) = c.borrow().as_ref() {
                        unsafe {
                            let _ = p.UpdateVideo();
                        }
                    }
                });
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                CLICKED.store(true, Ordering::Relaxed);
                unsafe {
                    if let Ok(parent) = GetParent(hwnd) {
                        let _ = SetFocus(Some(parent));
                    }
                }
                LRESULT(0)
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
        }
    }

    type MfStartupFn = unsafe extern "system" fn(u32, u32) -> windows::core::HRESULT;
    type CreatePlayerFn = unsafe extern "system" fn(
        windows::core::PCWSTR,
        BOOL,
        MFP_CREATION_OPTIONS,
        *mut core::ffi::c_void,
        HWND,
        *mut *mut core::ffi::c_void,
    ) -> windows::core::HRESULT;

    /// Nạp Media Foundation khi cần (Windows bản N không có sẵn – khi đó chỉ không phát được video,
    /// chương trình vẫn chạy bình thường)
    fn mf() -> Option<CreatePlayerFn> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::s;
        static F: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let f = F.get_or_init(|| unsafe {
            let plat = LoadLibraryW(w!("mfplat.dll")).ok()?;
            let play = LoadLibraryW(w!("mfplay.dll")).ok()?;
            let start: MfStartupFn = std::mem::transmute(GetProcAddress(plat, s!("MFStartup"))?);
            let _ = start(0x0002_0070, 0);
            let create = GetProcAddress(play, s!("MFPCreateMediaPlayer"))?;
            Some(create as usize)
        });
        f.map(|p| unsafe { std::mem::transmute::<usize, CreatePlayerFn>(p) })
    }

    pub struct VideoPlayer {
        player: Option<IMFPMediaPlayer>,
        path: Option<PathBuf>,
        win: Option<HWND>,
        rect: RECT,
        shown: bool,
        pending: Option<(PathBuf, Instant)>,
        failed: Option<PathBuf>,
        opened: Instant,
    }

    impl VideoPlayer {
        pub fn new() -> Self {
            Self {
                player: None,
                path: None,
                win: None,
                rect: RECT::default(),
                shown: false,
                pending: None,
                failed: None,
                opened: Instant::now(),
            }
        }

        pub fn supported() -> bool {
            mf().is_some()
        }

        pub fn failed_for(&self, p: &Path) -> bool {
            self.failed.as_deref() == Some(p)
        }

        pub fn close(&mut self) {
            if let Some(p) = self.player.take() {
                unsafe {
                    let _ = p.Stop();
                    let _ = p.Shutdown();
                }
            }
            CUR.with(|c| *c.borrow_mut() = None);
            self.path = None;
            if let Some(h) = self.win {
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
            self.shown = false;
        }

        fn window(&mut self, main: HWND) -> Option<HWND> {
            unsafe {
                if self.win.is_some_and(|h| !IsWindow(Some(h)).as_bool()) {
                    self.win = None;
                }
                if self.win.is_none() {
                    let class = w!("RCommanderVideo");
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wndproc),
                        lpszClassName: class,
                        hCursor: LoadCursorW(None, IDC_HAND).unwrap_or_default(),
                        ..Default::default()
                    };
                    RegisterClassW(&wc);
                    let h = CreateWindowExW(
                        Default::default(),
                        class,
                        w!(""),
                        WS_CHILD | WS_CLIPSIBLINGS,
                        0,
                        0,
                        1,
                        1,
                        Some(main),
                        None,
                        None,
                        None,
                    )
                    .ok()?;
                    self.win = Some(h);
                    self.shown = false;
                }
                self.win
            }
        }

        /// Gọi mỗi khung hình. `want`: file cần phát (None = không phát).
        /// `rect`: vùng video (pixel vật lý); None = ẩn khung video nhưng vẫn phát (nhạc, đang mở hộp thoại).
        /// Trả về true nếu cần vẽ lại sớm.
        pub fn update(
            &mut self,
            main: Option<HWND>,
            want: Option<&Path>,
            rect: Option<RECT>,
            autoplay: bool,
            muted: bool,
            volume: f32,
        ) -> bool {
            let Some(main) = main else { return false };
            let Some(want) = want else {
                if self.player.is_some() || self.shown {
                    self.close();
                }
                self.pending = None;
                return false;
            };
            if self.path.as_deref() != Some(want) {
                self.close();
                if self.failed_for(want) {
                    return false;
                }
                // chờ con trỏ dừng một chút rồi mới mở (tránh mở liên tục khi cuộn nhanh)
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
                let Some(create) = mf() else {
                    self.failed = Some(want.to_path_buf());
                    return false;
                };
                let Some(win) = self.window(main) else {
                    self.failed = Some(want.to_path_buf());
                    return false;
                };
                let url = HSTRING::from(want.as_os_str());
                let mut raw: *mut core::ffi::c_void = std::ptr::null_mut();
                let hr = unsafe {
                    create(windows::core::PCWSTR(url.as_ptr()), BOOL::from(autoplay), MFP_OPTION_NONE, std::ptr::null_mut(), win, &mut raw)
                };
                let out = (hr.is_ok() && !raw.is_null()).then(|| unsafe { IMFPMediaPlayer::from_raw(raw) });
                match (hr.ok(), out) {
                    (Ok(()), Some(p)) => unsafe {
                        let _ = p.SetMute(muted);
                        let _ = p.SetVolume(volume.clamp(0.0, 1.0));
                        let _ = p.SetBorderColor(COLORREF(0));
                        CUR.with(|c| *c.borrow_mut() = Some(p.clone()));
                        self.player = Some(p);
                        self.path = Some(want.to_path_buf());
                        self.opened = Instant::now();
                        CLICKED.store(false, Ordering::Relaxed);
                    },
                    _ => {
                        self.failed = Some(want.to_path_buf());
                        return false;
                    }
                }
            }
            // không mở được file (thiếu codec…): sau vài giây vẫn chưa có media item
            if let Some(p) = &self.player
                && self.opened.elapsed().as_secs() >= 6
                && unsafe { p.GetMediaItem() }.is_err()
            {
                self.failed = self.path.clone();
                self.close();
                return false;
            }
            unsafe {
                match (rect, self.win) {
                    (Some(r), Some(h)) => {
                        if r != self.rect || !self.shown {
                            let _ = MoveWindow(h, r.left, r.top, (r.right - r.left).max(1), (r.bottom - r.top).max(1), true);
                            let _ = ShowWindow(h, SW_SHOWNA);
                            if let Some(p) = &self.player {
                                let _ = p.UpdateVideo();
                            }
                            self.rect = r;
                            self.shown = true;
                        }
                    }
                    (None, Some(h)) if self.shown => {
                        let _ = ShowWindow(h, SW_HIDE);
                        self.shown = false;
                    }
                    _ => {}
                }
            }
            if CLICKED.swap(false, Ordering::Relaxed) {
                self.toggle();
            }
            self.player.is_some()
        }

        pub fn info(&self) -> Option<VideoInfo> {
            let p = self.player.as_ref()?;
            unsafe {
                let playing = p.GetState().is_ok_and(|s| s == MFP_MEDIAPLAYER_STATE_PLAYING);
                let secs = |v: windows::core::Result<PROPVARIANT>| {
                    v.ok().and_then(|v| i64::try_from(&v).ok()).map(|t| t as f64 / 1e7).unwrap_or(0.0)
                };
                let pos = secs(p.GetPosition(&MFP_POSITIONTYPE_100NS));
                let dur = secs(p.GetDuration(&MFP_POSITIONTYPE_100NS));
                let has_video = p.GetMediaItem().ok().map(|it| {
                    let mut v = BOOL(0);
                    let _ = it.HasVideo(Some(&mut v), None);
                    v.as_bool()
                });
                Some(VideoInfo { playing, pos, dur, has_video })
            }
        }

        pub fn toggle(&self) {
            let Some(p) = &self.player else { return };
            unsafe {
                if p.GetState().is_ok_and(|s| s == MFP_MEDIAPLAYER_STATE_PLAYING) {
                    let _ = p.Pause();
                } else {
                    // phát lại từ đầu nếu đã hết
                    if let Some(i) = self.info()
                        && i.dur > 0.0
                        && i.pos >= i.dur - 0.3
                    {
                        self.seek(0.0);
                    }
                    let _ = p.Play();
                }
            }
        }

        pub fn seek(&self, secs: f64) {
            if let Some(p) = &self.player {
                let v = PROPVARIANT::from((secs.max(0.0) * 1e7) as i64);
                unsafe {
                    let _ = p.SetPosition(&MFP_POSITIONTYPE_100NS, &v);
                }
            }
        }

        pub fn set_mute(&self, m: bool) {
            if let Some(p) = &self.player {
                unsafe {
                    let _ = p.SetMute(m);
                }
            }
        }

        pub fn set_volume(&self, v: f32) {
            if let Some(p) = &self.player {
                unsafe {
                    let _ = p.SetVolume(v.clamp(0.0, 1.0));
                }
            }
        }
    }

    impl Drop for VideoPlayer {
        fn drop(&mut self) {
            self.close();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::VideoInfo;
    use crate::winshell::{Hwnd, Rect};
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    /// Không có trình phát trên hệ khác. Đặt RC_FAKE_VIDEO=1 để giả lập (thử giao diện).
    pub struct VideoPlayer {
        path: Option<PathBuf>,
        start: Instant,
        paused_at: Option<f64>,
        offset: f64,
    }

    impl VideoPlayer {
        pub fn new() -> Self {
            Self { path: None, start: Instant::now(), paused_at: None, offset: 0.0 }
        }
        pub fn supported() -> bool {
            std::env::var_os("RC_FAKE_VIDEO").is_some()
        }
        pub fn failed_for(&self, _p: &Path) -> bool {
            !Self::supported()
        }
        pub fn close(&mut self) {
            self.path = None;
        }
        pub fn update(&mut self, _h: Option<Hwnd>, want: Option<&Path>, _r: Option<Rect>, _a: bool, _m: bool, _v: f32) -> bool {
            if want.map(|p| p.to_path_buf()) != self.path {
                self.path = want.map(|p| p.to_path_buf());
                self.start = Instant::now();
                self.paused_at = None;
                self.offset = 0.0;
            }
            self.path.is_some()
        }
        fn pos(&self) -> f64 {
            self.paused_at.unwrap_or(self.offset + self.start.elapsed().as_secs_f64()).min(125.0)
        }
        pub fn info(&self) -> Option<VideoInfo> {
            self.path.as_ref()?;
            Some(VideoInfo { playing: self.paused_at.is_none(), pos: self.pos(), dur: 125.0, has_video: Some(true) })
        }
        pub fn toggle(&mut self) {
            match self.paused_at.take() {
                Some(p) => {
                    self.offset = p;
                    self.start = Instant::now();
                }
                None => self.paused_at = Some(self.pos()),
            }
        }
        pub fn seek(&mut self, s: f64) {
            self.offset = s;
            self.start = Instant::now();
            if self.paused_at.is_some() {
                self.paused_at = Some(s);
            }
        }
        pub fn set_mute(&self, _m: bool) {}
        pub fn set_volume(&self, _v: f32) {}
    }
}

pub use imp::VideoPlayer;
