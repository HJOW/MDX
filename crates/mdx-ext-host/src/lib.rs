//! # mdx-ext-host
//!
//! 확장 기능 호스트 (PLAN.md Phase 10, 21, HISTORY.md D-10 확정).
//!
//! - 확장 폴더 구조: `<확장 루트>/<확장 폴더>/extension.toml`
//! - 확장 루트 위치:
//!   1. 배포판 폴더의 `extensions/` (기본 제공 확장)
//!   2. 사용자 설정 폴더의 `extensions/` (사용자 설치 확장)
//! - 로드 실패한 확장은 건너뛰고 오류 목록으로 보고한다. (에디터 실행을 막지 않음)
//! - 선언형 기여(언어/문법/테마/단축키), `wasmi` WASM 코드 확장 런타임(`BudgetKind::Extensions`),
//!   네이티브(DLL/SO) 플러그인 런타임을 관리한다.

pub mod native_runtime;
pub mod wasm_runtime;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mdx_core::language::CustomLanguageInput;
use mdx_core::memory::BudgetTracker;
use mdx_core::theme::{Color, SyntaxColors, Theme, ThemeKind, UiColors};
use mdx_ext_api::theme::{ThemeDefinition, ThemeKind as ApiThemeKind};
use mdx_ext_api::{
    CommandContribution, ExtensionManifest, KeybindingContribution, MANIFEST_FILE_NAME, ManifestError, ViewContribution,
};

pub use native_runtime::{HostWaker, LoadedNativePlugin, NativeHostBridge, NativeLoadOptions};
pub use wasm_runtime::{ExtensionHostBridge, LoadedWasmModule};

/// 발견된 확장
#[derive(Debug)]
pub struct DiscoveredExtension {
    /// 확장 폴더 경로 (기여 항목의 상대 경로 기준)
    pub dir: PathBuf,
    /// 매니페스트
    pub manifest: ExtensionManifest,
    /// 기본 제공(bundled) 확장 여부
    pub bundled: bool,
}

/// 로드 실패 정보
#[derive(Debug, Clone)]
pub struct DiscoveryError {
    /// 문제가 된 확장 폴더
    pub dir: PathBuf,
    /// 원인
    pub message: String,
}

/// 확장 탐색 결과
#[derive(Debug, Default)]
pub struct Discovery {
    /// 정상 로드된 확장 (확장 ID 순)
    pub extensions: Vec<DiscoveredExtension>,
    /// 실패 목록
    pub errors: Vec<DiscoveryError>,
}

/// 네이티브 플러그인이 기여한 화면 하나 (우측 사이드바 또는 설정 탭)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionView {
    /// 화면을 그리는 확장 ID
    pub extension_id: String,
    /// 화면 ID
    pub view_id: String,
    /// 탭에 표시할 이름
    pub title: String,
}

/// 확장 기능(선언형 TOML 또는 네이티브 플러그인 코드)이 기여한 커스텀 테마 항목 (Phase 10.2, 23.1)
#[derive(Clone, Debug)]
pub struct ContributedTheme {
    /// 테마를 제공한 확장 ID
    pub extension_id: String,
    /// 메뉴와 설정 창에 표시할 이름 (예: `"베이지 (네이티브 테마 예제)"`)
    pub display_name: String,
    /// 파싱·검증된 테마 데이터
    pub theme: Theme,
}

/// 활성화된 확장에서 로드된 선언형 기여 + WASM 모듈 + 네이티브 플러그인 묶음 (`10.2`, `10.3`, `21.2`, `23.1`)
#[derive(Default)]
pub struct ActiveExtensionContributions {
    /// 동적 언어 등록 목록
    pub languages: Vec<CustomLanguageInput>,
    /// `(language_id, sublime_syntax_src)` 문법 정의 목록
    pub syntaxes: Vec<(String, String)>,
    /// 확장이 기여한 커스텀 테마 목록
    pub themes: Vec<ContributedTheme>,
    /// `(key_chord, command_id)` 단축키 목록
    pub keybindings: Vec<KeybindingContribution>,
    /// `(extension_id, 커맨드 기여)` 목록
    pub commands: Vec<(String, CommandContribution)>,
    /// 컴파일된 WASM 모듈 목록 (`extension_id` 별 1개)
    pub wasm_modules: Vec<LoadedWasmModule>,
    /// 실행 중인 네이티브 플러그인 목록 (`extension_id` 별 1개)
    pub native_plugins: Vec<Arc<LoadedNativePlugin>>,
    /// 우측 사이드바 화면
    pub sidebar_views: Vec<ExtensionView>,
    /// 설정 창 탭
    pub settings_tabs: Vec<ExtensionView>,
}

