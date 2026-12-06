//! 플랫폼별 프린터 직접 출력 백엔드 (PLAN.md 7.5 Windows GDI, 7.6 Linux CUPS).

use crate::page::PageSetup;
use crate::scene::PrintPage;
use crate::PrintError;

/// 인쇄 대화상자를 띄워 물리 프린터로 페이지를 출력한다. (Windows: GDI, Linux: CUPS `lp`)
pub fn print_pages(title: &str, setup: &PageSetup, pages: &[PrintPage]) -> Result<(), PrintError> {
    if pages.is_empty() {
        return Err(PrintError::Backend("인쇄할 페이지가 없습니다".into()));
    }
    #[cfg(windows)]
    {
        windows_gdi::print_with_dialog(title, setup, pages)
    }
    #[cfg(not(windows))]
    {
        linux_cups::print_via_lp(title, setup, pages)
    }
}

/// 사용 가능한 프린터 목록을 조회한다. (Linux CUPS 대화상자/상태 확인용)
pub fn list_printers() -> Vec<String> {
    #[cfg(windows)]
    {
        Vec::new()
    }
    #[cfg(not(windows))]
    {
        linux_cups::list_lp_printers()
    }
}

/// Linux: 특정 프린터와 매수를 지정해 CUPS(`lp`) 로 출력한다.
#[cfg(not(windows))]
pub fn print_pages_linux_with_options(
    title: &str,
    setup: &PageSetup,
    pages: &[PrintPage],
    printer: Option<&str>,
    copies: u32,
) -> Result<(), PrintError> {
    linux_cups::print_via_lp_opts(title, setup, pages, printer, copies)
}

#[cfg(windows)]
mod windows_gdi {
    use core::ffi::c_void;

    use crate::page::PageSetup;
    use crate::scene::{PrintColor, PrintDrawCmd, PrintPage};
    use crate::PrintError;

    const PD_RETURNDC: u32 = 0x0000_0100;
    const PD_NOPAGENUMS: u32 = 0x0000_0008;
    const PD_NOSELECTION: u32 = 0x0000_0004;
    const PD_USEDEVMODECOPIESANDCOLLATE: u32 = 0x0004_0000;
    const LOGPIXELSX: i32 = 88;
    const LOGPIXELSY: i32 = 90;
    const MM_ANISOTROPIC: i32 = 8;
    const TRANSPARENT_BK: i32 = 1;
    const FW_NORMAL: i32 = 400;
    const FW_BOLD: i32 = 700;
    const DEFAULT_CHARSET: u32 = 1;
    const DIB_RGB_COLORS: u32 = 0;
    const SRCCOPY: u32 = 0x00CC_0020;

    #[repr(C)]
    struct PrintDlgW {
        l_struct_size: u32,
        hwnd_owner: isize,
        h_dev_mode: isize,
        h_dev_names: isize,
        h_dc: isize,
        flags: u32,
        n_from_page: u16,
        n_to_page: u16,
        n_min_page: u16,
        n_max_page: u16,
        n_copies: u16,
        h_instance: isize,
        l_cust_data: isize,
        lpfn_print_hook: *const c_void,
        lpfn_setup_hook: *const c_void,
        lp_print_template_name: *const u16,
        lp_setup_template_name: *const u16,
        h_print_template: isize,
        h_setup_template: isize,
    }

    #[repr(C)]
    struct DocInfoW {
        cb_size: i32,
        lpsz_doc_name: *const u16,
        lpsz_output: *const u16,
        lpsz_datatype: *const u16,
        fw_type: u32,
    }

    #[repr(C)]
    struct BitmapInfoHeader {
        bi_size: u32,
        bi_width: i32,
        bi_height: i32,
        bi_planes: u16,
        bi_bit_count: u16,
        bi_compression: u32,
        bi_size_image: u32,
        bi_x_pels_per_meter: i32,
        bi_y_pels_per_meter: i32,
        bi_clr_used: u32,
        bi_clr_important: u32,
    }

