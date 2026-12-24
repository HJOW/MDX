//! 확장 기능 런타임 통합, 선언형 기여 적용, 네이티브 플러그인 화면 연결 및 확장 관리 UI (PLAN.md Phase 10, 21).

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, Key, RichText, Ui};
use mdx_core::buffer::TextBuffer;
use mdx_core::command::{CommandError, CommandKind, CommandMeta, CommandRegistry};
use mdx_core::config::AppConfig;
use mdx_core::i18n::UiLanguage;
use mdx_core::language;
use mdx_core::memory::{BudgetKind, BudgetTracker};
use mdx_core::theme::ThemeKind;
use mdx_ext_api::native::host_methods;
use mdx_ext_api::sdk::{ActiveDocument, CommandInfo, CommandResult};
use mdx_ext_api::ui::{RenderContext, View};
use mdx_ext_api::{CommandContribution, ContributedCommandKind, KeybindingContribution};
use mdx_ext_host::{
    ContributedTheme, DiscoveredExtension, DiscoveryError, ExtensionHostBridge, ExtensionView, HostWaker,
    LoadedNativePlugin, LoadedWasmModule, NativeHostBridge, NativeLoadOptions, discover_all, load_contributions,
};
use serde_json::{Value, json};

use crate::editor_widget::selected_text;
use crate::native_ui::{DrawContext, MarkdownSnippets, Placement, draw_view};
use crate::state::{AppState, SettingsTab};

/// 한 번의 처리에서 플러그인 요청을 이어서 실행하는 최대 횟수. 서로 부르며 끝나지 않는 플러그인이 화면을 멈추지
/// 못하게 하고, 남은 요청은 다음 프레임에 이어서 처리한다.
const MAX_REQUESTS_PER_PUMP: usize = 64;

/// 플러그인이 돌려준 화면과 그때의 표시 환경
struct CachedView {
    context: RenderContext,
    view: Result<View, String>,
}

/// 플러그인이 예약한 에디터 커맨드
struct NativeCommandRequest {
    extension_id: String,
    request_id: u64,
    command: String,
    args: Value,
}

/// 앱 내부 확장 관리 상태
pub struct ExtensionHostState {
    /// 확장 메모리 예산 (BudgetKind::Extensions, 32MB)
    pub budget: Arc<BudgetTracker>,
    /// 발견된 확장 목록 (활성/비활성 모두 포함)
    pub discovered: Vec<DiscoveredExtension>,
    /// 탐색·로드 중 발생한 오류
    pub errors: Vec<DiscoveryError>,
    /// 확장이 기여한 커스텀 테마 목록 (선언형 및 네이티브 플러그인 코드 기여 통합)
    pub custom_themes: Vec<ContributedTheme>,
    /// 확장이 기여한 단축키
    pub ext_keybindings: Vec<KeybindingContribution>,
    /// 현재 `CommandRegistry` 에 등록된 WASM 확장 커맨드 ID 목록
    pub registered_commands: Vec<String>,
    /// 컴파일된 WASM 모듈 (`extension_id` -> `LoadedWasmModule`)
    pub wasm_modules: HashMap<String, Arc<LoadedWasmModule>>,
    /// 실행 중인 네이티브 플러그인 (21.2)
    pub native_plugins: Vec<Arc<LoadedNativePlugin>>,
    /// 우측 사이드바 화면 (21.3)
    pub sidebar_views: Vec<ExtensionView>,
    /// 확장이 기여한 설정 탭 (21.3)
    pub settings_tabs: Vec<ExtensionView>,
    /// 플러그인의 작업 스레드가 UI 를 깨우는 통로
    pub waker: Arc<HostWaker>,
    /// 플러그인 화면 보관함 (화면 ID 별). 상태가 바뀌었을 때만 다시 요청한다
    views: HashMap<String, CachedView>,
    /// 플러그인 화면의 Markdown 배치 보관함 (화면 ID 별)
    snippets: HashMap<String, MarkdownSnippets>,
    /// 플러그인이 예약했고 아직 실행하지 않은 에디터 커맨드
    requests: VecDeque<NativeCommandRequest>,
    /// 플러그인에 알려 줄 커맨드 목록
    command_infos: Vec<CommandInfo>,
    /// 플러그인이 클립보드에 쓰려는 글자
    clipboard: Option<String>,
}

impl Default for ExtensionHostState {
    fn default() -> Self {
        ExtensionHostState {
            budget: Arc::new(BudgetTracker::new(BudgetKind::Extensions)),
            discovered: Vec::new(),
            errors: Vec::new(),
            custom_themes: Vec::new(),
            ext_keybindings: Vec::new(),
            registered_commands: Vec::new(),
            wasm_modules: HashMap::new(),
            native_plugins: Vec::new(),
            sidebar_views: Vec::new(),
            settings_tabs: Vec::new(),
            waker: Arc::default(),
            views: HashMap::new(),
            snippets: HashMap::new(),
            requests: VecDeque::new(),
            command_infos: Vec::new(),
            clipboard: None,
        }
    }
}

impl ExtensionHostState {
    /// 실행 중인 네이티브 플러그인을 찾는다.
    fn native_plugin(&self, extension_id: &str) -> Option<Arc<LoadedNativePlugin>> {
        self.native_plugins.iter().find(|p| p.extension_id == extension_id).cloned()
    }

    /// 플러그인 상태가 바뀌었을 수 있으므로 그 플러그인의 화면을 다시 요청하게 한다.
    fn invalidate_views(&mut self, extension_id: &str) {
        let views = self.sidebar_views.iter().chain(&self.settings_tabs);
        for view in views.filter(|v| v.extension_id == extension_id) {
            self.views.remove(&view.view_id);
        }
    }
}

