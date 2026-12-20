//! `mdx_app` — MDX 에디터 주 구현 동적 라이브러리 (`mdx_app.dll` / `libmdx_app.so`).
//!
//! 경량 런처(`mdx` / `mdx.exe`)가 실행 파일과 동일 경로에서 이 라이브러리를 동적 로드한 뒤
//! [`mdx_entry`] C ABI 진입점을 호출한다. (PLAN.md Phase 12 / HISTORY.md D-17)

pub mod app;
pub mod assoc;
pub mod document;
pub mod editor_widget;
pub mod ext_ui;
pub mod fonts;
pub mod git_ui;
pub mod linux_assoc;
pub mod markdown_view;
pub mod native_ui;
pub mod notices;
pub mod platform;
pub mod print_bridge;
pub mod recovery;
pub mod settings_ui;
pub mod state;
#[cfg(windows)]
pub mod win_assoc;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;
use mdx_core::config::{AppConfig, AppPaths, RendererPreference};
use mdx_core::encoding::DetectOptions;
use mdx_core::file_info;
use mdx_core::ipc::{self, IpcEndpoint, IpcRequest};
use mdx_git::status::UntrackedChanges;
use serde_json::json;

/// 동적 라이브러리 C ABI 진입점 심볼 이름
pub const MDX_ENTRY_SYMBOL: &str = "mdx_entry";

/// 사용법 안내 문구
const USAGE: &str = "\
사용법:
  mdx [파일 또는 폴더...]           MDX 에디터 GUI 실행
  mdx --renderer <glow|wgpu>       렌더러 지정 실행 (기본: glow, 실패 시 wgpu 전환)
  mdx --measure-mem [초]           GUI 창을 잠시 띄워 메모리 실측 후 종료
  mdx --bench-large [MB]           대용량 파일(기본 1024MB) 메모리 회귀 측정
  mdx --info <파일...>             파일 정보 출력 (용량, 줄 수, 캐릭터셋, 줄바꿈, 언어)
  mdx --git-status [폴더]          git 상태 출력 (VS Code 와 같은 그룹 분류)
  mdx --headless-mcp               GUI 없이 로컬 IPC/MCP 서버만 헤드리스 모드로 실행
  mdx --version                    버전 출력
  mdx --help                       이 도움말 출력";

/// 런처가 C ABI 로 전달하는 스플래시 종료 콜백 함수 타입
pub type SplashCloseCallback = extern "C" fn();

/// 런처(`mdx`)가 동적 라이브러리를 로드한 뒤 호출하는 C ABI 진입점.
///
/// - `on_gui_ready`: 메인 창 준비 완료(또는 즉시 종료 직전) 시 런처 스플래시를 닫기 위한 콜백.
/// - 반환값: 프로세스 종료 코드 (`0` = 성공, `1` = 실패).
#[unsafe(no_mangle)]
pub extern "C" fn mdx_entry(on_gui_ready: Option<SplashCloseCallback>) -> i32 {
    let result = std::panic::catch_unwind(|| {
        let args: Vec<String> = std::env::args().skip(1).collect();
        run_with_args(&args, on_gui_ready)
    });
    match result {
        Ok(code) => code,
        Err(_) => {
            if let Some(cb) = on_gui_ready {
                cb();
            }
            eprintln!("[mdx] 내부 패닉으로 비정상 종료되었습니다.");
            1
        }
    }
}

/// 명령줄 인자 배열을 해석해 CLI / 헤드리스 / GUI 모드를 실행한다.
pub fn run_with_args(args: &[String], on_gui_ready: Option<SplashCloseCallback>) -> i32 {
    if is_cli_mode(args) {
        platform::attach_parent_console_if_needed();
        // CLI 모드에서는 스플래시가 떠 있더라도 즉시 닫는다
        if let Some(cb) = on_gui_ready {
            cb();
        }
    }

    match args.first().map(String::as_str) {
        Some("--help" | "-h") => {
            println!("{USAGE}");
            0
        }
        Some("--version" | "-V") => {
            println!("{} {}", mdx_core::APP_NAME, mdx_core::APP_VERSION);
            0
        }
        Some("--info") => print_file_info(&args[1..]),
        Some("--git-status") => print_git_status(args.get(1).map(PathBuf::from)),
        Some("--bench-large") => run_large_file_benchmark(
            args.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1024),
        ),
        Some("--headless-mcp") => run_headless_mcp(),
        _ => run_gui(args, on_gui_ready),
    }
}

