//! MDX 메인 GUI 애플리케이션 (Phase 1 & Phase 2).

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, ColorImage, Key, RichText, Stroke, TextureHandle, TextureOptions, Ui};
use mdx_core::buffer::{Position, Selection, TextBuffer};
use mdx_core::command::{CommandRegistry, ids};
use mdx_core::encoding::{self, Charset};
use mdx_core::ipc::{IpcEndpoint, IpcRequest, IpcResponse, IpcServer};
use mdx_core::language::all_languages;
use mdx_core::lines::LineEnding;
use mdx_core::theme::ThemePreference;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use serde_json::{Value, json};

use crate::document::DocBanner;
use crate::editor_widget::{EditorDrawOptions, show_editor};
use crate::fonts::{
    apply_egui_theme, choose_initial_font_family, configure_fonts, discover_available_fonts, to_color32,
};
use crate::markdown_view::{MarkdownAction, show_markdown_view};
use crate::platform;
use crate::print_bridge::{PrintPreviewState, build_print_pages, show_print_preview_modal};
use crate::state::{
    AppState, EncodingPickerMode, FileTreeNode, McpConfirmRequest, PendingModal, SidebarTab, build_command_registry,
};

/// 파일 툴바 아이콘의 래스터 크기 (고해상도 화면에서도 선명도 유지)
const TOOLBAR_ICON_RASTER_SIZE: u32 = 48;

/// 파일 툴바에 사용할 Google Material Icons SVG
const TOOLBAR_NEW_SVG: &str =
    include_str!("../../../assets/images/note_add_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg");
const TOOLBAR_SAVE_SVG: &str =
    include_str!("../../../assets/images/save_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg");
const TOOLBAR_SAVE_AS_SVG: &str =
    include_str!("../../../assets/images/save_as_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg");
const TOOLBAR_OPEN_SVG: &str =
    include_str!("../../../assets/images/folder_open_24dp_E3E3E3_FILL0_wght400_GRAD0_opsz24.svg");

/// 파일 툴바에 한 번만 로드하는 아이콘 텍스처 묶음
#[derive(Clone)]
struct ToolbarIconSet {
    new: TextureHandle,
    save: TextureHandle,
    save_as: TextureHandle,
    open: TextureHandle,
}

impl ToolbarIconSet {
    /// 제공된 SVG 를 egui 텍스처로 변환한다.
    fn load(ctx: &egui::Context) -> Result<Self, String> {
        Ok(Self {
            new: load_toolbar_icon_texture(ctx, "toolbar_new", TOOLBAR_NEW_SVG)?,
            save: load_toolbar_icon_texture(ctx, "toolbar_save", TOOLBAR_SAVE_SVG)?,
            save_as: load_toolbar_icon_texture(ctx, "toolbar_save_as", TOOLBAR_SAVE_AS_SVG)?,
            open: load_toolbar_icon_texture(ctx, "toolbar_open", TOOLBAR_OPEN_SVG)?,
        })
    }
}

/// IPC 를 통해 기존 창에 전달되는 이벤트
pub enum IpcUiEvent {
    /// 파일/폴더 열기 (단일 인스턴스 1.16)
    OpenPaths(Vec<PathBuf>),
    /// 커맨드 실행 (Phase 9 공용 기반)
    RunCommand {
        id: String,
        args: Value,
        from_mcp: bool,
        reply: mpsc::Sender<Result<Value, String>>,
    },
    /// 등록된 커맨드 메타 목록 조회 (Phase 9 공용 기반)
    ListCommands {
        reply: mpsc::Sender<Vec<mdx_core::command::CommandMeta>>,
    },
    /// MCP 리소스 목록 조회 (`9.5`)
    ListResources {
        reply: mpsc::Sender<Vec<Value>>,
    },
    /// MCP 리소스 본문 조회 (`9.5`)
    ReadResource {
        uri: String,
        reply: mpsc::Sender<Result<Vec<Value>, String>>,
    },
}

/// `eframe::App` 구현체
pub struct MdxApp {
    pub state: AppState,
    pub registry: CommandRegistry<AppState>,
    watcher: Option<RecommendedWatcher>,
    watched_paths: Vec<PathBuf>,
    last_disk_poll: Instant,
    ipc_rx: Receiver<IpcUiEvent>,
    _ipc_server: Option<IpcServer>,
    measure_secs: Option<f32>,
    started: Instant,
    measured_printed: bool,
    renderer_name: &'static str,
    print_preview: PrintPreviewState,
    /// 메뉴 아래 파일 툴바 아이콘 텍스처 (첫 렌더링 시 1회 로드)
    toolbar_icons: Option<ToolbarIconSet>,
    /// SVG 로딩 실패 시 매 프레임 반복 알림/파싱하지 않도록 하는 플래그
    toolbar_icons_attempted: bool,
}