/// 사용자 승인이 필요한 확장인지 확인한다. (사용자 폴더의 네이티브 플러그인, 21.4)
///
/// 네이티브 플러그인은 샌드박스 없이 MDX 와 같은 권한으로 실행되므로, 파일이 폴더에 있다는 것만으로 실행하지 않는다.
fn needs_approval(ext: &DiscoveredExtension) -> bool {
    ext.manifest.native.is_some() && !ext.bundled
}

/// 확장이 켜져 있는지 확인한다.
fn is_enabled(config: &AppConfig, ext: &DiscoveredExtension) -> bool {
    let id = &ext.manifest.id;
    !config.disabled_extensions.contains(id)
        && (!needs_approval(ext) || config.approved_native_extensions.contains(id))
}

/// 확장을 켜거나 끈다. 승인이 필요한 확장은 켜는 것이 곧 승인이고, 끄면 승인도 거둔다.
fn set_enabled(config: &mut AppConfig, ext_id: &str, approval: bool, enable: bool) {
    config.disabled_extensions.retain(|d| d != ext_id);
    config.approved_native_extensions.retain(|a| a != ext_id);
    if !enable {
        config.disabled_extensions.push(ext_id.to_string());
    } else if approval {
        config.approved_native_extensions.push(ext_id.to_string());
    }
}

/// 확장 루트 폴더 목록을 결정한다 (배포 `extensions/` → 개발 워크스페이스 `extensions/` 폴백 → 사용자 `extensions/`).
fn extension_roots(state: &AppState) -> Vec<(PathBuf, bool)> {
    let mut roots = Vec::new();
    let bundled = &state.paths.bundled_extensions_dir;
    if bundled.is_dir() {
        roots.push((bundled.clone(), true));
    } else {
        // 개발 실행(`target/debug/mdx`) 시 프로젝트 루트의 extensions/ 를 폴백으로 탐색
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
        if dev.is_dir() {
            roots.push((dev, true));
        }
    }
    let user = &state.paths.user_extensions_dir;
    if user.is_dir() {
        roots.push((user.clone(), false));
    }
    roots
}

/// 네이티브 플러그인 로드 조건을 만든다. (21.2)
fn native_options(state: &AppState) -> NativeLoadOptions {
    // 배포 폴더 구성 없이 `target/<프로필>/mdx` 로 실행할 때는 라이브러리가 실행 파일 옆에 있다
    let extra_library_dirs = if state.paths.bundled_extensions_dir.is_dir() {
        Vec::new()
    } else {
        state.paths.bundled_extensions_dir.parent().map(PathBuf::from).into_iter().collect()
    };
    NativeLoadOptions {
        data_root: state.paths.config_dir.join("extension-data"),
        extra_library_dirs,
        host_version: mdx_core::APP_VERSION.to_string(),
        waker: Arc::clone(&state.ext.waker),
        running: state.ext.native_plugins.clone(),
    }
}

/// 확장들을 다시 탐색·로드하고 선언형 기여와 WASM·네이티브 커맨드, 화면을 반영한다. (`10.2`, `10.3`, `21.3`, `21.4`)
pub fn reload_extensions(state: &mut AppState, registry: Option<&mut CommandRegistry<AppState>>) {
    let roots = extension_roots(state);
    let root_refs: Vec<(&std::path::Path, bool)> = roots.iter().map(|(p, b)| (p.as_path(), *b)).collect();
    let mut disc = discover_all(&root_refs);

    let skipped: Vec<String> = disc
        .extensions
        .iter()
        .filter(|ext| !is_enabled(&state.config, ext))
        .map(|ext| ext.manifest.id.clone())
        .collect();
    let options = native_options(state);
    let active = load_contributions(&disc.extensions, &skipped, &state.ext.budget, &options, &mut disc.errors);

    // 1) 언어 기여 적용
    language::set_custom_languages(active.languages);

    // 2) 문법 정의 기여 적용 (지연 컴파일)
    for (lang_id, src) in active.syntaxes {
        state.syntax_engine.register_custom_syntax(lang_id, src);
    }

    // 3) 테마 / 단축키 / WASM 모듈 보관
    state.ext.custom_themes = active.themes;
    state.ext.ext_keybindings = active.keybindings;
    state.ext.wasm_modules = active
        .wasm_modules
        .into_iter()
        .map(|m| (m.extension_id.clone(), Arc::new(m)))
        .collect();
    state.ext.native_plugins = active.native_plugins;
    state.ext.sidebar_views = active.sidebar_views;
    state.ext.settings_tabs = active.settings_tabs;
    state.ext.views.clear();
    state.ext.snippets.clear();
    state.ext.discovered = disc.extensions;
    state.ext.errors = disc.errors;
    state.theme_dirty = true;
    // 확장 설정 탭은 순번으로 가리키므로 목록이 바뀌면 확장 관리 탭으로 돌아간다
    if matches!(state.settings_tab, SettingsTab::ExtensionView(_)) {
        state.settings_tab = SettingsTab::Extensions;
    }

    // 4) WASM·네이티브 확장 커맨드를 CommandRegistry 에 동적 등록 (MCP 노출 포함)
    if let Some(reg) = registry {
        for old_id in state.ext.registered_commands.drain(..) {
            reg.unregister(&old_id);
        }
        for (ext_id, cmd) in active.commands {
            let cmd_id = cmd.id.clone();
            let exec_id = cmd_id.clone();
            let meta = match command_meta(&ext_id, cmd) {
                Ok(meta) => meta,
                Err(message) => {
                    state.ext.errors.push(DiscoveryError { dir: PathBuf::from(&ext_id), message });
                    continue;
                }
            };
            let registered = if let Some(module) = state.ext.wasm_modules.get(&ext_id).cloned() {
                reg.register(meta, move |s, args| execute_wasm_extension_command(s, &module, &exec_id, args))
            } else if let Some(plugin) = state.ext.native_plugin(&ext_id) {
                reg.register(meta, move |s, args| execute_native_command(s, &plugin, &exec_id, &args))
            } else {
                continue;
            };
            if registered.is_ok() {
                state.ext.registered_commands.push(cmd_id);
            }
        }
        state.ext.command_infos = reg.list().map(command_info).collect();
    }
}