    #[link(name = "comdlg32")]
    unsafe extern "system" {
        fn PrintDlgW(lppd: *mut PrintDlgW) -> i32;
        fn CommDlgExtendedError() -> u32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn StartDocW(hdc: isize, lpdi: *const DocInfoW) -> i32;
        fn EndDoc(hdc: isize) -> i32;
        fn StartPage(hdc: isize) -> i32;
        fn EndPage(hdc: isize) -> i32;
        fn DeleteDC(hdc: isize) -> i32;
        fn GetDeviceCaps(hdc: isize, index: i32) -> i32;
        fn SetMapMode(hdc: isize, mode: i32) -> i32;
        fn SetWindowExtEx(hdc: isize, x: i32, y: i32, lpsz: *mut c_void) -> i32;
        fn SetViewportExtEx(hdc: isize, x: i32, y: i32, lpsz: *mut c_void) -> i32;
        fn SetBkMode(hdc: isize, mode: i32) -> i32;
        fn SetTextColor(hdc: isize, color: u32) -> u32;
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
        ) -> isize;
        fn CreatePen(i_style: i32, c_width: i32, color: u32) -> isize;
        fn CreateSolidBrush(color: u32) -> isize;
        fn GetStockObject(i: i32) -> isize;
        fn SelectObject(hdc: isize, h: isize) -> isize;
        fn DeleteObject(ho: isize) -> i32;
        fn TextOutW(hdc: isize, x: i32, y: i32, lp_string: *const u16, c: i32) -> i32;
        fn MoveToEx(hdc: isize, x: i32, y: i32, lppt: *mut c_void) -> i32;
        fn LineTo(hdc: isize, x: i32, y: i32) -> i32;
        fn Rectangle(hdc: isize, left: i32, top: i32, right: i32, bottom: i32) -> i32;
        fn StretchDIBits(
            hdc: isize,
            x_dest: i32,
            y_dest: i32,
            dest_width: i32,
            dest_height: i32,
            x_src: i32,
            y_src: i32,
            src_width: i32,
            src_height: i32,
            lp_bits: *const c_void,
            lpbmi: *const BitmapInfoHeader,
            i_usage: u32,
            rop: u32,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalFree(h_mem: isize) -> isize;
    }

