//! `mdx` — MDX 에디터 초경량 실행 런처 (PLAN.md Phase 12 / HISTORY.md D-17).
//!
//! 무거운 GUI·문법 강조·Mermaid·PDF·WASM 의존성을 전혀 링크하지 않아 실행 파일 크기를 최소화하고,
//! GUI 실행 시에는 즉시 네이티브 스플래시 이미지를 표시한 뒤 동일 경로의 주 구현 동적 라이브러리
//! (`mdx_app.dll` / `libmdx_app.so`)를 런타임에 동적 로드해 실행한다.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod loader;
mod splash;

use std::path::PathBuf;
use std::process::ExitCode;

/// 콘솔 출력을 기대하는 CLI / 헤드리스 실행인지 판별한다.
fn is_cli_or_headless_mode(args: &[String]) -> bool {
    matches!(
        args.first().map(String::as_str),
        Some(
            "--help"
                | "-h"
                | "--version"
                | "-V"
                | "--info"
                | "--git-status"
                | "--measure-mem"
                | "--bench-large"
                | "--headless-mcp"
        )
    )
}

/// 런처 메인 진입점
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli_mode = is_cli_or_headless_mode(&args);
    if cli_mode {
        attach_parent_console_if_needed();
    }

    // 1) GUI 모드라면 동적 라이브러리 로딩을 시작하기 전에 스플래시 창을 즉시 띄운다
    let splash_guard = if cli_mode { None } else { Some(splash::SplashGuard::show()) };

    // 2) 실행 파일과 동일 경로의 주 구현 동적 라이브러리 경로 계산 및 로드
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("mdx"));
    let lib_path = loader::resolve_library_path(&exe_path);
    let lib = match loader::LoadedAppLibrary::load(&lib_path) {
        Ok(l) => l,
        Err(err) => {
            if let Some(guard) = splash_guard {
                guard.close();
            }
            report_launch_error(&err, cli_mode);
            return ExitCode::FAILURE;
        }
    };

    // 3) 주 구현 진입점 호출 (본체 GUI 초기화 완료 시 콜백으로 스플래시 창 자동 종료)
    let cb = if splash_guard.is_some() {
        Some(splash::close_splash_callback as extern "C" fn())
    } else {
        None
    };
    let exit_code = lib.invoke(cb);
    if let Some(guard) = splash_guard {
        guard.close();
    }
    // 네이티브 플러그인 등 아직 돌고 있는 스레드가 본체 코드를 쓸 수 있으므로 내리지 않고 프로세스 종료에 맡긴다
    std::mem::forget(lib);
    if exit_code == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Windows 릴리스 서브시스템에서 CLI 명령 실행 시 부모 콘솔에 연결한다.
#[cfg(windows)]
fn attach_parent_console_if_needed() {
    /// 부모 프로세스 콘솔 ID 상수
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    // SAFETY: 콘솔 없는 GUI 실행에서 실패할 수 있으며 무시해도 안전하다.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// 비 Windows 환경에서는 부모 콘솔 연결이 불필요하다.
#[cfg(not(windows))]
fn attach_parent_console_if_needed() {}

/// 라이브러리 로딩 실패 등 치명적 런처 오류를 출력(GUI 모드에서는 메시지 상자 포함)한다.
fn report_launch_error(message: &str, cli_mode: bool) {
    eprintln!("[mdx] {message}");
    #[cfg(windows)]
    if !cli_mode {
        /// 오류 아이콘 메시지 상자 플래그 (`MB_OK | MB_ICONERROR`)
        const MB_OK_ERROR: u32 = 0x0000_0010;
        #[link(name = "user32")]
        unsafe extern "system" {
            fn MessageBoxW(hwnd: usize, lp_text: *const u16, lp_caption: *const u16, u_type: u32) -> i32;
        }
        let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
        let caption: Vec<u16> = "MDX 실행 오류".encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: NULL 종료 UTF-16 문자열로 표준 오류 메시지 상자를 띄운다.
        unsafe {
            MessageBoxW(0, text.as_ptr(), caption.as_ptr(), MB_OK_ERROR);
        }
    }
    #[cfg(not(windows))]
    let _ = cli_mode;
}