/// 매니페스트의 커맨드 선언을 커맨드 정보로 바꾼다.
fn command_meta(ext_id: &str, cmd: CommandContribution) -> Result<CommandMeta, String> {
    let description = match cmd.description.trim() {
        "" => format!("확장 기능 '{ext_id}' 가 제공하는 커맨드"),
        text => text.to_string(),
    };
    let mut meta = CommandMeta::new(cmd.id.clone(), cmd.title).description(description).kind(match cmd.kind {
        ContributedCommandKind::ReadOnly => CommandKind::ReadOnly,
        ContributedCommandKind::Mutating => CommandKind::Mutating,
        ContributedCommandKind::Destructive => CommandKind::Destructive,
    });
    if let Some(schema) = &cmd.args_schema {
        let schema = serde_json::from_str(schema).map_err(|e| format!("{}: args_schema 형식 오류: {e}", cmd.id))?;
        meta = meta.args_schema(schema);
    }
    Ok(if cmd.expose_to_mcp { meta } else { meta.hide_from_mcp() })
}

/// 커맨드 정보를 플러그인에 알려 줄 형식으로 바꾼다.
fn command_info(meta: &CommandMeta) -> CommandInfo {
    CommandInfo {
        id: meta.id.clone(),
        title: meta.title.clone(),
        description: meta.description.clone(),
        kind: match meta.kind {
            CommandKind::ReadOnly => "readOnly",
            CommandKind::Mutating => "mutating",
            CommandKind::Destructive => "destructive",
        }
        .to_string(),
        args_schema: meta.args_schema.clone(),
    }
}

/// 네이티브 플러그인의 커맨드를 실행한다. (21.4)
fn execute_native_command(
    state: &mut AppState,
    plugin: &LoadedNativePlugin,
    cmd_id: &str,
    args: &Value,
) -> Result<Value, CommandError> {
    let mut bridge = NativeBridge { state, extension_id: &plugin.extension_id };
    let result = plugin.execute_command(cmd_id, args, &mut bridge).map_err(CommandError::Failed);
    state.ext.invalidate_views(&plugin.extension_id);
    result
}

/// 플러그인의 갱신 요청과 예약한 에디터 커맨드를 처리한다. UI 스레드에서 프레임마다 부른다. (21.3, 21.4)
///
/// 커맨드를 하나라도 실행했으면 true 를 돌려준다. (파일 감시·대화상자 후속 처리용)
pub fn pump_native_plugins(state: &mut AppState, registry: &CommandRegistry<AppState>) -> bool {
    for plugin in state.ext.native_plugins.clone() {
        if plugin.take_update_request() {
            let mut bridge = NativeBridge { state, extension_id: &plugin.extension_id };
            report_error(&plugin, plugin.tick(&mut bridge));
            state.ext.invalidate_views(&plugin.extension_id);
        }
    }
    let mut executed = 0;
    // 결과를 받은 플러그인이 다음 커맨드를 예약할 수 있으므로 남은 요청이 없을 때까지 처리한다
    while executed < MAX_REQUESTS_PER_PUMP
        && let Some(request) = state.ext.requests.pop_front()
    {
        executed += 1;
        let outcome = registry.execute(state, &request.command, request.args);
        // 실행하는 동안 꺼진 플러그인에는 알리지 않는다
        let Some(plugin) = state.ext.native_plugin(&request.extension_id) else { continue };
        let (value, error) = match outcome {
            Ok(value) => (value, None),
            Err(e) => (Value::Null, Some(e.to_string())),
        };
        let result = CommandResult { request_id: request.request_id, value, error };
        let mut bridge = NativeBridge { state, extension_id: &plugin.extension_id };
        report_error(&plugin, plugin.send_command_result(&result, &mut bridge));
        state.ext.invalidate_views(&plugin.extension_id);
    }
    if !state.ext.requests.is_empty() {
        state.ext.waker.wake();
    }
    executed > 0
}

/// 플러그인 호출 실패를 로그로 남긴다.
fn report_error(plugin: &LoadedNativePlugin, result: Result<(), String>) {
    if let Err(message) = result {
        eprintln!("[{}] {message}", plugin.extension_id);
    }
}

/// 네이티브 플러그인에 제공하는 본체 기능 ([`host_methods`])
struct NativeBridge<'a> {
    state: &'a mut AppState,
    extension_id: &'a str,
}

impl NativeBridge<'_> {
    /// 활성 문서 정보. `include_text` 이면 `max_bytes` 이하인 글자도 담는다.
    fn active_document(&self, include_text: bool, max_bytes: u64) -> Option<ActiveDocument> {
        let tab = self.state.current_tab()?;
        let bytes = tab.buffer.len_bytes();
        let selection = if include_text { selected_text(tab) } else { None };
        Some(ActiveDocument {
            tab_id: tab.id,
            title: tab.title.clone(),
            path: tab.path.as_deref().map(crate::platform::display_path),
            language: tab.language.id.to_string(),
            bytes,
            selection_bytes: selection.as_ref().map_or(0, |s| s.len() as u64),
            selection: selection.filter(|s| s.len() as u64 <= max_bytes),
            text: if include_text && bytes <= max_bytes { tab.buffer.to_full_string().ok() } else { None },
        })
    }
}