/// 콘솔 출력을 기대하는 CLI 명령인지 판별한다.
pub fn is_cli_mode(args: &[String]) -> bool {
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

/// 스플래시 종료 콜백을 최대 한 번만 호출하기 위한 보조 래퍼
#[derive(Clone)]
struct OnceSplashCloser {
    callback: Option<SplashCloseCallback>,
    closed: Arc<AtomicBool>,
}

impl OnceSplashCloser {
    /// 콜백 래퍼를 생성한다.
    fn new(callback: Option<SplashCloseCallback>) -> Self {
        OnceSplashCloser {
            callback,
            closed: Arc::new(AtomicBool::new(false)),
        }
    }

    /// 아직 닫히지 않았다면 스플래시 종료 콜백을 1회 호출한다.
    fn close_once(&self) {
        if !self.closed.swap(true, Ordering::AcqRel)
            && let Some(cb) = self.callback
        {
            cb();
        }
    }
}

/// GUI 실행 (단일 인스턴스 확인 + 렌더러 폴백 + 스플래시 종료 통지)
fn run_gui(args: &[String], on_gui_ready: Option<SplashCloseCallback>) -> i32 {
    let splash_closer = OnceSplashCloser::new(on_gui_ready);
    let paths_cfg = AppPaths::resolve();
    let cfg = AppConfig::load_or_default(&paths_cfg.config_file).unwrap_or_default();
    let mut renderer = cfg.renderer;
    let mut measure_secs: Option<f32> = None;
    let mut open_paths: Vec<PathBuf> = Vec::new();
    let mut i = 0usize;

    // CLI 인자 파싱
    while i < args.len() {
        match args[i].as_str() {
            "--renderer" => {
                if let Some(val) = args.get(i + 1) {
                    renderer = match val.as_str() {
                        "glow" => RendererPreference::Glow,
                        "wgpu" => RendererPreference::Wgpu,
                        _ => RendererPreference::Auto,
                    };
                    i += 2;
                    continue;
                }
            }
            "--measure-mem" => {
                let secs = args.get(i + 1).and_then(|s| s.parse::<f32>().ok()).unwrap_or(1.0);
                measure_secs = Some(secs);
                if args.get(i + 1).and_then(|s| s.parse::<f32>().ok()).is_some() {
                    i += 2;
                    continue;
                }
            }
            arg if !arg.starts_with('-') => {
                open_paths.push(PathBuf::from(arg));
            }
            _ => {}
        }
        i += 1;
    }

    // 1.16 단일 인스턴스: 이미 실행 중인 창이 있으면 IPC 로 경로를 전달하고 종료
    if measure_secs.is_none() {
        let abs_paths: Vec<String> = open_paths
            .iter()
            .map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone()).display().to_string())
            .collect();
        let req = IpcRequest {
            method: "app.openPaths".into(),
            params: json!({ "paths": abs_paths }),
        };
        if let Ok(resp) = ipc::send_request(&IpcEndpoint::default_for_user(), &req)
            && resp.ok
        {
            splash_closer.close_once();
            return 0;
        }
    }

    let candidates = match renderer {
        RendererPreference::Auto => vec![eframe::Renderer::Glow, eframe::Renderer::Wgpu],
        RendererPreference::Glow => vec![eframe::Renderer::Glow],
        RendererPreference::Wgpu => vec![eframe::Renderer::Wgpu],
    };

    let mut last_err = None;
    // 기본 렌더러(glow) 실패 시 대체 렌더러(wgpu)로 자동 재시도한다
    for chosen in candidates {
        let mut options = eframe::NativeOptions {
            renderer: chosen,
            viewport: egui::ViewportBuilder::default()
                .with_inner_size([1180.0, 760.0])
                .with_title(format!("{} {}", mdx_core::APP_NAME, mdx_core::APP_VERSION)),
            ..Default::default()
        };
        if measure_secs.is_some() {
            options.persist_window = false;
        }
        let renderer_name = match chosen {
            eframe::Renderer::Glow => "glow",
            eframe::Renderer::Wgpu => "wgpu",
        };
        let initial = open_paths.clone();
        let closer_for_app = splash_closer.clone();
        match eframe::run_native(
            "MDX",
            options,
            Box::new(move |cc| {
                let app = app::MdxApp::new(cc, initial, renderer_name, measure_secs);
                // 메인 GUI 초기화가 끝났으므로 로딩 스플래시 창을 닫는다
                closer_for_app.close_once();
                Ok(Box::new(app))
            }),
        ) {
            Ok(()) => {
                splash_closer.close_once();
                return 0;
            }
            Err(err) => {
                eprintln!("[mdx] {renderer_name} 렌더러 초기화 실패: {err}");
                last_err = Some(err);
            }
        }
    }

    splash_closer.close_once();
    if let Some(err) = last_err {
        eprintln!("[mdx] GUI 실행 실패: {err}");
    }
    1
}

