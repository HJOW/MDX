//! 애플리케이션 핵심 상태와 커맨드 레지스트리 등록 (GUI/단축키/팔레트/MCP 공용 진입점).

use crate::assoc::{self, AssocOs, AssocState, AssocStatus};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use mdx_core::buffer::{Position, Selection, TextBuffer};
use mdx_core::column::{ColumnPos, ColumnSelection, MAX_COLUMN};
use mdx_core::command::{CommandError, CommandKind, CommandMeta, CommandRegistry, ids};
use mdx_core::config::{AppConfig, AppPaths};
use mdx_core::encoding::Charset;
use mdx_core::i18n::{I18nCatalog, UiLanguage};
use mdx_core::language;
use mdx_core::large_file::stream_find_in_buffer;
use mdx_core::lines::LineEnding;
use mdx_core::memory::{BudgetKind, BudgetTracker};
use mdx_core::search::{FolderSearchHit, SearchMatch, SearchOptions, find_all_in_str, replace_all_in_str, search_folder};
use mdx_core::text_ops;
use mdx_core::theme::{Theme, ThemePreference};
use mdx_markdown::{ImageCache, ViewMode};
use mdx_mermaid::{MermaidCache, new_mermaid_budget};
use mdx_syntax::{SyntaxEngine, new_highlight_budget};
use serde_json::{Value, json};

use crate::document::DocumentTab;
use crate::editor_widget::{delete_selection, replace_selection_with, select_all, selected_text};
use crate::platform;

/// 사이드바 탭 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    /// 파일 탐색기 (1.17)
    Files,
    /// 폴더 전체 검색 (1.18)
    Search,
    /// Git 소스 제어 (Phase 8)
    Git,
}

/// 설정 창의 상단 영역 탭 종류
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    /// 일반 설정
    #[default]
    General,
    /// 글꼴 설정
    Font,
    /// 편집기 설정
    Editor,
    /// Git 및 MCP 설정
    GitMcp,
    /// 파일 연결 및 기본 프로그램 설정
    DefaultPrograms,
    /// 확장 기능 관리
    Extensions,
    /// 확장이 기여한 설정 탭 (`ext.settings_tabs` 의 순번, 21.3)
    ExtensionView(usize),
}

/// 지연 로딩 파일 트리 노드 (1.17)
#[derive(Clone, Debug)]
pub struct FileTreeNode {
    /// 파일/폴더 전체 경로
    pub path: PathBuf,
    /// 표시 이름
    pub name: String,
    /// 디렉터리 여부
    pub is_dir: bool,
    /// 펼침 여부
    pub expanded: bool,
    /// 하위 항목을 한 번이라도 읽었는지 (지연 로딩)
    pub loaded: bool,
    /// 하위 항목 목록
    pub children: Vec<FileTreeNode>,
}

impl FileTreeNode {
    /// 폴더 루트 노드를 만든다.
    pub fn new_dir(path: PathBuf) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| path.display().to_string());
        FileTreeNode {
            path,
            name,
            is_dir: true,
            expanded: false,
            loaded: false,
            children: Vec::new(),
        }
    }

    /// 아직 로드하지 않았다면 디렉터리 직계 자식만 읽는다.
    pub fn ensure_loaded(&mut self) {
        if !self.is_dir || self.loaded {
            return;
        }
        self.loaded = true;
        let Ok(entries) = std::fs::read_dir(&self.path) else { return };
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        // 폴더 우선, 이름 순 정렬
        for entry in entries.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == "target" || name == "node_modules" {
                continue;
            }
            let is_dir = p.is_dir();
            let node = FileTreeNode {
                path: p,
                name,
                is_dir,
                expanded: false,
                loaded: false,
                children: Vec::new(),
            };
            if is_dir {
                dirs.push(node);
            } else {
                files.push(node);
            }
        }
        dirs.sort_by_key(|a| a.name.to_lowercase());
        files.sort_by_key(|a| a.name.to_lowercase());
        dirs.extend(files);
        self.children = dirs;
    }
}

/// UI 대화상자 요청 (커맨드가 UI 다이얼로그를 열어야 할 때 사용)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingModal {
    /// 저장 확인 후 탭 닫기 (탭 ID)
    CloseTab(u64),
    /// 저장 확인 후 앱 종료
    Quit,
    /// 메모 복원본 저장 실패로 종료를 진행할 수 없는 상태
    RecoveryFailure { error: String },
    /// 캐릭터셋 지정 저장 확인 다이얼로그 (탭 ID, 대상 캐릭터셋, 문제 위치)
    LossySave {
        tab_id: u64,
        charset: Charset,
        line: usize,
        col: usize,
        ch: char,
    },
}

/// MCP 파괴적 커맨드 사용자 확인 대기 요청 (`9.7`)
pub struct McpConfirmRequest {
    /// 커맨드 ID
    pub command_id: String,
    /// 커맨드 제목
    pub title: String,
    /// 전달된 인자 문자열
    pub args: Value,
    /// 실행 결과 회신 채널
    pub reply: Sender<Result<Value, String>>,
}

/// 찾기/바꾸기 UI 상태
#[derive(Clone, Debug, Default)]
pub struct FindBarState {
    pub open: bool,
    pub show_replace: bool,
    pub query: String,
    pub replacement: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub error: Option<String>,
}

/// 폴더 전체 검색 상태
#[derive(Clone, Debug, Default)]
pub struct FolderSearchState {
    pub query: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub use_regex: bool,
    pub hits: Vec<FolderSearchHit>,
    pub searching: bool,
    pub error: Option<String>,
}

/// 앱 공유 상태 (`CommandRegistry<AppState>` 컨텍스트)
pub struct AppState {
    pub paths: AppPaths,
    pub config: AppConfig,
    pub i18n: I18nCatalog,
    pub light_theme: Theme,
    pub dark_theme: Theme,
    pub os_dark: bool,
    pub theme_dirty: bool,
    /// 기본 글꼴 변경 시 다음 프레임에서 폰트를 즉시 재적용하기 위한 플래그 (Phase 13)
    pub font_dirty: bool,

    pub tabs: Vec<DocumentTab>,
    pub active_tab: usize,
    pub next_tab_id: u64,

    pub workspace_root: Option<PathBuf>,
    pub file_tree: Option<FileTreeNode>,
    pub sidebar_open: bool,
    pub sidebar_tab: SidebarTab,
    /// 우측 사이드바에 표시하는 확장 화면 ID. 사라졌거나 비어 있으면 첫 화면을 쓴다 (21.3)
    pub right_sidebar_view: String,

    pub find_bar: FindBarState,
    pub folder_search: FolderSearchState,
    pub goto_line_open: bool,
    pub goto_line_input: String,
    pub command_palette_open: bool,
    pub command_palette_query: String,
    pub settings_open: bool,
    /// 프로그램 및 써드파티 라이선스 고지 팝업 표시 여부 (Phase 18.2)
    pub license_notices_open: bool,
    /// 이미 열려 있는 별도 설정 창을 다시 호출했을 때 포커스를 주기 위한 플래그 (13.1)
    pub settings_focus_requested: bool,
    /// 설정 창에서 마지막으로 선택한 탭 (17.3)
    pub settings_tab: SettingsTab,
    /// 마지막으로 편집기 자동 포커스를 판단한 탭 ID. 활성 탭이 이 값과 다르면 새로 포커스를 준다 (16.3)
    pub editor_focused_tab: Option<u64>,
    /// 설정 창 글꼴 검색 입력어 (13.4)
    pub settings_font_filter: String,
    /// 경량 스캔된 사용 가능 글꼴 목록 (설정 창 최초 열림 시 지연 채움, 13.3)
    pub available_fonts: Option<Vec<crate::fonts::FontCandidate>>,
    /// 「기본 프로그램」 탭에서 선택한 언어 ID (17.6)
    pub assoc_selected: &'static str,
    /// 선택 언어의 파일 연결 상태 캐시 (언어 ID, 조회 결과). 다시 조회하려면 `None`.
    pub assoc_status: Option<(&'static str, Result<crate::assoc::AssocStatus, String>)>,
    pub encoding_picker_mode: Option<EncodingPickerMode>,
    pub language_picker_open: bool,
    /// 프로그래밍 언어 선택 창 검색어
    pub language_picker_query: String,
    /// 언어 선택 창이 방금 열려 검색창 포커스가 필요한지 여부
    pub language_picker_just_opened: bool,

    pub pending_modal: Option<PendingModal>,
    pub status_message: Option<(String, Instant)>,

    /// Ctrl+K 코드 단축키 대기 여부
    pub chord_ctrl_k: bool,
    /// 앱 종료 허용 여부 (저장 확인 통과 시 true)
    pub allow_close: bool,

    pub region_hint: Option<&'static str>,
    pub undo_budget: Arc<BudgetTracker>,
    pub doc_budget: Arc<BudgetTracker>,
    pub block_budget: Arc<BudgetTracker>,
    pub highlight_budget: Arc<BudgetTracker>,
    pub syntax_engine: Arc<SyntaxEngine>,
    pub image_cache: ImageCache,
    pub mermaid_cache: MermaidCache,

    /// 파일 감시 이벤트 수신 채널 (외부 변경 감지용)
    pub watch_rx: Receiver<PathBuf>,
    pub watch_tx: Sender<PathBuf>,

    /// 폴더 검색 비동기 결과 수신
    pub search_rx: Option<Receiver<Result<Vec<FolderSearchHit>, String>>>,
    pub search_cancel: Option<Arc<AtomicBool>>,

    /// 비-GUI 명령에서 요청된 다이얼로그 플래그
    pub request_open_file_dialog: bool,
    pub request_open_folder_dialog: bool,
    pub request_save_as_dialog: bool,
    pub request_save_encoding_dialog: Option<Charset>,
    /// 인쇄 미리보기 요청 (Phase 7)
    pub request_print_preview: bool,
    /// PDF 내보내기 요청 (지정 경로 없으면 다이얼로그)
    pub request_export_pdf: Option<Option<PathBuf>>,
    /// Git 복제 폴더 선택 다이얼로그 요청 (Phase 8)
    pub request_clone_url: Option<String>,
    /// Git 소스 제어 및 Diff/Blame 상태 (Phase 8)
    pub git: crate::git_ui::GitPanelState,
    /// MCP 파괴적 커맨드 사용자 확인 대기 (9.7)
    pub pending_mcp_confirm: Option<McpConfirmRequest>,
    /// 확장 기능 런타임 상태 (Phase 10)
    pub ext: crate::ext_ui::ExtensionHostState,
    /// WASM 확장에서 예약한 후속 에디터 커맨드 (10.3)
    pub ext_queued_commands: Vec<(String, Value)>,
}

/// 커맨드 인자에서 등록 대상 언어를 찾는다.
fn language_argument(args: &Value) -> Result<&'static str, CommandError> {
    let id = args
        .get("language")
        .and_then(Value::as_str)
        .ok_or_else(|| CommandError::InvalidArgs("language 인자가 필요합니다".into()))?;
    assoc::ensure_registrable(AssocOs::current(), id)
        .map(|l| l.id)
        .map_err(CommandError::InvalidArgs)
}

