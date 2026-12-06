//! 페이지 분할 알고리즘.
//!
//! 규칙:
//! 1. 분할 불가 블록(이미지, Mermaid 도표, 제목 등)이 현재 페이지 남은 공간에 들어가지 않으면
//!    다음 페이지로 넘기고, 남은 공간은 공백으로 둔다. ← "페이지 분리 시점마다 공백 자동 삽입"
//! 2. 한 페이지보다 큰 분할 불가 블록은 페이지 높이에 맞게 축소한다.
//! 3. 줄 단위 블록(문단, 코드 블록, 표 행)은 줄 경계에서만 나눈다.
//!    - 고아 줄 방지(orphans): 페이지 끝에 블록의 첫 줄이 너무 적게 남으면 블록 전체를 다음 페이지로
//!    - 과부 줄 방지(widows): 다음 페이지로 넘어가는 줄이 너무 적으면 이 페이지에서 줄을 덜 놓음
//! 4. `keep_with_next` 블록(제목)은 다음 블록의 시작 부분과 같은 페이지에 놓는다.
//! 5. 페이지 맨 위에서는 블록 앞 간격(space_before)을 생략한다.
//!
//! 모든 길이 단위는 pt 이며, 알고리즘은 렌더링 방식과 무관하다. (텍스트 파일 인쇄에도 재사용 가능)

use std::ops::Range;

use crate::page::PageSetup;

/// 부동소수 비교 허용 오차
const EPSILON: f32 = 0.01;

/// 블록 모양
#[derive(Clone, Debug, PartialEq)]
pub enum BlockShape {
    /// 나눌 수 없는 블록 (이미지, 도표, 수평선, 제목 등)
    Atomic {
        /// 높이
        height: f32,
    },
    /// 줄(행) 경계에서 나눌 수 있는 블록 (문단, 코드 블록, 표)
    Lines {
        /// 각 줄(행)의 높이
        line_heights: Vec<f32>,
    },
}

/// 페이지 분할 입력: 블록 하나의 치수
#[derive(Clone, Debug, PartialEq)]
pub struct BlockMetrics {
    /// 모양과 높이
    pub shape: BlockShape,
    /// 블록 앞 간격 (페이지 맨 위에서는 생략)
    pub space_before: f32,
    /// 다음 블록과 같은 페이지에 둘지 여부 (제목)
    pub keep_with_next: bool,
}

impl BlockMetrics {
    /// 분할 불가 블록
    pub fn atomic(height: f32) -> Self {
        BlockMetrics { shape: BlockShape::Atomic { height }, space_before: 0.0, keep_with_next: false }
    }

    /// 줄 단위 블록
    pub fn lines(line_heights: Vec<f32>) -> Self {
        BlockMetrics { shape: BlockShape::Lines { line_heights }, space_before: 0.0, keep_with_next: false }
    }

    /// 앞 간격 지정
    pub fn with_space_before(mut self, space: f32) -> Self {
        self.space_before = space;
        self
    }

    /// 다음 블록과 붙여 두기
    pub fn keep_with_next(mut self) -> Self {
        self.keep_with_next = true;
        self
    }
}

/// 페이지 안에 놓인 블록 (또는 블록의 일부)
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// 블록 번호 (입력 배열 인덱스)
    pub block: usize,
    /// 줄 단위 블록이면 이 페이지에 놓인 줄 범위, 분할 불가 블록이면 None
    pub lines: Option<Range<usize>>,
    /// 본문 영역 위쪽 기준 y 위치
    pub y: f32,
    /// 이 페이지에서 차지하는 높이
    pub height: f32,
    /// 축소 비율 (1.0 = 원본 크기)
    pub scale: f32,
}

/// 한 페이지
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// 배치된 블록들 (위에서 아래 순)
    pub placements: Vec<Placement>,
}

/// 분할 옵션
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PaginateOptions {
    /// 본문 영역 높이 (pt)
    pub content_height: f32,
    /// 페이지 끝에 남길 최소 줄 수 (고아 줄 방지)
    pub orphans: usize,
    /// 다음 페이지로 넘길 최소 줄 수 (과부 줄 방지)
    pub widows: usize,
}

impl Default for PaginateOptions {
    fn default() -> Self {
        PaginateOptions { content_height: PageSetup::a4().content_height_pt(), orphans: 2, widows: 2 }
    }
}