impl NativeHostBridge for NativeBridge<'_> {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let text = |key: &str| params.get(key).and_then(Value::as_str).ok_or_else(|| format!("{key} 가 필요합니다"));
        let number = |key: &str| params.get(key).and_then(Value::as_u64);
        match method {
            host_methods::EDITOR_ACTIVE_DOCUMENT => {
                let include_text = params.get("includeText").and_then(Value::as_bool).unwrap_or(false);
                let document = self.active_document(include_text, number("maxBytes").unwrap_or(0));
                serde_json::to_value(document).map_err(|e| e.to_string())
            }
            host_methods::EDITOR_WORKSPACE_FOLDER => {
                Ok(json!(self.state.workspace_root.as_deref().map(crate::platform::display_path)))
            }
            host_methods::EDITOR_REPLACE_RANGE => {
                let start = number("start").ok_or("start 가 필요합니다")?;
                let end = number("end").ok_or("end 가 필요합니다")?;
                let text = text("text")?;
                let tab = self.state.current_tab_mut().ok_or("열린 탭 없음")?;
                tab.buffer.replace(start..end, text).map_err(|e| e.to_string())?;
                tab.highlighter.invalidate_from(0);
                tab.clamp_selection();
                self.state.git.gutter_cache_key = None;
                Ok(Value::Null)
            }
            host_methods::EDITOR_NOTIFY => {
                let message = text("message")?.to_string();
                self.state.notify(message);
                Ok(Value::Null)
            }
            host_methods::EDITOR_SET_THEME => {
                let target = text("theme")?;
                self.state.set_theme_by_name(target)
            }
            host_methods::COMMAND_LIST => {
                serde_json::to_value(&self.state.ext.command_infos).map_err(|e| e.to_string())
            }
            host_methods::COMMAND_REQUEST => {
                let command = text("command")?.to_string();
                // 커맨드는 플러그인 호출이 끝난 뒤 실행한다 (실행 중에 같은 플러그인이 다시 불리는 것을 막음)
                self.state.ext.requests.push_back(NativeCommandRequest {
                    extension_id: self.extension_id.to_string(),
                    request_id: number("requestId").unwrap_or(0),
                    command,
                    args: params.get("args").cloned().unwrap_or_else(|| json!({})),
                });
                self.state.ext.waker.wake();
                Ok(Value::Null)
            }
            host_methods::CLIPBOARD_WRITE => {
                self.state.ext.clipboard = Some(text("text")?.to_string());
                Ok(Value::Null)
            }
            _ => Err(format!("지원하지 않는 본체 기능: {method}")),
        }
    }
}

/// 플러그인이 기여한 화면 하나를 그린다. (21.3)
pub fn draw_extension_view(ui: &mut Ui, state: &mut AppState, target: &ExtensionView, placement: Placement) {
    let Some(plugin) = state.ext.native_plugin(&target.extension_id) else { return };
    let context = RenderContext {
        language: if state.config.language == UiLanguage::En { "en" } else { "ko" }.to_string(),
        dark: state.active_theme().kind == ThemeKind::Dark,
    };
    // 상태나 표시 환경이 바뀌었을 때만 플러그인에 화면을 다시 요청한다
    let mut cached = match state.ext.views.remove(&target.view_id) {
        Some(cached) if cached.context == context => cached,
        _ => {
            let mut bridge = NativeBridge { state, extension_id: &plugin.extension_id };
            let view = plugin.render(&target.view_id, &context, &mut bridge);
            CachedView { context, view }
        }
    };
    let events = match &mut cached.view {
        Ok(view) => {
            let mut snippets = state.ext.snippets.remove(&target.view_id).unwrap_or_default();
            let mut cx = DrawContext {
                view_id: &target.view_id,
                theme: state.active_theme(),
                config: &state.config,
                syntax_engine: &state.syntax_engine,
                snippets: &mut snippets,
            };
            let events = draw_view(ui, view, placement, &mut cx);
            state.ext.snippets.insert(target.view_id.clone(), snippets);
            events
        }
        Err(message) => {
            ui.colored_label(Color32::from_rgb(230, 90, 90), message.as_str());
            Vec::new()
        }
    };
    if events.is_empty() {
        state.ext.views.insert(target.view_id.clone(), cached);
    } else {
        for event in &events {
            let mut bridge = NativeBridge { state, extension_id: &plugin.extension_id };
            report_error(&plugin, plugin.send_event(&target.view_id, event, &mut bridge));
        }
        state.ext.invalidate_views(&plugin.extension_id);
        ui.ctx().request_repaint();
    }
    if let Some(text) = state.ext.clipboard.take() {
        ui.ctx().copy_text(text);
    }
}

/// `AppState` 상에서 WASM 확장 커맨드를 실행한다.
fn execute_wasm_extension_command(
    state: &mut AppState,
    module: &LoadedWasmModule,
    cmd_id: &str,
    args: Value,
) -> Result<Value, mdx_core::command::CommandError> {
    let mut bridge = AppHostBridge {
        state,
        notices: Vec::new(),
        queued_commands: Vec::new(),
    };
    let result = module
        .invoke(cmd_id, &args, &mut bridge)
        .map_err(mdx_core::command::CommandError::Failed)?;
    let notices = bridge.notices;
    let queued = bridge.queued_commands;
    for msg in notices {
        state.notify(msg);
    }
    if !queued.is_empty() {
        state.ext_queued_commands.extend(queued);
    }
    Ok(result)
}

/// `ExtensionHostBridge` 의 `AppState` 연결 구현
struct AppHostBridge<'a> {
    state: &'a mut AppState,
    notices: Vec<String>,
    queued_commands: Vec<(String, Value)>,
}

