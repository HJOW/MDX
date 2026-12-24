//! # mdx-ext-api
//!
//! 써드파티 확장 기능 개발용 공개 API (AGENTS.md 세부 기능 13).
//!
//! 확장 방식 (HISTORY.md D-10 / PLAN.md Phase 10, 21):
//! 1. **선언형 확장** — `extension.toml` 만으로 언어 매핑, 문법 정의, 테마, 단축키를 기여한다. (코드 없음)
//! 2. **WASM 코드 확장** — WebAssembly 모듈(`main`)로 커맨드를 구현한다. 샌드박스 안에서 실행된다.
//! 3. **네이티브 플러그인** — Rust 로 만든 DLL/SO(`native`)로 커맨드와 화면을 구현한다. 본체와 같은 권한으로
//!    실행된다. [`sdk::NativePlugin`] 을 구현하고 [`export_native_plugin!`] 으로 내보낸다.
//!
//! 이 크레이트는 확장 작성자가 의존하는 안정 API 이므로, 호환성을 깨는 변경 시 [`API_VERSION`] 을 올린다.

pub mod native;
pub mod sdk;
pub mod theme;
pub mod ui;

use serde::Deserialize;
use thiserror::Error;

/// 확장 API 버전. 매니페스트의 `api_version` 이 이보다 크면 로드하지 않는다.
///
/// - 1: 선언형 확장, WASM 코드 확장
/// - 2: 네이티브 플러그인(`native`), 화면 기여(`sidebar_views`, `settings_tabs`), 커맨드의 설명·종류·인자 스키마
pub const API_VERSION: u32 = 2;

/// 네이티브 플러그인을 쓸 수 있는 최소 확장 API 버전
pub const NATIVE_MIN_API_VERSION: u32 = 2;

/// 확장 매니페스트 파일 이름
pub const MANIFEST_FILE_NAME: &str = "extension.toml";

/// 확장 매니페스트 (`extension.toml`)
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ExtensionManifest {
    /// 확장 ID (영문 소문자, 숫자, '-', '.' — 예: "hjow.sample")
    pub id: String,
    /// 표시 이름
    pub name: String,
    /// 확장 버전 (SemVer)
    pub version: String,
    /// 요구하는 확장 API 버전
    pub api_version: u32,
    /// 설명
    #[serde(default)]
    pub description: String,
    /// 작성자
    #[serde(default)]
    pub authors: Vec<String>,
    /// 코드 확장 진입점 (WASM 파일 상대 경로). 선언형 확장은 생략.
    #[serde(default)]
    pub main: Option<String>,
    /// 네이티브 플러그인 라이브러리 이름. 플랫폼별 접두사·확장자는 쓰지 않는다.
    /// 예: `"my_plugin"` → Windows `my_plugin.dll`, Linux `libmy_plugin.so`
    #[serde(default)]
    pub native: Option<String>,
    /// 기여 항목
    #[serde(default)]
    pub contributes: Contributes,
}

/// 확장이 기여하는 항목 모음
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Contributes {
    /// 언어 (확장자 → 언어 ID 매핑)
    #[serde(default)]
    pub languages: Vec<LanguageContribution>,
    /// 문법 강조 정의 파일
    #[serde(default)]
    pub syntaxes: Vec<SyntaxContribution>,
    /// 테마 파일
    #[serde(default)]
    pub themes: Vec<ThemeContribution>,
    /// 커맨드 (코드 확장에서 구현)
    #[serde(default)]
    pub commands: Vec<CommandContribution>,
    /// 단축키
    #[serde(default)]
    pub keybindings: Vec<KeybindingContribution>,
    /// 우측 사이드바 화면 (네이티브 플러그인 전용)
    #[serde(default)]
    pub sidebar_views: Vec<ViewContribution>,
    /// 설정 창 탭 (네이티브 플러그인 전용)
    #[serde(default)]
    pub settings_tabs: Vec<ViewContribution>,
}

