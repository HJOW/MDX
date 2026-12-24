//! 네이티브 플러그인용 커스텀 테마 데이터 모델 (PLAN.md Phase 23.1).
//!
//! 네이티브 플러그인이 Rust 코드로 직접 테마를 정의하여 [`crate::sdk::NativePlugin::themes`] 로
//! 본체에 제공할 때 사용한다. 각 색상은 `"#RRGGBB"` 또는 `"#RRGGBBAA"` 형식의 문자열로 지정한다.

use serde::{Deserialize, Serialize};

/// 테마의 기본 밝기 계열 (egui 기본 시각 스타일 및 Mermaid 도표 배경 결정에 사용)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    /// 밝은 배경 계열 테마
    Light,
    /// 어두운 배경 계열 테마
    Dark,
}

/// 편집기 및 UI 영역 색상 팔레트 (`"#RRGGBB"` 또는 `"#RRGGBBAA"`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiColors {
    /// 편집기 배경
    pub background: String,
    /// 편집기 기본 글자
    pub foreground: String,
    /// 좌측 줄 번호 영역 배경
    pub gutter_background: String,
    /// 좌측 줄 번호 글자
    pub gutter_foreground: String,
    /// 현재 커서가 있는 줄 강조 배경
    pub current_line: String,
    /// 텍스트 선택 영역 및 활성 위젯 배경
    pub selection: String,
    /// 편집 커서
    pub cursor: String,
    /// 사이드바·메뉴·툴바·설정 창 패널 배경
    pub panel_background: String,
    /// 패널 테두리 및 구분선
    pub border: String,
    /// 강조색 (활성 탭 표시선, 선택 강조 테두리 등)
    pub accent: String,
    /// 하단 상태 표시줄 배경
    pub status_bar_background: String,
    /// 하단 상태 표시줄 글자
    pub status_bar_foreground: String,
    /// 활성 탭 배경
    pub tab_active_background: String,
    /// 비활성 탭 및 기본 위젯 배경
    pub tab_inactive_background: String,
    /// Git 추가된 줄/파일 표시
    pub git_added: String,
    /// Git 수정된 줄/파일 표시
    pub git_modified: String,
    /// Git 삭제된 줄/파일 표시
    pub git_deleted: String,
}

/// 문법 강조 토큰별 색상 팔레트 (`"#RRGGBB"` 또는 `"#RRGGBBAA"`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyntaxColors {
    /// 주석
    pub comment: String,
    /// 언어 예약어·키워드
    pub keyword: String,
    /// 문자열 리터럴
    pub string: String,
    /// 숫자 리터럴
    pub number: String,
    /// 자료형·클래스·트레이트 이름
    #[serde(rename = "type")]
    pub type_name: String,
    /// 함수·메서드 이름
    pub function: String,
    /// 변수·식별자
    pub variable: String,
    /// 상수·열거값
    pub constant: String,
    /// 연산자
    pub operator: String,
    /// 구두점·괄호
    pub punctuation: String,
    /// HTML/XML 태그
    pub tag: String,
    /// HTML/XML/데코레이터 속성
    pub attribute: String,
    /// 매크로·전처리기 지시어
    #[serde(rename = "macro")]
    pub macro_name: String,
    /// Markdown 제목
    pub heading: String,
    /// 하이퍼링크
    pub link: String,
    /// 잘못된 구문 강조
    pub invalid: String,
}

/// 네이티브 플러그인이 본체에 제공하는 테마 정의
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeDefinition {
    /// 커맨드·설정에서 참조할 수 있는 선택적 고유 ID (예: `"beige"`, `"red"`)
    #[serde(default)]
    pub id: Option<String>,
    /// 사용자에게 표시할 테마 이름 (예: `"베이지"`, `"빨강"`)
    pub name: String,
    /// 밝기 계열
    pub kind: ThemeKind,
    /// UI 색상 팔레트
    pub ui: UiColors,
    /// 문법 강조 색상 팔레트
    pub syntax: SyntaxColors,
}

impl ThemeDefinition {
    /// MDX 테마 TOML 문자열을 파싱하여 [`ThemeDefinition`] 을 만든다.
    pub fn from_toml(src: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(src)
    }

    /// [`ThemeDefinition`] 을 MDX 테마 TOML 형식 문자열로 직렬화한다.
    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 내장 밝은 테마와 동일한 형식의 TOML 이 왕복 직렬화되는지 검증한다.
    #[test]
    fn theme_definition_roundtrips_toml_and_json() {
        let raw = include_str!("../../../assets/themes/light.toml");
        let mut parsed = ThemeDefinition::from_toml(raw).unwrap();
        assert_eq!(parsed.name, "MDX Light");
        assert_eq!(parsed.kind, ThemeKind::Light);
        assert_eq!(parsed.id, None);

        parsed.id = Some("sample-light".into());
        let toml_out = parsed.to_toml().unwrap();
        let reparsed = ThemeDefinition::from_toml(&toml_out).unwrap();
        assert_eq!(reparsed, parsed);

        let json_out = serde_json::to_string(&parsed).unwrap();
        let from_json: ThemeDefinition = serde_json::from_str(&json_out).unwrap();
        assert_eq!(from_json, parsed);
    }
}