impl ExtensionHostBridge for AppHostBridge<'_> {
    fn active_text(&self) -> Option<String> {
        self.state.current_tab().and_then(|t| t.buffer.to_full_string().ok())
    }

    fn replace_range(&mut self, start_byte: usize, end_byte: usize, text: &str) -> Result<(), String> {
        let tab = self.state.current_tab_mut().ok_or_else(|| "열린 탭 없음".to_string())?;
        let s = start_byte as u64;
        let e = end_byte as u64;
        tab.buffer.replace(s..e, text).map_err(|err| err.to_string())?;
        tab.highlighter.invalidate_from(0);
        Ok(())
    }

    fn notify(&mut self, msg: &str) {
        self.notices.push(msg.to_string());
    }

    fn execute_command(&mut self, id: &str, args: Value) -> Result<Value, String> {
        self.queued_commands.push((id.to_string(), args));
        Ok(serde_json::json!({ "queued": true }))
    }
}

/// 확장이 기여한 단축키와 사용자 `config.keybindings` 재정의를 조합해 눌린 단축키의 커맨드를 찾는다. (`10.2`)
pub fn match_custom_shortcut(ctx: &egui::Context, state: &AppState) -> Option<String> {
    ctx.input(|i| {
        // 1) 사용자 config.keybindings 우선
        for (cmd_id, chord) in &state.config.keybindings {
            if shortcut_pressed(i, chord) {
                return Some(cmd_id.clone());
            }
        }
        // 2) 활성 확장의 단축키 기여 확인
        for kb in &state.ext.ext_keybindings {
            if !state.config.keybindings.contains_key(&kb.command) && shortcut_pressed(i, &kb.key) {
                return Some(kb.command.clone());
            }
        }
        None
    })
}

/// `"Ctrl+Alt+W"` 같은 단축키 문자열이 현재 입력 상태에서 눌렸는지 판정한다.
fn shortcut_pressed(input: &egui::InputState, chord: &str) -> bool {
    let mut want_ctrl = false;
    let mut want_alt = false;
    let mut want_shift = false;
    let mut target_key: Option<Key> = None;

    for part in chord.split('+').map(str::trim) {
        if part.eq_ignore_ascii_case("ctrl") || part.eq_ignore_ascii_case("cmd") {
            want_ctrl = true;
        } else if part.eq_ignore_ascii_case("alt") {
            want_alt = true;
        } else if part.eq_ignore_ascii_case("shift") {
            want_shift = true;
        } else if let Some(k) = parse_key_name(part) {
            target_key = Some(k);
        } else {
            return false;
        }
    }

    let Some(key) = target_key else { return false };
    let has_ctrl = input.modifiers.ctrl || input.modifiers.command;
    has_ctrl == want_ctrl
        && input.modifiers.alt == want_alt
        && input.modifiers.shift == want_shift
        && input.key_pressed(key)
}

fn parse_key_name(name: &str) -> Option<Key> {
    if name.len() == 1 {
        let ch = name.chars().next()?.to_ascii_uppercase();
        return match ch {
            'A' => Some(Key::A), 'B' => Some(Key::B), 'C' => Some(Key::C), 'D' => Some(Key::D),
            'E' => Some(Key::E), 'F' => Some(Key::F), 'G' => Some(Key::G), 'H' => Some(Key::H),
            'I' => Some(Key::I), 'J' => Some(Key::J), 'K' => Some(Key::K), 'L' => Some(Key::L),
            'M' => Some(Key::M), 'N' => Some(Key::N), 'O' => Some(Key::O), 'P' => Some(Key::P),
            'Q' => Some(Key::Q), 'R' => Some(Key::R), 'S' => Some(Key::S), 'T' => Some(Key::T),
            'U' => Some(Key::U), 'V' => Some(Key::V), 'W' => Some(Key::W), 'X' => Some(Key::X),
            'Y' => Some(Key::Y), 'Z' => Some(Key::Z), '0' => Some(Key::Num0), '1' => Some(Key::Num1),
            '2' => Some(Key::Num2), '3' => Some(Key::Num3), '4' => Some(Key::Num4), '5' => Some(Key::Num5),
            '6' => Some(Key::Num6), '7' => Some(Key::Num7), '8' => Some(Key::Num8), '9' => Some(Key::Num9),
            _ => None,
        };
    }
    match name.to_ascii_uppercase().as_str() {
        "F1" => Some(Key::F1), "F2" => Some(Key::F2), "F3" => Some(Key::F3), "F4" => Some(Key::F4),
        "F5" => Some(Key::F5), "F6" => Some(Key::F6), "F7" => Some(Key::F7), "F8" => Some(Key::F8),
        "F9" => Some(Key::F9), "F10" => Some(Key::F10), "F11" => Some(Key::F11), "F12" => Some(Key::F12),
        "ENTER" => Some(Key::Enter), "ESCAPE" | "ESC" => Some(Key::Escape), "SPACE" => Some(Key::Space),
        _ => None,
    }
}