impl MdxApp {
    /// 애플리케이션 초기화 (폰트, 테마, 커맨드 레지스트리, IPC 서버, 파일 감시)
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        initial_paths: Vec<PathBuf>,
        renderer_name: &'static str,
        measure_secs: Option<f32>,
    ) -> Self {
        let os_dark = cc
            .egui_ctx
            .input(|i| i.raw.system_theme)
            .map(|t| t == egui::Theme::Dark)
            .unwrap_or(false);

        let mut state = AppState::new(os_dark);
        let first_run = !state.paths.config_file.exists();
        let system_locale = crate::platform::system_locale();
        if state.config.memo_enabled {
            match state.restore_memos() {
                Ok((count, warnings)) => {
                    if count > 0 {
                        state.notify(state.i18n.format("memo_restored", &[("count", &count.to_string())]));
                    }
                    if !warnings.is_empty() {
                        state.notify(format!("{} {}", state.i18n.get("memo_restore_warning"), warnings.join(" | ")));
                    }
                }
                Err(error) => state.notify(state.i18n.format("memo_restore_failed", &[("error", &error)])),
            }
        }
        let bundled_fonts = crate::settings_ui::bundled_fonts_dir();
        let user_fonts = Some(state.paths.config_dir.join("fonts"));
        if first_run {
            state.available_fonts = Some(discover_available_fonts(bundled_fonts.as_deref(), user_fonts.as_deref()));
            if let Some(selected) =
                choose_initial_font_family(true, system_locale.as_deref(), None, state.available_fonts.as_deref().unwrap())
            {
                state.config.font_family = selected;
            }
            // 설정 파일 자체를 최초 실행 판정 표지로 사용해 다음 실행에서 사용자 글꼴을 절대 덮어쓰지 않는다.
            if let Err(error) = state.config.save(&state.paths.config_file) {
                state.notify(format!("최초 실행 글꼴 설정 저장 실패: {error}"));
            }
        }
        if let Some(warn) = configure_fonts(
            &cc.egui_ctx,
            bundled_fonts.as_deref(),
            user_fonts.as_deref(),
            state.config.font_family.as_deref(),
            state.available_fonts.as_deref(),
        ) {
            state.notify(warn);
        }
        apply_egui_theme(&cc.egui_ctx, state.active_theme(), state.config.font_size);

        // 명령줄 인자로 전달된 파일/폴더 열기
        for p in initial_paths {
            if let Err(err) = state.open_path(&p) {
                state.notify(format!("열기 실패 ({}): {err}", p.display()));
            }
        }

        let mut registry = build_command_registry();
        crate::ext_ui::reload_extensions(&mut state, Some(&mut registry));
        // 확장이 기여한 커스텀 테마가 로드되었을 수 있으므로 첫 프레임 전에 한 번 더 적용한다 (23.2)
        apply_egui_theme(&cc.egui_ctx, state.active_theme(), state.config.font_size);
        state.theme_dirty = false;
        // 네이티브 플러그인의 작업 스레드가 화면 갱신을 요청하면 다음 프레임을 그린다 (21.3)
        let plugin_wakeup = cc.egui_ctx.clone();
        state.ext.waker.set_callback(move || plugin_wakeup.request_repaint());

        // 파일 감시자(1.15) 초기화
        let watch_tx = state.watch_tx.clone();
        let watcher = notify::recommended_watcher(move |res: Result<notify::Event, notify::Error>| {
            if let Ok(ev) = res {
                for p in ev.paths {
                    let _ = watch_tx.send(p);
                }
            }
        })
        .ok();

        // 단일 인스턴스 및 Phase 9 MCP 공용 IPC 서버 시작 (1.16)
        let (ipc_tx, ipc_rx) = mpsc::channel::<IpcUiEvent>();
        let ctx_wakeup = cc.egui_ctx.clone();
        let ipc_server = if measure_secs.is_none() {
            IpcServer::start(IpcEndpoint::default_for_user(), move |req: IpcRequest| {
                handle_ipc_request(&ipc_tx, &ctx_wakeup, req)
            })
            .ok()
        } else {
            None
        };

        let mut app = MdxApp {
            state,
            registry,
            watcher,
            watched_paths: Vec::new(),
            last_disk_poll: Instant::now(),
            ipc_rx,
            _ipc_server: ipc_server,
            measure_secs,
            started: Instant::now(),
            measured_printed: false,
            renderer_name,
            print_preview: PrintPreviewState::default(),
            toolbar_icons: None,
            toolbar_icons_attempted: false,
        };
        app.sync_watched_files();
        crate::git_ui::refresh_git_repo(&mut app.state);
        app
    }

    /// 커맨드 ID 실행
    fn run_command(&mut self, id: &str, args: Value) {
        match self.registry.execute(&mut self.state, id, args) {
            Ok(_) => {}
            Err(err) => self.state.notify(format!("{err}")),
        }
        // WASM 확장에서 예약한 후속 커맨드가 있으면 순차 실행 (10.3)
        let queued = std::mem::take(&mut self.state.ext_queued_commands);
        for (qid, qargs) in queued {
            if let Err(err) = self.registry.execute(&mut self.state, &qid, qargs) {
                self.state.notify(format!("{err}"));
            }
        }
        self.process_deferred_dialogs();
    }

    /// 커맨드가 요청한 네이티브 파일 다이얼로그 실행
    fn process_deferred_dialogs(&mut self) {
        if self.state.request_open_file_dialog {
            self.state.request_open_file_dialog = false;
            if let Some(files) = rfd::FileDialog::new().pick_files() {
                for f in files {
                    if let Err(e) = self.state.open_path(&f) {
                        self.state.notify(e);
                    }
                }
                self.sync_watched_files();
            }
        }
        if self.state.request_open_folder_dialog {
            self.state.request_open_folder_dialog = false;
            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                self.state.open_folder(dir);
                self.sync_watched_files();
            }
        }
        if let Some(url) = self.state.request_clone_url.take()
            && let Some(dir) = rfd::FileDialog::new().pick_folder()
            && let Ok(cli) = crate::git_ui::resolve_git_cli(&self.state.config)
        {
            match cli.clone_repo(&url, &dir) {
                Ok(_) => {
                    self.state.open_folder(dir);
                    self.sync_watched_files();
                    self.state.notify(format!("저장소 복제 완료: {url}"));
                }
                Err(e) => self.state.notify(format!("저장소 복제 실패: {e}")),
            }
        }
        if self.state.request_save_as_dialog {
            self.state.request_save_as_dialog = false;
            let default_name = self
                .state
                .current_tab()
                .map(|t| t.title.clone())
                .unwrap_or_else(|| "untitled.txt".to_string());
            if let Some(path) = rfd::FileDialog::new().set_file_name(&default_name).save_file() {
                let charset = self.state.current_tab().map(|t| t.charset).unwrap_or(Charset::Utf8);
                if let Err(e) = self.state.save_tab_to_path(self.state.active_tab, &path, charset, false) {
                    self.state.notify(e);
                }
                self.sync_watched_files();
            }
        }
        if let Some(charset) = self.state.request_save_encoding_dialog.take() {
            let default_name = self
                .state
                .current_tab()
                .map(|t| t.title.clone())
                .unwrap_or_else(|| "untitled.txt".to_string());
            if let Some(path) = rfd::FileDialog::new().set_file_name(&default_name).save_file() {
                if let Err(e) = self.state.save_tab_to_path(self.state.active_tab, &path, charset, false) {
                    self.state.notify(e);
                }
                self.sync_watched_files();
            }
        }
        if self.state.request_print_preview {
            self.state.request_print_preview = false;
            if let Some(tab) = self.state.tabs.get(self.state.active_tab) {
                let (setup, pages) = build_print_pages(
                    tab,
                    &self.state.syntax_engine,
                    &mut self.state.image_cache,
                    &mut self.state.mermaid_cache,
                );
                self.print_preview.reset_for(tab.title.clone(), setup, pages);
            }
        }
        if let Some(opt_path) = self.state.request_export_pdf.take()
            && let Some(tab) = self.state.tabs.get(self.state.active_tab)
        {
            let target = opt_path.or_else(|| {
                let suggested = format!("{}.pdf", tab.title.trim_end_matches(".md"));
                rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(&suggested).save_file()
            });
            if let Some(pdf_path) = target {
                let (setup, pages) = build_print_pages(
                    tab,
                    &self.state.syntax_engine,
                    &mut self.state.image_cache,
                    &mut self.state.mermaid_cache,
                );
                match mdx_print::pdf::PdfPrintBackend::export_to_file(&tab.title, &setup, &pages, &pdf_path) {
                    Ok(()) => self.state.notify(format!("PDF 저장 완료: {}", pdf_path.display())),
                    Err(e) => self.state.notify(format!("PDF 저장 실패: {e}")),
                }
            }
        }
    }

    /// 열린 탭들의 파일 감시 목록과 `.git` 감시 경로를 최신화한다. (1.15, 8.2)
    fn sync_watched_files(&mut self) {
        let Some(watcher) = &mut self.watcher else { return };
        let mut desired: Vec<PathBuf> = self.state.tabs.iter().filter_map(|t| t.path.clone()).collect();
        if let Some(git_dir) = &self.state.git.git_dir {
            for sub in ["index", "HEAD"] {
                let p = git_dir.join(sub);
                if p.exists() {
                    desired.push(p);
                }
            }
        }
        for old in &self.watched_paths {
            if !desired.contains(old) {
                let _ = watcher.unwatch(old);
            }
        }
        for p in &desired {
            if !self.watched_paths.contains(p) {
                let _ = watcher.watch(p, RecursiveMode::NonRecursive);
            }
        }
        self.watched_paths = desired;
    }

    /// 백그라운드 이벤트(IPC, 파일 감시, 폴더 검색) 처리
    fn poll_background_events(&mut self, ctx: &egui::Context) {
        // 1) IPC 이벤트 (단일 인스턴스 열기, MCP 명령)
        while let Ok(ev) = self.ipc_rx.try_recv() {
            match ev {
                IpcUiEvent::OpenPaths(paths) => {
                    for p in paths {
                        if let Err(e) = self.state.open_path(&p) {
                            self.state.notify(e);
                        }
                    }
                    self.sync_watched_files();
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                IpcUiEvent::RunCommand { id, args, from_mcp, reply } => {
                    let is_destructive = self
                        .registry
                        .get(&id)
                        .is_some_and(|m| m.kind == mdx_core::command::CommandKind::Destructive);
                    if from_mcp && self.state.config.mcp_confirm_destructive && is_destructive {
                        if self.state.pending_mcp_confirm.is_some() {
                            let _ = reply.send(Err("이전 MCP 확인 창이 아직 열려 있습니다".into()));
                        } else {
                            let title = self
                                .registry
                                .get(&id)
                                .map(|m| m.title.clone())
                                .unwrap_or_else(|| id.clone());
                            self.state.pending_mcp_confirm = Some(McpConfirmRequest {
                                command_id: id,
                                title,
                                args,
                                reply,
                            });
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    } else {
                        let res = self.registry.execute(&mut self.state, &id, args).map_err(|e| e.to_string());
                        self.process_deferred_dialogs();
                        let _ = reply.send(res);
                    }
                }
                IpcUiEvent::ListCommands { reply } => {
                    let metas: Vec<_> = self.registry.list().cloned().collect();
                    let _ = reply.send(metas);
                }
                IpcUiEvent::ListResources { reply } => {
                    let _ = reply.send(self.state.list_mcp_resources());
                }
                IpcUiEvent::ReadResource { uri, reply } => {
                    let _ = reply.send(self.state.read_mcp_resource(&uri));
                }
            }
        }

        // 2) 외부 파일 변경 감시 이벤트(notify + 2초 폴백 폴링) 및 대용량 인덱스 동기화
        for tab in &mut self.state.tabs {
            if tab.buffer.sync_background_index() && tab.is_large_file && tab.buffer.len_lines().is_some() {
                // 백그라운드 줄 계산이 방금 끝났다면 상태 표시줄이 갱신된다
            }
        }
        let mut changed_paths = Vec::new();
        while let Ok(p) = self.state.watch_rx.try_recv() {
            if let Some(git_dir) = &self.state.git.git_dir
                && p.starts_with(git_dir)
            {
                self.state.git.pending_refresh_at = Some(Instant::now());
            }
            changed_paths.push(p);
        }
        crate::git_ui::poll_git_background(&mut self.state);
        crate::git_ui::refresh_active_gutter_marks(&mut self.state);
        let poll_due = self.last_disk_poll.elapsed() > Duration::from_secs(2);
        if poll_due {
            self.last_disk_poll = Instant::now();
        }
        if !changed_paths.is_empty() || poll_due {
            for tab in &mut self.state.tabs {
                if let Some(tp) = &tab.path
                    && (poll_due || changed_paths.iter().any(|cp| cp == tp))
                {
                    tab.check_external_change();
                }
            }
        }

        // 3) 폴더 검색 결과 수신
        self.state.poll_folder_search();

        // 4) 네이티브 플러그인의 갱신 요청과 예약한 커맨드 (21.4)
        if crate::ext_ui::pump_native_plugins(&mut self.state, &self.registry) {
            self.process_deferred_dialogs();
            self.sync_watched_files();
        }
    }

    /// 메인 창에 드롭된 파일은 새 탭으로, 폴더는 작업 영역으로 연다. (20.1)
    fn handle_dropped_files(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if !paths.is_empty() && self.state.open_dropped_paths(&paths) {
            self.sync_watched_files();
            // 드롭 직후에는 끌어 온 쪽 창에 포커스가 남아 있으므로 바로 편집할 수 있게 가져온다
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    /// 전역 키보드 단축키 처리 (부록 A + 사용자/확장 단축키 10.2)
    fn handle_global_shortcuts(&mut self, ctx: &egui::Context) {
        // 사용자 config.keybindings / 활성 확장 단축키 먼저 확인
        if let Some(custom_cmd) = crate::ext_ui::match_custom_shortcut(ctx, &self.state) {
            self.run_command(&custom_cmd, json!({}));
            return;
        }
        let mut triggered: Option<(&'static str, Value)> = None;
        let mut close_overlays = false;
        let mut cycle_tab: Option<isize> = None;
        // 입력창(찾기, 우측 사이드바 등)에서 누른 실행 취소는 문서가 아니라 그 입력창의 것이다
        let typing_elsewhere = ctx.text_edit_focused();
        let has_right_sidebar = !self.state.ext.sidebar_views.is_empty();

        ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            let shift = i.modifiers.shift;

            // Ctrl+K 이후 O 코드 단축키 (폴더 열기)
            if self.state.chord_ctrl_k {
                if i.key_pressed(Key::O) {
                    triggered = Some((ids::FILE_OPEN_FOLDER, json!({})));
                    self.state.chord_ctrl_k = false;
                    return;
                } else if !i.events.is_empty() && i.key_pressed(Key::Escape) {
                    self.state.chord_ctrl_k = false;
                }
            }

            if i.key_pressed(Key::Escape) {
                close_overlays = true;
                return;
            }
            if ctrl && i.key_pressed(Key::K) {
                self.state.chord_ctrl_k = true;
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::B) {
                // 화면을 제공하는 확장이 없으면 아무 일도 하지 않는다
                if has_right_sidebar {
                    triggered = Some((ids::VIEW_TOGGLE_RIGHT_SIDEBAR, json!({})));
                }
            } else if ctrl && typing_elsewhere && (i.key_pressed(Key::Z) || i.key_pressed(Key::Y)) {
                // 입력창이 처리한다
            } else if ctrl && shift && i.key_pressed(Key::P) {
                triggered = Some((ids::WORKBENCH_COMMAND_PALETTE, json!({})));
            } else if ctrl && shift && i.key_pressed(Key::S) {
                triggered = Some((ids::FILE_SAVE_AS, json!({})));
            } else if ctrl && shift && i.key_pressed(Key::Z) {
                triggered = Some((ids::EDIT_REDO, json!({})));
            } else if ctrl && shift && i.key_pressed(Key::F) {
                triggered = Some((ids::EDIT_FIND_IN_FILES, json!({})));
            } else if ctrl && shift && i.key_pressed(Key::V) {
                triggered = Some((ids::MARKDOWN_TOGGLE_MODE, json!({})));
            } else if ctrl && shift && i.key_pressed(Key::G) {
                self.state.sidebar_open = true;
                self.state.sidebar_tab = SidebarTab::Git;
            } else if ctrl && i.key_pressed(Key::N) {
                triggered = Some((ids::FILE_NEW, json!({})));
            } else if ctrl && i.key_pressed(Key::O) {
                triggered = Some((ids::FILE_OPEN, json!({})));
            } else if ctrl && i.key_pressed(Key::S) {
                triggered = Some((ids::FILE_SAVE, json!({})));
            } else if ctrl && i.key_pressed(Key::W) {
                triggered = Some((ids::FILE_CLOSE, json!({})));
            } else if ctrl && i.key_pressed(Key::Z) {
                triggered = Some((ids::EDIT_UNDO, json!({})));
            } else if ctrl && i.key_pressed(Key::Y) {
                triggered = Some((ids::EDIT_REDO, json!({})));
            } else if ctrl && i.key_pressed(Key::F) {
                triggered = Some((ids::EDIT_FIND, json!({})));
            } else if ctrl && i.key_pressed(Key::H) {
                triggered = Some((ids::EDIT_REPLACE, json!({})));
            } else if ctrl && i.key_pressed(Key::G) {
                triggered = Some((ids::EDIT_GOTO_LINE, json!({})));
            } else if ctrl && i.key_pressed(Key::B) {
                triggered = Some((ids::VIEW_TOGGLE_SIDEBAR, json!({})));
            } else if ctrl && i.key_pressed(Key::P) {
                triggered = Some((ids::MARKDOWN_PRINT, json!({})));
            } else if ctrl && i.key_pressed(Key::Tab) {
                cycle_tab = Some(if shift { -1 } else { 1 });
            }
        });

        if close_overlays {
            self.state.command_palette_open = false;
            self.state.goto_line_open = false;
            self.state.find_bar.open = false;
            self.state.encoding_picker_mode = None;
            self.state.language_picker_open = false;
            self.state.chord_ctrl_k = false;
        }
        if let Some(dir) = cycle_tab && !self.state.tabs.is_empty() {
            let len = self.state.tabs.len() as isize;
            self.state.active_tab = (self.state.active_tab as isize + dir).rem_euclid(len) as usize;
        }
        if let Some((cmd, args)) = triggered {
            self.run_command(cmd, args);
        }
    }
}

impl eframe::App for MdxApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // OS 다크 모드 감지 반영
        if let Some(sys_theme) = ctx.input(|i| i.raw.system_theme) {
            let is_dark = sys_theme == egui::Theme::Dark;
            if is_dark != self.state.os_dark {
                self.state.os_dark = is_dark;
                self.state.theme_dirty = true;
            }
        }
        if self.state.font_dirty {
            let bundled_fonts = crate::settings_ui::bundled_fonts_dir();
            let user_fonts = Some(self.state.paths.config_dir.join("fonts"));
            if let Some(warn) = configure_fonts(
                &ctx,
                bundled_fonts.as_deref(),
                user_fonts.as_deref(),
                self.state.config.font_family.as_deref(),
                self.state.available_fonts.as_deref(),
            ) {
                self.state.notify(warn);
            }
            self.state.font_dirty = false;
        }
        if self.state.theme_dirty {
            apply_egui_theme(&ctx, self.state.active_theme(), self.state.config.font_size);
            self.state.theme_dirty = false;
        }

        self.poll_background_events(&ctx);
        self.state.expire_notification();
        self.handle_dropped_files(&ctx);

        // 창 닫기 요청 시 저장되지 않은 탭 확인 (1.8)
        if ctx.input(|i| i.viewport().close_requested()) && !self.state.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.state.needs_save_prompt_on_quit() {
                self.state.pending_modal = Some(PendingModal::Quit);
            } else {
                match self.state.persist_memos_for_exit() {
                    Ok(_) => {
                        self.state.allow_close = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Err(error) => {
                        self.state.pending_modal = Some(PendingModal::RecoveryFailure { error });
                    }
                }
            }
        }

        // 창 제목 갱신
        if let Some(tab) = self.state.current_tab() {
            let dirty = if tab.buffer.is_dirty() { "* " } else { "" };
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                "{dirty}{} — {}",
                tab.title, mdx_core::APP_NAME
            )));
        }

        self.handle_global_shortcuts(&ctx);

        // 메뉴와 파일 툴바는 글꼴 크기가 바뀌어도 같은 높이를 유지한다.
        let top_bar_height = (ui.text_style_height(&egui::TextStyle::Body) + 8.0)
            .max(ui.spacing().interact_size.y + 4.0);

        // 1) 상단 메뉴 바
        egui::Panel::top("mdx_menubar")
            .exact_size(top_bar_height)
            .show(ui, |ui| {
                self.draw_menu_bar(ui);
            });

        // 2) 파일 툴바 (메뉴 바로 아래 전체 폭, 17.2)
        egui::Panel::top("mdx_file_toolbar")
            .exact_size(top_bar_height)
            .show(ui, |ui| {
                self.draw_file_toolbar(ui);
            });

        // 3) 열린 파일 탭 줄 (사이드바 위까지 창 전체 폭 사용, 17.1)
        egui::Panel::top("mdx_tabbar")
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                self.draw_tab_bar(ui);
            });

        // 4) 하단 상태 표시줄 (1.6)
        egui::Panel::bottom("mdx_statusbar").show(ui, |ui| {
            self.draw_status_bar(ui);
        });

        // 5) 좌측 사이드바 (1.17 파일 트리 / 1.18 폴더 전체 검색)
        if self.state.sidebar_open {
            egui::Panel::left("mdx_sidebar")
                .default_size(250.0)
                .min_size(180.0)
                .show(ui, |ui| {
                    self.draw_sidebar(ui);
                });
        }

        // 6) 우측 사이드바 (네이티브 플러그인 화면, 21.3)
        self.draw_right_sidebar(ui);

        // 7) 중앙 영역 (배너 + 찾기/바꾸기 + 편집기)
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(to_color32(self.state.active_theme().ui.background)))
            .show(ui, |ui| {
                self.draw_active_banner(ui);
                if self.state.find_bar.open {
                    self.draw_find_bar(ui);
                }
                self.draw_main_editor(ui);
            });

        // 8) 팝업/모달 창
        self.draw_modals(&ctx);

        // 프레임 도중(보기 메뉴·별도 설정 창·커맨드 팔레트·확장 재로드 등) 테마가 바뀌었으면 즉시 스타일을 갱신한다
        if self.state.theme_dirty {
            apply_egui_theme(&ctx, self.state.active_theme(), self.state.config.font_size);
            self.state.theme_dirty = false;
            ctx.request_repaint();
        }

        // `--measure-mem` 측정 모드 지원
        if let Some(limit_secs) = self.measure_secs {
            ctx.request_repaint_after(Duration::from_millis(50));
            if self.started.elapsed().as_secs_f32() >= limit_secs {
                if !self.measured_printed {
                    self.measured_printed = true;
                    if let Some(mem) = platform::current_process_memory() {
                        println!(
                            "renderer={} private_mb={:.2} working_set_mb={:.2}",
                            self.renderer_name,
                            mem.private_bytes as f64 / (1024.0 * 1024.0),
                            mem.working_set_bytes as f64 / (1024.0 * 1024.0),
                        );
                    }
                }
                self.state.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

impl MdxApp {
    /// 상단 메뉴 바
    fn draw_menu_bar(&mut self, ui: &mut Ui) {
        let i18n = self.state.i18n.clone();
        let mut cmd_to_run: Option<(&'static str, Value)> = None;

        egui::MenuBar::new().ui(ui, |ui| {
            ui.menu_button(i18n.get("menu_file"), |ui| {
                if ui.button(format!("{}  (Ctrl+N)", i18n.get("cmd_file_new"))).clicked() {
                    cmd_to_run = Some((ids::FILE_NEW, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+O)", i18n.get("cmd_file_open"))).clicked() {
                    cmd_to_run = Some((ids::FILE_OPEN, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+K O)", i18n.get("cmd_file_open_folder"))).clicked() {
                    cmd_to_run = Some((ids::FILE_OPEN_FOLDER, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(format!("{}  (Ctrl+S)", i18n.get("cmd_file_save"))).clicked() {
                    cmd_to_run = Some((ids::FILE_SAVE, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+Shift+S)", i18n.get("cmd_file_save_as"))).clicked() {
                    cmd_to_run = Some((ids::FILE_SAVE_AS, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(i18n.get("cmd_file_reopen_encoding")).clicked() {
                    self.state.encoding_picker_mode = Some(EncodingPickerMode::Reopen);
                    ui.close();
                }
                if ui.button(i18n.get("cmd_file_save_encoding")).clicked() {
                    self.state.encoding_picker_mode = Some(EncodingPickerMode::Save);
                    ui.close();
                }
                ui.separator();
                if ui.button(format!("{}  (Ctrl+P)", i18n.get("cmd_md_print"))).clicked() {
                    cmd_to_run = Some((ids::MARKDOWN_PRINT, json!({})));
                    ui.close();
                }
                if ui.button(i18n.get("cmd_md_export_pdf")).clicked() {
                    cmd_to_run = Some((ids::MARKDOWN_EXPORT_PDF, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(format!("{}  (Ctrl+W)", i18n.get("cmd_file_close"))).clicked() {
                    cmd_to_run = Some((ids::FILE_CLOSE, json!({})));
                    ui.close();
                }
            });

            ui.menu_button(i18n.get("menu_edit"), |ui| {
                if ui.button(format!("{}  (Ctrl+Z)", i18n.get("cmd_edit_undo"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_UNDO, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+Y)", i18n.get("cmd_edit_redo"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_REDO, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(format!("{}  (Ctrl+A)", i18n.get("cmd_edit_select_all"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_SELECT_ALL, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(format!("{}  (Ctrl+F)", i18n.get("cmd_edit_find"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_FIND, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+Shift+F)", i18n.get("cmd_edit_find_in_files"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_FIND_IN_FILES, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+G)", i18n.get("cmd_edit_goto_line"))).clicked() {
                    cmd_to_run = Some((ids::EDIT_GOTO_LINE, json!({})));
                    ui.close();
                }
            });

            ui.menu_button(i18n.get("menu_tools"), |ui| {
                if ui.button(i18n.get("cmd_edit_trim_line_ends")).clicked() {
                    cmd_to_run = Some((ids::EDIT_TRIM_LINE_ENDS, json!({})));
                    ui.close();
                }
                if ui.button(i18n.get("cmd_edit_trim_document")).clicked() {
                    cmd_to_run = Some((ids::EDIT_TRIM_DOCUMENT, json!({})));
                    ui.close();
                }
                if ui.button(i18n.get("cmd_edit_trim_trailing")).clicked() {
                    cmd_to_run = Some((ids::EDIT_TRIM_TRAILING, json!({})));
                    ui.close();
                }
                if ui.button(i18n.get("cmd_edit_normalize_whitespace")).clicked() {
                    cmd_to_run = Some((ids::EDIT_NORMALIZE_WHITESPACE, json!({})));
                    ui.close();
                }
            });

            ui.menu_button(i18n.get("menu_view"), |ui| {
                if ui.button(format!("{}  (Ctrl+B)", i18n.get("cmd_view_toggle_sidebar"))).clicked() {
                    cmd_to_run = Some((ids::VIEW_TOGGLE_SIDEBAR, json!({})));
                    ui.close();
                }
                if !self.state.ext.sidebar_views.is_empty()
                    && ui.button(format!("{}  (Ctrl+Alt+B)", i18n.get("cmd_view_toggle_right_sidebar"))).clicked()
                {
                    cmd_to_run = Some((ids::VIEW_TOGGLE_RIGHT_SIDEBAR, json!({})));
                    ui.close();
                }
                if ui.button(i18n.get("cmd_view_toggle_theme")).clicked() {
                    cmd_to_run = Some((ids::VIEW_TOGGLE_THEME, json!({})));
                    ui.close();
                }
                ui.menu_button(i18n.get("menu_view_theme"), |ui| {
                    let active_custom = self.state.active_custom_theme().map(|t| t.display_name.clone());
                    // 내장 테마 3종 항목 표시
                    for (pref, arg, label_key) in [
                        (ThemePreference::System, "system", "theme_system"),
                        (ThemePreference::Light, "light", "theme_light"),
                        (ThemePreference::Dark, "dark", "theme_dark"),
                    ] {
                        let is_active = active_custom.is_none() && self.state.config.theme == pref;
                        let mark = if is_active { "✓ " } else { "   " };
                        if ui.button(format!("{mark}{}", i18n.get(label_key))).clicked() {
                            cmd_to_run = Some((ids::VIEW_SET_THEME, json!({ "theme": arg })));
                            ui.close();
                        }
                    }
                    if !self.state.ext.custom_themes.is_empty() {
                        ui.separator();
                        let ext_names: Vec<String> = self
                            .state
                            .ext
                            .custom_themes
                            .iter()
                            .map(|t| t.display_name.clone())
                            .collect();
                        // 활성 확장이 제공하는 커스텀 테마(베이지, 빨강 등) 표시
                        for display in ext_names {
                            let is_active = active_custom.as_deref() == Some(display.as_str());
                            let mark = if is_active { "✓ " } else { "   " };
                            if ui.button(format!("{mark}{display}")).clicked() {
                                cmd_to_run = Some((ids::VIEW_SET_THEME, json!({ "theme": display })));
                                ui.close();
                            }
                        }
                    }
                });
                if ui.button(i18n.get("cmd_view_set_language")).clicked() {
                    cmd_to_run = Some((ids::VIEW_SET_LANGUAGE, json!({})));
                    ui.close();
                }
                if ui.button(format!("{}  (Ctrl+Shift+P)", i18n.get("cmd_view_command_palette"))).clicked() {
                    cmd_to_run = Some((ids::WORKBENCH_COMMAND_PALETTE, json!({})));
                    ui.close();
                }
                ui.separator();
                if ui.button(i18n.get("cmd_view_settings")).clicked() {
                    cmd_to_run = Some((ids::VIEW_SETTINGS, json!({})));
                    ui.close();
                }
            });

            ui.menu_button(i18n.get("menu_help"), |ui| {
                if ui.button(i18n.get("cmd_app_license_notices")).clicked() {
                    cmd_to_run = Some((ids::APP_SHOW_LICENSE_NOTICES, json!({})));
                    ui.close();
                }
            });
        });

        if let Some((id, args)) = cmd_to_run {
            self.run_command(id, args);
        }
    }

    /// 메뉴 아래 파일 명령 툴바를 그린다. (새 파일 / 저장 / 다른 이름으로 저장 / 불러오기)
    fn draw_file_toolbar(&mut self, ui: &mut Ui) {
        if !self.toolbar_icons_attempted {
            self.toolbar_icons_attempted = true;
            match ToolbarIconSet::load(ui.ctx()) {
                Ok(icons) => self.toolbar_icons = Some(icons),
                Err(err) => self.state.notify(format!("파일 툴바 아이콘 로드 실패: {err}")),
            }
        }

        let icons = self.toolbar_icons.clone();
        let i18n = self.state.i18n.clone();
        let mut command = None;

        // 버튼 순서는 PLAN.md 17.2와 일치시키고, 기존 파일 명령을 직접 재사용한다.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if toolbar_button(
                ui,
                icons.as_ref().map(|v| &v.new),
                "＋",
                &format!("{} (Ctrl+N)", i18n.get("cmd_file_new")),
            ) {
                command = Some(ids::FILE_NEW);
            }
            if toolbar_button(
                ui,
                icons.as_ref().map(|v| &v.save),
                "S",
                &format!("{} (Ctrl+S)", i18n.get("cmd_file_save")),
            ) {
                command = Some(ids::FILE_SAVE);
            }
            if toolbar_button(
                ui,
                icons.as_ref().map(|v| &v.save_as),
                "A",
                &format!("{} (Ctrl+Shift+S)", i18n.get("cmd_file_save_as")),
            ) {
                command = Some(ids::FILE_SAVE_AS);
            }
            if toolbar_button(
                ui,
                icons.as_ref().map(|v| &v.open),
                "O",
                &format!("{} (Ctrl+O)", i18n.get("cmd_file_open")),
            ) {
                command = Some(ids::FILE_OPEN);
            }
            // 우측 사이드바 여닫기 버튼은 화면을 제공하는 확장이 있을 때만 오른쪽 끝에 표시한다 (21.3)
            if let Some(index) = self.state.current_sidebar_view() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let title = self.state.ext.sidebar_views[index].title.as_str();
                    let tooltip = format!("{} (Ctrl+Alt+B)", i18n.get("cmd_view_toggle_right_sidebar"));
                    if ui.selectable_label(self.state.config.right_sidebar_open, title).on_hover_text(tooltip).clicked()
                    {
                        command = Some(ids::VIEW_TOGGLE_RIGHT_SIDEBAR);
                    }
                });
            }
        });

        if let Some(id) = command {
            self.run_command(id, json!({}));
        }
    }

    /// 상단 탭 바 + Markdown 문서/텍스트 모드 전환 탭
    fn draw_tab_bar(&mut self, ui: &mut Ui) {
        let theme = self.state.active_theme().clone();
        let active_bg = to_color32(theme.ui.tab_active_background);
        let inactive_bg = to_color32(theme.ui.tab_inactive_background);
        let border = to_color32(theme.ui.border);
        let accent = to_color32(theme.ui.accent);
        let fg = to_color32(theme.ui.foreground);

        let mut switch_to: Option<usize> = None;
        let mut close_idx: Option<usize> = None;
        let mut toggle_md = false;

        egui::Frame::NONE
            .fill(inactive_bg)
            .stroke(Stroke::new(1.0, border))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                // 탭 내용이 짧아도 배경과 테두리가 창 전체 폭을 차지하게 한다.
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (idx, tab) in self.state.tabs.iter().enumerate() {
                        let is_active = idx == self.state.active_tab;
                        let dirty = if tab.buffer.is_dirty() { "● " } else { "" };
                        let label = format!("{dirty}{}", tab.title);
                        let frame = egui::Frame::NONE
                            .fill(if is_active { active_bg } else { inactive_bg })
                            .stroke(Stroke::new(1.0, if is_active { accent } else { border }))
                            .inner_margin(egui::Margin::symmetric(8, 3));
                        frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(is_active, RichText::new(label).color(fg)).clicked() {
                                    switch_to = Some(idx);
                                }
                                if ui.small_button("×").clicked() {
                                    close_idx = Some(idx);
                                }
                            });
                        });
                    }
                    if ui.small_button("+").on_hover_text(self.state.i18n.get("cmd_file_new")).clicked() {
                        self.state.new_untitled_tab();
                    }

                    // 우측 상단: Markdown 파일이면 문서/텍스트 모드 탭 표시 (5.1)
                    if let Some(tab) = self.state.current_tab()
                        && tab.supports_markdown_modes()
                    {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let is_doc = !tab.view_mode.is_editable();
                            let txt_btn = ui.selectable_label(
                                !is_doc,
                                self.state.i18n.get("tab_mode_text"),
                            );
                            let doc_btn = ui.selectable_label(
                                is_doc,
                                self.state.i18n.get("tab_mode_document"),
                            );
                            if (doc_btn.clicked() && !is_doc) || (txt_btn.clicked() && is_doc) {
                                toggle_md = true;
                            }
                        });
                    }
                });
            });

        if let Some(idx) = switch_to {
            self.state.active_tab = idx;
        }
        if let Some(idx) = close_idx
            && let Err(error) = self.state.try_close_tab(idx)
        {
            self.state.notify(error);
        }
        if toggle_md {
            self.run_command(ids::MARKDOWN_TOGGLE_MODE, json!({}));
        }
    }

    /// 활성 문서의 상단 경고/알림 배너 (외부 변경, 손실 디코딩 등)
    fn draw_active_banner(&mut self, ui: &mut Ui) {
        let Some(banner) = self.state.current_tab().and_then(|t| t.banner.clone()) else {
            return;
        };
        let mut action: Option<BannerAction> = None;
        egui::Frame::NONE
            .fill(Color32::from_rgb(70, 56, 24))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    match &banner {
                        DocBanner::LossyDecode => {
                            ui.label(
                                RichText::new(self.state.i18n.get("banner_decode_lossy"))
                                    .color(Color32::from_rgb(255, 224, 150)),
                            );
                            if ui.small_button(self.state.i18n.get("cmd_file_reopen_encoding")).clicked() {
                                action = Some(BannerAction::OpenEncodingReopen);
                            }
                            if ui.small_button("×").clicked() {
                                action = Some(BannerAction::Dismiss);
                            }
                        }
                        DocBanner::ExternallyModified => {
                            ui.label(
                                RichText::new(self.state.i18n.get("banner_external_change"))
                                    .color(Color32::from_rgb(255, 224, 150)),
                            );
                            if ui.small_button(self.state.i18n.get("btn_reload")).clicked() {
                                action = Some(BannerAction::ReloadFromDisk);
                            }
                            if ui.small_button(self.state.i18n.get("btn_ignore")).clicked() {
                                action = Some(BannerAction::IgnoreExternal);
                            }
                        }
                        DocBanner::ConfirmReopenEncoding(cs) => {
                            ui.label(
                                RichText::new(self.state.i18n.get("banner_unsaved_reopen"))
                                    .color(Color32::from_rgb(255, 200, 150)),
                            );
                            if ui.small_button(format!("{} ({})", self.state.i18n.get("btn_reload"), cs.display_name())).clicked() {
                                action = Some(BannerAction::ForceReopen(*cs));
                            }
                            if ui.small_button(self.state.i18n.get("btn_cancel")).clicked() {
                                action = Some(BannerAction::Dismiss);
                            }
                        }
                    }
                });
            });

        match action {
            Some(BannerAction::Dismiss) => {
                if let Some(t) = self.state.current_tab_mut() {
                    t.banner = None;
                }
            }
            Some(BannerAction::OpenEncodingReopen) => {
                self.state.encoding_picker_mode = Some(EncodingPickerMode::Reopen);
            }
            Some(BannerAction::ReloadFromDisk) => {
                let undo = self.state.undo_budget.clone();
                let docb = self.state.doc_budget.clone();
                let blockb = self.state.block_budget.clone();
                if let Some(tab) = self.state.current_tab_mut() {
                    let cs = tab.charset;
                    let _ = tab.reopen_with_encoding(cs, undo, docb, blockb);
                }
            }
            Some(BannerAction::ForceReopen(cs)) => {
                let undo = self.state.undo_budget.clone();
                let docb = self.state.doc_budget.clone();
                let blockb = self.state.block_budget.clone();
                if let Some(tab) = self.state.current_tab_mut() {
                    let _ = tab.reopen_with_encoding(cs, undo, docb, blockb);
                }
            }
            Some(BannerAction::IgnoreExternal) => {
                if let Some(tab) = self.state.current_tab_mut() {
                    if let Some(p) = &tab.path
                        && let Ok(meta) = std::fs::metadata(p)
                    {
                        tab.disk_mtime = meta.modified().ok();
                        tab.disk_size = Some(meta.len());
                    }
                    tab.banner = None;
                }
            }
            None => {}
        }
    }

    /// 찾기/바꾸기 바 (1.11)
    fn draw_find_bar(&mut self, ui: &mut Ui) {
        let mut run_find = false;
        let mut nav: Option<bool> = None;
        let mut do_replace: Option<bool> = None;
        let mut close = false;

        egui::Frame::NONE
            .fill(to_color32(self.state.active_theme().ui.panel_background))
            .stroke(Stroke::new(1.0, to_color32(self.state.active_theme().ui.border)))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.state.find_bar.query)
                            .hint_text(self.state.i18n.get("search_placeholder"))
                            .desired_width(200.0),
                    );
                    if resp.changed() {
                        run_find = true;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        nav = Some(!ui.input(|i| i.modifiers.shift));
                    }
                    if ui
                        .checkbox(
                            &mut self.state.find_bar.case_sensitive,
                            self.state.i18n.get("search_case_sensitive"),
                        )
                        .changed()
                    {
                        run_find = true;
                    }
                    if ui
                        .checkbox(
                            &mut self.state.find_bar.whole_word,
                            self.state.i18n.get("search_whole_word"),
                        )
                        .changed()
                    {
                        run_find = true;
                    }
                    if ui
                        .checkbox(&mut self.state.find_bar.use_regex, self.state.i18n.get("search_regex"))
                        .changed()
                    {
                        run_find = true;
                    }
                    if ui.button(self.state.i18n.get("search_btn_find_prev")).clicked() {
                        nav = Some(false);
                    }
                    if ui.button(self.state.i18n.get("search_btn_find_next")).clicked() {
                        nav = Some(true);
                    }
                    let count = self.state.current_tab().map(|t| t.search_matches.len()).unwrap_or(0);
                    ui.small(self.state.i18n.format("search_matches", &[("count", &count.to_string())]));
                    if ui.small_button("×").clicked() {
                        close = true;
                    }
                });

                if self.state.find_bar.show_replace {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.state.find_bar.replacement)
                                .hint_text(self.state.i18n.get("replace_placeholder"))
                                .desired_width(200.0),
                        );
                        if ui.button(self.state.i18n.get("search_btn_replace")).clicked() {
                            do_replace = Some(false);
                        }
                        if ui.button(self.state.i18n.get("search_btn_replace_all")).clicked() {
                            do_replace = Some(true);
                        }
                    });
                }

                if let Some(err) = &self.state.find_bar.error {
                    ui.colored_label(Color32::from_rgb(230, 90, 90), err);
                }
            });

        if run_find {
            self.state.run_document_find();
        }
        if let Some(fwd) = nav {
            self.state.jump_find_match(fwd);
        }
        if let Some(all) = do_replace {
            self.state.replace_matches(all);
        }
        if close {
            self.state.find_bar.open = false;
        }
    }

    /// 중앙 편집기 또는 Markdown 문서 모드 영역
    fn draw_main_editor(&mut self, ui: &mut Ui) {
        crate::git_ui::draw_conflict_banner_if_needed(ui, &mut self.state);
        let theme = self.state.active_theme().clone();
        let config = self.state.config.clone();
        let syntax_engine = self.state.syntax_engine.clone();
        // 확인 창이 떠 있는 동안에는 편집기가 키 입력을 받지 않는다
        let modal_open = self.state.pending_modal.is_some() || self.state.pending_mcp_confirm.is_some();
        // 새로 열었거나 전환한 비-Markdown 문서는 클릭 없이 바로 입력할 수 있게 한다 (16.3)
        let request_focus = !modal_open && self.state.claim_editor_autofocus();
        let git_marks = &self.state.git.active_gutter_marks;
        let Some(tab) = self.state.tabs.get_mut(self.state.active_tab) else { return };
        if tab.view_mode == mdx_markdown::ViewMode::Document && tab.supports_markdown_modes() {
            // 편집기가 화면에서 사라졌으므로, 다시 나타나면 자동 포커스 대상이 된다
            self.state.editor_focused_tab = None;
            let md_action = show_markdown_view(
                ui,
                tab,
                &theme,
                &config,
                &syntax_engine,
                &mut self.state.image_cache,
                &mut self.state.mermaid_cache,
            );
            if let Some(act) = md_action {
                match act {
                    MarkdownAction::OpenUrl(url) => {
                        if let Err(e) = platform::open_external_url(&url) {
                            self.state.notify(e);
                        }
                    }
                    MarkdownAction::OpenRelativeMarkdown { path, anchor } => {
                        match self.state.open_path(&path) {
                            Ok(()) => {
                                if let Some(a) = anchor
                                    && let Some(t) = self.state.current_tab_mut()
                                {
                                    t.md_cache.pending_anchor = Some(a);
                                }
                                self.sync_watched_files();
                            }
                            Err(e) => self.state.notify(e),
                        }
                    }
                    MarkdownAction::Notify(msg) => self.state.notify(msg),
                }
            }
            return;
        }
        let read_only = !tab.view_mode.is_editable();
        let out = show_editor(
            ui,
            tab,
            EditorDrawOptions {
                theme: &theme,
                config: &config,
                read_only,
                request_focus,
                accept_input: !modal_open,
                highlight_enabled: true,
                gutter_mark: Some(&|line| git_marks.get(&line).copied()),
            },
        );
        if out.changed {
            self.state.git.gutter_cache_key = None;
        }
    }

    /// 좌측 사이드바 (파일 탐색기 1.17 / 폴더 전체 검색 1.18)
    fn draw_sidebar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.selectable_value(
                &mut self.state.sidebar_tab,
                SidebarTab::Files,
                self.state.i18n.get("sidebar_files"),
            );
            ui.selectable_value(
                &mut self.state.sidebar_tab,
                SidebarTab::Search,
                self.state.i18n.get("sidebar_search"),
            );
            ui.selectable_value(
                &mut self.state.sidebar_tab,
                SidebarTab::Git,
                self.state.i18n.get("sidebar_git"),
            );
        });
        ui.separator();

        match self.state.sidebar_tab {
            SidebarTab::Files => self.draw_file_explorer(ui),
            SidebarTab::Search => self.draw_folder_search(ui),
            SidebarTab::Git => {
                let mut deferred_cmd = None;
                crate::git_ui::draw_git_sidebar(ui, &mut self.state, &mut deferred_cmd);
                if let Some((id, args)) = deferred_cmd {
                    self.run_command(&id, args);
                }
            }
        }
    }

    /// 우측 사이드바: 네이티브 플러그인이 기여한 화면. 화면이 없으면 열어 둔 설정이어도 표시하지 않는다. (21.3)
    fn draw_right_sidebar(&mut self, ui: &mut Ui) {
        let Some(current) = self.state.current_sidebar_view().filter(|_| self.state.config.right_sidebar_open) else {
            return;
        };
        let views = self.state.ext.sidebar_views.clone();
        egui::Panel::right("mdx_right_sidebar").default_size(330.0).min_size(240.0).show(ui, |ui| {
            let mut close = false;
            ui.horizontal(|ui| {
                // 화면이 여러 개면 탭으로 고른다
                for (index, view) in views.iter().enumerate() {
                    if ui.selectable_label(index == current, view.title.as_str()).clicked() {
                        self.state.right_sidebar_view = view.view_id.clone();
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.small_button("×").on_hover_text(self.state.i18n.get("right_sidebar_close")).clicked();
                });
            });
            ui.separator();
            let placement = crate::native_ui::Placement::Sidebar;
            crate::ext_ui::draw_extension_view(ui, &mut self.state, &views[current], placement);
            if close {
                self.state.set_right_sidebar_open(false);
            }
        });
    }

    /// 파일 트리 사이드바 (지연 로딩)
    fn draw_file_explorer(&mut self, ui: &mut Ui) {
        if self.state.file_tree.is_none() {
            ui.label("열린 폴더가 없습니다.");
            if ui.button(self.state.i18n.get("cmd_file_open_folder")).clicked() {
                self.run_command(ids::FILE_OPEN_FOLDER, json!({}));
            }
            return;
        }
        let mut open_file: Option<PathBuf> = None;
        // 내용 폭보다 넓은 사이드바 여백까지 스크롤 영역을 채워 스크롤바를 우측 경계에 붙인다.
        egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(root) = &mut self.state.file_tree {
                draw_tree_node(ui, root, &mut open_file);
            }
        });
        if let Some(path) = open_file {
            if let Err(e) = self.state.open_path(&path) {
                self.state.notify(e);
            }
            self.sync_watched_files();
        }
    }

    /// 폴더 내 전체 검색 패널 (1.18)
    fn draw_folder_search(&mut self, ui: &mut Ui) {
        let enter = ui
            .add(
                egui::TextEdit::singleline(&mut self.state.folder_search.query)
                    .hint_text(self.state.i18n.get("search_placeholder"))
                    .desired_width(f32::INFINITY),
            )
            .lost_focus()
            && ui.input(|i| i.key_pressed(Key::Enter));

        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.state.folder_search.case_sensitive,
                self.state.i18n.get("search_case_sensitive"),
            );
            ui.checkbox(
                &mut self.state.folder_search.whole_word,
                self.state.i18n.get("search_whole_word"),
            );
            ui.checkbox(
                &mut self.state.folder_search.use_regex,
                self.state.i18n.get("search_regex"),
            );
        });

        if ui.button(self.state.i18n.get("search_btn_run_folder")).clicked() || enter {
            self.state.start_folder_search();
        }
        if self.state.folder_search.searching {
            ui.small("검색 중…");
        }
        if let Some(err) = &self.state.folder_search.error {
            ui.colored_label(Color32::from_rgb(230, 90, 90), err);
        }

        ui.separator();
        let mut jump_hit: Option<(PathBuf, usize)> = None;
        let root = self.state.workspace_root.clone();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for hit in &self.state.folder_search.hits {
                let text = format!("{}:{}  {}", hit.path.display(), hit.line, hit.preview);
                if ui.selectable_label(false, text).clicked() {
                    let full = root.as_ref().map(|r| r.join(&hit.path)).unwrap_or_else(|| hit.path.clone());
                    jump_hit = Some((full, hit.line));
                }
            }
        });
        if let Some((path, line1)) = jump_hit {
            if self.state.open_path(&path).is_ok()
                && let Some(tab) = self.state.current_tab_mut()
            {
                let target = (line1 as u64).saturating_sub(1);
                tab.selection = Selection::caret(Position { line: target, column: 0 });
                tab.scroll_to_line = Some(target);
            }
            self.sync_watched_files();
        }
    }

    /// 하단 상태 표시줄 (1.6: 좌측 알림, 우측 커서·용량·줄수·줄바꿈·캐릭터셋·언어)
    fn draw_status_bar(&mut self, ui: &mut Ui) {
        let theme = self.state.active_theme().clone();
        let fg = to_color32(theme.ui.status_bar_foreground);
        let bg = to_color32(theme.ui.status_bar_background);
        ui.visuals_mut().panel_fill = bg;

        let mut open_charset_menu = false;
        let mut open_lang_menu = false;
        let mut toggle_git_sidebar = false;
        let mut toggle_line_ending: Option<LineEnding> = None;

        ui.horizontal(|ui| {
            // 좌측: 작업 폴더, Git 브랜치(8.9), 임시 알림
            if let Some(root) = &self.state.workspace_root {
                ui.label(RichText::new(root.file_name().and_then(|n| n.to_str()).unwrap_or("폴더")).color(fg));
                ui.separator();
            }
            if self.state.git.repo_root.is_some() {
                let mut badge = format!("⎇ {}", self.state.git.summary.branch);
                if self.state.git.summary.behind > 0 || self.state.git.summary.ahead > 0 {
                    badge.push_str(&format!(
                        " ↓{}↑{}",
                        self.state.git.summary.behind, self.state.git.summary.ahead
                    ));
                }
                if ui.selectable_label(false, RichText::new(badge).color(fg)).clicked() {
                    toggle_git_sidebar = true;
                }
                ui.separator();
            }
            if let Some((msg, _)) = &self.state.status_message {
                ui.label(RichText::new(msg).color(fg));
            } else if self.state.chord_ctrl_k {
                ui.label(RichText::new("Ctrl+K 입력됨 — 다음 키 대기 (O: 폴더 열기)").color(fg));
            }

            // 우측: 파일 정보 (커서, 용량, 줄 수, 줄바꿈, 캐릭터셋, 언어)
            if let Some(tab) = self.state.current_tab() {
                let info = tab.file_info();
                let cursor_txt = self.state.i18n.format(
                    "status_cursor",
                    &[
                        ("line", &(tab.selection.head.line + 1).to_string()),
                        ("col", &(tab.selection.head.column + 1).to_string()),
                    ],
                );
                let lines_txt = match info.line_count {
                    Some(n) => format!("{n}줄"),
                    None => self.state.i18n.get("status_calculating_lines").to_string(),
                };
                let size_txt = mdx_core::file_info::format_size(info.size_bytes);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.selectable_label(false, RichText::new(info.language.display_name).color(fg)).clicked() {
                        open_lang_menu = true;
                    }
                    ui.separator();
                    if ui
                        .selectable_label(false, RichText::new(info.charset.display_name()).color(fg))
                        .on_hover_text("클릭하여 캐릭터셋으로 다시 열기 / 저장")
                        .clicked()
                    {
                        open_charset_menu = true;
                    }
                    ui.separator();
                    let next_le = match info.line_ending {
                        LineEnding::Lf => LineEnding::CrLf,
                        LineEnding::CrLf | LineEnding::Cr => LineEnding::Lf,
                    };
                    if ui
                        .selectable_label(false, RichText::new(info.line_ending.display_name()).color(fg))
                        .on_hover_text("클릭하여 LF ↔ CRLF 변환")
                        .clicked()
                    {
                        toggle_line_ending = Some(next_le);
                    }
                    ui.separator();
                    ui.label(RichText::new(lines_txt).color(fg));
                    ui.separator();
                    ui.label(RichText::new(size_txt).color(fg));
                    ui.separator();
                    ui.label(RichText::new(cursor_txt).color(fg));
                });
            }
        });

        if open_charset_menu {
            self.state.encoding_picker_mode = Some(EncodingPickerMode::Reopen);
        }
        if open_lang_menu {
            self.run_command(ids::VIEW_SET_LANGUAGE, json!({}));
        }
        if toggle_git_sidebar {
            self.state.sidebar_open = true;
            self.state.sidebar_tab = SidebarTab::Git;
        }
        if let Some(target_le) = toggle_line_ending {
            self.run_command(ids::FILE_CONVERT_LINE_ENDING, json!({ "lineEnding": target_le.display_name() }));
        }
    }

    /// 팝업/모달 창들 (저장 확인, 캐릭터셋 선택, 언어 선택, 줄 이동, 커맨드 팔레트, 설정)
    fn draw_modals(&mut self, ctx: &egui::Context) {
        crate::notices::show_license_notices_modal(
            ctx,
            &mut self.state.license_notices_open,
            &self.state.i18n,
        );

        // 1) 저장 확인 모달 / 표현 불가 문자 저장 확인 모달
        if let Some(modal) = self.state.pending_modal.clone() {
            let mut close_modal = false;
            egui::Window::new(self.state.i18n.get("prompt_save_changes_title"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| match &modal {
                    PendingModal::CloseTab(tab_id) => {
                        ui.label(self.state.i18n.get("prompt_save_changes_body"));
                        ui.horizontal(|ui| {
                            if ui.button(self.state.i18n.get("btn_save")).clicked()
                                && let Some(idx) = self.state.tabs.iter().position(|t| t.id == *tab_id)
                            {
                                self.state.active_tab = idx;
                                match self.state.save_active_tab() {
                                    Ok(true) => {
                                        if let Err(error) = self.state.force_close_tab_by_id(*tab_id) {
                                            self.state.notify(error);
                                            close_modal = false;
                                        } else {
                                            close_modal = true;
                                        }
                                    }
                                    Ok(false) => close_modal = true,
                                    Err(error) => {
                                        self.state.notify(error);
                                        close_modal = false;
                                    }
                                }
                                self.process_deferred_dialogs();
                            }
                            if ui.button(self.state.i18n.get("btn_dont_save")).clicked() {
                                if let Err(error) = self.state.force_close_tab_by_id(*tab_id) {
                                    self.state.notify(error);
                                    close_modal = false;
                                } else {
                                    close_modal = true;
                                }
                            }
                            if ui.button(self.state.i18n.get("btn_cancel")).clicked() {
                                close_modal = true;
                            }
                        });
                    }
                    PendingModal::Quit => {
                        ui.label("저장되지 않은 탭이 있습니다. 저장하지 않고 종료하시겠습니까?");
                        ui.horizontal(|ui| {
                            if ui.button("저장 안 하고 종료").clicked() {
                                match self.state.persist_memos_for_exit() {
                                    Ok(_) => {
                                        self.state.allow_close = true;
                                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                        close_modal = true;
                                    }
                                    Err(error) => {
                                        self.state.pending_modal =
                                            Some(PendingModal::RecoveryFailure { error });
                                        close_modal = false;
                                    }
                                }
                            }
                            if ui.button(self.state.i18n.get("btn_cancel")).clicked() {
                                close_modal = true;
                            }
                        });
                    }
                    PendingModal::RecoveryFailure { error } => {
                        ui.label(self.state.i18n.get("memo_save_failed_title"));
                        ui.label(error);
                        ui.horizontal(|ui| {
                            if ui.button(self.state.i18n.get("btn_cancel")).clicked() {
                                close_modal = true;
                            }
                        });
                    }
                    PendingModal::LossySave { tab_id, charset, line, col, ch } => {
                        let msg = format!(
                            "{} 인코딩으로 표현할 수 없는 문자 '{ch}' 가 있습니다. (줄 {line}, 열 {col})\n'?' 로 치환하여 저장하시겠습니까?",
                            charset.display_name()
                        );
                        ui.label(msg);
                        ui.horizontal(|ui| {
                            if ui.button("'?' 치환하여 저장").clicked()
                                && let Some(idx) = self.state.tabs.iter().position(|t| t.id == *tab_id)
                                && let Some(p) = self.state.tabs[idx].path.clone()
                            {
                                if let Err(error) = self.state.save_tab_to_path(idx, &p, *charset, true) {
                                    self.state.notify(error);
                                    close_modal = false;
                                } else {
                                    close_modal = true;
                                }
                            }
                            if ui.button(self.state.i18n.get("btn_cancel")).clicked() {
                                close_modal = true;
                            }
                        });
                    }
                });
            if close_modal && self.state.pending_modal.as_ref() == Some(&modal) {
                self.state.pending_modal = None;
            }
        }

        // 2) 캐릭터셋 선택 창 (2.2 / 2.3 / 2.4)
        if let Some(mut mode) = self.state.encoding_picker_mode {
            let mut open = true;
            let mut chosen: Option<Charset> = None;
            egui::Window::new("캐릭터셋 선택")
                .open(&mut open)
                .collapsible(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut mode, EncodingPickerMode::Reopen, "다시 열기");
                        ui.selectable_value(&mut mode, EncodingPickerMode::Save, "지정 저장");
                    });
                    self.state.encoding_picker_mode = Some(mode);
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for cs in encoding::selectable_charsets() {
                            if ui.button(cs.display_name()).clicked() {
                                chosen = Some(cs);
                            }
                        }
                    });
                });
            if !open {
                self.state.encoding_picker_mode = None;
            }
            if let Some(cs) = chosen {
                self.state.encoding_picker_mode = None;
                match mode {
                    EncodingPickerMode::Reopen => {
                        let dirty = self.state.current_tab().is_some_and(|t| t.buffer.is_dirty());
                        if dirty {
                            if let Some(tab) = self.state.current_tab_mut() {
                                tab.banner = Some(DocBanner::ConfirmReopenEncoding(cs));
                            }
                        } else {
                            let undo = self.state.undo_budget.clone();
                            let docb = self.state.doc_budget.clone();
                            let blockb = self.state.block_budget.clone();
                            if let Some(tab) = self.state.current_tab_mut()
                                && let Err(e) = tab.reopen_with_encoding(cs, undo, docb, blockb)
                            {
                                self.state.notify(e);
                            }
                        }
                    }
                    EncodingPickerMode::Save => {
                        let path = self.state.current_tab().and_then(|t| t.path.clone());
                        if let Some(p) = path {
                            if let Err(e) = self.state.save_tab_to_path(self.state.active_tab, &p, cs, false) {
                                self.state.notify(e);
                            }
                        } else {
                            self.state.request_save_encoding_dialog = Some(cs);
                            self.process_deferred_dialogs();
                        }
                    }
                }
            }
        }

        // 3) 프로그래밍 언어 수동 지정 창 (검색·정렬·현재 언어 강조·확장자 힌트·키보드 조작)
        self.draw_language_picker(ctx);

        // 4) 줄로 이동 창 (Ctrl+G)
        if self.state.goto_line_open {
            let mut open = true;
            let mut jump: Option<u64> = None;
            egui::Window::new(self.state.i18n.get("cmd_edit_goto_line"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 60.0])
                .show(ctx, |ui| {
                    let resp = ui.text_edit_singleline(&mut self.state.goto_line_input);
                    resp.request_focus();
                    if ui.input(|i| i.key_pressed(Key::Enter))
                        && let Ok(n) = self.state.goto_line_input.trim().parse::<u64>()
                    {
                        jump = Some(n);
                    }
                });
            if !open {
                self.state.goto_line_open = false;
            }
            if let Some(n) = jump {
                self.state.goto_line_open = false;
                self.run_command(ids::EDIT_GOTO_LINE, json!({ "line": n }));
            }
        }

        // 5) 커맨드 팔레트 (Ctrl+Shift+P)
        if self.state.command_palette_open {
            let mut open = true;
            let mut run_id: Option<String> = None;
            let metas: Vec<_> = self.registry.list().cloned().collect();
            egui::Window::new(self.state.i18n.get("cmd_view_command_palette"))
                .open(&mut open)
                .collapsible(false)
                .default_width(420.0)
                .anchor(egui::Align2::CENTER_TOP, [0.0, 50.0])
                .show(ctx, |ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.state.command_palette_query)
                            .desired_width(f32::INFINITY)
                            .hint_text("명령어 이름 또는 ID 입력…"),
                    );
                    edit.request_focus();
                    ui.separator();
                    let q = self.state.command_palette_query.trim().to_lowercase();
                    egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                        for m in &metas {
                            if !q.is_empty()
                                && !m.title.to_lowercase().contains(&q)
                                && !m.id.to_lowercase().contains(&q)
                            {
                                continue;
                            }
                            let kb = m.default_keybinding.as_deref().unwrap_or("");
                            let text = if kb.is_empty() {
                                format!("{}  [{}]", m.title, m.id)
                            } else {
                                format!("{}  [{}]  ({kb})", m.title, m.id)
                            };
                            if ui.selectable_label(false, text).clicked() {
                                run_id = Some(m.id.clone());
                            }
                        }
                    });
                });
            if !open {
                self.state.command_palette_open = false;
            }
            if let Some(id) = run_id {
                self.state.command_palette_open = false;
                self.run_command(&id, json!({}));
            }
        }

        // 6) 설정 창 — 별도 OS 창(독립 뷰포트, Phase 13)
        if crate::settings_ui::show_settings_window(ctx, &mut self.state) {
            crate::ext_ui::reload_extensions(&mut self.state, Some(&mut self.registry));
        }

        // 7) 인쇄 미리보기 창 (7.3)
        if let Some(msg) = show_print_preview_modal(ctx, &mut self.print_preview) {
            self.state.notify(msg);
        }
        // 8) Git Diff 비교 창 및 Blame 창 (8.6, 8.8, 8.13, 8.14)
        crate::git_ui::show_diff_viewer_modal(ctx, &mut self.state);
        crate::git_ui::show_blame_modal(ctx, &mut self.state);

        // 9) MCP 파괴적 커맨드 실행 확인 모달 (9.7)
        if let Some(req) = self.state.pending_mcp_confirm.take() {
            let mut decision: Option<bool> = None;
            egui::Window::new("MCP 파괴적 커맨드 실행 확인")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("외부 MCP 클라이언트가 다음 파괴적 커맨드를 실행하려고 합니다:");
                    ui.strong(format!("{} ({})", req.title, req.command_id));
                    ui.small(serde_json::to_string_pretty(&req.args).unwrap_or_default());
                    ui.horizontal(|ui| {
                        if ui.button("실행 허용").clicked() {
                            decision = Some(true);
                        }
                        if ui.button("거부").clicked() {
                            decision = Some(false);
                        }
                    });
                });
            match decision {
                Some(true) => {
                    let res = self
                        .registry
                        .execute(&mut self.state, &req.command_id, req.args)
                        .map_err(|e| e.to_string());
                    self.process_deferred_dialogs();
                    let _ = req.reply.send(res);
                }
                Some(false) => {
                    let _ = req.reply.send(Err("사용자가 MCP 파괴적 커맨드 실행을 거부했습니다".into()));
                }
                None => {
                    self.state.pending_mcp_confirm = Some(req);
                }
            }
        }
    }

    /// 프로그래밍 언어 선택 창 UI 를 렌더링한다. (검색 필터, 이름순 정렬, 현재 언어 강조, 확장자 힌트, Enter/Esc)
    fn draw_language_picker(&mut self, ctx: &egui::Context) {
        if !self.state.language_picker_open {
            return;
        }
        let mut open = true;
        let mut selected_id: Option<&'static str> = None;
        let current_lang = self.state.current_tab().map(|t| t.language);
        let current_id = current_lang.map(|l| l.id).unwrap_or(mdx_core::language::PLAIN_TEXT);
        let total_count = all_languages().len();
        let filtered = filter_and_sort_languages(&self.state.language_picker_query);
        let shown_count = filtered.len();
        let bg = to_color32(self.state.active_theme().ui.background);
        let border = to_color32(self.state.active_theme().ui.border);

        egui::Window::new(self.state.i18n.get("lang_picker_title"))
            .id(egui::Id::NULL.with("mdx_language_picker_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_width(420.0)
            .min_width(320.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                // 현재 활성 문서의 언어 배지 표시
                if let Some(cur) = current_lang {
                    ui.horizontal(|ui| {
                        ui.small(format!("{}:", self.state.i18n.get("lang_picker_current")));
                        ui.strong(format!("{} ({})", cur.display_name, cur.id));
                    });
                }
                ui.add_space(4.0);

                // 실시간 검색 입력창 (열릴 때 자동 포커스, Enter 로 첫 항목 선택)
                let mut enter_pressed = false;
                ui.horizontal(|ui| {
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut self.state.language_picker_query)
                            .desired_width(ui.available_width() - 28.0)
                            .hint_text(self.state.i18n.get("lang_picker_search_placeholder")),
                    );
                    if self.state.language_picker_just_opened {
                        edit.request_focus();
                        self.state.language_picker_just_opened = false;
                    }
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        enter_pressed = true;
                    }
                    if !self.state.language_picker_query.is_empty() && ui.small_button("×").clicked() {
                        self.state.language_picker_query.clear();
                        edit.request_focus();
                    }
                });

                if enter_pressed && let Some(first) = filtered.first() {
                    selected_id = Some(first.id);
                }

                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(Stroke::new(1.0, border))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.label(self.state.i18n.get("lang_picker_empty"));
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("mdx_language_picker_list")
                                .max_height(320.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    // 필터링·정렬된 모든 언어를 균일한 전체 폭 행으로 표시
                                    for lang in &filtered {
                                        let is_current = lang.id == current_id;
                                        let label = format_language_picker_row(lang, is_current);
                                        if ui
                                            .add_sized(
                                                [ui.available_width(), 24.0],
                                                egui::Button::selectable(is_current, ())
                                                    .left_text(label),
                                            )
                                            .clicked()
                                        {
                                            selected_id = Some(lang.id);
                                        }
                                    }
                                });
                        }
                    });

                ui.add_space(4.0);
                ui.small(self.state.i18n.format(
                    "lang_picker_count",
                    &[
                        ("shown", &shown_count.to_string()),
                        ("total", &total_count.to_string()),
                    ],
                ));
            });

        if !open {
            self.state.language_picker_open = false;
        }
        if let Some(id) = selected_id {
            self.state.language_picker_open = false;
            self.state.language_picker_query.clear();
            self.run_command(ids::VIEW_SET_LANGUAGE, json!({ "language": id }));
        }
    }
}