/// 파일 연결 상태를 커맨드 결과 JSON 으로 만든다.
fn association_json(language_id: &str, status: &AssocStatus) -> Value {
    let state = match status.state {
        AssocState::Unregistered => "unregistered",
        AssocState::Registered => "registered",
        AssocState::RegisteredOtherPath => "registeredOtherPath",
    };
    json!({
        "language": language_id,
        "state": state,
        "complete": status.is_complete(),
        "missing": status.missing,
        "pending": status.pending,
    })
}

/// 상태 표시줄 캐릭터셋 팝업 모드
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodingPickerMode {
    Reopen,
    Save,
}

impl AppState {
    /// 기본 상태 생성 및 설정 로드
    pub fn new(os_dark: bool) -> Self {
        let paths = AppPaths::resolve();
        let config = AppConfig::load_or_default(&paths.config_file).unwrap_or_default();
        let i18n = I18nCatalog::new(config.language);
        let locale = platform::system_locale();
        let region_hint = platform::region_hint_from_locale(locale.as_deref());
        let undo_budget = Arc::new(BudgetTracker::new(BudgetKind::Undo));
        let doc_budget = Arc::new(BudgetTracker::new(BudgetKind::Documents));
        let block_budget = Arc::new(BudgetTracker::new(BudgetKind::LargeFileBlocks));
        let highlight_budget = new_highlight_budget();
        let syntax_engine = Arc::new(SyntaxEngine::new());
        let doc_render_budget = Arc::new(BudgetTracker::new(BudgetKind::DocumentRender));
        let image_cache = ImageCache::new(doc_render_budget);
        let mermaid_cache = MermaidCache::new(new_mermaid_budget());
        let (watch_tx, watch_rx) = mpsc::channel();

        let mut state = AppState {
            paths,
            config,
            i18n,
            light_theme: Theme::builtin_light(),
            dark_theme: Theme::builtin_dark(),
            os_dark,
            theme_dirty: true,
            font_dirty: false,
            tabs: Vec::new(),
            active_tab: 0,
            next_tab_id: 1,
            workspace_root: None,
            file_tree: None,
            sidebar_open: false,
            sidebar_tab: SidebarTab::Files,
            right_sidebar_view: String::new(),
            find_bar: FindBarState::default(),
            folder_search: FolderSearchState::default(),
            goto_line_open: false,
            goto_line_input: String::new(),
            command_palette_open: false,
            command_palette_query: String::new(),
            settings_open: false,
            license_notices_open: false,
            settings_focus_requested: false,
            settings_tab: SettingsTab::General,
            editor_focused_tab: None,
            settings_font_filter: String::new(),
            available_fonts: None,
            assoc_selected: mdx_core::language::MARKDOWN,
            assoc_status: None,
            encoding_picker_mode: None,
            language_picker_open: false,
            language_picker_query: String::new(),
            language_picker_just_opened: false,
            pending_modal: None,
            status_message: None,
            chord_ctrl_k: false,
            allow_close: false,
            region_hint,
            undo_budget,
            doc_budget,
            block_budget,
            highlight_budget,
            syntax_engine,
            image_cache,
            mermaid_cache,
            watch_rx,
            watch_tx,
            search_rx: None,
            search_cancel: None,
            request_open_file_dialog: false,
            request_open_folder_dialog: false,
            request_save_as_dialog: false,
            request_save_encoding_dialog: None,
            request_print_preview: false,
            request_export_pdf: None,
            request_clone_url: None,
            git: crate::git_ui::GitPanelState::default(),
            pending_mcp_confirm: None,
            ext: crate::ext_ui::ExtensionHostState::default(),
            ext_queued_commands: Vec::new(),
        };
        state.new_untitled_tab();
        state
    }

    /// 이름, 표시 이름 또는 고유 ID 로 등록된 확장 테마를 찾는다 (Phase 23.2).
    pub fn find_custom_theme(&self, query: &str) -> Option<&mdx_ext_host::ContributedTheme> {
        let key = query.trim();
        if key.is_empty() {
            return None;
        }
        self.ext
            .custom_themes
            .iter()
            .find(|t| t.display_name == key || t.display_name.eq_ignore_ascii_case(key))
            .or_else(|| {
                self.ext
                    .custom_themes
                    .iter()
                    .find(|t| t.theme.id.as_deref().is_some_and(|id| id.eq_ignore_ascii_case(key)))
            })
            .or_else(|| {
                self.ext
                    .custom_themes
                    .iter()
                    .find(|t| t.theme.name == key || t.theme.name.eq_ignore_ascii_case(key))
            })
    }

    /// 현재 설정에 의해 실제로 선택된 확장 테마 항목을 돌려준다.
    pub fn active_custom_theme(&self) -> Option<&mdx_ext_host::ContributedTheme> {
        self.config.custom_theme.as_deref().and_then(|name| self.find_custom_theme(name))
    }

    /// 현재 유효 테마 (커스텀 확장 테마 지정 시 우선 적용, 비활성 시 내장 테마로 폴백)
    pub fn active_theme(&self) -> &Theme {
        if let Some(custom) = self.active_custom_theme() {
            return &custom.theme;
        }
        match self.config.theme {
            ThemePreference::Light => &self.light_theme,
            ThemePreference::Dark => &self.dark_theme,
            ThemePreference::System => {
                if self.os_dark {
                    &self.dark_theme
                } else {
                    &self.light_theme
                }
            }
        }
    }