    /// Windows `COLORREF` (0x00BBGGRR)
    fn colorref(c: PrintColor) -> u32 {
        (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
    }

    /// Windows 네이티브 인쇄 대화상자 + GDI 벡터/이미지 출력
    pub fn print_with_dialog(title: &str, setup: &PageSetup, pages: &[PrintPage]) -> Result<(), PrintError> {
        let mut pd = PrintDlgW {
            l_struct_size: size_of::<PrintDlgW>() as u32,
            hwnd_owner: 0,
            h_dev_mode: 0,
            h_dev_names: 0,
            h_dc: 0,
            flags: PD_RETURNDC | PD_NOPAGENUMS | PD_NOSELECTION | PD_USEDEVMODECOPIESANDCOLLATE,
            n_from_page: 1,
            n_to_page: pages.len() as u16,
            n_min_page: 1,
            n_max_page: pages.len() as u16,
            n_copies: 1,
            h_instance: 0,
            l_cust_data: 0,
            lpfn_print_hook: std::ptr::null(),
            lpfn_setup_hook: std::ptr::null(),
            lp_print_template_name: std::ptr::null(),
            lp_setup_template_name: std::ptr::null(),
            h_print_template: 0,
            h_setup_template: 0,
        };

        // SAFETY: PrintDlgW 구조체 크기를 정확히 기입해 호출한다.
        let ok = unsafe { PrintDlgW(&mut pd) };
        if pd.h_dev_mode != 0 {
            unsafe { GlobalFree(pd.h_dev_mode); }
        }
        if pd.h_dev_names != 0 {
            unsafe { GlobalFree(pd.h_dev_names); }
        }
        if ok == 0 {
            let err = unsafe { CommDlgExtendedError() };
            if err == 0 {
                return Err(PrintError::Cancelled);
            }
            return Err(PrintError::Backend(format!("인쇄 대화상자 오류 (코드 0x{err:X})")));
        }

        let hdc = pd.h_dc;
        if hdc == 0 {
            return Err(PrintError::NoPrinter);
        }

        let doc_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let di = DocInfoW {
            cb_size: size_of::<DocInfoW>() as i32,
            lpsz_doc_name: doc_title.as_ptr(),
            lpsz_output: std::ptr::null(),
            lpsz_datatype: std::ptr::null(),
            fw_type: 0,
        };

        // SAFETY: 유효한 프린터 DC 에 대해 문서 인쇄 작업을 시작한다.
        let job_id = unsafe { StartDocW(hdc, &di) };
        if job_id <= 0 {
            unsafe { DeleteDC(hdc); }
            return Err(PrintError::Backend("StartDocW 실패".into()));
        }

        // 논리 좌표를 pt × 10 단위(0.1pt) 로 설정해 소수점 정밀도를 확보
        const SCALE: f32 = 10.0;
        let dpi_x = unsafe { GetDeviceCaps(hdc, LOGPIXELSX) }.max(72);
        let dpi_y = unsafe { GetDeviceCaps(hdc, LOGPIXELSY) }.max(72);
        let win_w = (setup.width_pt() * SCALE).round() as i32;
        let win_h = (setup.height_pt() * SCALE).round() as i32;
        let dev_w = (setup.width_pt() / 72.0 * dpi_x as f32).round() as i32;
        let dev_h = (setup.height_pt() / 72.0 * dpi_y as f32).round() as i32;

        let face_prop: Vec<u16> = "Malgun Gothic\0".encode_utf16().collect();
        let face_mono: Vec<u16> = "Consolas\0".encode_utf16().collect();
        // NULL_BRUSH = 5, NULL_PEN = 8
        let null_brush = unsafe { GetStockObject(5) };
        let null_pen = unsafe { GetStockObject(8) };

        for page in pages {
            if unsafe { StartPage(hdc) } <= 0 {
                unsafe {
                    EndDoc(hdc);
                    DeleteDC(hdc);
                }
                return Err(PrintError::Backend("StartPage 실패".into()));
            }
            unsafe {
                SetMapMode(hdc, MM_ANISOTROPIC);
                SetWindowExtEx(hdc, win_w, win_h, std::ptr::null_mut());
                SetViewportExtEx(hdc, dev_w, dev_h, std::ptr::null_mut());
                SetBkMode(hdc, TRANSPARENT_BK);
            }

            // 페이지 내 그리기 명령을 GDI 로 출력
            for cmd in &page.cmds {
                match cmd {
                    PrintDrawCmd::Rect { x, y, w, h, fill, stroke } => {
                        let brush = fill.map(|c| unsafe { CreateSolidBrush(colorref(c)) }).unwrap_or(0);
                        let pen = stroke
                            .map(|(c, sw)| unsafe { CreatePen(0, (sw * SCALE).round().max(1.0) as i32, colorref(c)) })
                            .unwrap_or(0);
                        let old_b = unsafe { SelectObject(hdc, if brush != 0 { brush } else { null_brush }) };
                        let old_p = unsafe { SelectObject(hdc, if pen != 0 { pen } else { null_pen }) };
                        unsafe {
                            Rectangle(
                                hdc,
                                (*x * SCALE).round() as i32,
                                (*y * SCALE).round() as i32,
                                ((*x + *w) * SCALE).round() as i32,
                                ((*y + *h) * SCALE).round() as i32,
                            );
                            SelectObject(hdc, old_b);
                            SelectObject(hdc, old_p);
                            if brush != 0 { DeleteObject(brush); }
                            if pen != 0 { DeleteObject(pen); }
                        }
                    }
                    PrintDrawCmd::Line { x1, y1, x2, y2, color, width } => {
                        let pen = unsafe { CreatePen(0, (*width * SCALE).round().max(1.0) as i32, colorref(*color)) };
                        let old_p = unsafe { SelectObject(hdc, pen) };
                        unsafe {
                            MoveToEx(hdc, (*x1 * SCALE).round() as i32, (*y1 * SCALE).round() as i32, std::ptr::null_mut());
                            LineTo(hdc, (*x2 * SCALE).round() as i32, (*y2 * SCALE).round() as i32);
                            SelectObject(hdc, old_p);
                            DeleteObject(pen);
                        }
                    }
                    PrintDrawCmd::Text { x, y, font_size, bold, italic, monospace, color, text } => {
                        let face = if *monospace { face_mono.as_ptr() } else { face_prop.as_ptr() };
                        let hfont = unsafe {
                            CreateFontW(
                                -((*font_size * SCALE).round() as i32),
                                0,
                                0,
                                0,
                                if *bold { FW_BOLD } else { FW_NORMAL },
                                u32::from(*italic),
                                0,
                                0,
                                DEFAULT_CHARSET,
                                0,
                                0,
                                4,
                                0,
                                face,
                            )
                        };
                        let old_f = unsafe { SelectObject(hdc, hfont) };
                        unsafe { SetTextColor(hdc, colorref(*color)); }
                        let wide: Vec<u16> = text.encode_utf16().collect();
                        unsafe {
                            TextOutW(
                                hdc,
                                (*x * SCALE).round() as i32,
                                (*y * SCALE).round() as i32,
                                wide.as_ptr(),
                                wide.len() as i32,
                            );
                            SelectObject(hdc, old_f);
                            DeleteObject(hfont);
                        }
                    }
                    PrintDrawCmd::ImagePng { x, y, w, h, png_bytes } => {
                        if let Ok(dyn_img) = image::load_from_memory(png_bytes) {
                            let rgba = dyn_img.to_rgba8();
                            let (iw, ih) = rgba.dimensions();
                            let mut bgra = rgba.into_raw();
                            for px in bgra.as_chunks_mut::<4>().0 {
                                px.swap(0, 2);
                            }
                            let bmi = BitmapInfoHeader {
                                bi_size: size_of::<BitmapInfoHeader>() as u32,
                                bi_width: iw as i32,
                                // 음수 높이는 top-down DIB
                                bi_height: -(ih as i32),
                                bi_planes: 1,
                                bi_bit_count: 32,
                                bi_compression: 0,
                                bi_size_image: bgra.len() as u32,
                                bi_x_pels_per_meter: 0,
                                bi_y_pels_per_meter: 0,
                                bi_clr_used: 0,
                                bi_clr_important: 0,
                            };
                            unsafe {
                                StretchDIBits(
                                    hdc,
                                    (*x * SCALE).round() as i32,
                                    (*y * SCALE).round() as i32,
                                    (*w * SCALE).round() as i32,
                                    (*h * SCALE).round() as i32,
                                    0,
                                    0,
                                    iw as i32,
                                    ih as i32,
                                    bgra.as_ptr().cast(),
                                    &bmi,
                                    DIB_RGB_COLORS,
                                    SRCCOPY,
                                );
                            }
                        }
                    }
                }
            }

            unsafe { EndPage(hdc); }
        }

        unsafe {
            EndDoc(hdc);
            DeleteDC(hdc);
        }
        Ok(())
    }
}

#[cfg(not(windows))]
mod linux_cups {
    use std::process::Command;