/// 프로그래밍 언어 목록을 검색어로 필터링하고 정렬한다. (`Plain Text` 최상단, 나머지 이름순)
pub(crate) fn filter_and_sort_languages(query: &str) -> Vec<&'static mdx_core::language::LanguageDef> {
    let q = query.trim().to_lowercase();
    let q_no_dot = q.strip_prefix('.').unwrap_or(&q);
    let mut langs: Vec<_> = all_languages()
        .into_iter()
        .filter(|l| {
            if q.is_empty() {
                return true;
            }
            l.display_name.to_lowercase().contains(&q)
                || l.id.to_lowercase().contains(&q)
                || l.extensions.iter().any(|e| e.to_lowercase().contains(q_no_dot))
                || l.file_names.iter().any(|f| f.to_lowercase().contains(&q))
        })
        .collect();
    langs.sort_by(|a, b| {
        let a_plain = a.id == mdx_core::language::PLAIN_TEXT;
        let b_plain = b.id == mdx_core::language::PLAIN_TEXT;
        b_plain
            .cmp(&a_plain)
            .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
            .then_with(|| a.id.cmp(b.id))
    });
    langs
}

/// 프로그래밍 언어 선택 창의 단일 행 표시 문자열을 만든다.
pub(crate) fn format_language_picker_row(lang: &mdx_core::language::LanguageDef, is_current: bool) -> String {
    let prefix = if is_current { "✓ " } else { "   " };
    if lang.extensions.is_empty() {
        format!("{prefix}{} ({})", lang.display_name, lang.id)
    } else {
        let preview_count = lang.extensions.len().min(4);
        let mut exts = lang.extensions[..preview_count]
            .iter()
            .map(|e| format!(".{e}"))
            .collect::<Vec<_>>()
            .join(", ");
        if lang.extensions.len() > preview_count {
            exts.push_str(", …");
        }
        format!("{prefix}{} ({})  —  {exts}", lang.display_name, lang.id)
    }
}