    /// MCP `resources/list` 용 열린 문서/작업 공간 리소스 목록 (`9.5`)
    pub fn list_mcp_resources(&self) -> Vec<Value> {
        let mut list = vec![json!({
            "uri": "mdx://workspace/info",
            "name": "MDX Workspace Info",
            "description": "열린 작업 폴더, 활성 탭 ID, 열린 탭 목록 요약",
            "mimeType": "application/json"
        })];
        for tab in &self.tabs {
            let mime = if tab.language.id == "markdown" {
                "text/markdown"
            } else {
                "text/plain"
            };
            list.push(json!({
                "uri": format!("mdx://tab/{}", tab.id),
                "name": tab.title,
                "description": tab.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "제목 없음 (미저장)".into()),
                "mimeType": mime
            }));
        }
        list
    }

    /// MCP `resources/read` 용 리소스 본문 조회 (`9.5`, 대용량 파일은 최대 2MB 까지만 안전하게 읽기)
    pub fn read_mcp_resource(&self, uri: &str) -> Result<Vec<Value>, String> {
        const MAX_RESOURCE_BYTES: usize = 2 * 1024 * 1024;
        if uri == "mdx://workspace/info" {
            let tabs_json: Vec<Value> = self
                .tabs
                .iter()
                .enumerate()
                .map(|(idx, t)| {
                    json!({
                        "id": t.id,
                        "active": idx == self.active_tab,
                        "title": t.title,
                        "path": t.path.as_ref().map(|p| p.display().to_string()),
                        "language": t.language.id,
                        "dirty": t.buffer.is_dirty(),
                        "bytes": t.buffer.len_bytes(),
                    })
                })
                .collect();
            let payload = json!({
                "workspaceRoot": self.workspace_root.as_ref().map(|p| p.display().to_string()),
                "tabs": tabs_json,
            });
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": "application/json",
                "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
            })]);
        }
        if let Some(id_str) = uri.strip_prefix("mdx://tab/")
            && let Ok(tab_id) = id_str.parse::<u64>()
            && let Some(tab) = self.tabs.iter().find(|t| t.id == tab_id)
        {
            let total = tab.buffer.len_bytes() as usize;
            let mut text = if total <= MAX_RESOURCE_BYTES {
                tab.buffer.to_full_string().map_err(|e| e.to_string())?
            } else {
                // 대용량 파일은 메모리 보호를 위해 앞 2MB 까지만 읽는다
                let mut head = String::new();
                let limit_lines = tab.buffer.len_lines().unwrap_or(10_000).min(10_000);
                for ln in 0..limit_lines {
                    let _ = tab.buffer.read_line(ln, &mut head);
                    if head.len() >= MAX_RESOURCE_BYTES {
                        break;
                    }
                }
                head.push_str("\n\n[... MDX MCP: 대용량 문서이므로 앞부분 일부만 표시됨 ...]");
                head
            };
            if text.len() > MAX_RESOURCE_BYTES {
                let mut end = MAX_RESOURCE_BYTES;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
            }
            let mime = if tab.language.id == "markdown" {
                "text/markdown"
            } else {
                "text/plain"
            };
            return Ok(vec![json!({
                "uri": uri,
                "mimeType": mime,
                "text": text
            })]);
        }
        Err(format!("존재하지 않는 리소스 URI: {uri}"))
    }

    /// 활성 탭 불변 참조
    pub fn current_tab(&self) -> Option<&DocumentTab> {
        self.tabs.get(self.active_tab)
    }

    /// 활성 탭 가변 참조
    pub fn current_tab_mut(&mut self) -> Option<&mut DocumentTab> {
        self.tabs.get_mut(self.active_tab)
    }

    /// 하단 상태 알림 설정
    pub fn notify(&mut self, msg: impl Into<String>) {
        self.status_message = Some((msg.into(), Instant::now()));
    }

    /// 언어를 기본 프로그램으로 등록하고 상태 캐시와 알림을 갱신한다. (17.4 ~ 17.6)
    pub fn register_file_association(&mut self, language_id: &str) -> Result<AssocStatus, String> {
        let lang = assoc::ensure_registrable(AssocOs::current(), language_id)?;
        self.assoc_status = None;
        let status = assoc::register(lang.id)?;
        // 확정이 남은 확장자가 있으면 완료로 알리지 않는다
        let message = if status.pending.is_empty() {
            self.i18n.format(
                "assoc_registered_message",
                &[("language", lang.display_name), ("exts", &assoc::dotted_extensions(&lang.extensions))],
            )
        } else {
            self.i18n.format(
                "assoc_pending_message",
                &[("language", lang.display_name), ("exts", &assoc::dotted_extensions(&status.pending))],
            )
        };
        self.notify(message);
        self.assoc_status = Some((lang.id, Ok(status.clone())));
        Ok(status)
    }

    /// 언어의 기본 프로그램 등록을 해제하고 상태 캐시와 알림을 갱신한다.
    pub fn unregister_file_association(&mut self, language_id: &str) -> Result<(), String> {
        let lang = assoc::ensure_registrable(AssocOs::current(), language_id)?;
        self.assoc_status = None;
        assoc::unregister(lang.id)?;
        let message = self.i18n.format("assoc_unregistered_message", &[("language", lang.display_name)]);
        self.notify(message);
        Ok(())
    }

    /// 오래된 알림 정리
    pub fn expire_notification(&mut self) {
        if let Some((_, at)) = &self.status_message
            && at.elapsed() > Duration::from_secs(5)
        {
            self.status_message = None;
        }
    }

    /// 새 빈 탭 추가
    pub fn new_untitled_tab(&mut self) -> usize {
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let title = self.i18n.get("tab_untitled").to_string();
        let mut tab = DocumentTab::new_empty(
            id,
            title,
            self.undo_budget.clone(),
            self.doc_budget.clone(),
            &self.syntax_engine,
            self.highlight_budget.clone(),
        );
        tab.recovery_id = Some(crate::recovery::new_recovery_id(id));
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
        self.active_tab
    }

    /// 파일 또는 폴더 경로 열기
    pub fn open_path(&mut self, path: &Path) -> Result<(), String> {
        if path.is_dir() {
            self.open_folder(path.to_path_buf());
            return Ok(());
        }
        let canon = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        // 이미 열려 있는 파일이면 해당 탭으로 전환
        if let Some(idx) = self.tabs.iter().position(|t| t.path.as_ref() == Some(&canon)) {
            self.active_tab = idx;
            // 같은 파일을 다시 열어도 바로 입력할 수 있게 자동 포커스를 다시 준다
            self.editor_focused_tab = None;
            return Ok(());
        }
        let id = self.next_tab_id;
        self.next_tab_id += 1;
        let tab = DocumentTab::open_file(
            id,
            canon,
            self.region_hint,
            self.undo_budget.clone(),
            self.doc_budget.clone(),
            self.block_budget.clone(),
            &self.syntax_engine,
            self.highlight_budget.clone(),
        )?;
        // 유일한 탭이 수정되지 않은 빈 새 탭이면 교체한다
        if self.tabs.len() == 1
            && self.tabs[0].path.is_none()
            && !self.tabs[0].buffer.is_dirty()
            && self.tabs[0].buffer.len_bytes() == 0
        {
            self.tabs[0] = tab;
            self.active_tab = 0;
        } else {
            self.tabs.push(tab);
            self.active_tab = self.tabs.len() - 1;
        }
        if self.git.repo_root.is_none() {
            crate::git_ui::refresh_git_repo(self);
        } else {
            self.git.gutter_cache_key = None;
        }
        Ok(())
    }

    /// 창에 드롭된 경로를 연다. 파일은 현재 창의 탭으로, 폴더는 작업 영역으로 연다. (20.1)
    ///
    /// 작업 영역은 하나뿐이므로 폴더가 여러 개면 첫 번째만 열고 나머지는 건너뛴다.
    /// 열지 못했거나 건너뛴 항목은 알림으로 표시하고, 하나라도 열었으면 true 를 반환한다.
    pub fn open_dropped_paths(&mut self, paths: &[PathBuf]) -> bool {
        let (dirs, files): (Vec<&PathBuf>, Vec<&PathBuf>) = paths.iter().partition(|p| p.is_dir());
        let mut opened = false;
        let mut notices = Vec::new();

        // 폴더를 먼저 열어 git 기준 폴더를 정한 뒤 파일 탭을 연다
        if let Some((first, skipped)) = dirs.split_first() {
            self.open_folder(first.to_path_buf());
            opened = true;
            if !skipped.is_empty() {
                notices.push(self.i18n.format(
                    "drop_folders_skipped",
                    &[("path", &first.display().to_string()), ("count", &skipped.len().to_string())],
                ));
            }
        }
        // 일부 파일을 열지 못해도 나머지 파일은 계속 연다
        for file in files {
            match self.open_path(file) {
                Ok(()) => opened = true,
                Err(error) => notices.push(self.i18n.format(
                    "drop_open_failed",
                    &[("path", &file.display().to_string()), ("error", &error)],
                )),
            }
        }
        if !notices.is_empty() {
            self.notify(notices.join(" | "));
        }
        opened
    }

    /// 사용 가능한 메모 복원본을 문서 탭으로 로드한다. 읽을 수 없는 파일은 경고 목록으로 돌려준다.
    pub fn restore_memos(&mut self) -> Result<(usize, Vec<String>), String> {
        if !self.config.memo_enabled {
            return Ok((0, Vec::new()));
        }
        let (memos, mut warnings) = crate::recovery::load_memos(&self.paths)?;
        let mut replace_blank = self.tabs.len() == 1
            && self.tabs[0].path.is_none()
            && self.tabs[0].buffer.len_bytes() == 0
            && !self.tabs[0].buffer.is_dirty();
        // 곧 교체할 시작용 빈 탭 ID 는 디스크 복원본과 충돌 판정하지 않는다.
        let existing_ids: std::collections::HashSet<_> = self
            .tabs
            .iter()
            .filter_map(|tab| tab.recovery_id.as_deref())
            .filter(|_| !replace_blank)
            .map(str::to_string)
            .collect();
        let mut restored_ids = Vec::new();
        let mut active_restored: Option<usize> = None;

        // 복원 순서대로 탭을 만들고 각 문서의 원래 커서·인코딩·언어 설정을 되살린다.
        for memo in memos {
            if existing_ids.contains(&memo.id)
                || restored_ids.iter().any(|id: &String| id == &memo.id)
            {
                warnings.push(format!("이미 열린 메모 복원본을 건너뜀: {}", memo.id));
                continue;
            }
            let id = self.next_tab_id;
            self.next_tab_id += 1;
            let title = memo.title.clone();
            let mut tab = DocumentTab::new_empty(
                id,
                title,
                self.undo_budget.clone(),
                self.doc_budget.clone(),
                &self.syntax_engine,
                self.highlight_budget.clone(),
            );
            tab.recovery_id = Some(memo.id.clone());
            tab.charset = memo.charset;
            tab.line_ending = memo.line_ending;
            tab.manual_language = memo.manual_language;
            if let Some(language) = language::language_by_id(&memo.language) {
                tab.language = language;
                tab.highlighter.set_language(&self.syntax_engine, language.id);
            } else if memo.manual_language {
                warnings.push(format!("{}: 알 수 없는 언어 {} (Plain Text 로 복원)", memo.id, memo.language));
            }
            tab.buffer.insert(0, &memo.text).map_err(|e| e.to_string())?;
            tab.selection = memo.selection;
            tab.clamp_selection();
            tab.highlighter.invalidate_from(0);
            tab.original_file_size = memo.text.len() as u64;
            restored_ids.push(memo.id);
            if replace_blank && self.tabs.len() == 1 {
                self.tabs[0] = tab;
                replace_blank = false;
            } else {
                self.tabs.push(tab);
            }
            if memo.active {
                active_restored = Some(self.tabs.len() - 1);
            }
        }
        if let Some(index) = active_restored {
            self.active_tab = index.min(self.tabs.len().saturating_sub(1));
        } else if !restored_ids.is_empty() {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.editor_focused_tab = None;
        Ok((restored_ids.len(), warnings))
    }

    /// 메모 기능 설정을 저장하고, 켤 때 기존 복원본을 즉시 불러오거나 끌 때 현재 복원본을 정리한다.
    pub fn set_memo_enabled(&mut self, enabled: bool) -> Result<(usize, Vec<String>), String> {
        if self.config.memo_enabled == enabled {
            return Ok((0, Vec::new()));
        }
        let mut next = self.config.clone();
        next.memo_enabled = enabled;
        next.save(&self.paths.config_file)?;
        self.config = next;
        if enabled {
            self.restore_memos()
        } else {
            crate::recovery::clear_memos(&self.paths)?;
            Ok((0, Vec::new()))
        }
    }

    /// 이번 프레임에 편집기에 자동 포커스를 줄지 판단하고 기록한다. (16.3)
    ///
    /// 활성 문서가 바뀐 첫 프레임에만, Markdown 이 아닌 문서에 대해 true 를 반환한다.
    /// (Markdown 은 기존 「문서 / 텍스트」 모드 동작을 그대로 유지한다)
    pub fn claim_editor_autofocus(&mut self) -> bool {
        let Some(tab) = self.tabs.get(self.active_tab) else { return false };
        let (id, is_markdown) = (tab.id, tab.supports_markdown_modes());
        let changed = self.editor_focused_tab.replace(id) != Some(id);
        changed && !is_markdown
    }

    /// 폴더(작업 영역) 열기
    pub fn open_folder(&mut self, dir: PathBuf) {
        let mut root = FileTreeNode::new_dir(dir.clone());
        root.expanded = true;
        root.ensure_loaded();
        self.workspace_root = Some(dir);
        self.file_tree = Some(root);
        self.sidebar_open = true;
        self.sidebar_tab = SidebarTab::Files;
        crate::git_ui::refresh_git_repo(self);
    }

    /// 활성 탭 저장 (경로 없으면 Save As 대화상자 요청)
    pub fn save_active_tab(&mut self) -> Result<bool, String> {
        let Some(tab) = self.tabs.get(self.active_tab) else {
            return Ok(false);
        };
        let Some(path) = tab.path.clone() else {
            self.request_save_as_dialog = true;
            return Ok(false);
        };
        let charset = tab.charset;
        self.save_tab_to_path(self.active_tab, &path, charset, false)?;
        Ok(true)
    }

    /// 특정 탭을 지정 경로와 캐릭터셋으로 저장 (표현 불가 문자 확인 포함)
    pub fn save_tab_to_path(
        &mut self,
        idx: usize,
        path: &Path,
        charset: Charset,
        allow_lossy: bool,
    ) -> Result<bool, String> {
        let tab = self.tabs.get_mut(idx).ok_or_else(|| "탭이 없습니다".to_string())?;
        if !allow_lossy && let Some((line, col, ch)) = tab.check_unmappable(charset)? {
            let tab_id = tab.id;
            self.pending_modal = Some(PendingModal::LossySave { tab_id, charset, line, col, ch });
            return Ok(false);
        }
        tab.save_to(path, charset, allow_lossy)?;
        let recovery_id = self.tabs[idx].recovery_id.clone();
        if let Some(recovery_id) = recovery_id.as_deref() {
            crate::recovery::delete_memo(&self.paths, recovery_id)?;
            self.tabs[idx].recovery_id = None;
        }
        self.git.gutter_cache_key = None;
        self.git.pending_refresh_at = Some(Instant::now());
        self.notify(format!("저장 완료: {}", path.display()));
        Ok(true)
    }

    /// 탭 닫기 시도 (저장 안 된 변경이 있으면 확인 모달)
    pub fn try_close_tab(&mut self, idx: usize) -> Result<(), String> {
        let Some(tab) = self.tabs.get(idx) else { return Ok(()) };
        if tab.buffer.is_dirty() {
            self.pending_modal = Some(PendingModal::CloseTab(tab.id));
        } else {
            self.force_close_tab_by_id(tab.id)?;
        }
        Ok(())
    }

    /// 탭 ID 로 강제 닫기
    pub fn force_close_tab_by_id(&mut self, tab_id: u64) -> Result<(), String> {
        if let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) {
            if let Some(recovery_id) = self.tabs[pos].recovery_id.as_deref() {
                crate::recovery::delete_memo(&self.paths, recovery_id)?;
            }
            self.tabs.remove(pos);
            if self.tabs.is_empty() {
                self.new_untitled_tab();
            } else if self.active_tab >= self.tabs.len() {
                self.active_tab = self.tabs.len() - 1;
            }
        }
        Ok(())
    }

    /// 미저장 새 메모가 아닌 변경 문서가 있어 종료 전 일반 저장 확인이 필요한지 판단한다.
    pub fn needs_save_prompt_on_quit(&self) -> bool {
        self.tabs.iter().any(|tab| {
            tab.buffer.is_dirty()
                && !(self.config.memo_enabled && tab.path.is_none())
        })
    }

    /// 정상 종료 전에 내용이 있는 미저장 새 문서를 모두 보존하고 오래된 복원본을 정리한다.
    pub fn persist_memos_for_exit(&self) -> Result<usize, String> {
        if self.config.memo_enabled {
            crate::recovery::persist_memos(&self.paths, &self.tabs, self.active_tab)
        } else {
            Ok(0)
        }
    }

    /// 언어 전환 (ko <-> en) 및 카탈로그 갱신
    pub fn set_ui_language(&mut self, lang: UiLanguage) {
        self.config.language = lang;
        self.i18n = I18nCatalog::new(lang);
        let _ = self.config.save(&self.paths.config_file);
    }

    /// 테마 전환 (Light <-> Dark). 확장 커스텀 테마가 선택되어 있었다면 해제하고 반대 밝기의 내장 테마로 전환한다.
    pub fn toggle_theme(&mut self) {
        let next = match self.active_theme().kind {
            mdx_core::theme::ThemeKind::Light => ThemePreference::Dark,
            mdx_core::theme::ThemeKind::Dark => ThemePreference::Light,
        };
        self.config.custom_theme = None;
        self.config.theme = next;
        self.theme_dirty = true;
        let _ = self.config.save(&self.paths.config_file);
    }

    /// 내장 테마(`"system"`, `"light"`, `"dark"`) 또는 확장 테마(ID/이름/표시 이름)를 지정해 적용한다 (Phase 23.2).
    pub fn set_theme_by_name(&mut self, requested: &str) -> Result<Value, String> {
        let key = requested.trim();
        if key.is_empty() {
            return Err("테마 이름이 비어 있습니다".into());
        }
        if key.eq_ignore_ascii_case("system") {
            self.config.custom_theme = None;
            self.config.theme = ThemePreference::System;
        } else if key.eq_ignore_ascii_case("light") || key.eq_ignore_ascii_case("mdx light") {
            self.config.custom_theme = None;
            self.config.theme = ThemePreference::Light;
        } else if key.eq_ignore_ascii_case("dark") || key.eq_ignore_ascii_case("mdx dark") {
            self.config.custom_theme = None;
            self.config.theme = ThemePreference::Dark;
        } else if let Some(display_name) = self.find_custom_theme(key).map(|t| t.display_name.clone()) {
            self.config.custom_theme = Some(display_name);
        } else {
            return Err(format!("알 수 없는 테마: {key}"));
        }
        self.theme_dirty = true;
        let _ = self.config.save(&self.paths.config_file);
        Ok(self.current_theme_json())
    }

    /// 현재 활성 테마 요약 정보를 JSON 값으로 만든다.
    pub fn current_theme_json(&self) -> Value {
        let active = self.active_theme();
        let active_custom = self.active_custom_theme();
        json!({
            "theme": active.name,
            "id": active.id,
            "kind": match active.kind {
                mdx_core::theme::ThemeKind::Light => "light",
                mdx_core::theme::ThemeKind::Dark => "dark",
            },
            "preference": self.config.theme,
            "customTheme": active_custom.map(|t| t.display_name.as_str()),
        })
    }

    /// 현재 선택 가능한 내장·확장 테마 목록을 JSON 값으로 만든다 (Phase 23.2).
    pub fn list_themes_json(&self) -> Value {
        let active_custom_name = self.active_custom_theme().map(|t| t.display_name.as_str());
        let mut items = Vec::with_capacity(3 + self.ext.custom_themes.len());
        // 내장 테마 선택지 3종 추가
        for (id, name, pref) in [
            ("system", "System", ThemePreference::System),
            ("light", self.light_theme.name.as_str(), ThemePreference::Light),
            ("dark", self.dark_theme.name.as_str(), ThemePreference::Dark),
        ] {
            items.push(json!({
                "id": id,
                "name": name,
                "displayName": name,
                "source": "builtin",
                "active": active_custom_name.is_none() && self.config.theme == pref,
            }));
        }
        // 확장이 기여한 커스텀 테마 항목 추가
        for custom in &self.ext.custom_themes {
            items.push(json!({
                "id": custom.theme.id,
                "name": custom.theme.name,
                "displayName": custom.display_name,
                "kind": match custom.theme.kind {
                    mdx_core::theme::ThemeKind::Light => "light",
                    mdx_core::theme::ThemeKind::Dark => "dark",
                },
                "source": custom.extension_id,
                "active": active_custom_name == Some(custom.display_name.as_str()),
            }));
        }
        json!({
            "current": self.current_theme_json(),
            "themes": items,
        })
    }

    /// 활성 문서에서 검색 실행
    pub fn run_document_find(&mut self) {
        self.find_bar.error = None;
        let opts = SearchOptions {
            query: self.find_bar.query.clone(),
            case_sensitive: self.find_bar.case_sensitive,
            whole_word: self.find_bar.whole_word,
            use_regex: self.find_bar.use_regex,
        };
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        if opts.query.is_empty() {
            tab.search_matches.clear();
            tab.active_match = 0;
            return;
        }
        if tab.is_large_file {
            match stream_find_in_buffer(&tab.buffer, &opts, 0, 500) {
                Ok(stream_hits) => {
                    tab.search_matches = stream_hits
                        .into_iter()
                        .filter_map(|h| {
                            let pos = tab.buffer.position_of(h.start).ok()?;
                            Some(SearchMatch {
                                start: h.start as usize,
                                end: h.end as usize,
                                line: pos.line as usize + 1,
                                column: pos.column as usize + 1,
                            })
                        })
                        .collect();
                    if tab.active_match >= tab.search_matches.len() {
                        tab.active_match = 0;
                    }
                }
                Err(err) => {
                    tab.search_matches.clear();
                    self.find_bar.error = Some(err);
                }
            }
            return;
        }
        let Ok(text) = tab.buffer.to_full_string() else { return };
        match find_all_in_str(&text, &opts) {
            Ok(matches) => {
                tab.search_matches = matches;
                if tab.active_match >= tab.search_matches.len() {
                    tab.active_match = 0;
                }
            }
            Err(err) => {
                tab.search_matches.clear();
                self.find_bar.error = Some(err);
            }
        }
    }

    /// 다음/이전 검색 결과로 이동
    pub fn jump_find_match(&mut self, forward: bool) {
        self.run_document_find();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        if tab.search_matches.is_empty() {
            return;
        }
        if forward {
            tab.active_match = (tab.active_match + 1) % tab.search_matches.len();
        } else {
            tab.active_match = if tab.active_match == 0 {
                tab.search_matches.len() - 1
            } else {
                tab.active_match - 1
            };
        }
        let m = tab.search_matches[tab.active_match].clone();
        if let (Ok(s), Ok(e)) = (
            tab.buffer.position_of(m.start as u64),
            tab.buffer.position_of(m.end as u64),
        ) {
            tab.selection = Selection { anchor: s, head: e };
            tab.scroll_to_line = Some(s.line);
        }
    }

    /// 현재 선택 또는 문서 전체 바꾸기
    pub fn replace_matches(&mut self, replace_all: bool) {
        self.find_bar.error = None;
        let opts = SearchOptions {
            query: self.find_bar.query.clone(),
            case_sensitive: self.find_bar.case_sensitive,
            whole_word: self.find_bar.whole_word,
            use_regex: self.find_bar.use_regex,
        };
        let replacement = self.find_bar.replacement.clone();
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        if replace_all {
            let Ok(text) = tab.buffer.to_full_string() else { return };
            match replace_all_in_str(&text, &replacement, &opts) {
                Ok((new_text, count)) => {
                    let len = tab.buffer.len_bytes();
                    let _ = tab.buffer.delete(0..len);
                    let _ = tab.buffer.insert(0, &new_text);
                    tab.clamp_selection();
                    self.notify(format!("{count}개 바꾸기 완료"));
                    self.run_document_find();
                }
                Err(err) => self.find_bar.error = Some(err),
            }
        } else {
            if tab.search_matches.is_empty() {
                self.jump_find_match(true);
                return;
            }
            let Some(m) = tab.search_matches.get(tab.active_match).cloned() else { return };
            let _ = tab.buffer.delete(m.start as u64..m.end as u64);
            let _ = tab.buffer.insert(m.start as u64, &replacement);
            if let Ok(pos) = tab.buffer.position_of((m.start + replacement.len()) as u64) {
                tab.selection = Selection::caret(pos);
            }
            self.jump_find_match(true);
        }
    }

    /// 폴더 전체 검색 시작 (백그라운드 스레드)
    pub fn start_folder_search(&mut self) {
        let Some(root) = self.workspace_root.clone() else {
            self.folder_search.error = Some("먼저 폴더를 여세요".to_string());
            return;
        };
        if let Some(cancel) = self.search_cancel.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let opts = SearchOptions {
            query: self.folder_search.query.clone(),
            case_sensitive: self.folder_search.case_sensitive,
            whole_word: self.folder_search.whole_word,
            use_regex: self.folder_search.use_regex,
        };
        self.folder_search.error = None;
        self.folder_search.hits.clear();
        self.folder_search.searching = true;
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_bg = Arc::clone(&cancel);
        let (tx, rx) = mpsc::channel();
        self.search_cancel = Some(cancel);
        self.search_rx = Some(rx);
        std::thread::Builder::new()
            .name("mdx-folder-search".into())
            .spawn(move || {
                let res = search_folder(&root, &opts, 2000, &cancel_bg);
                let _ = tx.send(res);
            })
            .ok();
    }

    /// 백그라운드 폴더 검색이 끝났으면 결과를 반영한다.
    pub fn poll_folder_search(&mut self) {
        if let Some(rx) = &self.search_rx
            && let Ok(res) = rx.try_recv()
        {
            self.folder_search.searching = false;
            match res {
                Ok(hits) => self.folder_search.hits = hits,
                Err(err) => self.folder_search.error = Some(err),
            }
            self.search_rx = None;
        }
    }

    /// 우측 사이드바에 지금 표시할 확장 화면의 순번. 화면을 제공하는 확장이 없으면 없음. (21.3)
    pub fn current_sidebar_view(&self) -> Option<usize> {
        let views = &self.ext.sidebar_views;
        views.iter().position(|v| v.view_id == self.right_sidebar_view).or((!views.is_empty()).then_some(0))
    }

    /// 우측 사이드바를 열거나 닫고 설정에 저장한다.
    pub fn set_right_sidebar_open(&mut self, open: bool) {
        if self.config.right_sidebar_open == open {
            return;
        }
        self.config.right_sidebar_open = open;
        if let Err(e) = self.config.save(&self.paths.config_file) {
            self.notify(e);
        }
    }

    /// 활성 문서(또는 선택 영역)에 공백 변환 함수를 적용한다. (Phase 1.19)
    pub fn apply_text_transform(&mut self, op: fn(&str) -> (String, usize)) {
        let Some(tab) = self.tabs.get_mut(self.active_tab) else { return };
        if !tab.view_mode.is_editable() {
            self.notify("문서 모드에서는 편집할 수 없습니다. 텍스트 모드로 전환하세요.");
            return;
        }
        let (range_start, range_end) = if tab.selection.is_empty() {
            (0u64, tab.buffer.len_bytes())
        } else {
            let (a, b) = tab.selection.ordered();
            let Ok(s) = tab.buffer.offset_of(a) else { return };
            let Ok(e) = tab.buffer.offset_of(b) else { return };
            (s, e)
        };
        let mut src = String::new();
        if tab.buffer.read_range(range_start..range_end, &mut src).is_err() {
            return;
        }
        let (dst, count) = op(&src);
        if dst == src {
            self.notify("변경할 공백이 없습니다.");
            return;
        }
        if tab.buffer.delete(range_start..range_end).is_ok() {
            let _ = tab.buffer.insert(range_start, &dst);
            tab.clamp_selection();
            tab.highlighter.invalidate_from(0);
            if count > 0 {
                self.notify(format!("공백 정리 완료 ({count}개 치환)"));
            } else {
                self.notify("공백 정리 완료");
            }
        }
    }
}