/// 블록 목록을 페이지로 나눈다. 블록이 없으면 빈 페이지 1장을 돌려준다.
pub fn paginate(blocks: &[BlockMetrics], opts: &PaginateOptions) -> Vec<Page> {
    let page_h = opts.content_height;
    let mut pages = vec![Page::default()];
    let mut y = 0.0f32;

    // 블록을 순서대로 배치
    for (index, block) in blocks.iter().enumerate() {
        // 규칙 4: 제목은 다음 블록 시작 부분과 함께 들어갈 공간이 없으면 미리 다음 페이지로
        if block.keep_with_next && y > EPSILON {
            let with_next = total_height(block, page_h) + min_leading_height(blocks.get(index + 1), opts);
            let fits_here = y + block.space_before + with_next <= page_h + EPSILON;
            let fits_fresh_page = with_next <= page_h + EPSILON;
            if !fits_here && fits_fresh_page {
                new_page(&mut pages, &mut y);
            }
        }

        match &block.shape {
            BlockShape::Atomic { height } => {
                // 규칙 2: 한 페이지보다 크면 축소
                let (placed_h, scale) =
                    if *height > page_h { (page_h, page_h / height) } else { (*height, 1.0) };
                let mut gap = if y > EPSILON { block.space_before } else { 0.0 };
                // 규칙 1: 남은 공간에 안 들어가면 다음 페이지로 (남은 공간은 공백)
                if y > EPSILON && y + gap + placed_h > page_h + EPSILON {
                    new_page(&mut pages, &mut y);
                    gap = 0.0;
                }
                current(&mut pages).placements.push(Placement {
                    block: index,
                    lines: None,
                    y: y + gap,
                    height: placed_h,
                    scale,
                });
                y += gap + placed_h;
            }
            BlockShape::Lines { line_heights } => {
                place_lines(index, block, line_heights, opts, &mut pages, &mut y);
            }
        }
    }

    // 마지막에 생긴 빈 페이지 제거 (최소 1장은 유지)
    if pages.len() > 1 && pages.last().is_some_and(|p| p.placements.is_empty()) {
        pages.pop();
    }
    pages
}

/// 줄 단위 블록 배치 (규칙 3)
fn place_lines(
    index: usize,
    block: &BlockMetrics,
    line_heights: &[f32],
    opts: &PaginateOptions,
    pages: &mut Vec<Page>,
    y: &mut f32,
) {
    let page_h = opts.content_height;
    let total_lines = line_heights.len();
    let mut start = 0usize;

    // 블록의 남은 줄이 모두 배치될 때까지 페이지를 넘기며 반복
    while start < total_lines {
        let at_top = *y <= EPSILON;
        let gap = if !at_top && start == 0 { block.space_before } else { 0.0 };
        let avail = page_h - *y - gap;

        // 이 페이지에 들어가는 줄 수 계산
        let mut fit = 0usize;
        let mut sum = 0.0f32;
        while start + fit < total_lines && sum + line_heights[start + fit] <= avail + EPSILON {
            sum += line_heights[start + fit];
            fit += 1;
        }

        let remaining = total_lines - start;
        if fit >= remaining {
            // 남은 줄이 모두 들어감
            current(pages).placements.push(Placement {
                block: index,
                lines: Some(start..total_lines),
                y: *y + gap,
                height: sum,
                scale: 1.0,
            });
            *y += gap + sum;
            return;
        }

        // 고아 줄 방지: 페이지 중간에서 시작하는데 첫 줄이 너무 적게 들어가면 블록째 다음 페이지로
        if !at_top && fit < opts.orphans.min(remaining) {
            new_page(pages, y);
            continue;
        }

        // 과부 줄 방지: 넘어갈 줄이 부족하면 이 페이지에 놓을 줄을 줄인다
        let carried = remaining - fit;
        if carried < opts.widows {
            let reduced = fit.saturating_sub(opts.widows - carried);
            let floor = if at_top { 1 } else { opts.orphans.max(1) };
            if reduced >= floor {
                fit = reduced;
            }
        }

        if fit == 0 {
            if !at_top {
                new_page(pages, y);
                continue;
            }
            // 페이지 맨 위인데 한 줄도 안 들어감(한 줄이 페이지보다 큼) → 무한 반복 방지를 위해 강제 배치
            fit = 1;
        }

        let height: f32 = line_heights[start..start + fit].iter().sum();
        current(pages).placements.push(Placement {
            block: index,
            lines: Some(start..start + fit),
            y: *y + gap,
            height,
            scale: 1.0,
        });
        start += fit;
        new_page(pages, y);
    }
}

/// 블록 전체 높이 (분할 불가 블록은 축소 후 높이)
fn total_height(block: &BlockMetrics, page_h: f32) -> f32 {
    match &block.shape {
        BlockShape::Atomic { height } => height.min(page_h),
        BlockShape::Lines { line_heights } => line_heights.iter().sum(),
    }
}

