//! 라이브러리 로딩 중 표시되는 초경량 네이티브 스플래시 이미지 창 (PLAN.md 12.4 / HISTORY.md D-17).
//!
//! 외부 GUI 프레임워크나 이미지 디코더 크레이트에 의존하지 않고 다음 방식으로
//! 즉시 스플래시 화면을 표시하고, 본체 초기화 콜백이 호출되면 닫는다.
//!
//! - Windows: Win32 GDI(`user32` / `gdi32`) 보더리스 팝업 창
//! - Linux: `libX11.so.6` 런타임 `dlopen` 보더리스 창 (X11 미사용·헤드리스 환경에서는 자동 생략)

use std::sync::atomic::{AtomicBool, Ordering};

/// 스플래시 창 가로 크기 (픽셀)
const SPLASH_WIDTH: i32 = 380;

/// 스플래시 창 세로 크기 (픽셀)
const SPLASH_HEIGHT: i32 = 180;

/// 전역 스플래시 닫기 요청 플래그 (C ABI 콜백에서 안전하게 접근)
static CLOSE_REQUESTED: AtomicBool = AtomicBool::new(false);

/// 실행 중인 스플래시 창 핸들. 드롭 시 자동으로 창을 닫고 스레드를 회수한다.
pub struct SplashGuard {
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl SplashGuard {
    /// 스플래시 창을 별도 스레드에서 즉시 띄운다.
    pub fn show() -> Self {
        CLOSE_REQUESTED.store(false, Ordering::Release);
        let join_handle = platform_impl::spawn_splash();
        SplashGuard { join_handle }
    }

    /// 스플래시 창을 즉시 닫고 백그라운드 스레드 종료를 기다린다.
    pub fn close(mut self) {
        close_global_splash();
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for SplashGuard {
    fn drop(&mut self) {
        close_global_splash();
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

/// 동적 라이브러리(`mdx_app`)가 본체 GUI 초기화 완료 시 호출하는 C ABI 스플래시 종료 콜백.
pub extern "C" fn close_splash_callback() {
    close_global_splash();
}

/// 전역 스플래시 창에 닫기 신호를 보낸다.
pub fn close_global_splash() {
    if !CLOSE_REQUESTED.swap(true, Ordering::AcqRel) {
        platform_impl::signal_close();
    }
}

#[cfg(windows)]
mod platform_impl {
    use core::ffi::c_void;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    use super::{CLOSE_REQUESTED, SPLASH_HEIGHT, SPLASH_WIDTH};

    /// 스플래시 창 `HWND` 저장용 전역 원자값 (`0` = 없음)
    static SPLASH_HWND: AtomicUsize = AtomicUsize::new(0);

    /// Win32 창 메시지 상수
    const WM_DESTROY: u32 = 0x0002;
    const WM_PAINT: u32 = 0x000F;
    const WM_CLOSE: u32 = 0x0010;
    const WM_ERASEBKGND: u32 = 0x0014;

    /// Win32 창 스타일 상수
    const WS_POPUP: u32 = 0x8000_0000;
    const WS_VISIBLE: u32 = 0x1000_0000;
    const WS_EX_TOPMOST: u32 = 0x0000_0008;
    const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;

    /// 시스템 화면 해상도 조회 인덱스
    const SM_CXSCREEN: i32 = 0;
    const SM_CYSCREEN: i32 = 1;

    /// GDI 그리기 모드 및 폰트 상수
    const TRANSPARENT: i32 = 1;
    const FW_BOLD: i32 = 700;
    const FW_NORMAL: i32 = 400;
    const DEFAULT_CHARSET: u32 = 1;
    const CLEARTYPE_QUALITY: u32 = 5;
    const DT_LEFT: u32 = 0x0000_0000;
    const DT_SINGLELINE: u32 = 0x0000_0020;
    const DT_VCENTER: u32 = 0x0000_0004;
    const SW_SHOWNOACTIVATE: i32 = 4;

    /// Win32 `RECT` 구조체
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    /// Win32 `POINT` 구조체
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: i32,
        y: i32,
    }

    /// Win32 `MSG` 구조체
    #[repr(C)]
    #[derive(Default)]
    struct Msg {
        hwnd: usize,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
    }

    /// Win32 `PAINTSTRUCT` 구조체
    #[repr(C)]
    struct PaintStruct {
        hdc: usize,
        f_erase: i32,
        rc_paint: Rect,
        f_restore: i32,
        f_inc_update: i32,
        rgb_reserved: [u8; 32],
    }

    /// Win32 `WNDCLASSEXW` 구조체
    #[repr(C)]
    struct WndClassExW {
        cb_size: u32,
        style: u32,
        lpfn_wnd_proc: unsafe extern "system" fn(usize, u32, usize, isize) -> isize,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: usize,
        h_icon: usize,
        h_cursor: usize,
        hbr_background: usize,
        lpsz_menu_name: *const u16,
        lpsz_class_name: *const u16,
        h_icon_sm: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lp_module_name: *const u16) -> usize;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn RegisterClassExW(lpwcx: *const WndClassExW) -> u16;
        fn CreateWindowExW(
            dw_ex_style: u32,
            lp_class_name: *const u16,
            lp_window_name: *const u16,
            dw_style: u32,
            x: i32,
            y: i32,
            n_width: i32,
            n_height: i32,
            h_wnd_parent: usize,
            h_menu: usize,
            h_instance: usize,
            lp_param: *mut c_void,
        ) -> usize;
        fn ShowWindow(hwnd: usize, n_cmd_show: i32) -> i32;
        fn UpdateWindow(hwnd: usize) -> i32;
        fn DestroyWindow(hwnd: usize) -> i32;
        fn PostMessageW(hwnd: usize, msg: u32, w_param: usize, l_param: isize) -> i32;
        fn PostQuitMessage(n_exit_code: i32);
        fn GetMessageW(lp_msg: *mut Msg, hwnd: usize, w_msg_filter_min: u32, w_msg_filter_max: u32) -> i32;
        fn TranslateMessage(lp_msg: *const Msg) -> i32;
        fn DispatchMessageW(lp_msg: *const Msg) -> isize;
        fn DefWindowProcW(hwnd: usize, msg: u32, w_param: usize, l_param: isize) -> isize;
        fn BeginPaint(hwnd: usize, lp_paint: *mut PaintStruct) -> usize;
        fn EndPaint(hwnd: usize, lp_paint: *const PaintStruct) -> i32;
        fn FillRect(hdc: usize, lprc: *const Rect, hbr: usize) -> i32;
        fn DrawTextW(hdc: usize, lpch_text: *const u16, cch_text: i32, lprc: *mut Rect, format: u32) -> i32;
        fn GetSystemMetrics(n_index: i32) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateSolidBrush(color: u32) -> usize;
        fn CreateFontW(
            c_height: i32,
            c_width: i32,
            c_escapement: i32,
            c_orientation: i32,
            c_weight: i32,
            b_italic: u32,
            b_underline: u32,
            b_strike_out: u32,
            i_char_set: u32,
            i_out_precision: u32,
            i_clip_precision: u32,
            i_quality: u32,
            i_pitch_and_family: u32,
            psz_face_name: *const u16,
        ) -> usize;
        fn SelectObject(hdc: usize, h: usize) -> usize;
        fn DeleteObject(ho: usize) -> i32;
        fn SetBkMode(hdc: usize, mode: i32) -> i32;
        fn SetTextColor(hdc: usize, color: u32) -> u32;
        fn Polygon(hdc: usize, apt: *const Point, cpt: i32) -> i32;
        fn CreatePen(i_style: i32, c_width: i32, color: u32) -> usize;
    }

    /// RGB 를 Win32 `COLORREF` (`0x00BBGGRR`) 로 변환한다.
    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    /// Rust 문자열을 NULL 종료 UTF-16 벡터로 변환한다.
    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// 스플래시 창 스레드를 시작하고 창이 화면에 그려진 직후 반환한다.
    pub fn spawn_splash() -> Option<JoinHandle<()>> {
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let handle = thread::Builder::new()
            .name("mdx-splash".into())
            .spawn(move || {
                run_splash_window(ready_tx);
            })
            .ok()?;
        let _ = ready_rx.recv_timeout(std::time::Duration::from_millis(250));
        Some(handle)
    }

    /// 열려 있는 스플래시 창에 `WM_CLOSE` 메시지를 전송한다.
    pub fn signal_close() {
        let hwnd = SPLASH_HWND.load(Ordering::Acquire);
        if hwnd != 0 {
            // SAFETY: 유효한 스플래시 창 핸들에 비동기 종료 메시지를 보낸다.
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
    }

    /// 스플래시 창을 생성하고 메시지 루프를 실행한다.
    fn run_splash_window(ready_tx: mpsc::Sender<()>) {
        let class_name = to_wide("MdxSplashWindowClass");
        let title = to_wide("MDX");

        // SAFETY: Win32 창 클래스 등록 및 보더리스 팝업 창 생성
        let hwnd = unsafe {
            let h_instance = GetModuleHandleW(std::ptr::null());
            let wc = WndClassExW {
                cb_size: size_of::<WndClassExW>() as u32,
                style: 0,
                lpfn_wnd_proc: splash_wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance,
                h_icon: 0,
                h_cursor: 0,
                hbr_background: 0,
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
                h_icon_sm: 0,
            };
            RegisterClassExW(&wc);

            let screen_w = GetSystemMetrics(SM_CXSCREEN).max(SPLASH_WIDTH);
            let screen_h = GetSystemMetrics(SM_CYSCREEN).max(SPLASH_HEIGHT);
            let x = (screen_w - SPLASH_WIDTH) / 2;
            let y = (screen_h - SPLASH_HEIGHT) / 2;

            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                x,
                y,
                SPLASH_WIDTH,
                SPLASH_HEIGHT,
                0,
                0,
                h_instance,
                std::ptr::null_mut(),
            )
        };

        if hwnd == 0 {
            let _ = ready_tx.send(());
            return;
        }

        SPLASH_HWND.store(hwnd, Ordering::Release);
        // SAFETY: 창 표시 및 즉시 초기 페인트 수행
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            UpdateWindow(hwnd);
        }
        let _ = ready_tx.send(());

        // 이미 닫기 요청이 도착했다면 바로 창을 닫는다
        if CLOSE_REQUESTED.load(Ordering::Acquire) {
            // SAFETY: 현재 스레드가 소유한 창 종료
            unsafe {
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }

        let mut msg = Msg::default();
        // Win32 메시지 루프 — WM_QUIT 수신 시 종료
        loop {
            // SAFETY: 표준 Win32 메시지 펌프 호출
            let ret = unsafe { GetMessageW(&mut msg, 0, 0, 0) };
            if ret <= 0 {
                break;
            }
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        SPLASH_HWND.store(0, Ordering::Release);
    }

    /// 스플래시 창 프로시저 (`WM_PAINT` 에서 MDX 로고·문구 렌더링)
    unsafe extern "system" fn splash_wnd_proc(hwnd: usize, msg: u32, w_param: usize, l_param: isize) -> isize {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps = PaintStruct {
                    hdc: 0,
                    f_erase: 0,
                    rc_paint: Rect::default(),
                    f_restore: 0,
                    f_inc_update: 0,
                    rgb_reserved: [0; 32],
                };
                // SAFETY: WM_PAINT 처리 범위에서 BeginPaint/EndPaint 짝을 맞춘다.
                unsafe {
                    let hdc = BeginPaint(hwnd, &mut ps);
                    paint_splash_contents(hdc);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            WM_CLOSE => {
                // SAFETY: 현재 창 파괴 요청
                unsafe {
                    DestroyWindow(hwnd);
                }
                0
            }
            WM_DESTROY => {
                // SAFETY: 메시지 루프 종료
                unsafe {
                    PostQuitMessage(0);
                }
                0
            }
            _ => {
                // SAFETY: 기본 창 프로시저 위임
                unsafe { DefWindowProcW(hwnd, msg, w_param, l_param) }
            }
        }
    }

    /// GDI 로 MDX 스플래시 카드(배경, 테두리, M 배지, 제목, 로딩 안내)를 그린다.
    unsafe fn paint_splash_contents(hdc: usize) {
        // SAFETY: 호출자가 유효한 BeginPaint HDC 를 전달함
        unsafe {
            // 1) 외곽 테두리 및 어두운 네이비 카드 배경
            let border_brush = CreateSolidBrush(rgb(90, 165, 250));
            let bg_brush = CreateSolidBrush(rgb(20, 32, 62));
            let badge_brush = CreateSolidBrush(rgb(36, 78, 170));
            let accent_brush = CreateSolidBrush(rgb(90, 165, 250));
            let track_brush = CreateSolidBrush(rgb(38, 56, 98));

            let full = Rect {
                left: 0,
                top: 0,
                right: SPLASH_WIDTH,
                bottom: SPLASH_HEIGHT,
            };
            FillRect(hdc, &full, border_brush);

            let inner = Rect {
                left: 2,
                top: 2,
                right: SPLASH_WIDTH - 2,
                bottom: SPLASH_HEIGHT - 2,
            };
            FillRect(hdc, &inner, bg_brush);

            // 2) 좌측 M 로고 배지 (64x64)
            let badge = Rect {
                left: 30,
                top: 46,
                right: 98,
                bottom: 114,
            };
            FillRect(hdc, &badge, badge_brush);

            let white_brush = CreateSolidBrush(rgb(255, 255, 255));
            let white_pen = CreatePen(0, 1, rgb(255, 255, 255));
            let old_brush = SelectObject(hdc, white_brush);
            let old_pen = SelectObject(hdc, white_pen);
            let m_poly = [
                Point { x: 42, y: 100 },
                Point { x: 42, y: 60 },
                Point { x: 51, y: 60 },
                Point { x: 64, y: 80 },
                Point { x: 77, y: 60 },
                Point { x: 86, y: 60 },
                Point { x: 86, y: 100 },
                Point { x: 78, y: 100 },
                Point { x: 78, y: 74 },
                Point { x: 64, y: 94 },
                Point { x: 50, y: 74 },
                Point { x: 50, y: 100 },
            ];
            Polygon(hdc, m_poly.as_ptr(), m_poly.len() as i32);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);

            // 3) 우측 텍스트 영역 ("MDX", 부제목, 로딩 상태)
            SetBkMode(hdc, TRANSPARENT);
            let font_face = to_wide("Segoe UI");
            let title_font = CreateFontW(
                36,
                0,
                0,
                0,
                FW_BOLD,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                CLEARTYPE_QUALITY,
                0,
                font_face.as_ptr(),
            );
            let sub_font = CreateFontW(
                16,
                0,
                0,
                0,
                FW_NORMAL,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                0,
                0,
                CLEARTYPE_QUALITY,
                0,
                font_face.as_ptr(),
            );

            let old_font = SelectObject(hdc, title_font);
            SetTextColor(hdc, rgb(255, 255, 255));
            let title_txt = to_wide("MDX");
            let mut title_rc = Rect {
                left: 118,
                top: 44,
                right: SPLASH_WIDTH - 24,
                bottom: 84,
            };
            DrawTextW(hdc, title_txt.as_ptr(), -1, &mut title_rc, DT_LEFT | DT_SINGLELINE | DT_VCENTER);

            SelectObject(hdc, sub_font);
            SetTextColor(hdc, rgb(186, 206, 240));
            let sub_txt = to_wide("Text & Markdown Editor");
            let mut sub_rc = Rect {
                left: 120,
                top: 84,
                right: SPLASH_WIDTH - 24,
                bottom: 106,
            };
            DrawTextW(hdc, sub_txt.as_ptr(), -1, &mut sub_rc, DT_LEFT | DT_SINGLELINE | DT_VCENTER);

            SetTextColor(hdc, rgb(134, 174, 232));
            let load_txt = to_wide("Loading MDX...");
            let mut load_rc = Rect {
                left: 120,
                top: 110,
                right: SPLASH_WIDTH - 24,
                bottom: 130,
            };
            DrawTextW(hdc, load_txt.as_ptr(), -1, &mut load_rc, DT_LEFT | DT_SINGLELINE | DT_VCENTER);

            // 4) 하단 장식 진행 바
            let bar_track = Rect {
                left: 30,
                top: SPLASH_HEIGHT - 28,
                right: SPLASH_WIDTH - 30,
                bottom: SPLASH_HEIGHT - 22,
            };
            FillRect(hdc, &bar_track, track_brush);
            let bar_fill = Rect {
                left: 30,
                top: SPLASH_HEIGHT - 28,
                right: 170,
                bottom: SPLASH_HEIGHT - 22,
            };
            FillRect(hdc, &bar_fill, accent_brush);

            // GDI 객체 정리
            SelectObject(hdc, old_font);
            DeleteObject(title_font);
            DeleteObject(sub_font);
            DeleteObject(white_brush);
            DeleteObject(white_pen);
            DeleteObject(border_brush);
            DeleteObject(bg_brush);
            DeleteObject(badge_brush);
            DeleteObject(accent_brush);
            DeleteObject(track_brush);
        }
    }
}

#[cfg(target_os = "linux")]
mod platform_impl {
    use core::ffi::{c_char, c_int, c_uint, c_ulong, c_void};
    use std::sync::atomic::Ordering;
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;

    use super::{CLOSE_REQUESTED, SPLASH_HEIGHT, SPLASH_WIDTH};

    /// `dlopen` 즉시 심볼 해석 + 로컬 가시성 플래그
    const RTLD_NOW: c_int = 2;

    /// X11 `XSetWindowAttributes` 오버라이드 리다이렉트 마스크
    const CW_BACK_PIXEL: c_ulong = 1 << 1;
    const CW_BORDER_PIXEL: c_ulong = 1 << 3;
    const CW_OVERRIDE_REDIRECT: c_ulong = 1 << 9;

    /// 최소 X11 `XSetWindowAttributes` 구조체 (Linux x86-64 ABI 기준)
    #[repr(C)]
    #[derive(Default)]
    struct XSetWindowAttributes {
        background_pixmap: c_ulong,
        background_pixel: c_ulong,
        border_pixmap: c_ulong,
        border_pixel: c_ulong,
        bit_gravity: c_int,
        win_gravity: c_int,
        backing_store: c_int,
        backing_planes: c_ulong,
        backing_pixel: c_ulong,
        save_under: c_int,
        event_mask: isize,
        do_not_propagate_mask: isize,
        override_redirect: c_int,
        colormap: c_ulong,
        cursor: c_ulong,
    }

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    /// Linux X11 보더리스 스플래시 창을 별도 스레드에서 시도한다. (X11 미사용 시 생략)
    pub fn spawn_splash() -> Option<JoinHandle<()>> {
        std::env::var_os("DISPLAY")?;
        let (ready_tx, ready_rx) = mpsc::channel::<()>();
        let handle = thread::Builder::new()
            .name("mdx-splash".into())
            .spawn(move || {
                run_x11_splash(ready_tx);
            })
            .ok()?;
        let _ = ready_rx.recv_timeout(Duration::from_millis(150));
        Some(handle)
    }

    /// 닫기 플래그는 상위 `CLOSE_REQUESTED` 로 공유되므로 별도 신호 불필요
    pub fn signal_close() {}

    /// `libX11.so.6` 을 런타임 `dlopen` 하여 경량 보더리스 스플래시 창을 띄운다.
    fn run_x11_splash(ready_tx: mpsc::Sender<()>) {
        // SAFETY: libX11.so.6 동적 로드 후 표준 X11 함수 포인터를 조회한다.
        unsafe {
            let x11 = dlopen(c"libX11.so.6".as_ptr(), RTLD_NOW);
            if x11.is_null() {
                let _ = ready_tx.send(());
                return;
            }

            type XOpenDisplayFn = unsafe extern "C" fn(*const c_char) -> *mut c_void;
            type XCloseDisplayFn = unsafe extern "C" fn(*mut c_void) -> c_int;
            type XDefaultScreenFn = unsafe extern "C" fn(*mut c_void) -> c_int;
            type XRootWindowFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong;
            type XDisplayWidthFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
            type XDisplayHeightFn = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
            type XCreateWindowFn = unsafe extern "C" fn(
                *mut c_void,
                c_ulong,
                c_int,
                c_int,
                c_uint,
                c_uint,
                c_uint,
                c_int,
                c_uint,
                *mut c_void,
                c_ulong,
                *mut XSetWindowAttributes,
            ) -> c_ulong;
            type XMapRaisedFn = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
            type XDestroyWindowFn = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
            type XDefaultGCFn = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
            type XSetForegroundFn = unsafe extern "C" fn(*mut c_void, *mut c_void, c_ulong) -> c_int;
            type XDrawStringFn =
                unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void, c_int, c_int, *const c_char, c_int) -> c_int;
            type XFillRectangleFn =
                unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_void, c_int, c_int, c_uint, c_uint) -> c_int;
            type XFlushFn = unsafe extern "C" fn(*mut c_void) -> c_int;

            macro_rules! load_sym {
                ($name:literal, $ty:ty) => {{
                    let ptr = dlsym(x11, $name.as_ptr());
                    if ptr.is_null() {
                        dlclose(x11);
                        let _ = ready_tx.send(());
                        return;
                    }
                    core::mem::transmute::<*mut c_void, $ty>(ptr)
                }};
            }

            let x_open_display = load_sym!(c"XOpenDisplay", XOpenDisplayFn);
            let x_close_display = load_sym!(c"XCloseDisplay", XCloseDisplayFn);
            let x_default_screen = load_sym!(c"XDefaultScreen", XDefaultScreenFn);
            let x_root_window = load_sym!(c"XRootWindow", XRootWindowFn);
            let x_display_width = load_sym!(c"XDisplayWidth", XDisplayWidthFn);
            let x_display_height = load_sym!(c"XDisplayHeight", XDisplayHeightFn);
            let x_create_window = load_sym!(c"XCreateWindow", XCreateWindowFn);
            let x_map_raised = load_sym!(c"XMapRaised", XMapRaisedFn);
            let x_destroy_window = load_sym!(c"XDestroyWindow", XDestroyWindowFn);
            let x_default_gc = load_sym!(c"XDefaultGC", XDefaultGCFn);
            let x_set_foreground = load_sym!(c"XSetForeground", XSetForegroundFn);
            let x_draw_string = load_sym!(c"XDrawString", XDrawStringFn);
            let x_fill_rect = load_sym!(c"XFillRectangle", XFillRectangleFn);
            let x_flush = load_sym!(c"XFlush", XFlushFn);

            let dpy = x_open_display(std::ptr::null());
            if dpy.is_null() {
                dlclose(x11);
                let _ = ready_tx.send(());
                return;
            }

            let screen = x_default_screen(dpy);
            let root = x_root_window(dpy, screen);
            let sw = x_display_width(dpy, screen).max(SPLASH_WIDTH);
            let sh = x_display_height(dpy, screen).max(SPLASH_HEIGHT);
            let x = (sw - SPLASH_WIDTH) / 2;
            let y = (sh - SPLASH_HEIGHT) / 2;

            let mut attrs = XSetWindowAttributes {
                background_pixel: 0x0014_203E,
                border_pixel: 0x005A_A5FA,
                override_redirect: 1,
                ..Default::default()
            };
            let win = x_create_window(
                dpy,
                root,
                x,
                y,
                SPLASH_WIDTH as c_uint,
                SPLASH_HEIGHT as c_uint,
                2,
                0,
                1,
                std::ptr::null_mut(),
                CW_BACK_PIXEL | CW_BORDER_PIXEL | CW_OVERRIDE_REDIRECT,
                &mut attrs,
            );
            x_map_raised(dpy, win);

            let gc = x_default_gc(dpy, screen);
            x_set_foreground(dpy, gc, 0x0024_4EAA);
            x_fill_rect(dpy, win, gc, 28, 46, 68, 68);
            x_set_foreground(dpy, gc, 0x00FF_FFFF);
            let title = c"MDX - Text & Markdown Editor";
            x_draw_string(dpy, win, gc, 118, 76, title.as_ptr(), title.to_bytes().len() as c_int);
            let msg = c"Loading MDX...";
            x_draw_string(dpy, win, gc, 118, 102, msg.as_ptr(), msg.to_bytes().len() as c_int);
            x_set_foreground(dpy, gc, 0x005A_A5FA);
            x_fill_rect(dpy, win, gc, 28, SPLASH_HEIGHT - 26, 150, 6);
            x_flush(dpy);
            let _ = ready_tx.send(());

            // 본체 초기화 완료 신호까지 짧은 주기로 대기
            while !CLOSE_REQUESTED.load(Ordering::Acquire) {
                thread::sleep(Duration::from_millis(20));
            }

            x_destroy_window(dpy, win);
            x_flush(dpy);
            x_close_display(dpy);
            dlclose(x11);
        }
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform_impl {
    use std::thread::JoinHandle;

    /// 기타 OS 에서는 스플래시 없이 바로 진행
    pub fn spawn_splash() -> Option<JoinHandle<()>> {
        None
    }

    /// 기타 OS 에서는 별도 동작 없음
    pub fn signal_close() {}
}
