//! 플러그인 UI 문자열의 한국어/영어 선택.

/// 표시 언어
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lang {
    /// 한국어
    #[default]
    Ko,
    /// 영어
    En,
}

impl Lang {
    /// 본체의 UI 언어 코드에서 만든다.
    pub fn from_code(code: &str) -> Self {
        if code == "en" { Lang::En } else { Lang::Ko }
    }

    /// 두 문장 중 현재 언어의 것을 고른다.
    pub fn t<'a>(self, ko: &'a str, en: &'a str) -> &'a str {
        match self {
            Lang::Ko => ko,
            Lang::En => en,
        }
    }
}
