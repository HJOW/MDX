//! UI 문자열 다국어 리소스 (HISTORY.md D-13: 한국어 기본 + 영어, TOML 키-값 분리).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 내장 한국어 문자열 리소스
const KO_TOML: &str = include_str!("../../../assets/i18n/ko.toml");
/// 내장 영어 문자열 리소스
const EN_TOML: &str = include_str!("../../../assets/i18n/en.toml");

/// 지원하는 UI 언어
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLanguage {
    /// 한국어 (기본)
    #[default]
    Ko,
    /// 영어
    En,
}

impl UiLanguage {
    /// 언어 코드 문자열
    pub fn code(&self) -> &'static str {
        match self {
            UiLanguage::Ko => "ko",
            UiLanguage::En => "en",
        }
    }

    /// 표시 이름
    pub fn display_name(&self) -> &'static str {
        match self {
            UiLanguage::Ko => "한국어",
            UiLanguage::En => "English",
        }
    }

    /// 시스템 로캘 문자열로부터 기본 UI 언어를 추정한다.
    pub fn from_locale(locale: Option<&str>) -> Self {
        let Some(loc) = locale else { return UiLanguage::Ko };
        let lower = loc.to_ascii_lowercase();
        if lower.starts_with("ko") {
            UiLanguage::Ko
        } else if lower.starts_with("en") {
            UiLanguage::En
        } else {
            UiLanguage::Ko
        }
    }
}

/// TOML 파일 역직렬화 구조
#[derive(Deserialize)]
struct StringsFile {
    strings: BTreeMap<String, String>,
}

/// 로드된 UI 문자열 카탈로그
#[derive(Clone, Debug)]
pub struct I18nCatalog {
    language: UiLanguage,
    primary: BTreeMap<String, String>,
    fallback: BTreeMap<String, String>,
}

impl Default for I18nCatalog {
    fn default() -> Self {
        Self::new(UiLanguage::Ko)
    }
}

impl I18nCatalog {
    /// 지정 언어의 카탈로그를 로드한다. 누락된 키는 한국어 기본값으로 대체한다.
    pub fn new(language: UiLanguage) -> Self {
        let ko: StringsFile = toml::from_str(KO_TOML).expect("내장 ko.toml 구문 오류");
        let en: StringsFile = toml::from_str(EN_TOML).expect("내장 en.toml 구문 오류");
        let primary = match language {
            UiLanguage::Ko => ko.strings.clone(),
            UiLanguage::En => en.strings,
        };
        I18nCatalog { language, primary, fallback: ko.strings }
    }

    /// 현재 언어
    pub fn language(&self) -> UiLanguage {
        self.language
    }

    /// 키에 해당하는 UI 문자열을 반환한다. 없으면 기본 언어, 그래도 없으면 키 자체를 돌려준다.
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        self.primary
            .get(key)
            .or_else(|| self.fallback.get(key))
            .map(String::as_str)
            .unwrap_or(key)
    }

    /// 자리 표시자(`{name}`)를 치환하여 반환한다.
    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut s = self.get(key).to_string();
        // 전달된 인자 쌍을 순서대로 치환
        for (name, val) in args {
            let needle = format!("{{{name}}}");
            s = s.replace(&needle, val);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_ko_and_en_resources() {
        let ko = I18nCatalog::new(UiLanguage::Ko);
        let en = I18nCatalog::new(UiLanguage::En);
        assert_eq!(ko.get("menu_file"), "파일");
        assert_eq!(en.get("menu_file"), "File");
        assert_eq!(ko.format("search_matches", &[("count", "3")]), "3개 일치");
        assert_eq!(en.format("search_matches", &[("count", "3")]), "3 matches");
    }

    #[test]
    fn all_english_keys_match_korean_keys() {
        let ko = I18nCatalog::new(UiLanguage::Ko);
        let en = I18nCatalog::new(UiLanguage::En);
        for key in ko.fallback.keys() {
            assert!(en.primary.contains_key(key), "en.toml 누락 키: {key}");
        }
    }
}
