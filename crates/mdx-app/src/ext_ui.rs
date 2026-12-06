//! 확장 기능 런타임 통합, 선언형 기여 적용 및 확장 관리 사이드바 UI (PLAN.md Phase 10).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui::{self, Color32, Key, RichText, ScrollArea, Ui};
use mdx_core::buffer::TextBuffer;
use mdx_core::command::{CommandKind, CommandMeta, CommandRegistry};
use mdx_core::language;
use mdx_core::memory::{BudgetKind, BudgetTracker};
use mdx_core::theme::Theme;
use mdx_ext_api::KeybindingContribution;
use mdx_ext_host::{
    DiscoveredExtension, DiscoveryError, ExtensionHostBridge, LoadedWasmModule, discover_all, load_contributions,
};
use serde_json::Value;

use crate::state::AppState;

/// 앱 내부 확장 관리 상태
pub struct ExtensionHostState {
    /// 확장 메모리 예산 (BudgetKind::Extensions, 32MB)
    pub budget: Arc<BudgetTracker>,
    /// 발견된 확장 목록 (활성/비활성 모두 포함)
    pub discovered: Vec<DiscoveredExtension>,
    /// 탐색·로드 중 발생한 오류
    pub errors: Vec<DiscoveryError>,
    /// 확장이 기여한 커스텀 테마 (`(표시 이름, Theme)`)
    pub custom_themes: Vec<(String, Theme)>,
    /// 확장이 기여한 단축키
    pub ext_keybindings: Vec<KeybindingContribution>,
    /// 현재 `CommandRegistry` 에 등록된 WASM 확장 커맨드 ID 목록
    pub registered_commands: Vec<String>,
    /// 컴파일된 WASM 모듈 (`extension_id` -> `LoadedWasmModule`)
    pub wasm_modules: HashMap<String, Arc<LoadedWasmModule>>,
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
        }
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

/// 확장들을 다시 탐색·로드하고 선언형 기여와 WASM 커맨드를 반영한다. (`10.2`, `10.3`)
pub fn reload_extensions(state: &mut AppState, registry: Option<&mut CommandRegistry<AppState>>) {
    let roots = extension_roots(state);
    let root_refs: Vec<(&std::path::Path, bool)> = roots.iter().map(|(p, b)| (p.as_path(), *b)).collect();
    let mut disc = discover_all(&root_refs);

    let active = load_contributions(
        &disc.extensions,
        &state.config.disabled_extensions,
        &state.ext.budget,
        &mut disc.errors,
    );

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
    state.ext.discovered = disc.extensions;
    state.ext.errors = disc.errors;
    state.theme_dirty = true;

    // 4) WASM 확장 커맨드를 CommandRegistry 에 동적 등록 (MCP 노출 포함)
    if let Some(reg) = registry {
        for old_id in state.ext.registered_commands.drain(..) {
            reg.unregister(&old_id);
        }
        for (ext_id, cmd) in active.commands {
            let Some(module) = state.ext.wasm_modules.get(&ext_id).cloned() else {
                continue;
            };
            let cmd_id = cmd.id.clone();
            let mut meta = CommandMeta::new(cmd_id.clone(), cmd.title.clone())
                .description(format!("확장 기능 '{ext_id}' 가 제공하는 커맨드"))
                .kind(CommandKind::Mutating);
            if !cmd.expose_to_mcp {
                meta = meta.hide_from_mcp();
            }
            let exec_id = cmd_id.clone();
            if reg
                .register(meta, move |s, args| execute_wasm_extension_command(s, &module, &exec_id, args))
                .is_ok()
            {
                state.ext.registered_commands.push(cmd_id);
            }
        }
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
        tab.buffer.delete(s..e).map_err(|err| err.to_string())?;
        tab.buffer.insert(s, text).map_err(|err| err.to_string())?;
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

/// 사이드바 확장 기능 관리 패널 (`10.5`). 변경이 발생하면 `true`(재로드 필요) 를 반환한다.
pub fn draw_extensions_sidebar(ui: &mut Ui, state: &mut AppState) -> bool {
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

    let mut toggled_id: Option<(String, bool)> = None;
    ScrollArea::vertical().show(ui, |ui| {
        if state.ext.discovered.is_empty() {
            ui.label("발견된 확장 기능이 없습니다.");
        }
        for ext in &state.ext.discovered {
            let m = &ext.manifest;
            let mut enabled = !state.config.disabled_extensions.iter().any(|d| d == &m.id);
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut enabled, "").changed() {
                        toggled_id = Some((m.id.clone(), enabled));
                    }
                    ui.strong(&m.name);
                    ui.small(format!("v{}", m.version));
                    let badge = if m.main.is_some() { "WASM" } else { "선언형" };
                    ui.small(RichText::new(badge).color(Color32::from_rgb(100, 175, 235)));
                });
                ui.small(RichText::new(&m.id).color(Color32::GRAY));
                if !m.description.is_empty() {
                    ui.label(RichText::new(&m.description).small());
                }
                let contrib = format!(
                    "언어 {}, 문법 {}, 테마 {}, 커맨드 {}, 단축키 {}",
                    m.contributes.languages.len(),
                    m.contributes.syntaxes.len(),
                    m.contributes.themes.len(),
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
    });

    if let Some((id, enable)) = toggled_id {
        if enable {
            state.config.disabled_extensions.retain(|d| d != &id);
        } else if !state.config.disabled_extensions.iter().any(|d| d == &id) {
            state.config.disabled_extensions.push(id);
        }
        let _ = state.config.save(&state.paths.config_file);
        need_reload = true;
    }

    need_reload
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::build_command_registry;

    #[test]
    fn loads_extensions_applies_declarative_and_executes_wasm_command() {
        let mut s = AppState::new(false);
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

        // 3) 비활성화 시 커맨드 등록 해제 확인
        s.config.disabled_extensions.push("mdx.example-wordcount".into());
        reload_extensions(&mut s, Some(&mut reg));
        assert!(reg.get("mdx.example-wordcount.count").is_none());
    }
}