/// 다음 블록이 페이지에 놓이기 위해 필요한 최소 높이 (제목과 함께 둘 부분)
fn min_leading_height(next: Option<&BlockMetrics>, opts: &PaginateOptions) -> f32 {
    let Some(next) = next else { return 0.0 };
    let body = match &next.shape {
        BlockShape::Atomic { height } => height.min(opts.content_height),
        BlockShape::Lines { line_heights } => {
            line_heights.iter().take(opts.orphans.max(1)).sum()
        }
    };
    next.space_before + body
}

/// 새 페이지를 시작한다. (현재 페이지가 비어 있으면 그대로 사용)
fn new_page(pages: &mut Vec<Page>, y: &mut f32) {
    if !pages.last().is_some_and(|p| p.placements.is_empty()) {
        pages.push(Page::default());
    }
    *y = 0.0;
}

/// 현재(마지막) 페이지
fn current(pages: &mut [Page]) -> &mut Page {
    pages.last_mut().expect("페이지는 항상 1장 이상")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 본문 높이 100pt, 고아/과부 2줄 옵션
    fn opts() -> PaginateOptions {
        PaginateOptions { content_height: 100.0, orphans: 2, widows: 2 }
    }

    /// 페이지별 (블록 번호, 줄 범위) 요약
    fn summary(pages: &[Page]) -> Vec<Vec<(usize, Option<Range<usize>>)>> {
        pages.iter().map(|p| p.placements.iter().map(|pl| (pl.block, pl.lines.clone())).collect()).collect()
    }

    #[test]
    fn empty_input_gives_one_page() {
        assert_eq!(paginate(&[], &opts()).len(), 1);
    }

    #[test]
    fn atomic_block_moves_to_next_page_leaving_blank_space() {
        let pages = paginate(&[BlockMetrics::atomic(60.0), BlockMetrics::atomic(60.0)], &opts());
        assert_eq!(summary(&pages), vec![vec![(0, None)], vec![(1, None)]]);
        assert_eq!(pages[1].placements[0].y, 0.0);
    }

    #[test]
    fn space_before_is_dropped_at_page_top() {
        let blocks = [BlockMetrics::atomic(90.0), BlockMetrics::atomic(50.0).with_space_before(8.0)];
        let pages = paginate(&blocks, &opts());
        assert_eq!(pages[1].placements[0].y, 0.0);
    }

    #[test]
    fn lines_block_splits_at_line_boundary() {
        let pages = paginate(&[BlockMetrics::lines(vec![10.0; 15])], &opts());
        assert_eq!(summary(&pages), vec![vec![(0, Some(0..10))], vec![(0, Some(10..15))]]);
    }

    #[test]
    fn widow_control_moves_extra_line() {
        // 11줄: 10줄 + 1줄로 나뉘면 과부 줄 → 9줄 + 2줄
        let pages = paginate(&[BlockMetrics::lines(vec![10.0; 11])], &opts());
        assert_eq!(summary(&pages), vec![vec![(0, Some(0..9))], vec![(0, Some(9..11))]]);
    }

    #[test]
    fn orphan_control_moves_whole_block() {
        // 85pt 사용 후 남은 15pt 에는 1줄만 들어감 → 고아 줄 → 블록째 다음 페이지
        let blocks = [BlockMetrics::atomic(85.0), BlockMetrics::lines(vec![10.0; 5])];
        let pages = paginate(&blocks, &opts());
        assert_eq!(summary(&pages), vec![vec![(0, None)], vec![(1, Some(0..5))]]);
    }

    #[test]
    fn heading_keeps_with_next_block() {
        let blocks = [
            BlockMetrics::atomic(80.0),
            BlockMetrics::atomic(10.0).keep_with_next(),
            BlockMetrics::atomic(30.0),
        ];
        let pages = paginate(&blocks, &opts());
        assert_eq!(summary(&pages), vec![vec![(0, None)], vec![(1, None), (2, None)]]);
    }

    #[test]
    fn oversized_atomic_is_scaled_down() {
        let pages = paginate(&[BlockMetrics::atomic(250.0)], &opts());
        let p = &pages[0].placements[0];
        assert_eq!(p.height, 100.0);
        assert!((p.scale - 0.4).abs() < 1e-6);
    }

    #[test]
    fn oversized_single_line_does_not_loop_forever() {
        let pages = paginate(&[BlockMetrics::lines(vec![150.0, 10.0])], &opts());
        assert_eq!(summary(&pages), vec![vec![(0, Some(0..1))], vec![(0, Some(1..2))]]);
    }
}
