//! 밝은/어두운 테마 데이터 모델.
//!
//! 테마 파일은 TOML 형식이며 내장 테마는 `assets/themes/*.toml` 에 있다.
//! 확장 기능도 같은 형식의 테마 파일을 기여할 수 있다. (Phase 10)
//!
//! 문법 강조 색은 [`TokenKind`] (약 16종 토큰 분류) 단위로 지정한다.
//! 강조 엔진(D-07)의 세부 스코프는 mdx-syntax 에서 TokenKind 로 매핑하므로, 테마 작성자는 엔진을 몰라도 된다.

use serde::Deserialize;

/// 내장 밝은 테마 원본
const BUILTIN_LIGHT_TOML: &str = include_str!("../../../assets/themes/light.toml");
/// 내장 어두운 테마 원본
const BUILTIN_DARK_TOML: &str = include_str!("../../../assets/themes/dark.toml");

/// RGBA 색상. TOML 에서는 "#RRGGBB" 또는 "#RRGGBBAA" 문자열로 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Color {
    /// 빨강
    pub r: u8,
    /// 초록
    pub g: u8,
    /// 파랑
    pub b: u8,
    /// 불투명도
    pub a: u8,
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        let hex = s.strip_prefix('#').ok_or_else(|| format!("색상은 '#' 으로 시작해야 합니다: {s}"))?;
        let byte = |i: usize| {
            hex.get(i..i + 2)
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .ok_or_else(|| format!("잘못된 색상 값: {s}"))
        };
        match hex.len() {
            6 => Ok(Color { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: 255 }),
            8 => Ok(Color { r: byte(0)?, g: byte(2)?, b: byte(4)?, a: byte(6)? }),
            _ => Err(format!("색상은 #RRGGBB 또는 #RRGGBBAA 형식이어야 합니다: {s}")),
        }
    }
}

/// 테마 밝기 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeKind {
    /// 밝은 테마
    Light,
    /// 어두운 테마
    Dark,
}

/// 사용자 테마 설정
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemePreference {
    /// 항상 밝은 테마
    Light,
    /// 항상 어두운 테마
    Dark,
    /// 운영체제 설정을 따름
    #[default]
    System,
}

/// 문법 강조 토큰 분류
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// 일반 텍스트
    Plain,
    /// 주석
    Comment,
    /// 키워드
    Keyword,
    /// 문자열
    String,
    /// 숫자
    Number,
    /// 타입 이름
    Type,
    /// 함수 이름
    Function,
    /// 변수
    Variable,
    /// 상수
    Constant,
    /// 연산자
    Operator,
    /// 구두점/괄호
    Punctuation,
    /// 태그 (HTML/XML)
    Tag,
    /// 속성
    Attribute,
    /// 매크로/전처리기
    Macro,
    /// 제목 (마크다운)
    Heading,
    /// 링크 (마크다운)
    Link,
    /// 잘못된 구문
    Invalid,
}

/// UI 색상
#[derive(Clone, Debug, Deserialize)]
pub struct UiColors {
    /// 편집기 배경
    pub background: Color,
    /// 편집기 글자
    pub foreground: Color,
    /// 줄 번호 영역 배경
    pub gutter_background: Color,
    /// 줄 번호 글자
    pub gutter_foreground: Color,
    /// 현재 줄 강조
    pub current_line: Color,
    /// 선택 영역
    pub selection: Color,
    /// 커서
    pub cursor: Color,
    /// 사이드바/패널 배경
    pub panel_background: Color,
    /// 테두리/구분선
    pub border: Color,
    /// 강조색 (활성 탭 표시, 버튼 등)
    pub accent: Color,
    /// 상태 표시줄 배경
    pub status_bar_background: Color,
    /// 상태 표시줄 글자
    pub status_bar_foreground: Color,
    /// 활성 탭 배경
    pub tab_active_background: Color,
    /// 비활성 탭 배경
    pub tab_inactive_background: Color,
    /// git: 추가된 줄/파일
    pub git_added: Color,
    /// git: 수정된 줄/파일
    pub git_modified: Color,
    /// git: 삭제된 줄/파일
    pub git_deleted: Color,
}

