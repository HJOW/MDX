//! # mdx-print
//!
//! 문서 모드 인쇄 (AGENTS.md 세부 기능 9: "A4 크기로 가정하고, 페이지 분리 시점마다 공백을 자동으로 넣어야 함").
//!
//! 처리 흐름 (PLAN.md Phase 7):
//! 1. mdx-markdown 이 A4 본문 폭으로 문서를 배치하고 블록별 높이/분할 가능 지점을 [`paginate::BlockMetrics`] 로 넘긴다.
//! 2. [`paginate::paginate`] 가 페이지를 나눈다. 블록이 페이지 경계에 걸리면 다음 페이지로 넘기고
//!    남은 자리는 공백으로 둔다. 긴 문단/코드/표는 줄(행) 경계에서만 나눈다.
//! 3. 출력 백엔드([`pdf::PdfPrintBackend`], [`printer::print_pages`]) 가 페이지를 PDF 또는 프린터로 보낸다.

pub mod page;
pub mod paginate;
pub mod pdf;
pub mod printer;
pub mod scene;

use thiserror::Error;

/// 인쇄 오류
#[derive(Debug, Error)]
pub enum PrintError {
    /// 사용자가 인쇄 대화상자에서 취소함
    #[error("인쇄가 취소되었습니다")]
    Cancelled,
    /// 사용할 수 있는 프린터가 없음
    #[error("사용할 수 있는 프린터가 없습니다")]
    NoPrinter,
    /// 출력 백엔드 오류
    #[error("인쇄 실패: {0}")]
    Backend(String),
    /// 파일 입출력 오류 (PDF 저장 등)
    #[error("파일 오류: {0}")]
    Io(#[from] std::io::Error),
}

/// 출력 백엔드 (PDF 파일, Windows 프린터, Linux CUPS 등)
pub trait PrintBackend<P> {
    /// 인쇄 작업을 시작한다. (문서 제목은 인쇄 대기열 표시용)
    fn begin(&mut self, title: &str, setup: &page::PageSetup) -> Result<(), PrintError>;
    /// 한 페이지를 출력한다.
    fn page(&mut self, page: &P) -> Result<(), PrintError>;
    /// 인쇄 작업을 마친다.
    fn end(&mut self) -> Result<(), PrintError>;
}
