//! 문서 모드 / 텍스트 모드 상태.

use std::path::Path;

use mdx_core::language;

/// 편집기 탭의 보기 모드
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ViewMode {
    /// 문서 모드: Markdown/Mermaid 를 렌더링하여 표시, 편집 불가
    Document,
    /// 텍스트 모드: 일반 텍스트로 표시, 편집 가능
    #[default]
    Text,
}

impl ViewMode {
    /// 편집 가능 여부
    pub fn is_editable(&self) -> bool {
        matches!(self, ViewMode::Text)
    }

    /// 반대 모드
    pub fn toggled(&self) -> ViewMode {
        match self {
            ViewMode::Document => ViewMode::Text,
            ViewMode::Text => ViewMode::Document,
        }
    }

    /// 우측 상단 탭에 표시할 이름
    pub fn label(&self) -> &'static str {
        match self {
            ViewMode::Document => "문서",
            ViewMode::Text => "텍스트",
        }
    }

    /// MCP/설정용 문자열 이름
    pub fn as_str(&self) -> &'static str {
        match self {
            ViewMode::Document => "document",
            ViewMode::Text => "text",
        }
    }

    /// 문자열 이름 해석 ("document" / "text")
    pub fn parse(s: &str) -> Option<ViewMode> {
        match s {
            "document" => Some(ViewMode::Document),
            "text" => Some(ViewMode::Text),
            _ => None,
        }
    }
}

/// 파일을 열 때의 초기 보기 모드. md 파일은 문서 모드, 그 외는 텍스트 모드.
/// 문서 모드/텍스트 모드 탭은 [`supports_document_mode`] 가 true 인 파일에만 표시한다.
pub fn initial_view_mode(path: Option<&Path>) -> ViewMode {
    if supports_document_mode(path) { ViewMode::Document } else { ViewMode::Text }
}

/// 문서 모드를 지원하는 파일인지 (현재는 Markdown 만)
pub fn supports_document_mode(path: Option<&Path>) -> bool {
    path.is_some_and(language::is_markdown_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_opens_in_document_mode() {
        assert_eq!(initial_view_mode(Some(Path::new("README.md"))), ViewMode::Document);
        assert_eq!(initial_view_mode(Some(Path::new("main.rs"))), ViewMode::Text);
        assert_eq!(initial_view_mode(None), ViewMode::Text);
    }

    #[test]
    fn only_text_mode_is_editable() {
        assert!(!ViewMode::Document.is_editable());
        assert!(ViewMode::Document.toggled().is_editable());
        assert_eq!(ViewMode::parse(ViewMode::Document.as_str()), Some(ViewMode::Document));
    }
}
