//! # mdx-markdown
//!
//! Markdown 문서 뷰어 (AGENTS.md 세부 기능 9, PLAN.md Phase 5).
//!
//! - md 파일을 불러온 직후에는 **문서 모드**로 표시한다. (편집 불가, 렌더링된 문서)
//! - 우측 상단 탭으로 **문서 모드 / 텍스트 모드**를 전환한다.
//! - 텍스트 모드에서 편집한 내용은 문서 모드로 전환하는 즉시 반영한다. (전환 시 다시 파싱·배치)
//! - 배치 결과([`layout::DocumentLayout`])는 화면 표시와 A4 인쇄(`mdx-print`)가 공용으로 사용한다.

pub mod ast;
pub mod layout;
pub mod mode;

pub use ast::{DocBlock, InlineRun, InlineStyle, MarkdownDocument, TableAlignment, parse_markdown, slugify_anchor};
pub use layout::{
    CachedImage, DocumentLayout, HighlightedCodeLine, ImageCache, LayoutBlock, LayoutItem, LayoutOptions,
    WrappedLine, layout_markdown,
};
pub use mode::{ViewMode, initial_view_mode, supports_document_mode};