/// 확장 루트 폴더 하나를 탐색한다. 루트가 없으면 빈 결과를 돌려준다.
pub fn discover(root: &Path) -> Discovery {
    discover_with_kind(root, true)
}

/// 여러 확장 루트를 순서대로 탐색해 중복 ID 를 제거한다. (사용자 루트가 뒤면 먼저 등록된 것이 우선)
pub fn discover_all(roots: &[(&Path, bool)]) -> Discovery {
    let mut merged = Discovery::default();
    for (root, bundled) in roots {
        let one = discover_with_kind(root, *bundled);
        merged.extensions.extend(one.extensions);
        merged.errors.extend(one.errors);
    }
    merged.extensions.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let mut unique: Vec<DiscoveredExtension> = Vec::with_capacity(merged.extensions.len());
    for ext in merged.extensions.drain(..) {
        if unique.last().is_some_and(|u| u.manifest.id == ext.manifest.id) {
            merged.errors.push(DiscoveryError {
                dir: ext.dir,
                message: format!("확장 ID 중복: {}", ext.manifest.id),
            });
        } else {
            unique.push(ext);
        }
    }
    merged.extensions = unique;
    merged
}

fn discover_with_kind(root: &Path, bundled: bool) -> Discovery {
    let mut result = Discovery::default();
    let Ok(entries) = std::fs::read_dir(root) else { return result };

    // 하위 폴더마다 extension.toml 을 읽어 본다
    for entry in entries.flatten() {
        let dir = entry.path();
        let manifest_path = dir.join(MANIFEST_FILE_NAME);
        if !manifest_path.is_file() {
            continue;
        }
        let loaded = std::fs::read_to_string(&manifest_path)
            .map_err(|e| e.to_string())
            .and_then(|src| ExtensionManifest::parse(&src).map_err(|e: ManifestError| e.to_string()));
        match loaded {
            Ok(manifest) => result.extensions.push(DiscoveredExtension { dir, manifest, bundled }),
            Err(message) => result.errors.push(DiscoveryError { dir, message }),
        }
    }

    result.extensions.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
    let mut unique: Vec<DiscoveredExtension> = Vec::with_capacity(result.extensions.len());
    for ext in result.extensions.drain(..) {
        if unique.last().is_some_and(|u| u.manifest.id == ext.manifest.id) {
            result.errors.push(DiscoveryError {
                dir: ext.dir,
                message: format!("확장 ID 중복: {}", ext.manifest.id),
            });
        } else {
            unique.push(ext);
        }
    }
    result.extensions = unique;
    result
}