    use crate::page::PageSetup;
    use crate::pdf::PdfPrintBackend;
    use crate::scene::PrintPage;
    use crate::PrintError;

    /// `lpstat -p` 출력에서 사용 가능한 CUPS 프린터 이름 목록을 읽는다.
    pub fn list_lp_printers() -> Vec<String> {
        let Ok(out) = Command::new("lpstat").arg("-p").output() else {
            return Vec::new();
        };
        if !out.status.success() {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("printer ")?;
                rest.split_whitespace().next().map(str::to_string)
            })
            .collect()
    }

    /// 기본 프린터로 1부 인쇄
    pub fn print_via_lp(title: &str, setup: &PageSetup, pages: &[PrintPage]) -> Result<(), PrintError> {
        print_via_lp_opts(title, setup, pages, None, 1)
    }

    /// 지정 프린터와 매수로 PDF 를 생성해 `lp` 로 전송한다. (PLAN.md 7.6)
    pub fn print_via_lp_opts(
        title: &str,
        setup: &PageSetup,
        pages: &[PrintPage],
        printer: Option<&str>,
        copies: u32,
    ) -> Result<(), PrintError> {
        let tmp_pdf = std::env::temp_dir().join(format!("mdx-print-{}.pdf", std::process::id()));
        PdfPrintBackend::export_to_file(title, setup, pages, &tmp_pdf)?;

        let mut cmd = Command::new("lp");
        cmd.arg("-t").arg(title);
        if copies > 1 {
            cmd.arg("-n").arg(copies.to_string());
        }
        if let Some(p) = printer
            && !p.trim().is_empty()
        {
            cmd.arg("-d").arg(p.trim());
        }
        cmd.arg(&tmp_pdf);

        let output = cmd.output();
        let _ = std::fs::remove_file(&tmp_pdf);

        match output {
            Ok(out) if out.status.success() => Ok(()),
            Ok(out) => Err(PrintError::Backend(
                String::from_utf8_lossy(&out.stderr).trim().to_string(),
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(PrintError::NoPrinter),
            Err(e) => Err(PrintError::Io(e)),
        }
    }
}