/// 설정 창 확장 기능 관리 패널 (`10.5`). 변경이 발생하면 `true`(재로드 필요) 를 반환한다.
pub fn draw_extensions_settings(ui: &mut Ui, state: &mut AppState) -> bool {
    let mut need_reload = false;
    let used_mb = state.ext.budget.used() as f64 / (1024.0 * 1024.0);
    let limit_mb = state.ext.budget.limit() as f64 / (1024.0 * 1024.0);

    ui.horizontal(|ui| {
        if ui.small_button("다시 불러오기").clicked() {
            need_reload = true;
        }
        ui.small(format!("메모리: {used_mb:.1}/{limit_mb:.0}MB"));
    });
    ui.small(format!("사용자 폴더: {}", state.paths.user_extensions_dir.display()));
    ui.separator();

    let mut toggled: Option<(String, bool, bool)> = None;
    if state.ext.discovered.is_empty() {
        ui.label("발견된 확장 기능이 없습니다.");
    }
    for ext in &state.ext.discovered {
        let m = &ext.manifest;
        let mut enabled = is_enabled(&state.config, ext);
        let approval = needs_approval(ext);
        ui.group(|ui| {
            ui.horizontal(|ui| {
                if ui.checkbox(&mut enabled, "").changed() {
                    toggled = Some((m.id.clone(), approval, enabled));
                }
                ui.strong(&m.name);
                ui.small(format!("v{}", m.version));
                let badge = match (&m.native, &m.main) {
                    (Some(_), _) => state.i18n.get("ext_badge_native"),
                    (None, Some(_)) => "WASM",
                    (None, None) => "선언형",
                };
                ui.small(RichText::new(badge).color(Color32::from_rgb(100, 175, 235)));
            });
            ui.small(RichText::new(&m.id).color(Color32::GRAY));
            if !m.description.is_empty() {
                ui.label(RichText::new(&m.description).small());
            }
            if approval {
                let warning = RichText::new(state.i18n.get("ext_native_warning")).small();
                ui.label(warning.color(Color32::from_rgb(235, 168, 52)));
            }
            let runtime_themes = state
                .ext
                .custom_themes
                .iter()
                .filter(|t| t.extension_id == m.id)
                .count();
            let theme_count = runtime_themes.max(m.contributes.themes.len());
            let contrib = format!(
                "언어 {}, 문법 {}, 테마 {}, 커맨드 {}, 단축키 {}",
                m.contributes.languages.len(),
                m.contributes.syntaxes.len(),
                theme_count,
                m.contributes.commands.len(),
                m.contributes.keybindings.len(),
            );
            ui.small(RichText::new(contrib).color(Color32::GRAY));
        });
    }

    if !state.ext.errors.is_empty() {
        ui.separator();
        ui.colored_label(Color32::from_rgb(230, 120, 90), "로드 오류:");
        for err in &state.ext.errors {
            ui.small(format!("{}: {}", err.dir.display(), err.message));
        }
    }

    if let Some((id, approval, enable)) = toggled {
        set_enabled(&mut state.config, &id, approval, enable);
        let _ = state.config.save(&state.paths.config_file);
        need_reload = true;
    }

    need_reload
}