/// 발견된 확장 목록 중 비활성(`disabled_ids`) 되지 않은 확장들의 선언형/WASM/네이티브 기여를 로드한다.
pub fn load_contributions(
    extensions: &[DiscoveredExtension],
    disabled_ids: &[String],
    budget: &Arc<BudgetTracker>,
    native: &NativeLoadOptions,
    errors: &mut Vec<DiscoveryError>,
) -> ActiveExtensionContributions {
    let mut out = ActiveExtensionContributions::default();

    for ext in extensions {
        if disabled_ids.iter().any(|d| d == &ext.manifest.id) {
            continue;
        }
        for lang in &ext.manifest.contributes.languages {
            out.languages.push(CustomLanguageInput {
                id: lang.id.clone(),
                name: lang.name.clone(),
                extensions: lang.extensions.clone(),
                file_names: lang.file_names.clone(),
            });
        }
        for syn in &ext.manifest.contributes.syntaxes {
            let p = safe_ext_path(&ext.dir, &syn.path);
            match p.and_then(|fp| std::fs::read_to_string(fp).map_err(|e| e.to_string())) {
                Ok(src) => out.syntaxes.push((syn.language.clone(), src)),
                Err(msg) => errors.push(DiscoveryError {
                    dir: ext.dir.clone(),
                    message: format!("문법 파일 로드 실패 ({}): {msg}", syn.path),
                }),
            }
        }
        if ext.manifest.native.is_none() {
            load_declarative_themes(ext, &mut out.themes, errors);
        }
        out.keybindings.extend(ext.manifest.contributes.keybindings.clone());

        if let Some(main_rel) = &ext.manifest.main {
            let wasm_res = safe_ext_path(&ext.dir, main_rel)
                .and_then(|fp| std::fs::read(fp).map_err(|e| e.to_string()))
                .and_then(|bytes| LoadedWasmModule::from_bytes(&ext.manifest.id, &bytes, Arc::clone(budget)));
            match wasm_res {
                Ok(module) => {
                    out.wasm_modules.push(module);
                    for cmd in &ext.manifest.contributes.commands {
                        out.commands.push((ext.manifest.id.clone(), cmd.clone()));
                    }
                }
                Err(msg) => errors.push(DiscoveryError {
                    dir: ext.dir.clone(),
                    message: format!("WASM 모듈 로드 실패 ({main_rel}): {msg}"),
                }),
            }
        }

        if let Some(library) = &ext.manifest.native {
            let id = &ext.manifest.id;
            match LoadedNativePlugin::load(id, &ext.manifest.version, &ext.dir, library, native, budget) {
                Ok(plugin) => {
                    load_declarative_themes(ext, &mut out.themes, errors);
                    // 네이티브 플러그인이 코드로 제공하는 커스텀 테마를 수집·검증한다 (Phase 23.1)
                    match plugin.themes() {
                        Ok(defs) => {
                            // 플러그인이 반환한 각 테마 정의의 색상을 검증해 등록한다
                            for def in defs {
                                match convert_plugin_theme(def) {
                                    Ok(theme) => {
                                        let display_name = format!("{} ({})", theme.name, ext.manifest.name);
                                        out.themes.push(ContributedTheme {
                                            extension_id: id.clone(),
                                            display_name,
                                            theme,
                                        });
                                    }
                                    Err(msg) => errors.push(DiscoveryError {
                                        dir: ext.dir.clone(),
                                        message: format!("네이티브 테마 정의 오류: {msg}"),
                                    }),
                                }
                            }
                        }
                        Err(msg) => errors.push(DiscoveryError {
                            dir: ext.dir.clone(),
                            message: format!("네이티브 테마 조회 실패 ({library}): {msg}"),
                        }),
                    }
                    out.native_plugins.push(plugin);
                    for cmd in &ext.manifest.contributes.commands {
                        out.commands.push((id.clone(), cmd.clone()));
                    }
                    let view = |v: &ViewContribution| ExtensionView {
                        extension_id: id.clone(),
                        view_id: v.id.clone(),
                        title: v.title.clone(),
                    };
                    out.sidebar_views.extend(ext.manifest.contributes.sidebar_views.iter().map(view));
                    out.settings_tabs.extend(ext.manifest.contributes.settings_tabs.iter().map(view));
                }
                // 이 확장의 테마, 화면, 커맨드만 빠지고 나머지 확장과 본체는 그대로 동작한다
                Err(message) => errors.push(DiscoveryError {
                    dir: ext.dir.clone(),
                    message: format!("네이티브 플러그인 로드 실패 ({library}): {message}"),
                }),
            }
        }
    }
    out
}

/// 매니페스트의 선언형 테마 파일(`contributes.themes`)을 읽어 목록에 추가한다.
fn load_declarative_themes(
    ext: &DiscoveredExtension,
    out: &mut Vec<ContributedTheme>,
    errors: &mut Vec<DiscoveryError>,
) {
    // 선언된 각 테마 TOML 파일을 순서대로 파싱한다
    for th in &ext.manifest.contributes.themes {
        let p = safe_ext_path(&ext.dir, &th.path);
        match p.and_then(|fp| {
            let raw = std::fs::read_to_string(fp).map_err(|e| e.to_string())?;
            Theme::from_toml(&raw).map_err(|e| e.to_string())
        }) {
            Ok(theme) => {
                let display_name = format!("{} ({})", theme.name, ext.manifest.name);
                out.push(ContributedTheme {
                    extension_id: ext.manifest.id.clone(),
                    display_name,
                    theme,
                });
            }
            Err(msg) => errors.push(DiscoveryError {
                dir: ext.dir.clone(),
                message: format!("테마 파일 로드 실패 ({}): {msg}", th.path),
            }),
        }
    }
}