/// `--info`: 각 파일의 상태 표시줄 정보를 출력한다.
fn print_file_info(paths: &[String]) -> i32 {
    if paths.is_empty() {
        eprintln!("--info 뒤에 파일 경로를 지정하세요.");
        return 1;
    }
    let mut ok = true;
    let locale = platform::system_locale();
    let region_hint = platform::region_hint_from_locale(locale.as_deref());
    // 지정된 파일마다 정보 수집
    for p in paths {
        match file_info::inspect_file(
            Path::new(p),
            DetectOptions {
                region_hint: region_hint.map(str::as_bytes),
            },
        ) {
            Ok(info) => println!("{p}: {}", info.status_text()),
            Err(e) => {
                eprintln!("{p}: 읽기 실패 - {e}");
                ok = false;
            }
        }
    }
    if ok { 0 } else { 1 }
}

/// `--git-status`: 저장소 상태를 그룹별로 출력한다.
fn print_git_status(dir: Option<PathBuf>) -> i32 {
    let dir = dir.unwrap_or_else(|| PathBuf::from("."));
    let result = mdx_git::GitCli::discover().and_then(|git| {
        let root = git.repository_root(&dir)?;
        let entries = git.status(&root)?;
        Ok((git, root, entries))
    });
    match result {
        Ok((git, root, entries)) => {
            println!("{} / 저장소: {}", git.version().unwrap_or_default(), root.display());
            if entries.is_empty() {
                println!("변경 사항 없음");
            }
            // 항목별 그룹/상태 출력
            for entry in &entries {
                for (group, status) in entry.classify(UntrackedChanges::Mixed) {
                    println!("{group:?}\t{status:?}\t{}", entry.path);
                }
            }
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// `--bench-large`: 지정 크기(기본 1024MB = 1GB)의 임시 파일을 만들고 열기/인덱싱/스크롤/편집/스트리밍 저장 중 메모리가 512MB 이하인지 검증한다. (Phase 3.7)
fn run_large_file_benchmark(size_mb: u64) -> i32 {
    use std::fs::File;
    use std::io::{BufWriter, Write};
    use std::time::Instant;

    use mdx_core::buffer::{PieceTable, Position, TextBuffer};
    use mdx_core::encoding::Charset;
    use mdx_core::large_file::{BlockCachedSource, stream_find_in_buffer, stream_save_piece_table};
    use mdx_core::memory::{BudgetKind, BudgetTracker};
    use mdx_core::search::SearchOptions;

    let total_start = Instant::now();
    let dir = std::env::temp_dir().join(format!("mdx-bench-large-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("임시 폴더 생성 실패: {e}");
        return 1;
    }
    let src_path = dir.join("input.txt");
    let out_path = dir.join("saved.txt");
    let target_bytes = size_mb * 1024 * 1024;

    // 1) 임시 대용량 UTF-8(한글 포함) 파일 생성
    {
        let f = match File::create(&src_path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("임시 파일 생성 실패: {e}");
                return 1;
            }
        };
        let mut w = BufWriter::with_capacity(1024 * 1024, f);
        let line = b"0123456789 ABCDEFGHIJKLMNOPQRSTUVWXYZ mdx-large-benchmark \xED\x95\x9C\xEA\xB8\x80 \xED\x85\x8C\xEC\x8A\xA4\xED\x8A\xB8 line\n";
        let mut written = 0u64;
        // 목표 바이트 크기에 도달할 때까지 반복 기록
        while written < target_bytes {
            if w.write_all(line).is_err() {
                break;
            }
            written += line.len() as u64;
        }
        let _ = w.flush();
    }

    let mut peak_private_mb = 0.0f64;
    let mut peak_ws_mb = 0.0f64;
    let mut sample_mem = |stage: &str| {
        if let Some(m) = platform::current_process_memory() {
            let p = m.private_bytes as f64 / (1024.0 * 1024.0);
            let w = m.working_set_bytes as f64 / (1024.0 * 1024.0);
            peak_private_mb = peak_private_mb.max(p);
            peak_ws_mb = peak_ws_mb.max(w);
            println!("[bench:{stage}] private_mb={p:.2} working_set_mb={w:.2}");
        }
    };

    // 2) 블록 캐시 모드로 열기 + 백그라운드 희소 줄 인덱싱 대기
    let block_budget = Arc::new(BudgetTracker::new(BudgetKind::LargeFileBlocks));
    let src = match BlockCachedSource::open_utf8(&src_path, Arc::clone(&block_budget)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("열기 실패: {e}");
            let _ = std::fs::remove_dir_all(&dir);
            return 1;
        }
    };
    let mut pt = PieceTable::from_source(Box::new(src));
    pt.set_undo_budget(Arc::new(BudgetTracker::new(BudgetKind::Undo)));
    sample_mem("open");

    // 백그라운드 희소 줄 인덱스 생성 완료 대기
    while !pt.sync_background_index() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let lines = pt.len_lines().unwrap_or(0);
    sample_mem("indexed");

    // 3) 처음/중간/끝 줄 스크롤 읽기 + 편집 + 스트리밍 검색
    let mut line_buf = String::new();
    for ratio in [0u64, 25, 50, 75, 99] {
        let l = (lines.saturating_sub(1)) * ratio / 100;
        line_buf.clear();
        let _ = pt.read_line(l, &mut line_buf);
    }
    sample_mem("scroll");

    if let Ok(mid_off) = pt.offset_of(Position {
        line: lines / 2,
        column: 0,
    }) {
        let _ = pt.insert(mid_off, "BENCH_INSERT ");
    }
    let _ = stream_find_in_buffer(
        &pt,
        &SearchOptions {
            query: "BENCH_INSERT".into(),
            ..Default::default()
        },
        0,
        5,
    );
    sample_mem("edit_and_find");

    // 4) 스트리밍 저장
    if let Err(e) = stream_save_piece_table(&pt, &out_path, Charset::Utf8, false) {
        eprintln!("스트리밍 저장 실패: {e}");
        let _ = std::fs::remove_dir_all(&dir);
        return 1;
    }
    sample_mem("stream_save");

    drop(pt);
    let _ = std::fs::remove_dir_all(&dir);
    println!(
        "bench_done size_mb={size_mb} lines={lines} elapsed_s={:.2} peak_private_mb={peak_private_mb:.2} peak_working_set_mb={peak_ws_mb:.2}",
        total_start.elapsed().as_secs_f64()
    );
    if peak_private_mb <= 512.0 && peak_ws_mb <= 512.0 {
        0
    } else {
        eprintln!("메모리 상한 512MB 초과!");
        1
    }
}

/// 화면이 없는 모드에서 처리할 수 없는 대화상자 요청을 지운다.
fn clear_dialog_requests(st: &mut state::AppState) {
    st.request_open_file_dialog = false;
    st.request_open_folder_dialog = false;
    st.request_save_as_dialog = false;
    st.request_save_encoding_dialog = None;
    st.request_print_preview = false;
    st.request_clone_url = None;
}

/// GUI 없이 로컬 IPC 서버만 띄워 UI 불필요 커맨드를 처리하는 헤드리스 MCP 모드 (PLAN.md 9.6)
fn run_headless_mcp() -> i32 {
    use std::sync::Mutex;

    use mdx_core::ipc::{IpcResponse, IpcServer};
    use serde_json::Value;

    let mut state = state::AppState::new(false);
    git_ui::refresh_git_repo(&mut state);
    let shared_state = Arc::new(Mutex::new(state));
    let mut registry = state::build_command_registry();
    if let Ok(mut st) = shared_state.lock() {
        ext_ui::reload_extensions(&mut st, Some(&mut registry));
    }
    let registry = Arc::new(registry);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_clone = Arc::clone(&stop_flag);
    let (pump_state, pump_registry) = (Arc::clone(&shared_state), Arc::clone(&registry));

    let endpoint = IpcEndpoint::default_for_user();
    let mut server = match IpcServer::start(endpoint, move |req: IpcRequest| match req.method.as_str() {
        "app.openPaths" => {
            let paths: Vec<PathBuf> = req
                .params
                .get("paths")
                .and_then(Value::as_array)
                .map(|arr| arr.iter().filter_map(Value::as_str).map(PathBuf::from).collect())
                .unwrap_or_default();
            let Ok(mut st) = shared_state.lock() else {
                return IpcResponse::failure("내부 상태 잠금 실패");
            };
            // 요청된 모든 경로를 순차적으로 연다
            for p in paths {
                if let Err(e) = st.open_path(&p) {
                    return IpcResponse::failure(e);
                }
            }
            IpcResponse::success(json!({ "opened": true }))
        }
        "mcp.listCommands" => {
            let metas: Vec<_> = registry.list().cloned().collect();
            IpcResponse::success(json!({ "commands": metas }))
        }
        "mcp.callCommand" => {
            let Some(id) = req.params.get("id").and_then(Value::as_str) else {
                return IpcResponse::failure("id 가 필요합니다");
            };
            let args = req.params.get("args").cloned().unwrap_or(json!({}));
            let Ok(mut st) = shared_state.lock() else {
                return IpcResponse::failure("내부 상태 잠금 실패");
            };
            match registry.execute(&mut st, id, args) {
                Ok(val) => {
                    // 헤드리스 모드에서 GUI 파일 다이얼로그가 필요한 명령은 거부한다 (9.6)
                    if st.request_open_file_dialog
                        || st.request_open_folder_dialog
                        || st.request_save_as_dialog
                        || st.request_save_encoding_dialog.is_some()
                        || st.request_print_preview
                        || st.request_clone_url.is_some()
                    {
                        clear_dialog_requests(&mut st);
                        return IpcResponse::failure(
                            "헤드리스 모드에서는 대화상자 대신 경로(path/targetDir) 인자를 직접 전달해야 합니다",
                        );
                    }
                    if let Some(Some(pdf_path)) = st.request_export_pdf.take() {
                        let st_ref = &mut *st;
                        if let Some(tab) = st_ref.tabs.get(st_ref.active_tab) {
                            let (setup, pages) = print_bridge::build_print_pages(
                                tab,
                                &st_ref.syntax_engine,
                                &mut st_ref.image_cache,
                                &mut st_ref.mermaid_cache,
                            );
                            if let Err(e) = mdx_print::pdf::PdfPrintBackend::export_to_file(
                                &tab.title, &setup, &pages, &pdf_path,
                            ) {
                                return IpcResponse::failure(e.to_string());
                            }
                            return IpcResponse::success(
                                json!({ "pdfPath": pdf_path.display().to_string(), "pages": pages.len() }),
                            );
                        }
                    } else if st.request_export_pdf.take().is_some() {
                        return IpcResponse::failure("헤드리스 모드에서는 PDF 저장 path 인자가 필요합니다");
                    }
                    IpcResponse::success(val)
                }
                Err(e) => IpcResponse::failure(e.to_string()),
            }
        }
        "mcp.listResources" => {
            let Ok(st) = shared_state.lock() else {
                return IpcResponse::failure("내부 상태 잠금 실패");
            };
            IpcResponse::success(json!({ "resources": st.list_mcp_resources() }))
        }
        "mcp.readResource" => {
            let Some(uri) = req.params.get("uri").and_then(Value::as_str) else {
                return IpcResponse::failure("uri 가 필요합니다");
            };
            let Ok(st) = shared_state.lock() else {
                return IpcResponse::failure("내부 상태 잠금 실패");
            };
            match st.read_mcp_resource(uri) {
                Ok(contents) => IpcResponse::success(json!({ "contents": contents })),
                Err(e) => IpcResponse::failure(e),
            }
        }
        "app.shutdown" => {
            stop_clone.store(true, Ordering::Release);
            IpcResponse::success(json!({ "shuttingDown": true }))
        }
        _ => IpcResponse::failure(format!("알 수 없는 IPC 메서드: {}", req.method)),
    }) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("헤드리스 IPC 서버 시작 실패: {e}");
            return 1;
        }
    };

    // 종료 신호가 올 때까지 헤드리스 서버를 유지한다
    while !stop_flag.load(Ordering::Acquire) {
        std::thread::sleep(std::time::Duration::from_millis(100));
        // GUI 의 프레임 대신 여기서 네이티브 플러그인의 요청을 처리한다 (21.4)
        if let Ok(mut st) = pump_state.lock()
            && ext_ui::pump_native_plugins(&mut st, &pump_registry)
        {
            clear_dialog_requests(&mut st);
        }
    }
    server.stop();
    0
}