/// 문법 강조 색상
#[derive(Clone, Debug, Deserialize)]
pub struct SyntaxColors {
    /// 주석
    pub comment: Color,
    /// 키워드
    pub keyword: Color,
    /// 문자열
    pub string: Color,
    /// 숫자
    pub number: Color,
    /// 타입
    #[serde(rename = "type")]
    pub type_name: Color,
    /// 함수
    pub function: Color,
    /// 변수
    pub variable: Color,
    /// 상수
    pub constant: Color,
    /// 연산자
    pub operator: Color,
    /// 구두점
    pub punctuation: Color,
    /// 태그
    pub tag: Color,
    /// 속성
    pub attribute: Color,
    /// 매크로
    #[serde(rename = "macro")]
    pub macro_name: Color,
    /// 제목
    pub heading: Color,
    /// 링크
    pub link: Color,
    /// 잘못된 구문
    pub invalid: Color,
}

/// 테마
#[derive(Clone, Debug, Deserialize)]
pub struct Theme {
    /// 선택적 테마 고유 식별자 (예: "beige", "red" — 생략 가능, Phase 23)
    #[serde(default)]
    pub id: Option<String>,
    /// 테마 이름
    pub name: String,
    /// 밝기 종류
    pub kind: ThemeKind,
    /// UI 색상
    pub ui: UiColors,
    /// 문법 강조 색상
    pub syntax: SyntaxColors,
}

impl Theme {
    /// TOML 문자열에서 테마를 읽는다.
    pub fn from_toml(src: &str) -> Result<Theme, toml::de::Error> {
        toml::from_str(src)
    }

    /// 내장 밝은 테마
    pub fn builtin_light() -> Theme {
        Theme::from_toml(BUILTIN_LIGHT_TOML).expect("내장 밝은 테마 파일 오류")
    }

    /// 내장 어두운 테마
    pub fn builtin_dark() -> Theme {
        Theme::from_toml(BUILTIN_DARK_TOML).expect("내장 어두운 테마 파일 오류")
    }

    /// 토큰 종류에 해당하는 글자색
    pub fn token_color(&self, kind: TokenKind) -> Color {
        let s = &self.syntax;
        match kind {
            TokenKind::Plain => self.ui.foreground,
            TokenKind::Comment => s.comment,
            TokenKind::Keyword => s.keyword,
            TokenKind::String => s.string,
            TokenKind::Number => s.number,
            TokenKind::Type => s.type_name,
            TokenKind::Function => s.function,
            TokenKind::Variable => s.variable,
            TokenKind::Constant => s.constant,
            TokenKind::Operator => s.operator,
            TokenKind::Punctuation => s.punctuation,
            TokenKind::Tag => s.tag,
            TokenKind::Attribute => s.attribute,
            TokenKind::Macro => s.macro_name,
            TokenKind::Heading => s.heading,
            TokenKind::Link => s.link,
            TokenKind::Invalid => s.invalid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_themes_parse() {
        let light = Theme::builtin_light();
        let dark = Theme::builtin_dark();
        assert_eq!(light.kind, ThemeKind::Light);
        assert_eq!(dark.kind, ThemeKind::Dark);
        assert_eq!(light.id, None);
        assert_eq!(dark.id, None);
    }

    #[test]
    fn color_parsing() {
        assert_eq!(Color::try_from("#FF8000".to_string()).unwrap(), Color { r: 255, g: 128, b: 0, a: 255 });
        assert_eq!(Color::try_from("#00000080".to_string()).unwrap().a, 128);
        assert!(Color::try_from("FF8000".to_string()).is_err());
        assert!(Color::try_from("#FF80".to_string()).is_err());
    }
}