/// 네이티브 플러그인 SDK 의 [`ThemeDefinition`] 을 코어 [`Theme`] 으로 변환하고 모든 색상 문자열을 검증한다.
pub fn convert_plugin_theme(def: ThemeDefinition) -> Result<Theme, String> {
    let name = def.name.trim().to_string();
    if name.is_empty() {
        return Err("테마 이름이 비어 있습니다".into());
    }
    let id = def.id.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let parse_color = |field: &str, raw: String| -> Result<Color, String> {
        Color::try_from(raw).map_err(|e| format!("{name} ({field}): {e}"))
    };
    let kind = match def.kind {
        ApiThemeKind::Light => ThemeKind::Light,
        ApiThemeKind::Dark => ThemeKind::Dark,
    };
    let ui = UiColors {
        background: parse_color("ui.background", def.ui.background)?,
        foreground: parse_color("ui.foreground", def.ui.foreground)?,
        gutter_background: parse_color("ui.gutter_background", def.ui.gutter_background)?,
        gutter_foreground: parse_color("ui.gutter_foreground", def.ui.gutter_foreground)?,
        current_line: parse_color("ui.current_line", def.ui.current_line)?,
        selection: parse_color("ui.selection", def.ui.selection)?,
        cursor: parse_color("ui.cursor", def.ui.cursor)?,
        panel_background: parse_color("ui.panel_background", def.ui.panel_background)?,
        border: parse_color("ui.border", def.ui.border)?,
        accent: parse_color("ui.accent", def.ui.accent)?,
        status_bar_background: parse_color("ui.status_bar_background", def.ui.status_bar_background)?,
        status_bar_foreground: parse_color("ui.status_bar_foreground", def.ui.status_bar_foreground)?,
        tab_active_background: parse_color("ui.tab_active_background", def.ui.tab_active_background)?,
        tab_inactive_background: parse_color("ui.tab_inactive_background", def.ui.tab_inactive_background)?,
        git_added: parse_color("ui.git_added", def.ui.git_added)?,
        git_modified: parse_color("ui.git_modified", def.ui.git_modified)?,
        git_deleted: parse_color("ui.git_deleted", def.ui.git_deleted)?,
    };
    let syntax = SyntaxColors {
        comment: parse_color("syntax.comment", def.syntax.comment)?,
        keyword: parse_color("syntax.keyword", def.syntax.keyword)?,
        string: parse_color("syntax.string", def.syntax.string)?,
        number: parse_color("syntax.number", def.syntax.number)?,
        type_name: parse_color("syntax.type", def.syntax.type_name)?,
        function: parse_color("syntax.function", def.syntax.function)?,
        variable: parse_color("syntax.variable", def.syntax.variable)?,
        constant: parse_color("syntax.constant", def.syntax.constant)?,
        operator: parse_color("syntax.operator", def.syntax.operator)?,
        punctuation: parse_color("syntax.punctuation", def.syntax.punctuation)?,
        tag: parse_color("syntax.tag", def.syntax.tag)?,
        attribute: parse_color("syntax.attribute", def.syntax.attribute)?,
        macro_name: parse_color("syntax.macro", def.syntax.macro_name)?,
        heading: parse_color("syntax.heading", def.syntax.heading)?,
        link: parse_color("syntax.link", def.syntax.link)?,
        invalid: parse_color("syntax.invalid", def.syntax.invalid)?,
    };
    Ok(Theme { id, name, kind, ui, syntax })
}

