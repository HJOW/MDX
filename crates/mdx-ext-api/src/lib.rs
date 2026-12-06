//! # mdx-ext-api
//!
//! 써드파티 확장 기능 개발용 공개 API (AGENTS.md 세부 기능 13).
//!
//! 확장 방식 (HISTORY.md D-10 추천안 / PLAN.md Phase 10):
//! 1. **선언형 확장** — `extension.toml` 만으로 언어 매핑, 문법 정의, 테마, 단축키를 기여한다. (코드 없음)
//! 2. **코드 확장** — WebAssembly 모듈(`main`)로 커맨드를 구현한다. 런타임/호스트 API 는 D-10 확정 후 정의.
//!
//! 이 크레이트는 확장 작성자가 의존하는 안정 API 이므로, 호환성을 깨는 변경 시 [`API_VERSION`] 을 올린다.

use serde::Deserialize;
use thiserror::Error;

/// 확장 API 버전. 매니페스트의 `api_version` 이 이보다 크면 로드하지 않는다.
pub const API_VERSION: u32 = 1;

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
    /// MCP 노출 여부
    #[serde(default = "default_true")]
    pub expose_to_mcp: bool,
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
}