/// 배너 클릭 동작
enum BannerAction {
    Dismiss,
    OpenEncodingReopen,
    ReloadFromDisk,
    ForceReopen(Charset),
    IgnoreExternal,
}

/// 파일 트리 재귀 그리기 (지연 로딩)
fn draw_tree_node(ui: &mut Ui, node: &mut FileTreeNode, open_file: &mut Option<PathBuf>) {
    if node.is_dir {
        let header = egui::CollapsingHeader::new(&node.name)
            .id_salt(&node.path)
            .default_open(node.expanded);
        let resp = header.show(ui, |ui| {
            node.ensure_loaded();
            for child in &mut node.children {
                draw_tree_node(ui, child, open_file);
            }
        });
        node.expanded = resp.fully_open();
    } else if ui.selectable_label(false, &node.name).clicked() {
        *open_file = Some(node.path.clone());
    }
}

/// SVG 아이콘을 고정 크기로 래스터화해 egui 텍스처에 적재한다.
fn load_toolbar_icon_texture(
    ctx: &egui::Context,
    name: &str,
    svg: &str,
) -> Result<TextureHandle, String> {
    let image = rasterize_toolbar_icon(svg)?;
    Ok(ctx.load_texture(name, image, TextureOptions::LINEAR))
}

/// 단색 Material Icons SVG 를 비선형 RGBA 픽셀로 변환한다.
fn rasterize_toolbar_icon(svg: &str) -> Result<ColorImage, String> {
    use resvg::{tiny_skia, usvg};

    let tree = usvg::Tree::from_str(svg, &usvg::Options::default())
        .map_err(|err| format!("SVG 파싱 실패: {err}"))?;
    let source_size = tree.size();
    let scale_x = TOOLBAR_ICON_RASTER_SIZE as f32 / source_size.width().max(1.0);
    let scale_y = TOOLBAR_ICON_RASTER_SIZE as f32 / source_size.height().max(1.0);
    let mut pixmap = tiny_skia::Pixmap::new(TOOLBAR_ICON_RASTER_SIZE, TOOLBAR_ICON_RASTER_SIZE)
        .ok_or_else(|| "아이콘 픽스맵 할당 실패".to_string())?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale_x, scale_y),
        &mut pixmap.as_mut(),
    );

    // tiny-skia 의 premultiplied alpha 를 egui 의 비선형 RGBA 로 복원한다.
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = pixel[3];
        if alpha > 0 && alpha < 255 {
            let alpha_unit = alpha as f32 / 255.0;
            pixel[0] = ((pixel[0] as f32 / alpha_unit).round().min(255.0)) as u8;
            pixel[1] = ((pixel[1] as f32 / alpha_unit).round().min(255.0)) as u8;
            pixel[2] = ((pixel[2] as f32 / alpha_unit).round().min(255.0)) as u8;
        }
    }

    Ok(ColorImage::from_rgba_unmultiplied(
        [
            TOOLBAR_ICON_RASTER_SIZE as usize,
            TOOLBAR_ICON_RASTER_SIZE as usize,
        ],
        &rgba,
    ))
}

