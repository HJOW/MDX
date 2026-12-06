//! # mdx-ext-host
//!
//! 확장 기능 호스트 (PLAN.md Phase 10, HISTORY.md D-10 확정).
//!
//! - 확장 폴더 구조: `<확장 루트>/<확장 폴더>/extension.toml`
//! - 확장 루트 위치:
//!   1. 배포판 폴더의 `extensions/` (기본 제공 확장)
//!   2. 사용자 설정 폴더의 `extensions/` (사용자 설치 확장)
//! - 로드 실패한 확장은 건너뛰고 오류 목록으로 보고한다. (에디터 실행을 막지 않음)
//! - 선언형 기여(언어/문법/테마/단축키) 및 `wasmi` WASM 코드 확장 런타임(`BudgetKind::Extensions`) 을 관리한다.

pub mod wasm_runtime;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mdx_core::language::CustomLanguageInput;
use mdx_core::memory::BudgetTracker;
use mdx_core::theme::Theme;
use mdx_ext_api::{CommandContribution, ExtensionManifest, KeybindingContribution, MANIFEST_FILE_NAME, ManifestError};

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

/// 활성화된 확장에서 로드된 선언형 기여 + WASM 모듈 묶음 (`10.2`, `10.3`)
#[derive(Default)]
pub struct ActiveExtensionContributions {
    /// 동적 언어 등록 목록
    pub languages: Vec<CustomLanguageInput>,
    /// `(language_id, sublime_syntax_src)` 문법 정의 목록
    pub syntaxes: Vec<(String, String)>,
    /// `(표시 이름, Theme)` 테마 목록
    pub themes: Vec<(String, Theme)>,
    /// `(key_chord, command_id)` 단축키 목록
    pub keybindings: Vec<KeybindingContribution>,
    /// `(extension_id, 커맨드 기여)` 목록
    pub commands: Vec<(String, CommandContribution)>,
    /// 컴파일된 WASM 모듈 목록 (`extension_id` 별 1개)
    pub wasm_modules: Vec<LoadedWasmModule>,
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

/// 발견된 확장 목록 중 비활성(`disabled_ids`) 되지 않은 확장들의 선언형/WASM 기여를 로드한다.
pub fn load_contributions(
    extensions: &[DiscoveredExtension],
    disabled_ids: &[String],
    budget: &Arc<BudgetTracker>,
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
        for th in &ext.manifest.contributes.themes {
            let p = safe_ext_path(&ext.dir, &th.path);
            match p.and_then(|fp| {
                let raw = std::fs::read_to_string(fp).map_err(|e| e.to_string())?;
                Theme::from_toml(&raw).map_err(|e| e.to_string())
            }) {
                Ok(theme) => {
                    let display = format!("{} ({})", theme.name, ext.manifest.name);
                    out.themes.push((display, theme));
                }
                Err(msg) => errors.push(DiscoveryError {
                    dir: ext.dir.clone(),
                    message: format!("테마 파일 로드 실패 ({}): {msg}", th.path),
                }),
            }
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
    }
    out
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
        let active = load_contributions(&disc.extensions, &[], &budget, &mut errs);
        assert!(errs.is_empty(), "{errs:?}");
        assert_eq!(active.wasm_modules.len(), 1);
        assert_eq!(active.commands.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }
}