/// 확장 폴더 밖(`..` 등) 을 벗어나는 상대 경로를 차단한다.
fn safe_ext_path(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    if p.is_absolute()
        || p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::Prefix(_)))
    {
        return Err(format!("허용되지 않는 상대 경로: {rel}"));
    }
    Ok(base.join(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_core::memory::BudgetKind;

    #[test]
    fn discovers_bundled_example_extension() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions");
        let found = discover(&root);
        assert!(found.errors.is_empty(), "{:?}", found.errors);
        assert!(found.extensions.iter().any(|e| e.manifest.id == "mdx.example-hello"));
        assert!(found.extensions.iter().any(|e| e.manifest.id == "mdx.example-themes"));
    }

    #[test]
    fn missing_root_is_empty() {
        let found = discover(Path::new("this/path/does/not/exist"));
        assert!(found.extensions.is_empty() && found.errors.is_empty());
    }

    #[test]
    fn loads_declarative_and_wasm_contributions() {
        let root = std::env::temp_dir().join(format!("mdx_ext_host_full_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ext_dir = root.join("demo-wasm");
        std::fs::create_dir_all(&ext_dir).unwrap();

        let wat = r#"(module (memory (export "memory") 1) (func (export "ping") (result i32) (i32.const 0)))"#;
        let wasm = wat::parse_str(wat).unwrap();
        std::fs::write(ext_dir.join("plugin.wasm"), wasm).unwrap();
        std::fs::write(
            ext_dir.join("extension.toml"),
            "id='mdx.test-wasm'\nname='Test WASM'\nversion='0.1.0'\napi_version=1\nmain='plugin.wasm'\n[[contributes.commands]]\nid='mdx.test-wasm.ping'\ntitle='Ping'\n",
        )
        .unwrap();

        let disc = discover(&root);
        assert_eq!(disc.extensions.len(), 1);
        let budget = Arc::new(BudgetTracker::new(BudgetKind::Extensions));
        let mut errs = Vec::new();
        let active =
            load_contributions(&disc.extensions, &[], &budget, &NativeLoadOptions::default(), &mut errs);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(active.wasm_modules.len(), 1);
        assert_eq!(active.commands.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    /// 예제 네이티브 플러그인이 있는 폴더를 만들고 라이브러리를 복사한다. 해제하지 않는 라이브러리는 Windows 에서
    /// 지울 수 없으므로 고정된 폴더를 다시 쓴다.
    fn native_example_root() -> PathBuf {
        // dev-dependency 로 빌드된 cdylib 는 테스트 실행 파일과 같은 target/<프로필>/deps 에 있다
        let exe = std::env::current_exe().unwrap();
        let file = mdx_ext_api::native::library_file_name("mdx_example_native");
        let root = exe.parent().unwrap().join("mdx-ext-host-native-test");
        let dir = root.join("example-native");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::copy(exe.with_file_name(&file), dir.join(&file)).unwrap();
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/native-plugin/extension.toml");
        std::fs::copy(manifest, dir.join(MANIFEST_FILE_NAME)).unwrap();
        // 라이브러리가 없는 확장은 이 확장만 실패해야 한다
        let broken = root.join("broken");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join(MANIFEST_FILE_NAME), "id='mdx.broken'\nname='B'\nversion='1'\napi_version=2\nnative='nope'\n[[contributes.sidebar_views]]\nid='mdx.broken.v'\ntitle='B'\n").unwrap();
        // 라이브러리가 아닌 파일도 오류로만 보고해야 한다
        let garbage = root.join("garbage");
        std::fs::create_dir_all(&garbage).unwrap();
        std::fs::write(garbage.join(MANIFEST_FILE_NAME), "id='mdx.garbage'\nname='G'\nversion='1'\napi_version=2\nnative='garbage'\n").unwrap();
        std::fs::write(garbage.join(mdx_ext_api::native::library_file_name("garbage")), "not a library").unwrap();
        root
    }

    /// 플러그인이 부른 본체 기능을 기록하는 연결
    #[derive(Default)]
    struct RecordingBridge {
        calls: Vec<(String, serde_json::Value)>,
    }

    impl NativeHostBridge for RecordingBridge {
        fn call(&mut self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
            self.calls.push((method.to_string(), params));
            match method {
                "editor.activeDocument" => Ok(serde_json::json!({
                    "tabId": 1, "title": "a.txt", "path": null, "language": "plaintext", "bytes": 9, "text": "한글 AB"
                })),
                "editor.notify" | "command.request" => Ok(serde_json::Value::Null),
                _ => Err(format!("모르는 기능: {method}")),
            }
        }
    }

    #[test]
    fn native_plugin_loads_renders_and_calls_host() {
        use mdx_ext_api::sdk::CommandResult;
        use mdx_ext_api::ui::{RenderContext, UiEvent, Widget};
        use serde_json::json;

        let found = discover(&native_example_root());
        assert_eq!(found.extensions.len(), 3, "{:?}", found.errors);
        let budget = Arc::new(BudgetTracker::new(BudgetKind::Extensions));
        let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut options = NativeLoadOptions { host_version: "test".into(), ..Default::default() };
        let counter = Arc::clone(&woken);
        options.waker.set_callback(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let mut errors = Vec::new();
        let active = load_contributions(&found.extensions, &[], &budget, &options, &mut errors);

        // 1) 정상 플러그인만 화면·커맨드를 기여하고, 실패한 둘은 오류로 남는다
        assert_eq!(errors.len(), 2, "{errors:?}");
        assert_eq!(active.native_plugins.len(), 1);
        assert_eq!(active.sidebar_views.len(), 1);
        assert_eq!(active.commands.len(), 1);
        let plugin = Arc::clone(&active.native_plugins[0]);
        assert!(budget.used() > 0);

        // 2) 커맨드 실행 중에 본체 기능을 부르고 결과를 돌려준다. 실패는 오류 문자열로 온다
        let mut bridge = RecordingBridge::default();
        let out = plugin.execute_command("mdx.example-native.count", &json!({}), &mut bridge).unwrap();
        assert_eq!(out["characters"], 5);
        assert_eq!(bridge.calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(), ["editor.activeDocument", "editor.notify"]);
        assert!(plugin.execute_command("mdx.example-native.none", &json!({}), &mut bridge).unwrap_err().contains("알 수 없는"));

        // 3) 화면 입력 → 상태 반영, 에디터 커맨드 예약과 결과 전달
        let view_id = active.sidebar_views[0].view_id.as_str();
        let context = RenderContext { language: "ko".into(), dark: true };
        plugin.send_event(view_id, &UiEvent::Text { id: "name".into(), value: "홍길동".into() }, &mut bridge).unwrap();
        plugin.send_event(view_id, &UiEvent::Click { id: "tabs".into() }, &mut bridge).unwrap();
        assert_eq!(bridge.calls.last().unwrap().1["command"], "workbench.listTabs");
        let result = CommandResult { request_id: 1, value: json!(["tab"]), error: None };
        plugin.send_command_result(&result, &mut bridge).unwrap();
        let view = plugin.render(view_id, &context, &mut bridge).unwrap();
        assert!(view.body.iter().any(|w| matches!(w, Widget::TextInput { value, .. } if value == "홍길동")));
        assert!(view.body.contains(&Widget::styled("[\"tab\"]", mdx_ext_api::ui::TextStyle::Code)));

        // 4) 작업 스레드의 갱신 요청이 본체를 깨운다
        plugin.send_event(view_id, &UiEvent::Click { id: "count".into() }, &mut bridge).unwrap();
        let started = std::time::Instant::now();
        while !plugin.take_update_request() {
            assert!(started.elapsed().as_secs() < 10, "갱신 요청이 오지 않음");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        plugin.tick(&mut bridge).unwrap();
        assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(plugin.render(view_id, &context, &mut bridge).unwrap().body.contains(&Widget::label("글자 수: 5")));

        // 5) 다시 탐색해도 실행 중인 플러그인을 이어서 쓰고, 끄면 예산을 돌려준다
        options.running = vec![Arc::clone(&plugin)];
        let again = load_contributions(&found.extensions, &[], &budget, &options, &mut Vec::new());
        assert!(Arc::ptr_eq(&again.native_plugins[0], &plugin));
        drop((again, active, plugin, options));
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn converts_and_validates_native_plugin_theme_definitions() {
        let mut def = ThemeDefinition::from_toml(include_str!("../../../assets/themes/dark.toml")).unwrap();
        def.id = Some("custom-dark".into());
        def.name = "커스텀 다크".into();
        let converted = convert_plugin_theme(def.clone()).unwrap();
        assert_eq!(converted.id.as_deref(), Some("custom-dark"));
        assert_eq!(converted.name, "커스텀 다크");
        assert_eq!(converted.kind, ThemeKind::Dark);

        // 빈 이름과 잘못된 색상 값은 필드 이름을 포함한 오류로 거부해야 한다
        let mut empty_name = def.clone();
        empty_name.name = "   ".into();
        assert!(convert_plugin_theme(empty_name).is_err());

        let mut bad_color = def;
        bad_color.ui.accent = "not-a-color".into();
        let err = convert_plugin_theme(bad_color).unwrap_err();
        assert!(err.contains("ui.accent"), "{err}");
    }
}
