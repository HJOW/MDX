//! 렌더링 백엔드 공용 페이지 그리기 장면(Scene) 모델 (PLAN.md 7.2, 7.3, 7.7).
//!
//! 인쇄 미리보기(egui), PDF 내보내기(krilla), Windows GDI 인쇄, Linux CUPS 출력이 모두
//! 동일한 [`PrintPage`] 그리기 명령 목록을 사용한다.

use std::sync::Arc;

use crate::page::PageSetup;

/// 인쇄용 RGBA 색상 (기본 흰 바탕 검은 글자)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrintColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl PrintColor {
    /// 불투명 RGB 색상 생성
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        PrintColor { r, g, b, a: 255 }
    }

    /// 검정색
    pub const BLACK: Self = Self::rgb(24, 24, 24);
    /// 흰색
    pub const WHITE: Self = Self::rgb(255, 255, 255);
}

impl From<mdx_core::theme::Color> for PrintColor {
    fn from(c: mdx_core::theme::Color) -> Self {
        PrintColor { r: c.r, g: c.g, b: c.b, a: c.a }
    }
}

/// 페이지 안의 단일 그리기 명령 (좌표 단위는 용지 좌상단 기준 pt)
#[derive(Clone, Debug)]
pub enum PrintDrawCmd {
    /// 텍스트 1줄/조각 (x, y 는 상단 좌측 기준선 근사 위치)
    Text {
        x: f32,
        y: f32,
        font_size: f32,
        bold: bool,
        italic: bool,
        monospace: bool,
        color: PrintColor,
        text: String,
    },
    /// 사각형 채우기/테두리
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<PrintColor>,
        stroke: Option<(PrintColor, f32)>,
    },
    /// 직선 (수평선, 표 구분선, 인용 막대 등)
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: PrintColor,
        width: f32,
    },
    /// PNG 인코딩된 이미지 또는 Mermaid 도표
    ImagePng {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        png_bytes: Arc<Vec<u8>>,
    },
}

/// 인쇄 출력용 완성 페이지 1장
#[derive(Clone, Debug)]
pub struct PrintPage {
    /// 페이지 번호 (1부터)
    pub page_number: usize,
    /// 전체 페이지 수
    pub total_pages: usize,
    /// 용지 설정 (A4)
    pub setup: PageSetup,
    /// 그리기 명령 목록
    pub cmds: Vec<PrintDrawCmd>,
}