/// 단일 파일 명령 아이콘 버튼을 그리고, 테마 글자색으로 아이콘을 틴트한다.
fn toolbar_button(
    ui: &mut Ui,
    icon: Option<&TextureHandle>,
    fallback: &str,
    tooltip: &str,
) -> bool {
    let button = if let Some(texture) = icon {
        egui::Button::image(
            egui::Image::new(texture)
                .fit_to_exact_size(egui::Vec2::splat(ui.text_style_height(&egui::TextStyle::Body))),
        )
        .image_tint_follows_text_color(true)
    } else {
        egui::Button::new(fallback)
    };
    ui.add(button.min_size(egui::Vec2::new(28.0, ui.spacing().interact_size.y)))
        .on_hover_text(tooltip)
        .clicked()
}

/// IPC 요청을 UI 스레드로 전달하고 응답을 기다린다.
fn handle_ipc_request(
    tx: &mpsc::Sender<IpcUiEvent>,
    ctx: &egui::Context,
    req: IpcRequest,
) -> IpcResponse {
    match req.method.as_str() {
        "app.openPaths" => {
            let paths: Vec<PathBuf> = req
                .params
                .get("paths")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(PathBuf::from)
                        .collect()
                })
                .unwrap_or_default();
            let _ = tx.send(IpcUiEvent::OpenPaths(paths));
            ctx.request_repaint();
            IpcResponse::success(json!({ "opened": true }))
        }
        "mcp.listCommands" => {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(IpcUiEvent::ListCommands { reply: reply_tx }).is_err() {
                return IpcResponse::failure("에디터 응답 채널 닫힘");
            }
            ctx.request_repaint();
            match reply_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(metas) => IpcResponse::success(json!({ "commands": metas })),
                Err(_) => IpcResponse::failure("에디터 응답 시간 초과"),
            }
        }
        "mcp.callCommand" => {
            let Some(id) = req.params.get("id").and_then(Value::as_str).map(str::to_string) else {
                return IpcResponse::failure("id 가 필요합니다");
            };
            let args = req.params.get("args").cloned().unwrap_or(json!({}));
            let from_mcp = req.params.get("fromMcp").and_then(Value::as_bool).unwrap_or(true);
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx
                .send(IpcUiEvent::RunCommand {
                    id,
                    args,
                    from_mcp,
                    reply: reply_tx,
                })
                .is_err()
            {
                return IpcResponse::failure("에디터 응답 채널 닫힘");
            }
            ctx.request_repaint();
            match reply_rx.recv_timeout(Duration::from_secs(60)) {
                Ok(Ok(val)) => IpcResponse::success(val),
                Ok(Err(err)) => IpcResponse::failure(err),
                Err(_) => IpcResponse::failure("에디터 응답 시간 초과"),
            }
        }
        "mcp.listResources" => {
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(IpcUiEvent::ListResources { reply: reply_tx }).is_err() {
                return IpcResponse::failure("에디터 응답 채널 닫힘");
            }
            ctx.request_repaint();
            match reply_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(resources) => IpcResponse::success(json!({ "resources": resources })),
                Err(_) => IpcResponse::failure("에디터 응답 시간 초과"),
            }
        }
        "mcp.readResource" => {
            let Some(uri) = req.params.get("uri").and_then(Value::as_str).map(str::to_string) else {
                return IpcResponse::failure("uri 가 필요합니다");
            };
            let (reply_tx, reply_rx) = mpsc::channel();
            if tx.send(IpcUiEvent::ReadResource { uri, reply: reply_tx }).is_err() {
                return IpcResponse::failure("에디터 응답 채널 닫힘");
            }
            ctx.request_repaint();
            match reply_rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(contents)) => IpcResponse::success(json!({ "contents": contents })),
                Ok(Err(err)) => IpcResponse::failure(err),
                Err(_) => IpcResponse::failure("에디터 응답 시간 초과"),
            }
        }
        _ => IpcResponse::failure(format!("알 수 없는 IPC 메서드: {}", req.method)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_toolbar_svg_assets() {
        for svg in [
            TOOLBAR_NEW_SVG,
            TOOLBAR_SAVE_SVG,
            TOOLBAR_SAVE_AS_SVG,
            TOOLBAR_OPEN_SVG,
        ] {
            let image = rasterize_toolbar_icon(svg).unwrap();
            assert_eq!(
                image.resolution(),
                [
                    TOOLBAR_ICON_RASTER_SIZE as usize,
                    TOOLBAR_ICON_RASTER_SIZE as usize
                ]
            );
            assert!(image.pixels().iter().any(|pixel| pixel.a() > 0));
        }
    }

    #[test]
    fn language_picker_sorts_plain_first_and_filters_by_name_id_and_extension() {
        let all = filter_and_sort_languages("");
        assert!(!all.is_empty());
        assert_eq!(all[0].id, mdx_core::language::PLAIN_TEXT);

        // SQL 이름 및 확장자(.ddl) 모두 검색 매칭 확인
        let sql_by_name = filter_and_sort_languages("sql");
        assert!(sql_by_name.iter().any(|l| l.id == "sql"));
        let sql_by_ext = filter_and_sort_languages(".ddl");
        assert!(sql_by_ext.iter().any(|l| l.id == "sql"));

        let sql_def = sql_by_name.iter().find(|l| l.id == "sql").unwrap();
        let row = format_language_picker_row(sql_def, true);
        assert!(row.starts_with("✓ SQL (sql)"));
        assert!(row.contains(".sql"));
    }
}