/// 화면 기여 (우측 사이드바, 설정 탭)
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct ViewContribution {
    /// 화면 ID ("확장ID." 으로 시작해야 함)
    pub id: String,
    /// 탭에 표시할 이름
    pub title: String,
}

/// 언어 기여
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct LanguageContribution {
    /// 언어 ID
    pub id: String,
    /// 표시 이름
    pub name: String,
    /// 확장자 목록 (점 제외)
    #[serde(default)]
    pub extensions: Vec<String>,
    /// 파일 이름 목록
    #[serde(default)]
    pub file_names: Vec<String>,
}

/// 문법 정의 기여
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SyntaxContribution {
    /// 대상 언어 ID
    pub language: String,
    /// 문법 정의 파일 상대 경로 (예: "syntaxes/foo.sublime-syntax")
    pub path: String,
}

/// 테마 기여
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct ThemeContribution {
    /// 테마 파일 상대 경로 (MDX 테마 TOML 형식)
    pub path: String,
}

/// 커맨드 기여
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct CommandContribution {
    /// 커맨드 ID ("확장ID." 으로 시작해야 함)
    pub id: String,
    /// 표시 이름
    pub title: String,
    /// 설명 (MCP 도구 설명으로도 사용)
    #[serde(default)]
    pub description: String,
    /// 부작용 종류. `destructive` 는 MCP 에서 호출할 때 사용자 확인을 거친다
    #[serde(default)]
    pub kind: ContributedCommandKind,
    /// 인자 JSON Schema (JSON 문자열). 생략하면 인자 없음
    #[serde(default)]
    pub args_schema: Option<String>,
    /// MCP 노출 여부
    #[serde(default = "default_true")]
    pub expose_to_mcp: bool,
}

/// 확장 커맨드의 부작용 종류
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ContributedCommandKind {
    /// 조회만 함
    ReadOnly,
    /// 상태를 바꾸지만 되돌릴 수 있음
    #[default]
    Mutating,
    /// 되돌리기 어려움 (외부 전송, 비용 발생, 파일 덮어쓰기 등)
    Destructive,
}

/// 단축키 기여
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct KeybindingContribution {
    /// 대상 커맨드 ID
    pub command: String,
    /// 키 조합 (예: "Ctrl+Alt+H")
    pub key: String,
}

/// serde 기본값: true
fn default_true() -> bool {
    true
}