/// 모든 내장 커맨드를 [`CommandRegistry`] 에 등록한다. (PLAN.md 1.9 / 9.4)
pub fn build_command_registry() -> CommandRegistry<AppState> {
    let mut reg: CommandRegistry<AppState> = CommandRegistry::new();

    // ── 파일 ──
    reg.register(
        CommandMeta::new(ids::FILE_NEW, "새 파일")
            .description("빈 텍스트 탭을 새로 연다")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+N"),
        |s, _| {
            let idx = s.new_untitled_tab();
            Ok(json!({ "tabIndex": idx }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_OPEN, "파일 열기")
            .description("지정 경로의 파일을 열거나 경로가 없으면 파일 선택 창을 연다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "열 파일 경로" } }
            }))
            .keybinding("Ctrl+O"),
        |s, args| {
            if let Some(p) = args.get("path").and_then(Value::as_str) {
                s.open_path(Path::new(p)).map_err(CommandError::Failed)?;
                Ok(json!({ "opened": p }))
            } else {
                s.request_open_file_dialog = true;
                Ok(json!({ "dialog": "openFile" }))
            }
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_OPEN_FOLDER, "폴더 열기")
            .description("작업 영역 폴더를 열고 파일 트리를 표시한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }))
            .keybinding("Ctrl+K Ctrl+O"),
        |s, args| {
            if let Some(p) = args.get("path").and_then(Value::as_str) {
                s.open_folder(PathBuf::from(p));
                Ok(json!({ "folder": p }))
            } else {
                s.request_open_folder_dialog = true;
                Ok(json!({ "dialog": "openFolder" }))
            }
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_SAVE, "저장")
            .description("활성 문서를 디스크에 저장한다")
            .kind(CommandKind::Destructive)
            .keybinding("Ctrl+S"),
        |s, _| {
            let saved = s.save_active_tab().map_err(CommandError::Failed)?;
            Ok(json!({ "saved": saved }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_SAVE_AS, "다른 이름으로 저장")
            .description("새 경로를 지정하여 저장한다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string" } }
            }))
            .keybinding("Ctrl+Shift+S"),
        |s, args| {
            if let Some(p) = args.get("path").and_then(Value::as_str) {
                let charset = s.current_tab().map(|t| t.charset).unwrap_or(Charset::Utf8);
                let ok = s
                    .save_tab_to_path(s.active_tab, Path::new(p), charset, false)
                    .map_err(CommandError::Failed)?;
                Ok(json!({ "saved": ok, "path": p }))
            } else {
                s.request_save_as_dialog = true;
                Ok(json!({ "dialog": "saveAs" }))
            }
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_REOPEN_WITH_ENCODING, "다른 캐릭터셋으로 다시 열기")
            .description("열려 있는 파일을 지정한 캐릭터셋으로 다시 디코딩한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "charset": { "type": "string", "description": "예: utf-8, cp949, euc-kr, utf-16le" } },
                "required": ["charset"]
            })),
        |s, args| {
            let Some(label) = args.get("charset").and_then(Value::as_str) else {
                s.encoding_picker_mode = Some(EncodingPickerMode::Reopen);
                return Ok(json!({ "picker": "reopen" }));
            };
            let cs = Charset::from_label(label)
                .ok_or_else(|| CommandError::InvalidArgs(format!("알 수 없는 캐릭터셋: {label}")))?;
            let undo = s.undo_budget.clone();
            let docb = s.doc_budget.clone();
            let blockb = s.block_budget.clone();
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            tab.reopen_with_encoding(cs, undo, docb, blockb).map_err(CommandError::Failed)?;
            Ok(json!({ "charset": cs.display_name() }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_SAVE_WITH_ENCODING, "캐릭터셋 지정하여 저장")
            .description("지정한 캐릭터셋으로 인코딩하여 저장한다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "charset": { "type": "string" },
                    "allowLossy": { "type": "boolean" }
                },
                "required": ["charset"]
            })),
        |s, args| {
            let Some(label) = args.get("charset").and_then(Value::as_str) else {
                s.encoding_picker_mode = Some(EncodingPickerMode::Save);
                return Ok(json!({ "picker": "save" }));
            };
            let cs = Charset::from_label(label)
                .ok_or_else(|| CommandError::InvalidArgs(format!("알 수 없는 캐릭터셋: {label}")))?;
            let allow_lossy = args.get("allowLossy").and_then(Value::as_bool).unwrap_or(false);
            let path = s.current_tab().and_then(|t| t.path.clone());
            if let Some(p) = path {
                let ok = s.save_tab_to_path(s.active_tab, &p, cs, allow_lossy).map_err(CommandError::Failed)?;
                Ok(json!({ "saved": ok, "charset": cs.display_name() }))
            } else {
                s.request_save_encoding_dialog = Some(cs);
                Ok(json!({ "dialog": "saveWithEncoding" }))
            }
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_CONVERT_LINE_ENDING, "줄바꿈 형식 변환")
            .description("문서의 줄바꿈 형식을 LF 또는 CRLF 로 변환한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "lineEnding": { "type": "string", "enum": ["LF", "CRLF", "CR"] } },
                "required": ["lineEnding"]
            })),
        |s, args| {
            let le = match args.get("lineEnding").and_then(Value::as_str) {
                Some("LF") | Some("lf") => LineEnding::Lf,
                Some("CRLF") | Some("crlf") => LineEnding::CrLf,
                Some("CR") | Some("cr") => LineEnding::Cr,
                _ => return Err(CommandError::InvalidArgs("lineEnding 은 LF, CRLF, CR 중 하나".into())),
            };
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            let changed = tab.convert_line_ending(le).map_err(CommandError::Failed)?;
            Ok(json!({ "changed": changed, "lineEnding": le.display_name() }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_CLOSE, "탭 닫기")
            .description("현재 활성 탭을 닫는다")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+W"),
        |s, _| {
            s.try_close_tab(s.active_tab).map_err(CommandError::Failed)?;
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::FILE_INFO, "파일 정보")
            .description("활성 문서의 용량, 줄 수, 캐릭터셋, 줄바꿈, 언어를 반환한다")
            .kind(CommandKind::ReadOnly),
        |s, _| {
            let tab = s.current_tab().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            let info = tab.file_info();
            Ok(json!({
                "path": info.path.as_ref().map(|p| p.display().to_string()),
                "sizeBytes": info.size_bytes,
                "lineCount": info.line_count,
                "charset": info.charset.display_name(),
                "lineEnding": info.line_ending.display_name(),
                "language": info.language.id,
                "dirty": tab.buffer.is_dirty(),
                "summary": info.status_text(),
            }))
        },
    )
    .unwrap();

    // ── 편집 ──
    reg.register(
        CommandMeta::new(ids::EDIT_UNDO, "실행 취소")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+Z"),
        |s, _| {
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            if let Ok(Some(off)) = tab.buffer.undo() {
                if let Ok(pos) = tab.buffer.position_of(off) {
                    tab.selection = Selection::caret(pos);
                }
                tab.highlighter.invalidate_from(0);
                tab.scroll_to_cursor = true;
                return Ok(json!({ "undone": true }));
            }
            Ok(json!({ "undone": false }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_REDO, "다시 실행")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+Y"),
        |s, _| {
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            if let Ok(Some(off)) = tab.buffer.redo() {
                if let Ok(pos) = tab.buffer.position_of(off) {
                    tab.selection = Selection::caret(pos);
                }
                tab.highlighter.invalidate_from(0);
                tab.scroll_to_cursor = true;
                return Ok(json!({ "redone": true }));
            }
            Ok(json!({ "redone": false }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_SELECT_ALL, "모두 선택")
            .kind(CommandKind::ReadOnly)
            .keybinding("Ctrl+A"),
        |s, _| {
            if let Some(tab) = s.current_tab_mut() {
                select_all(tab);
            }
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_FIND, "찾기")
            .description("열린 문서 내에서 검색어를 찾는다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "caseSensitive": { "type": "boolean" },
                    "wholeWord": { "type": "boolean" },
                    "useRegex": { "type": "boolean" }
                }
            }))
            .keybinding("Ctrl+F"),
        |s, args| {
            s.find_bar.open = true;
            if let Some(cs) = args.get("caseSensitive").and_then(Value::as_bool) {
                s.find_bar.case_sensitive = cs;
            }
            if let Some(ww) = args.get("wholeWord").and_then(Value::as_bool) {
                s.find_bar.whole_word = ww;
            }
            if let Some(rx) = args.get("useRegex").and_then(Value::as_bool) {
                s.find_bar.use_regex = rx;
            }
            if let Some(q) = args.get("query").and_then(Value::as_str) {
                s.find_bar.query = q.to_string();
                s.run_document_find();
            }
            Ok(json!({ "matches": s.current_tab().map(|t| t.search_matches.len()).unwrap_or(0) }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_REPLACE, "바꾸기")
            .description("열린 문서 내 검색 결과를 바꾼다 (replaceAll=true 시 전체 바꾸기)")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "replacement": { "type": "string" },
                    "replaceAll": { "type": "boolean" }
                }
            }))
            .keybinding("Ctrl+H"),
        |s, args| {
            s.find_bar.open = true;
            s.find_bar.show_replace = true;
            if let Some(q) = args.get("query").and_then(Value::as_str) {
                s.find_bar.query = q.to_string();
                s.run_document_find();
            }
            if let Some(rep) = args.get("replacement").and_then(Value::as_str) {
                s.find_bar.replacement = rep.to_string();
                let all = args.get("replaceAll").and_then(Value::as_bool).unwrap_or(false);
                s.replace_matches(all);
            }
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_FIND_IN_FILES, "폴더 내 전체 검색")
            .description(
                "작업 폴더 내 모든 파일의 검색을 시작한다 (대소문자/정규식 지원). 결과는 edit.getSearchResults 로 조회한다",
            )
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "caseSensitive": { "type": "boolean" },
                    "useRegex": { "type": "boolean" },
                    "show": { "type": "boolean", "description": "검색 사이드바를 열지 여부 (기본 true)" }
                }
            }))
            .keybinding("Ctrl+Shift+F"),
        |s, args| {
            if args.get("show").and_then(Value::as_bool).unwrap_or(true) {
                s.sidebar_open = true;
                s.sidebar_tab = SidebarTab::Search;
            }
            if let Some(q) = args.get("query").and_then(Value::as_str) {
                s.folder_search.query = q.to_string();
                if let Some(cs) = args.get("caseSensitive").and_then(Value::as_bool) {
                    s.folder_search.case_sensitive = cs;
                }
                if let Some(re) = args.get("useRegex").and_then(Value::as_bool) {
                    s.folder_search.use_regex = re;
                }
                s.start_folder_search();
            }
            Ok(json!({ "searching": s.folder_search.searching, "error": s.folder_search.error }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_GET_SEARCH_RESULTS, "폴더 검색 결과 조회")
            .description("edit.findInFiles 의 진행 상태와 결과(작업 폴더 기준 상대 경로, 줄 번호, 내용)를 반환한다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": { "limit": { "type": "integer", "minimum": 1, "description": "최대 개수 (기본 200)" } }
            })),
        |s, args| {
            s.poll_folder_search();
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(200) as usize;
            let search = &s.folder_search;
            let hits: Vec<Value> = search
                .hits
                .iter()
                .take(limit)
                .map(|h| json!({ "path": h.path.display().to_string(), "line": h.line, "text": h.preview }))
                .collect();
            Ok(json!({
                "query": search.query,
                "searching": search.searching,
                "error": search.error,
                "total": search.hits.len(),
                "hits": hits,
            }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_GOTO_LINE, "줄로 이동")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": { "line": { "type": "integer", "minimum": 1 } }
            }))
            .keybinding("Ctrl+G"),
        |s, args| {
            if let Some(line1) = args.get("line").and_then(Value::as_u64) {
                let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
                let max_line = tab.buffer.len_lines().unwrap_or(1).max(1);
                let target = line1.saturating_sub(1).min(max_line - 1);
                tab.selection = Selection::caret(Position { line: target, column: 0 });
                tab.scroll_to_line = Some(target);
                Ok(json!({ "line": target + 1 }))
            } else {
                s.goto_line_open = true;
                s.goto_line_input.clear();
                Ok(json!({ "dialog": "gotoLine" }))
            }
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_TRIM_LINE_ENDS, "각 줄 양 끝 공백 제거")
            .description("문서 또는 선택 영역의 각 줄 앞뒤 공백을 제거한다")
            .kind(CommandKind::Mutating),
        |s, _| {
            s.apply_text_transform(|txt| (text_ops::trim_line_ends(txt), 0));
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_TRIM_DOCUMENT, "문서 양 끝 공백 제거")
            .description("문서 또는 선택 영역 전체의 앞뒤 공백을 제거한다")
            .kind(CommandKind::Mutating),
        |s, _| {
            s.apply_text_transform(|txt| (text_ops::trim_document_ends(txt), 0));
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_TRIM_TRAILING, "줄 끝 공백 제거")
            .description("각 줄 뒤쪽 공백을 제거한다")
            .kind(CommandKind::Mutating),
        |s, _| {
            s.apply_text_transform(|txt| (text_ops::trim_trailing_whitespace(txt), 0));
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_NORMALIZE_WHITESPACE, "비정상 공백 치환")
            .description("특수/전각/비분리 공백 문자를 일반 ASCII 공백(U+0020)으로 치환한다")
            .kind(CommandKind::Mutating),
        |s, _| {
            s.apply_text_transform(text_ops::normalize_abnormal_whitespace);
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    // ── MCP / 프로그래밍 편집 공용 커맨드 ──
    reg.register(
        CommandMeta::new(ids::EDIT_GET_TEXT, "텍스트 읽기")
            .description("활성 문서의 지정 줄 범위 텍스트를 읽는다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                }
            })),
        |s, args| {
            let tab = s.current_tab().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            let total = tab.buffer.len_lines().unwrap_or(1).max(1);
            let start = args.get("startLine").and_then(Value::as_u64).unwrap_or(1).saturating_sub(1).min(total - 1);
            let end = args.get("endLine").and_then(Value::as_u64).unwrap_or(total).min(total);
            let mut lines = Vec::new();
            let mut buf = String::new();
            // 요청된 줄 범위만 버퍼에서 읽는다
            for l in start..end {
                buf.clear();
                tab.buffer.read_line(l, &mut buf).map_err(|e| CommandError::Failed(e.to_string()))?;
                lines.push(buf.clone());
            }
            Ok(json!({ "startLine": start + 1, "endLine": end, "totalLines": total, "text": lines.join("\n") }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_REPLACE_RANGE, "범위 텍스트 교체")
            .description(
                "줄/열(0기반 바이트) 범위를 교체한다. 범위를 생략하면 현재 선택 영역을 교체하며, \
                 수직 선택(edit.columnSelect) 중이면 블록의 모든 줄에 같은 글자를 넣는다",
            )
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "startLine": { "type": "integer", "minimum": 1 },
                    "startCol": { "type": "integer", "minimum": 0 },
                    "endLine": { "type": "integer", "minimum": 1 },
                    "endCol": { "type": "integer", "minimum": 0 },
                    "text": { "type": "string" }
                },
                "required": ["text"]
            })),
        |s, args| {
            let text = args.get("text").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("text 필요".into()))?;
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            if let (Some(sl), Some(sc), Some(el), Some(ec)) = (
                args.get("startLine").and_then(Value::as_u64),
                args.get("startCol").and_then(Value::as_u64),
                args.get("endLine").and_then(Value::as_u64),
                args.get("endCol").and_then(Value::as_u64),
            ) {
                let start_off = tab
                    .buffer
                    .offset_of(Position { line: sl.saturating_sub(1), column: sc as u32 })
                    .map_err(|e| CommandError::Failed(e.to_string()))?;
                let end_off = tab
                    .buffer
                    .offset_of(Position { line: el.saturating_sub(1), column: ec as u32 })
                    .map_err(|e| CommandError::Failed(e.to_string()))?;
                tab.buffer.delete(start_off..end_off).map_err(|e| CommandError::Failed(e.to_string()))?;
                tab.buffer.insert(start_off, text).map_err(|e| CommandError::Failed(e.to_string()))?;
            } else {
                replace_selection_with(tab, text);
            }
            tab.clamp_selection();
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_GET_SELECTION, "선택 영역 조회")
            .description("현재 커서 위치와 선택 텍스트를 반환한다")
            .kind(CommandKind::ReadOnly),
        |s, _| {
            let tab = s.current_tab().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            // 수직 선택 중이면 블록 범위(줄 1부터, 표시 열 0부터)도 함께 알려 준다
            let column = tab.column_selection().map(|c| {
                json!({
                    "firstLine": c.first_line() + 1,
                    "lastLine": c.last_line() + 1,
                    "left": c.left(),
                    "right": c.right(),
                })
            });
            Ok(json!({
                "anchor": { "line": tab.selection.anchor.line + 1, "column": tab.selection.anchor.column },
                "head": { "line": tab.selection.head.line + 1, "column": tab.selection.head.column },
                "text": selected_text(tab),
                "column": column,
            }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::EDIT_COLUMN_SELECT, "수직(열) 선택")
            .description(
                "직사각형 열 블록을 선택한다 (Alt+드래그와 같음). 열은 화면 칸 기준(0부터, 한글 등 넓은 문자 2칸, 탭 4칸)이며 \
                 줄 끝을 넘어도 된다. 선택한 뒤 edit.replaceRange 를 범위 없이 호출하면 블록의 모든 줄에 같은 글자를 넣고 \
                 (줄 끝이 모자란 줄은 공백으로 채움), edit.getSelection 은 블록 글자를 돌려준다. 다른 커서 이동·편집을 하면 해제된다",
            )
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "startLine": { "type": "integer", "minimum": 1, "description": "블록을 시작할 줄 (1부터)" },
                    "startCol": { "type": "integer", "minimum": 0, "description": "블록을 시작할 표시 열 (0부터)" },
                    "endLine": { "type": "integer", "minimum": 1, "description": "커서가 놓일 끝 줄 (1부터)" },
                    "endCol": { "type": "integer", "minimum": 0, "description": "커서가 놓일 끝 표시 열 (0부터)" }
                },
                "required": ["startLine", "startCol", "endLine", "endCol"]
            })),
        |s, args| {
            let arg = |key: &str| {
                args.get(key)
                    .and_then(Value::as_u64)
                    .ok_or_else(|| CommandError::InvalidArgs(format!("{key} 인자가 필요합니다")))
            };
            let (start_line, start_col, end_line, end_col) =
                (arg("startLine")?, arg("startCol")?, arg("endLine")?, arg("endCol")?);
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            if !tab.view_mode.is_editable() {
                return Err(CommandError::Unavailable("문서 모드에서는 수직 선택을 할 수 없습니다".into()));
            }
            let lines = tab.buffer.len_lines().unwrap_or(1).max(1);
            if !(1..=lines).contains(&start_line) || !(1..=lines).contains(&end_line) {
                return Err(CommandError::InvalidArgs(format!("줄 번호는 1~{lines} 이어야 합니다")));
            }
            let to_col = |c: u64| c.min(u64::from(MAX_COLUMN)) as u32;
            let block = ColumnSelection::new(
                ColumnPos { line: start_line - 1, col: to_col(start_col) },
                ColumnPos { line: end_line - 1, col: to_col(end_col) },
            );
            tab.set_column_selection(block);
            tab.scroll_to_cursor = true;
            Ok(json!({
                "firstLine": block.first_line() + 1,
                "lastLine": block.last_line() + 1,
                "left": block.left(),
                "right": block.right(),
            }))
        },
    )
    .unwrap();

    // ── 보기 ──
    reg.register(
        CommandMeta::new(ids::VIEW_TOGGLE_THEME, "밝은/어두운 테마 전환")
            .kind(CommandKind::Mutating),
        |s, _| {
            s.toggle_theme();
            Ok(json!({ "theme": s.active_theme().name }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_SET_THEME, "테마 지정")
            .description("내장 테마('system', 'light', 'dark') 또는 확장 테마(ID·이름)를 지정해 적용한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "theme": {
                        "type": "string",
                        "description": "적용할 테마 ('system', 'light', 'dark' 또는 확장 테마 ID/이름)"
                    }
                },
                "required": ["theme"]
            })),
        |s, args| {
            let target = args
                .get("theme")
                .and_then(Value::as_str)
                .ok_or_else(|| CommandError::InvalidArgs("theme 문자열 인자가 필요합니다".into()))?;
            s.set_theme_by_name(target).map_err(CommandError::InvalidArgs)
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_LIST_THEMES, "테마 목록 조회")
            .description("현재 활성 테마와 선택 가능한 내장·확장 테마 목록을 조회한다")
            .kind(CommandKind::ReadOnly),
        |s, _| Ok(s.list_themes_json()),
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_SET_LANGUAGE, "언어 수동 지정")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "language": { "type": "string" } }
            })),
        |s, args| {
            let Some(id) = args.get("language").and_then(Value::as_str) else {
                s.language_picker_open = true;
                s.language_picker_query.clear();
                s.language_picker_just_opened = true;
                return Ok(json!({ "picker": "language" }));
            };
            let def = language::language_by_id(id)
                .or_else(|| language::all_languages().into_iter().find(|l| l.display_name.eq_ignore_ascii_case(id)))
                .ok_or_else(|| CommandError::InvalidArgs(format!("알 수 없는 언어: {id}")))?;
            let engine = s.syntax_engine.clone();
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            tab.language = def;
            tab.manual_language = true;
            tab.normalize_view_mode();
            tab.highlighter.set_language(&engine, def.id);
            Ok(json!({ "language": def.id }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_TOGGLE_SIDEBAR, "사이드바 표시/숨기기")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+B"),
        |s, _| {
            s.sidebar_open = !s.sidebar_open;
            Ok(json!({ "open": s.sidebar_open }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_TOGGLE_RIGHT_SIDEBAR, "우측 사이드바 표시/숨기기")
            .description("확장 기능이 제공하는 화면(AI Agent 등)을 우측 사이드바에 표시하거나 숨긴다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "open": { "type": "boolean", "description": "생략하면 반대로 바꾼다" },
                    "view": { "type": "string", "description": "표시할 확장 화면 ID" }
                }
            }))
            .keybinding("Ctrl+Alt+B"),
        |s, args| {
            if s.ext.sidebar_views.is_empty() {
                return Err(CommandError::Unavailable("우측 사이드바에 표시할 확장 화면이 없습니다".into()));
            }
            if let Some(view) = args.get("view").and_then(Value::as_str) {
                if !s.ext.sidebar_views.iter().any(|v| v.view_id == view) {
                    return Err(CommandError::InvalidArgs(format!("알 수 없는 화면: {view}")));
                }
                s.right_sidebar_view = view.to_string();
            }
            let open = args.get("open").and_then(Value::as_bool).unwrap_or(!s.config.right_sidebar_open);
            s.set_right_sidebar_open(open);
            Ok(json!({ "open": open }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::VIEW_SETTINGS, "설정")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": { "tab": { "type": "string", "description": "처음 보여 줄 확장 설정 탭의 화면 ID" } }
            })),
        |s, args| {
            if let Some(tab) = args.get("tab").and_then(Value::as_str)
                && let Some(index) = s.ext.settings_tabs.iter().position(|v| v.view_id == tab)
            {
                s.settings_tab = SettingsTab::ExtensionView(index);
            }
            s.settings_open = true;
            s.settings_focus_requested = true;
            s.assoc_status = None;
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::APP_SHOW_LICENSE_NOTICES, "라이선스 및 써드파티 고지")
            .description("MDX Apache-2.0 라이선스와 내장 써드파티 고지 팝업을 연다")
            .kind(CommandKind::ReadOnly),
        |s, _| {
            s.license_notices_open = true;
            Ok(json!({ "dialog": "licenseNotices", "open": true }))
        },
    )
    .unwrap();

    // ── 파일 연결 커맨드 (Phase 14.3, 17.4, 17.5) ──
    // `.md` 전용 커맨드는 기존 MCP 클라이언트 호환을 위해 Windows 에 남긴다
    #[cfg(windows)]
    {
        reg.register(
            CommandMeta::new(ids::APP_REGISTER_MD_ASSOCIATION, ".md 기본 프로그램으로 등록 (Windows)")
                .description("현재 사용자 레지스트리(HKCU)에 MDX 를 Markdown 파일 기본 프로그램으로 등록한다")
                .kind(CommandKind::Mutating),
            |s, _| {
                let status = s
                    .register_file_association(mdx_core::language::MARKDOWN)
                    .map_err(CommandError::Failed)?;
                Ok(json!({ "registered": true, "userChoiceOverridden": !status.pending.is_empty() }))
            },
        )
        .unwrap();

        reg.register(
            CommandMeta::new(ids::APP_UNREGISTER_MD_ASSOCIATION, ".md 기본 프로그램 등록 해제 (Windows)")
                .description("현재 사용자 레지스트리(HKCU)에서 MDX 의 Markdown 파일 연결 등록을 제거한다")
                .kind(CommandKind::Mutating),
            |s, _| {
                s.unregister_file_association(mdx_core::language::MARKDOWN)
                    .map_err(CommandError::Failed)?;
                Ok(json!({ "unregistered": true }))
            },
        )
        .unwrap();
    }

    let language_schema = json!({
        "type": "object",
        "properties": { "language": { "type": "string", "description": "언어 ID (예: markdown, rust, python)" } },
        "required": ["language"]
    });

    reg.register(
        CommandMeta::new(ids::APP_REGISTER_FILE_ASSOCIATION, "기본 프로그램 등록")
            .description("언어의 소스 파일 확장자를 현재 사용자의 MDX 기본 프로그램으로 등록한다")
            .kind(CommandKind::Mutating)
            .args_schema(language_schema.clone()),
        |s, args| {
            let language = language_argument(&args)?;
            let status = s.register_file_association(language).map_err(CommandError::Failed)?;
            Ok(association_json(language, &status))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::APP_UNREGISTER_FILE_ASSOCIATION, "기본 프로그램 등록 해제")
            .description("언어의 MDX 파일 연결 등록을 제거한다")
            .kind(CommandKind::Mutating)
            .args_schema(language_schema),
        |s, args| {
            let language = language_argument(&args)?;
            s.unregister_file_association(language).map_err(CommandError::Failed)?;
            Ok(json!({ "language": language, "unregistered": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::APP_FILE_ASSOCIATION_STATUS, "기본 프로그램 등록 상태")
            .description("기본 프로그램으로 등록할 수 있는 언어와 확장자, 등록 상태를 조회한다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": { "language": { "type": "string", "description": "생략하면 모든 언어" } }
            })),
        |_, args| {
            let os = AssocOs::current();
            let languages = if args.get("language").and_then(Value::as_str).is_some() {
                vec![assoc::ensure_registrable(os, language_argument(&args)?).map_err(CommandError::InvalidArgs)?]
            } else {
                assoc::registrable_languages(os)
            };
            let mut list = Vec::with_capacity(languages.len());
            // 언어마다 현재 OS 의 등록 상태를 조회한다
            for lang in languages {
                let status = assoc::query(lang.id).map_err(CommandError::Failed)?;
                let mut item = association_json(lang.id, &status);
                item["name"] = json!(lang.display_name);
                item["extensions"] = json!(lang.extensions);
                list.push(item);
            }
            Ok(json!({ "languages": list }))
        },
    )
    .unwrap();

    // ── 작업 공간 ──
    reg.register(
        CommandMeta::new(ids::WORKBENCH_COMMAND_PALETTE, "커맨드 팔레트")
            .kind(CommandKind::ReadOnly)
            .hide_from_mcp()
            .keybinding("Ctrl+Shift+P"),
        |s, _| {
            s.command_palette_open = !s.command_palette_open;
            s.command_palette_query.clear();
            Ok(json!({ "open": s.command_palette_open }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::WORKBENCH_LIST_TABS, "열린 탭 목록")
            .description("현재 에디터에 열려 있는 모든 탭과 활성 탭 인덱스를 반환한다")
            .kind(CommandKind::ReadOnly),
        |s, _| {
            let list: Vec<Value> = s
                .tabs
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    json!({
                        "index": i,
                        "id": t.id,
                        "title": t.title,
                        "path": t.path.as_ref().map(|p| p.display().to_string()),
                        "dirty": t.buffer.is_dirty(),
                        "active": i == s.active_tab,
                    })
                })
                .collect();
            Ok(json!({ "tabs": list, "activeTab": s.active_tab }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::WORKBENCH_ACTIVATE_TAB, "탭 활성화")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "index": { "type": "integer", "minimum": 0 } },
                "required": ["index"]
            })),
        |s, args| {
            let idx = args.get("index").and_then(Value::as_u64).ok_or_else(|| CommandError::InvalidArgs("index".into()))? as usize;
            if idx >= s.tabs.len() {
                return Err(CommandError::InvalidArgs(format!("유효하지 않은 탭 인덱스: {idx}")));
            }
            s.active_tab = idx;
            Ok(json!({ "activeTab": idx }))
        },
    )
    .unwrap();

    // ── 마크다운 ──
    reg.register(
        CommandMeta::new(ids::MARKDOWN_TOGGLE_MODE, "문서/텍스트 모드 전환")
            .kind(CommandKind::Mutating)
            .keybinding("Ctrl+Shift+V"),
        |s, _| {
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            if !tab.supports_markdown_modes() {
                return Err(CommandError::Unavailable("Markdown 파일이 아닙니다".into()));
            }
            tab.view_mode = tab.view_mode.toggled();
            Ok(json!({ "mode": tab.view_mode.as_str() }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::MARKDOWN_SET_MODE, "문서/텍스트 모드 지정")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "mode": { "type": "string", "enum": ["document", "text"] } },
                "required": ["mode"]
            })),
        |s, args| {
            let mode_str = args.get("mode").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("mode".into()))?;
            let mode = ViewMode::parse(mode_str).ok_or_else(|| CommandError::InvalidArgs("document 또는 text".into()))?;
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            // 문서 모드는 Markdown 전용이다. 다른 파일이 읽기 전용으로 바뀌지 않도록 거부한다.
            if mode == ViewMode::Document && !tab.supports_markdown_modes() {
                return Err(CommandError::Unavailable("Markdown 파일이 아닙니다".into()));
            }
            tab.view_mode = mode;
            Ok(json!({ "mode": tab.view_mode.as_str() }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::MARKDOWN_PRINT, "인쇄 (A4)")
            .description("A4 페이지 분할 인쇄 미리보기 및 프린터 출력을 연다")
            .kind(CommandKind::ReadOnly)
            .keybinding("Ctrl+P"),
        |s, _| {
            if s.current_tab().is_none() {
                return Err(CommandError::Unavailable("열린 탭 없음".into()));
            }
            s.request_print_preview = true;
            Ok(json!({ "preview": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::MARKDOWN_EXPORT_PDF, "PDF 로 내보내기 (A4)")
            .description("활성 문서를 A4 PDF 파일로 저장한다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "저장할 PDF 경로" } }
            })),
        |s, args| {
            if s.current_tab().is_none() {
                return Err(CommandError::Unavailable("열린 탭 없음".into()));
            }
            let path = args.get("path").and_then(Value::as_str).map(PathBuf::from);
            s.request_export_pdf = Some(path);
            Ok(json!({ "queued": true }))
        },
    )
    .unwrap();

    // ── 편집기 선택 삭제(팔레트 보조) ──
    reg.register(
        CommandMeta::new("edit.deleteSelection", "선택 영역 삭제")
            .hide_from_mcp()
            .kind(CommandKind::Mutating),
        |s, _| {
            if let Some(tab) = s.current_tab_mut() {
                delete_selection(tab);
            }
            Ok(json!({ "ok": true }))
        },
    )
    .ok();

    crate::git_ui::register_git_commands(&mut reg);
    reg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn column_select_command_drives_block_edits() {
        let reg = build_command_registry();
        let mut s = AppState::new(false);
        s.tabs[0].buffer.insert(0, "abc\nabc\nabc\nabc").unwrap();

        let out = reg
            .execute(&mut s, ids::EDIT_COLUMN_SELECT, json!({ "startLine": 1, "startCol": 1, "endLine": 3, "endCol": 2 }))
            .unwrap();
        assert_eq!((out["firstLine"].as_u64(), out["lastLine"].as_u64()), (Some(1), Some(3)));
        assert_eq!((out["left"].as_u64(), out["right"].as_u64()), (Some(1), Some(2)));

        // 선택 조회는 블록 범위와 블록 글자를 돌려준다
        let sel = reg.execute(&mut s, ids::EDIT_GET_SELECTION, json!({})).unwrap();
        assert_eq!(sel["column"]["lastLine"], 3);
        let eol = s.tabs[0].line_ending.as_str();
        assert_eq!(sel["text"], ["b", "b", "b"].join(eol));

        // 범위 없는 교체는 블록의 모든 줄에 적용되고, 실행 취소 한 번에 돌아간다
        reg.execute(&mut s, ids::EDIT_REPLACE_RANGE, json!({ "text": "XY" })).unwrap();
        assert_eq!(s.tabs[0].buffer.to_full_string().unwrap(), "aXYc\naXYc\naXYc\nabc");
        reg.execute(&mut s, ids::EDIT_UNDO, json!({})).unwrap();
        assert_eq!(s.tabs[0].buffer.to_full_string().unwrap(), "abc\nabc\nabc\nabc");
        assert_eq!(s.tabs[0].column_selection(), None);

        // 문서 밖 줄 번호는 거부한다
        for bad in [json!({ "startLine": 0, "startCol": 0, "endLine": 1, "endCol": 0 }),
                    json!({ "startLine": 1, "startCol": 0, "endLine": 9, "endCol": 0 }),
                    json!({ "startLine": 1, "startCol": 0 })] {
            assert!(matches!(reg.execute(&mut s, ids::EDIT_COLUMN_SELECT, bad), Err(CommandError::InvalidArgs(_))));
        }
    }

    #[test]
    fn folder_search_results_can_be_read_without_opening_the_sidebar() {
        let dir = std::env::temp_dir().join(format!("mdx_search_results_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "one\nneedle here\n").unwrap();
        let reg = build_command_registry();
        let mut s = AppState::new(false);

        // 열린 폴더가 없으면 이유를 돌려준다
        let out = reg.execute(&mut s, ids::EDIT_FIND_IN_FILES, json!({ "query": "needle", "show": false })).unwrap();
        assert!(out["searching"] == false && out["error"].is_string());

        s.open_folder(dir.clone());
        s.sidebar_open = false;
        let out = reg.execute(&mut s, ids::EDIT_FIND_IN_FILES, json!({ "query": "needle", "show": false })).unwrap();
        assert!(out["searching"] == true && out["error"].is_null());
        assert!(!s.sidebar_open);
        let started = Instant::now();
        let results = loop {
            let out = reg.execute(&mut s, ids::EDIT_GET_SEARCH_RESULTS, json!({ "limit": 5 })).unwrap();
            if out["searching"] == false {
                break out;
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(results["total"], 1);
        assert_eq!((&results["hits"][0]["path"], &results["hits"][0]["line"]), (&json!("a.txt"), &json!(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn license_notices_command_opens_dialog_and_is_exposed_to_mcp() {
        let reg = build_command_registry();
        let mut state = AppState::new(false);
        let meta = reg.get(ids::APP_SHOW_LICENSE_NOTICES).unwrap();
        assert!(meta.expose_to_mcp);

        let result = reg.execute(&mut state, ids::APP_SHOW_LICENSE_NOTICES, json!({})).unwrap();
        assert_eq!(result["dialog"], "licenseNotices");
        assert!(state.license_notices_open);
    }

    #[test]
    fn commands_cover_file_encoding_whitespace_and_search() {
        let reg = build_command_registry();
        let mut s = AppState::new(false);
        let dir = std::env::temp_dir().join(format!("mdx_app_state_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let file_path = dir.join("sample.txt");
        std::fs::write(&file_path, "  hello\u{00A0}world  \nsecond line\n").unwrap();

        reg.execute(&mut s, ids::FILE_OPEN, json!({ "path": file_path.display().to_string() })).unwrap();
        assert_eq!(s.tabs.len(), 1);
        assert_eq!(s.tabs[0].line_ending, LineEnding::Lf);

        // 비정상 공백 치환 + 각 줄 양 끝 공백 제거
        reg.execute(&mut s, ids::EDIT_NORMALIZE_WHITESPACE, json!({})).unwrap();
        reg.execute(&mut s, ids::EDIT_TRIM_LINE_ENDS, json!({})).unwrap();
        assert_eq!(s.tabs[0].buffer.to_full_string().unwrap(), "hello world\nsecond line\n");

        // 줄바꿈 변환 (LF -> CRLF) + 저장
        reg.execute(&mut s, ids::FILE_CONVERT_LINE_ENDING, json!({ "lineEnding": "CRLF" })).unwrap();
        assert_eq!(s.tabs[0].buffer.to_full_string().unwrap(), "hello world\r\nsecond line\r\n");
        reg.execute(&mut s, ids::FILE_SAVE, json!({})).unwrap();
        assert!(!s.tabs[0].buffer.is_dirty());

        // EUC-KR 저장 시도 시 한글 불가 여부가 아니라 ASCII 는 성공, 한글 추가 시 확인 모달 생성
        s.tabs[0].buffer.insert(0, "😀").unwrap();
        reg.execute(&mut s, ids::FILE_SAVE_WITH_ENCODING, json!({ "charset": "cp949" })).unwrap();
        assert!(matches!(s.pending_modal, Some(PendingModal::LossySave { .. })));

        // 찾기
        let found = reg.execute(&mut s, ids::EDIT_FIND, json!({ "query": "world" })).unwrap();
        assert_eq!(found["matches"], 1);

        // MCP 노출 커맨드 전체의 인자 스키마/리소스 검사 (9.4, 9.5)
        for meta in reg.list().filter(|m| m.expose_to_mcp) {
            assert_eq!(meta.args_schema["type"], "object", "{} 스키마 type 누락", meta.id);
        }
        let resources = s.list_mcp_resources();
        assert!(resources.iter().any(|r| r["uri"] == "mdx://workspace/info"));
        let tab_uri = format!("mdx://tab/{}", s.tabs[0].id);
        let read_res = s.read_mcp_resource(&tab_uri).unwrap();
        assert!(read_res[0]["text"].as_str().unwrap().contains("world"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dropped_files_open_as_tabs_and_folder_opens_as_workspace() {
        let mut s = AppState::new(false);
        let dir = std::env::temp_dir().join(format!("mdx_app_drop_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (folder, other) = (dir.join("folder"), dir.join("other"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let (a, b, missing) = (dir.join("a.txt"), dir.join("한글 문서.md"), dir.join("missing.txt"));
        std::fs::write(&a, "a\n").unwrap();
        std::fs::write(&b, "# b\n").unwrap();

        // 편집 중인 탭은 그대로 두고 드롭한 파일마다 탭을 새로 연다 (작업 영역은 바꾸지 않음)
        s.tabs[0].buffer.insert(0, "draft").unwrap();
        assert!(s.open_dropped_paths(&[a.clone(), b.clone()]));
        let titles: Vec<&str> = s.tabs[1..].iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["a.txt", "한글 문서.md"]);
        assert_eq!(s.tabs[0].buffer.to_full_string().unwrap(), "draft");
        assert_eq!(s.active_tab, 2);
        assert!(s.workspace_root.is_none() && s.status_message.is_none());

        // 이미 열린 파일을 드롭하면 탭을 늘리지 않고 해당 탭으로 전환한다
        assert!(s.open_dropped_paths(std::slice::from_ref(&a)));
        assert_eq!((s.tabs.len(), s.active_tab), (3, 1));

        // 폴더는 작업 영역으로 열고 탭은 바꾸지 않는다
        assert!(s.open_dropped_paths(std::slice::from_ref(&folder)));
        assert_eq!(s.workspace_root.as_ref(), Some(&folder));
        assert!(s.sidebar_open && s.sidebar_tab == SidebarTab::Files);
        assert_eq!((s.tabs.len(), s.active_tab), (3, 1));
        assert!(s.status_message.is_none());

        // 폴더가 여러 개면 첫 번째만 열고, 실패한 파일이 있어도 나머지는 연다
        assert!(s.open_dropped_paths(&[missing.clone(), other.clone(), b.clone(), folder.clone()]));
        assert_eq!(s.workspace_root.as_ref(), Some(&other));
        assert_eq!((s.tabs.len(), s.active_tab), (3, 2));
        let message = s.status_message.take().unwrap().0;
        assert!(message.contains("missing.txt") && message.contains(&other.display().to_string()), "{message}");

        // 아무것도 열지 못하면 false 를 돌려주고 이유를 알린다
        assert!(!s.open_dropped_paths(&[missing]));
        assert!(s.status_message.is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 파일 연결 커맨드는 상태 조회와 거부 경로만 검사한다. (실제 등록은 사용자 설정을 바꾼다)
    #[test]
    fn file_association_commands_validate_language() {
        let reg = build_command_registry();
        let mut s = AppState::new(false);
        let all = reg.execute(&mut s, ids::APP_FILE_ASSOCIATION_STATUS, json!({})).unwrap();
        assert_eq!(all["languages"][0]["language"], "markdown");

        // OS 가 직접 실행하는 확장자만 가진 언어는 커맨드(MCP)에서도 거부한다
        let rejected = if cfg!(windows) { "bat" } else { "shellscript" };
        for id in [ids::APP_REGISTER_FILE_ASSOCIATION, ids::APP_UNREGISTER_FILE_ASSOCIATION] {
            for args in [json!({ "language": rejected }), json!({ "language": "swift" }), json!({})] {
                assert!(matches!(reg.execute(&mut s, id, args), Err(CommandError::InvalidArgs(_))));
            }
        }
    }

    #[test]
    fn non_markdown_files_are_immediately_editable() {
        let reg = build_command_registry();
        let mut s = AppState::new(false);
        let dir = std::env::temp_dir().join(format!("mdx_app_editable_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let code = dir.join("main.rs");
        std::fs::write(&code, "fn main() {}\n").unwrap();
        let doc = dir.join("note.md");
        std::fs::write(&doc, "# note\n").unwrap();

        // 시작 시의 빈 새 문서도 자동 포커스 대상이며, 한 번만 준다
        assert!(s.claim_editor_autofocus());
        assert!(!s.claim_editor_autofocus());

        s.open_path(&code).unwrap();
        assert!(s.tabs[0].view_mode.is_editable());
        assert!(s.claim_editor_autofocus());
        assert!(!s.claim_editor_autofocus());

        // 이미 열린 파일을 다시 열면 다시 포커스를 준다
        s.open_path(&code).unwrap();
        assert!(s.claim_editor_autofocus());

        // 비-Markdown 파일은 문서 모드(읽기 전용)로 바꿀 수 없다
        assert!(reg.execute(&mut s, ids::MARKDOWN_SET_MODE, json!({ "mode": "document" })).is_err());
        assert!(s.tabs[0].view_mode.is_editable());

        // Markdown 은 기존대로 문서 모드로 열리고 자동 포커스 대상이 아니다
        s.open_path(&doc).unwrap();
        assert_eq!(s.current_tab().unwrap().view_mode, ViewMode::Document);
        assert!(!s.claim_editor_autofocus());
        reg.execute(&mut s, ids::MARKDOWN_TOGGLE_MODE, json!({})).unwrap();
        assert!(!s.claim_editor_autofocus());
        reg.execute(&mut s, ids::MARKDOWN_TOGGLE_MODE, json!({})).unwrap();
        assert_eq!(s.current_tab().unwrap().view_mode, ViewMode::Document);

        // 탭을 전환해 비-Markdown 으로 돌아오면 다시 포커스를 준다
        s.active_tab = 0;
        assert!(s.claim_editor_autofocus());

        // 문서 모드의 `.md` 를 `.txt` 로 저장하면 편집 가능한 텍스트 모드가 된다
        s.active_tab = 1;
        let as_text = dir.join("note.txt");
        reg.execute(&mut s, ids::FILE_SAVE_AS, json!({ "path": as_text.display().to_string() })).unwrap();
        assert!(!s.current_tab().unwrap().supports_markdown_modes());
        assert!(s.current_tab().unwrap().view_mode.is_editable());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