#[cfg(test)]
#[path = "ext_ui_ai_tests.rs"]
mod ai_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::build_command_registry;

    #[test]
    fn loads_extensions_applies_declarative_and_executes_wasm_command() {
        let mut s = AppState::new(false);
        s.config.disabled_extensions.clear();
        let mut reg = build_command_registry();
        reload_extensions(&mut s, Some(&mut reg));

        // 1) 선언형 확장 (example-hello) 언어 등록 확인
        assert!(s.ext.discovered.iter().any(|e| e.manifest.id == "mdx.example-hello"));
        assert_eq!(language::detect_language(Some(std::path::Path::new("foo.hello")), None).id, "hello");

        // 2) WASM 예제 확장 (example-wordcount) 커맨드 등록 및 실행 확인
        assert!(s.ext.discovered.iter().any(|e| e.manifest.id == "mdx.example-wordcount"));
        let res = reg.execute(&mut s, "mdx.example-wordcount.count", serde_json::json!({})).unwrap();
        assert_eq!(res["ok"], true);
        assert_eq!(res["from"], "wasm");
        assert!(s.status_message.as_ref().is_some_and(|(m, _)| m.contains("WordCount")));

        // 2-1) 개발 실행 폴백 경로에서도 번들 네이티브 테마 플러그인(베이지·빨강)이 자동 로드되는지 확인
        assert!(s.ext.discovered.iter().any(|e| e.manifest.id == "mdx.example-themes"));
        assert!(s.ext.custom_themes.iter().any(|t| t.theme.id.as_deref() == Some("beige")));
        assert!(s.ext.custom_themes.iter().any(|t| t.theme.id.as_deref() == Some("red")));

        // 3) 비활성화 시 커맨드 등록 해제 확인
        s.config.disabled_extensions.push("mdx.example-wordcount".into());
        reload_extensions(&mut s, Some(&mut reg));
        assert!(reg.get("mdx.example-wordcount.count").is_none());
    }

    /// 실제 설정 폴더 대신 격리된 폴더를 쓰는 상태를 만든다. 기본 제공 확장은 비어 있다.
    pub(super) fn isolated_state(name: &str) -> AppState {
        let exe = std::env::current_exe().unwrap();
        // 로드한 라이브러리는 Windows 에서 지울 수 없으므로 target 폴더 안의 고정된 자리를 다시 쓴다
        let root = exe.parent().unwrap().join("mdx-app-ext-test").join(name);
        let config_dir = root.join("config");
        let _ = std::fs::remove_dir_all(config_dir.join("extension-data"));
        let mut s = AppState::new(false);
        s.config = AppConfig::default();
        s.paths.config_file = config_dir.join("config.toml");
        s.paths.bundled_extensions_dir = root.join("bundled");
        s.paths.user_extensions_dir = config_dir.join("extensions");
        s.paths.config_dir = config_dir;
        std::fs::create_dir_all(&s.paths.bundled_extensions_dir).unwrap();
        std::fs::create_dir_all(&s.paths.user_extensions_dir).unwrap();
        s
    }

    /// 예제 네이티브 플러그인을 사용자 확장 폴더에 설치한다.
    fn install_native_example(s: &AppState) {
        let dir = s.paths.user_extensions_dir.join("example-native");
        std::fs::create_dir_all(&dir).unwrap();
        let file = mdx_ext_api::native::library_file_name("mdx_example_native");
        std::fs::copy(std::env::current_exe().unwrap().with_file_name(&file), dir.join(&file)).unwrap();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-plugin/extension.toml");
        std::fs::copy(manifest, dir.join("extension.toml")).unwrap();
    }

    /// 우측 사이드바 화면을 한 프레임 그린다.
    fn draw_sidebar_frame(ctx: &egui::Context, s: &mut AppState) {
        let view = s.ext.sidebar_views[0].clone();
        let mut output =
            ctx.run_ui(egui::RawInput::default(), |ui| draw_extension_view(ui, s, &view, Placement::Sidebar));
        output.textures_delta.clear();
    }

    #[test]
    fn user_native_plugin_needs_approval_then_adds_views_and_commands() {
        const ID: &str = "mdx.example-native";
        let mut s = isolated_state("approval");
        install_native_example(&s);
        let mut reg = build_command_registry();

        // 1) 폴더에 넣기만 해서는 실행되지 않고, 목록에는 꺼진 상태로 보인다
        reload_extensions(&mut s, Some(&mut reg));
        assert!(s.ext.errors.is_empty(), "{:?}", s.ext.errors);
        assert_eq!(s.ext.discovered.len(), 1);
        assert!(!is_enabled(&s.config, &s.ext.discovered[0]));
        assert!(s.ext.native_plugins.is_empty() && s.current_sidebar_view().is_none());
        let toggle = mdx_core::command::ids::VIEW_TOGGLE_RIGHT_SIDEBAR;
        assert!(matches!(reg.execute(&mut s, toggle, json!({})), Err(CommandError::Unavailable(_))));

        // 2) 승인하면 화면과 커맨드가 생긴다
        set_enabled(&mut s.config, ID, true, true);
        reload_extensions(&mut s, Some(&mut reg));
        assert!(s.ext.errors.is_empty(), "{:?}", s.ext.errors);
        assert_eq!(s.current_sidebar_view(), Some(0));
        assert_eq!(reg.get("mdx.example-native.count").unwrap().kind, CommandKind::ReadOnly);
        s.current_tab_mut().unwrap().buffer.insert(0, "한글 AB").unwrap();
        let out = reg.execute(&mut s, "mdx.example-native.count", json!({})).unwrap();
        assert_eq!(out["characters"], 5);
        assert!(s.status_message.as_ref().is_some_and(|(m, _)| m.contains('5')));
        reg.execute(&mut s, toggle, json!({ "open": true, "view": "mdx.example-native.panel" })).unwrap();
        assert!(AppConfig::load_or_default(&s.paths.config_file).unwrap().right_sidebar_open);
        assert!(reg.execute(&mut s, toggle, json!({ "view": "none" })).is_err());

        // 3) 화면 이벤트로 예약한 에디터 커맨드가 실행되고 결과가 화면에 나타난다
        let ctx = egui::Context::default();
        draw_sidebar_frame(&ctx, &mut s);
        let plugin = s.ext.native_plugin(ID).unwrap();
        let click = mdx_ext_api::ui::UiEvent::Click { id: "tabs".into() };
        let mut bridge = NativeBridge { state: &mut s, extension_id: ID };
        plugin.send_event("mdx.example-native.panel", &click, &mut bridge).unwrap();
        assert!(pump_native_plugins(&mut s, &reg));
        assert!(!pump_native_plugins(&mut s, &reg), "남은 요청이 없어야 한다");
        draw_sidebar_frame(&ctx, &mut s);
        let shown = format!("{:?}", s.ext.views["mdx.example-native.panel"].view);
        assert!(shown.contains("activeTab"), "{shown}");

        // 4) 다른 확장을 켜고 끄며 다시 불러와도 플러그인 상태가 유지된다
        reload_extensions(&mut s, Some(&mut reg));
        assert!(Arc::ptr_eq(&plugin, &s.ext.native_plugin(ID).unwrap()));

        // 5) 끄면 화면·커맨드가 사라지고 승인도 거둔다
        s.settings_tab = SettingsTab::ExtensionView(0);
        set_enabled(&mut s.config, ID, true, false);
        reload_extensions(&mut s, Some(&mut reg));
        assert!(s.ext.sidebar_views.is_empty() && reg.get("mdx.example-native.count").is_none());
        assert!(s.config.approved_native_extensions.is_empty());
        assert_eq!(s.settings_tab, SettingsTab::Extensions);
    }

    #[test]
    fn native_bridge_reads_selection_and_edits_with_single_undo() {
        use mdx_core::buffer::{Position, Selection};

        let mut s = AppState::new(false);
        s.current_tab_mut().unwrap().buffer.insert(0, "가나다\nabc").unwrap();
        let tab = s.current_tab_mut().unwrap();
        tab.selection = Selection { anchor: Position { line: 1, column: 0 }, head: Position { line: 1, column: 2 } };
        let mut bridge = NativeBridge { state: &mut s, extension_id: "t" };
        let params = json!({ "includeText": true, "maxBytes": 100 });
        let doc: Option<ActiveDocument> =
            serde_json::from_value(bridge.call(host_methods::EDITOR_ACTIVE_DOCUMENT, params).unwrap()).unwrap();
        let doc = doc.unwrap();
        assert_eq!((doc.selection.as_deref(), doc.selection_bytes), (Some("ab"), 2));
        assert_eq!(doc.text.as_deref(), Some("가나다\nabc"));
        // 최대 크기를 넘으면 잘라 주지 않고 없다고 알린다
        let params = json!({ "includeText": true, "maxBytes": 1 });
        let doc = bridge.call(host_methods::EDITOR_ACTIVE_DOCUMENT, params).unwrap();
        assert!(doc["text"].is_null() && doc["selection"].is_null());
        assert_eq!(doc["selectionBytes"], 2);

        let edit = |start: u64, end: u64| json!({ "start": start, "end": end, "text": "X" });
        assert!(bridge.call(host_methods::EDITOR_REPLACE_RANGE, edit(1, 3)).is_err(), "글자 중간은 거부한다");
        bridge.call(host_methods::EDITOR_REPLACE_RANGE, edit(3, 6)).unwrap();
        assert!(bridge.call("editor.unknown", json!({})).is_err());
        assert!(bridge.call(host_methods::EDITOR_WORKSPACE_FOLDER, Value::Null).unwrap().is_null());
        let buffer = &mut s.current_tab_mut().unwrap().buffer;
        assert_eq!(buffer.to_full_string().unwrap(), "가X다\nabc");
        buffer.undo().unwrap();
        assert_eq!(buffer.to_full_string().unwrap(), "가나다\nabc");
    }

    /// 번들 네이티브 테마 플러그인(`mdx-example-themes`)이 베이지·빨강 테마를 등록하고 전환하며,
    /// 비활성화하거나 폴더를 없애면 기본 테마로 안전하게 폴백하는지 검증한다 (Phase 23.4).
    #[test]
    fn bundled_native_theme_plugin_registers_beige_and_red_and_falls_back_when_removed() {
        use mdx_core::command::ids;

        let mut s = isolated_state("bundled-themes");
        let dir = s.paths.bundled_extensions_dir.join("example-themes");
        std::fs::create_dir_all(&dir).unwrap();
        let file = mdx_ext_api::native::library_file_name("mdx_example_themes");
        std::fs::copy(std::env::current_exe().unwrap().with_file_name(&file), dir.join(&file)).unwrap();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/example-themes/extension.toml");
        std::fs::copy(manifest, dir.join("extension.toml")).unwrap();

        let mut reg = build_command_registry();
        reload_extensions(&mut s, Some(&mut reg));
        assert!(s.ext.errors.is_empty(), "{:?}", s.ext.errors);

        // 1) 번들 플러그인이므로 별도 승인 없이 베이지·빨강 2종 테마가 등록된다
        assert_eq!(s.ext.custom_themes.len(), 2);
        assert_eq!(s.ext.custom_themes[0].theme.id.as_deref(), Some("beige"));
        assert_eq!(s.ext.custom_themes[0].theme.name, "베이지");
        assert_eq!(s.ext.custom_themes[0].theme.kind, ThemeKind::Light);
        assert_eq!(s.ext.custom_themes[1].theme.id.as_deref(), Some("red"));
        assert_eq!(s.ext.custom_themes[1].theme.name, "빨강");
        assert_eq!(s.ext.custom_themes[1].theme.kind, ThemeKind::Dark);

        let listed = reg.execute(&mut s, "mdx.example-themes.list", json!({})).unwrap();
        assert_eq!(listed["themes"].as_array().unwrap().len(), 2);

        // 2) 플러그인 커맨드 및 내장 view.setTheme 으로 베이지·빨강 테마를 적용한다
        let beige = reg.execute(&mut s, "mdx.example-themes.applyBeige", json!({})).unwrap();
        assert_eq!(beige["id"], "beige");
        assert_eq!(s.active_theme().name, "베이지");
        assert_eq!(s.active_theme().kind, ThemeKind::Light);
        assert!(s.status_message.as_ref().is_some_and(|(m, _)| m.contains("베이지")));

        let ctx = egui::Context::default();
        crate::fonts::apply_egui_theme(&ctx, s.active_theme(), s.config.font_size);

        let red = reg.execute(&mut s, "mdx.example-themes.applyRed", json!({})).unwrap();
        assert_eq!(red["id"], "red");
        assert_eq!(s.active_theme().name, "빨강");
        assert_eq!(s.active_theme().kind, ThemeKind::Dark);
        crate::fonts::apply_egui_theme(&ctx, s.active_theme(), s.config.font_size);

        // 한국어 이름("베이지")과 전체 테마 목록 조회도 정상 동작해야 한다
        reg.execute(&mut s, ids::VIEW_SET_THEME, json!({ "theme": "베이지" })).unwrap();
        assert_eq!(s.active_theme().name, "베이지");
        let all_themes = reg.execute(&mut s, ids::VIEW_LIST_THEMES, json!({})).unwrap();
        assert_eq!(all_themes["current"]["id"], "beige");
        assert_eq!(all_themes["themes"].as_array().unwrap().len(), 5);

        // 3) 확장 테마 사용 중 밝은/어두운 테마 전환(toggleTheme)을 실행하면 custom_theme 이 해제되고 반대 밝기 내장 테마가 된다
        reg.execute(&mut s, ids::VIEW_TOGGLE_THEME, json!({})).unwrap();
        assert!(s.config.custom_theme.is_none());
        assert_eq!(s.active_theme().name, "MDX Dark");

        // 4) 다시 빨강 테마를 고른 뒤 플러그인을 끄면 내장 테마로 안전하게 폴백한다
        reg.execute(&mut s, ids::VIEW_SET_THEME, json!({ "theme": "red" })).unwrap();
        assert_eq!(s.active_theme().name, "빨강");
        s.config.disabled_extensions.push("mdx.example-themes".into());
        reload_extensions(&mut s, Some(&mut reg));
        assert!(s.ext.custom_themes.is_empty());
        assert!(reg.get("mdx.example-themes.applyRed").is_none());
        assert_eq!(s.active_theme().name, "MDX Dark");
    }
}