/// 매니페스트 오류
#[derive(Debug, Error)]
pub enum ManifestError {
    /// TOML 문법/형식 오류
    #[error("매니페스트 형식 오류: {0}")]
    Parse(#[from] toml::de::Error),
    /// 지원하지 않는 API 버전
    #[error("확장 API 버전 {required} 이 필요하지만 이 에디터는 {supported} 까지 지원합니다")]
    UnsupportedApiVersion {
        /// 확장이 요구하는 버전
        required: u32,
        /// 에디터가 지원하는 버전
        supported: u32,
    },
    /// 값 검증 실패
    #[error("매니페스트 값 오류: {0}")]
    Invalid(String),
}

impl ExtensionManifest {
    /// TOML 문자열을 읽고 검증한다.
    pub fn parse(src: &str) -> Result<Self, ManifestError> {
        let manifest: ExtensionManifest = toml::from_str(src)?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// 값 검증
    pub fn validate(&self) -> Result<(), ManifestError> {
        if self.api_version > API_VERSION {
            return Err(ManifestError::UnsupportedApiVersion { required: self.api_version, supported: API_VERSION });
        }
        let id_ok = !self.id.is_empty()
            && self.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.');
        if !id_ok {
            return Err(ManifestError::Invalid(format!("확장 ID 형식이 잘못되었습니다: {}", self.id)));
        }
        // 확장 커맨드는 내장 커맨드와 겹치지 않도록 "확장ID." 접두사를 강제한다
        let prefix = format!("{}.", self.id);
        if let Some(bad) = self.contributes.commands.iter().find(|c| !c.id.starts_with(&prefix)) {
            return Err(ManifestError::Invalid(format!("커맨드 ID 는 '{prefix}' 으로 시작해야 합니다: {}", bad.id)));
        }
        self.validate_native(&prefix)
    }

    /// 네이티브 플러그인 항목과 화면 기여를 검증한다.
    fn validate_native(&self, prefix: &str) -> Result<(), ManifestError> {
        let invalid = |message: String| Err(ManifestError::Invalid(message));
        if let Some(name) = &self.native {
            if self.main.is_some() {
                return invalid("main(WASM)과 native(DLL/SO)는 함께 쓸 수 없습니다".into());
            }
            if self.api_version < NATIVE_MIN_API_VERSION {
                return invalid(format!("native 플러그인은 api_version = {NATIVE_MIN_API_VERSION} 이상이어야 합니다"));
            }
            // 경로나 확장자를 넣지 못하게 해서 확장 폴더 안의 라이브러리만 가리키게 한다
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                return invalid(format!("native 는 영문, 숫자, '_', '-' 로 된 라이브러리 이름이어야 합니다: {name}"));
            }
        }
        // 화면 기여는 그릴 코드가 있는 네이티브 플러그인만 쓸 수 있고, ID 는 커맨드처럼 접두사를 강제한다
        for view in self.contributes.sidebar_views.iter().chain(&self.contributes.settings_tabs) {
            if self.native.is_none() {
                return invalid(format!("화면 기여에는 native 플러그인이 필요합니다: {}", view.id));
            }
            if !view.id.starts_with(prefix) {
                return invalid(format!("화면 ID 는 '{prefix}' 으로 시작해야 합니다: {}", view.id));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 저장소에 포함된 예제 확장 매니페스트
    const EXAMPLE: &str = include_str!("../../../extensions/example-hello/extension.toml");

    #[test]
    fn example_manifest_parses() {
        let m = ExtensionManifest::parse(EXAMPLE).unwrap();
        assert_eq!(m.id, "mdx.example-hello");
        assert_eq!(m.contributes.languages[0].extensions, vec!["hello".to_string()]);
    }

    #[test]
    fn rejects_newer_api_and_bad_command_prefix() {
        let newer = "id='a'\nname='A'\nversion='1.0.0'\napi_version=999\n";
        assert!(matches!(ExtensionManifest::parse(newer), Err(ManifestError::UnsupportedApiVersion { .. })));
        let bad_cmd = "id='a'\nname='A'\nversion='1.0.0'\napi_version=1\n[[contributes.commands]]\nid='file.save'\ntitle='x'\n";
        assert!(matches!(ExtensionManifest::parse(bad_cmd), Err(ManifestError::Invalid(_))));
    }

    #[test]
    fn native_manifest_is_validated() {
        let parse = |body: &str| ExtensionManifest::parse(&format!("id='a'\nname='A'\nversion='1.0.0'\n{body}"));
        let view = "[[contributes.sidebar_views]]\nid='a.chat'\ntitle='Chat'\n";

        let ok = parse(&format!("api_version=2\nnative='my_plugin'\n{view}")).unwrap();
        assert_eq!(ok.native.as_deref(), Some("my_plugin"));
        assert_eq!(ok.contributes.sidebar_views[0].title, "Chat");

        for bad in [
            // 이전 에디터가 native 를 모르고 무시하지 않도록 API 버전 2 를 요구한다
            "api_version=1\nnative='my_plugin'\n".to_string(),
            "api_version=2\nnative='../evil'\n".to_string(),
            "api_version=2\nnative='my_plugin.dll'\n".to_string(),
            "api_version=2\nnative='my_plugin'\nmain='a.wasm'\n".to_string(),
            format!("api_version=2\n{view}"),
            "api_version=2\nnative='p'\n[[contributes.settings_tabs]]\nid='b.tab'\ntitle='x'\n".to_string(),
        ] {
            assert!(matches!(parse(&bad), Err(ManifestError::Invalid(_))), "{bad}");
        }
    }
}
