//! 페이지 설정 (A4 고정, 여백 조정 가능).
//!
//! 내부 길이 단위는 포인트(pt, 1/72 인치)를 쓴다. PDF 와 같은 단위라 변환 오차가 없다.

/// 1 인치 = 25.4 mm
pub const MM_PER_INCH: f32 = 25.4;
/// 1 인치 = 72 pt
pub const PT_PER_INCH: f32 = 72.0;

/// A4 용지 폭 (mm)
pub const A4_WIDTH_MM: f32 = 210.0;
/// A4 용지 높이 (mm)
pub const A4_HEIGHT_MM: f32 = 297.0;
/// 기본 여백 (mm, 상하좌우 동일)
pub const DEFAULT_MARGIN_MM: f32 = 20.0;

/// mm → pt 변환
pub fn mm_to_pt(mm: f32) -> f32 {
    mm / MM_PER_INCH * PT_PER_INCH
}

/// pt → 지정 DPI 의 픽셀 변환 (프린터 래스터 출력용)
pub fn pt_to_px(pt: f32, dpi: f32) -> f32 {
    pt / PT_PER_INCH * dpi
}

/// 여백 (mm)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Margins {
    /// 위
    pub top: f32,
    /// 오른쪽
    pub right: f32,
    /// 아래
    pub bottom: f32,
    /// 왼쪽
    pub left: f32,
}

impl Margins {
    /// 상하좌우 같은 여백
    pub fn uniform(mm: f32) -> Self {
        Margins { top: mm, right: mm, bottom: mm, left: mm }
    }
}

/// 페이지 설정
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSetup {
    /// 용지 폭 (mm)
    pub width_mm: f32,
    /// 용지 높이 (mm)
    pub height_mm: f32,
    /// 여백 (mm)
    pub margins: Margins,
}

impl Default for PageSetup {
    fn default() -> Self {
        PageSetup::a4()
    }
}

impl PageSetup {
    /// A4 세로, 기본 여백
    pub fn a4() -> Self {
        PageSetup { width_mm: A4_WIDTH_MM, height_mm: A4_HEIGHT_MM, margins: Margins::uniform(DEFAULT_MARGIN_MM) }
    }

    /// 용지 폭 (pt)
    pub fn width_pt(&self) -> f32 {
        mm_to_pt(self.width_mm)
    }

    /// 용지 높이 (pt)
    pub fn height_pt(&self) -> f32 {
        mm_to_pt(self.height_mm)
    }

    /// 본문 영역 폭 (pt) — 문서 배치 폭
    pub fn content_width_pt(&self) -> f32 {
        mm_to_pt(self.width_mm - self.margins.left - self.margins.right)
    }

    /// 본문 영역 높이 (pt) — 페이지 분할 기준
    pub fn content_height_pt(&self) -> f32 {
        mm_to_pt(self.height_mm - self.margins.top - self.margins.bottom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a4_in_points() {
        let a4 = PageSetup::a4();
        assert!((a4.width_pt() - 595.28).abs() < 0.01);
        assert!((a4.height_pt() - 841.89).abs() < 0.01);
        assert!((a4.content_width_pt() - mm_to_pt(170.0)).abs() < 0.001);
    }
}
