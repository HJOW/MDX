//! Markdown 공용 배치 엔진 및 로컬 이미지 축소 캐시 (PLAN.md 5.3, 5.4, 7.2).
//!
//! - 입력: [`MarkdownDocument`], 대상 폭(pt), 문법 강조 엔진
//! - 출력: 화면 표시와 A4 인쇄(`mdx_print::paginate`) 가 함께 쓰는 [`DocumentLayout`]

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mdx_core::buffer::PieceTable;
use mdx_core::memory::{BudgetKind, BudgetTracker};
use mdx_print::paginate::BlockMetrics;
use mdx_syntax::{DocumentHighlighter, HighlightSpan, SyntaxEngine};

use crate::ast::{DocBlock, InlineRun, InlineStyle, MarkdownDocument, TableAlignment};

/// 한 줄에 포함된 인라인 세그먼트 (줄 나눔 결과)
#[derive(Clone, Debug, PartialEq)]
pub struct WrappedLine {
    /// 줄을 이루는 인라인 조각
    pub runs: Vec<InlineRun>,
    /// 줄 높이 (pt)
    pub height: f32,
}

/// 문법 강조가 적용된 코드 블록 한 줄
#[derive(Clone, Debug)]
pub struct HighlightedCodeLine {
    /// 줄 원문
    pub text: String,
    /// 강조 스팬
    pub spans: Vec<HighlightSpan>,
    /// 줄 높이 (pt)
    pub height: f32,
}

/// 배치된 블록 요소
#[derive(Clone, Debug)]
pub enum LayoutItem {
    /// 제목
    Heading {
        level: u8,
        anchor: String,
        font_size: f32,
        lines: Vec<WrappedLine>,
    },
    /// 문단 (또는 인용/목록/각주 항목의 텍스트 블록)
    Paragraph {
        indent: f32,
        quote_depth: u8,
        prefix: Option<String>,
        lines: Vec<WrappedLine>,
    },
    /// 코드 블록 (문법 강조 완료)
    CodeBlock {
        language: Option<String>,
        indent: f32,
        lines: Vec<HighlightedCodeLine>,
    },
    /// Mermaid 도표 블록 (Phase 6 에서 SVG/래스터로 연결)
    Mermaid {
        source: String,
        width: f32,
        height: f32,
    },
    /// 표
    Table {
        indent: f32,
        col_widths: Vec<f32>,
        alignments: Vec<TableAlignment>,
        headers: Vec<Vec<WrappedLine>>,
        rows: Vec<Vec<Vec<WrappedLine>>>,
        row_heights: Vec<f32>,
    },
    /// 수평선
    ThematicBreak { height: f32 },
    /// 이미지
    Image {
        url: String,
        alt: String,
        width: f32,
        height: f32,
    },
    /// `<details>` 접기 헤더 (화면에서는 토글, 인쇄에서는 펼쳐서 출력)
    DetailsHeader { summary: String, height: f32 },
    /// 허용되지 않은 HTML 원문
    RawHtml { lines: Vec<WrappedLine> },
}

/// 배치된 블록 하나 (앞 간격 + 내용 + `BlockMetrics` 변환 가능)
#[derive(Clone, Debug)]
pub struct LayoutBlock {
    /// 블록 위쪽 여백 (pt)
    pub space_before: f32,
    /// 다음 블록과 같은 페이지에 붙일지 (제목)
    pub keep_with_next: bool,
    /// 실제 콘텐츠
    pub item: LayoutItem,
}

impl LayoutBlock {
    /// `mdx_print::paginate` 입력용 치수로 변환한다. (PLAN.md 7.2)
    pub fn to_block_metrics(&self) -> BlockMetrics {
        let m = match &self.item {
            LayoutItem::Heading { lines, .. } => {
                let h: f32 = lines.iter().map(|l| l.height).sum();
                BlockMetrics::atomic(h.max(18.0))
            }
            LayoutItem::Paragraph { lines, .. } | LayoutItem::RawHtml { lines } => {
                BlockMetrics::lines(lines.iter().map(|l| l.height).collect())
            }
            LayoutItem::CodeBlock { lines, .. } => {
                let heights = if lines.is_empty() {
                    vec![16.0]
                } else {
                    lines.iter().map(|l| l.height).collect()
                };
                BlockMetrics::lines(heights)
            }
            LayoutItem::Mermaid { height, .. } | LayoutItem::Image { height, .. } => {
                BlockMetrics::atomic(*height)
            }
            LayoutItem::Table { row_heights, .. } => BlockMetrics::lines(row_heights.clone()),
            LayoutItem::ThematicBreak { height } | LayoutItem::DetailsHeader { height, .. } => {
                BlockMetrics::atomic(*height)
            }
        };
        let m = m.with_space_before(self.space_before);
        if self.keep_with_next { m.keep_with_next() } else { m }
    }
}

/// 문서 전체 배치 결과
#[derive(Clone, Debug)]
pub struct DocumentLayout {
    /// 배치 기준 폭 (pt)
    pub width: f32,
    /// 순서대로 배치된 블록 목록
    pub blocks: Vec<LayoutBlock>,
}

impl DocumentLayout {
    /// 인쇄용 페이지 분할 치수 목록을 생성한다.
    pub fn print_metrics(&self) -> Vec<BlockMetrics> {
        self.blocks.iter().map(LayoutBlock::to_block_metrics).collect()
    }
}

/// 배치 옵션
#[derive(Clone, Copy, Debug)]
pub struct LayoutOptions {
    /// 본문 폭 (pt)
    pub max_width: f32,
    /// 기본 본문 글자 크기 (pt)
    pub base_font_size: f32,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        LayoutOptions { max_width: 680.0, base_font_size: 14.0 }
    }
}

/// Markdown AST 를 주어진 폭에 맞춰 배치한다. (화면/A4 인쇄 공용)
pub fn layout_markdown(
    doc: &MarkdownDocument,
    opts: LayoutOptions,
    syntax_engine: &SyntaxEngine,
    image_dims: &mut dyn FnMut(&str, f32) -> (f32, f32),
    mermaid_dims: &mut dyn FnMut(&str, f32) -> (f32, f32),
) -> DocumentLayout {
    let mut out = Vec::new();
    let hl_budget = Arc::new(BudgetTracker::new(BudgetKind::Highlight));
    for block in &doc.blocks {
        layout_block(
            block,
            0.0,
            0,
            None,
            opts,
            syntax_engine,
            &hl_budget,
            image_dims,
            mermaid_dims,
            &mut out,
        );
    }
    DocumentLayout { width: opts.max_width, blocks: out }
}

/// 재귀적으로 단일 블록을 배치 목록에 추가한다.
#[allow(clippy::too_many_arguments)]
fn layout_block(
    block: &DocBlock,
    indent: f32,
    quote_depth: u8,
    prefix: Option<String>,
    opts: LayoutOptions,
    syntax_engine: &SyntaxEngine,
    hl_budget: &Arc<BudgetTracker>,
    image_dims: &mut dyn FnMut(&str, f32) -> (f32, f32),
    mermaid_dims: &mut dyn FnMut(&str, f32) -> (f32, f32),
    out: &mut Vec<LayoutBlock>,
) {
    let avail = (opts.max_width - indent).max(120.0);
    match block {
        DocBlock::Heading { level, anchor, runs } => {
            let scale = match level {
                1 => 1.75,
                2 => 1.45,
                3 => 1.25,
                4 => 1.1,
                _ => 1.0,
            };
            let font_size = opts.base_font_size * scale;
            let lines = wrap_runs(runs, avail, font_size);
            out.push(LayoutBlock {
                space_before: if *level <= 2 { 16.0 } else { 12.0 },
                keep_with_next: true,
                item: LayoutItem::Heading {
                    level: *level,
                    anchor: anchor.clone(),
                    font_size,
                    lines,
                },
            });
        }
        DocBlock::Paragraph { runs } => {
            let lines = wrap_runs(runs, avail, opts.base_font_size);
            out.push(LayoutBlock {
                space_before: 8.0,
                keep_with_next: false,
                item: LayoutItem::Paragraph { indent, quote_depth, prefix, lines },
            });
        }
        DocBlock::BlockQuote { blocks } => {
            for (idx, child) in blocks.iter().enumerate() {
                let p = if idx == 0 { prefix.clone() } else { None };
                layout_block(
                    child,
                    indent + 16.0,
                    quote_depth.saturating_add(1),
                    p,
                    opts,
                    syntax_engine,
                    hl_budget,
                    image_dims,
                    mermaid_dims,
                    out,
                );
            }
        }
        DocBlock::List { ordered, start, items } => {
            for (i, item) in items.iter().enumerate() {
                let marker = match item.checked {
                    Some(true) => "[x] ".to_string(),
                    Some(false) => "[ ] ".to_string(),
                    None if *ordered => format!("{}. ", start + i as u64),
                    None => "• ".to_string(),
                };
                for (b_idx, child) in item.blocks.iter().enumerate() {
                    let p = if b_idx == 0 { Some(marker.clone()) } else { None };
                    layout_block(
                        child,
                        indent + 20.0,
                        quote_depth,
                        p,
                        opts,
                        syntax_engine,
                        hl_budget,
                        image_dims,
                        mermaid_dims,
                        out,
                    );
                }
            }
        }
        DocBlock::CodeBlock { language, code, is_mermaid } => {
            if *is_mermaid {
                let (w, h) = mermaid_dims(code, avail);
                out.push(LayoutBlock {
                    space_before: 10.0,
                    keep_with_next: false,
                    item: LayoutItem::Mermaid { source: code.clone(), width: w, height: h },
                });
                return;
            }
            let lang_id = language.as_deref().unwrap_or("plaintext");
            let mut hl = DocumentHighlighter::new(syntax_engine, lang_id, Arc::clone(hl_budget));
            let pt = PieceTable::from_str_copy(code);
            let line_h = (opts.base_font_size * 1.35).ceil();
            let mut lines = Vec::new();
            for (idx, line_str) in code.lines().enumerate() {
                let spans = hl.highlight_visible_line(&pt, idx as u64, line_str);
                lines.push(HighlightedCodeLine {
                    text: line_str.to_string(),
                    spans,
                    height: line_h,
                });
            }
            out.push(LayoutBlock {
                space_before: 10.0,
                keep_with_next: false,
                item: LayoutItem::CodeBlock {
                    language: language.clone(),
                    indent,
                    lines,
                },
            });
        }
        DocBlock::Table { alignments, headers, rows } => {
            let cols = headers.len().max(rows.first().map(|r| r.len()).unwrap_or(1)).max(1);
            let col_w = (avail / cols as f32).max(48.0);
            let col_widths = vec![col_w; cols];
            let cell_avail = (col_w - 12.0).max(24.0);
            let mut row_heights = Vec::with_capacity(1 + rows.len());

            let header_wrapped: Vec<Vec<WrappedLine>> = headers
                .iter()
                .map(|cell| wrap_runs(cell, cell_avail, opts.base_font_size))
                .collect();
            let h_height = header_wrapped
                .iter()
                .map(|ls| ls.iter().map(|l| l.height).sum::<f32>())
                .fold(0.0f32, f32::max)
                .max(opts.base_font_size * 1.5)
                + 8.0;
            row_heights.push(h_height);

            let mut body_wrapped = Vec::with_capacity(rows.len());
            for row in rows {
                let mut wrow = Vec::with_capacity(cols);
                let mut max_h = opts.base_font_size * 1.5;
                for cell in row {
                    let wrapped = wrap_runs(cell, cell_avail, opts.base_font_size);
                    let h: f32 = wrapped.iter().map(|l| l.height).sum();
                    max_h = max_h.max(h);
                    wrow.push(wrapped);
                }
                row_heights.push(max_h + 8.0);
                body_wrapped.push(wrow);
            }

            out.push(LayoutBlock {
                space_before: 10.0,
                keep_with_next: false,
                item: LayoutItem::Table {
                    indent,
                    col_widths,
                    alignments: alignments.clone(),
                    headers: header_wrapped,
                    rows: body_wrapped,
                    row_heights,
                },
            });
        }
        DocBlock::ThematicBreak => {
            out.push(LayoutBlock {
                space_before: 10.0,
                keep_with_next: false,
                item: LayoutItem::ThematicBreak { height: 10.0 },
            });
        }
        DocBlock::Image { url, alt, .. } => {
            let (w, h) = image_dims(url, avail);
            out.push(LayoutBlock {
                space_before: 10.0,
                keep_with_next: false,
                item: LayoutItem::Image {
                    url: url.clone(),
                    alt: alt.clone(),
                    width: w,
                    height: h,
                },
            });
        }
        DocBlock::FootnoteDefinition { label, blocks } => {
            for (idx, child) in blocks.iter().enumerate() {
                let p = if idx == 0 { Some(format!("[{label}]: ")) } else { None };
                layout_block(
                    child,
                    indent + 12.0,
                    quote_depth,
                    p,
                    opts,
                    syntax_engine,
                    hl_budget,
                    image_dims,
                    mermaid_dims,
                    out,
                );
            }
        }
        DocBlock::Details { summary, blocks } => {
            out.push(LayoutBlock {
                space_before: 10.0,
                keep_with_next: true,
                item: LayoutItem::DetailsHeader {
                    summary: summary.clone(),
                    height: (opts.base_font_size * 1.6).ceil(),
                },
            });
            for child in blocks {
                layout_block(
                    child,
                    indent + 14.0,
                    quote_depth,
                    None,
                    opts,
                    syntax_engine,
                    hl_budget,
                    image_dims,
                    mermaid_dims,
                    out,
                );
            }
        }
        DocBlock::RawHtml(raw) => {
            let runs = vec![InlineRun {
                text: raw.clone(),
                style: InlineStyle { code: true, ..Default::default() },
            }];
            let lines = wrap_runs(&runs, avail, opts.base_font_size * 0.9);
            out.push(LayoutBlock {
                space_before: 6.0,
                keep_with_next: false,
                item: LayoutItem::RawHtml { lines },
            });
        }
    }
}

/// 문자의 대략적인 표시 폭 (한글/CJK 는 전각 1.0em, ASCII 는 약 0.56em)
fn approx_char_width(c: char, font_size: f32) -> f32 {
    if c.is_ascii() {
        font_size * 0.56
    } else {
        font_size * 0.98
    }
}

/// 인라인 런 목록을 폭 `max_width` 에 맞게 줄 나눔한다. (한글 음절 경계 + 영문 단어 경계 지원)
pub fn wrap_runs(runs: &[InlineRun], max_width: f32, font_size: f32) -> Vec<WrappedLine> {
    let line_height = (font_size * 1.48).ceil();
    let max_width = max_width.max(40.0);
    let mut lines: Vec<WrappedLine> = Vec::new();
    let mut cur_runs: Vec<InlineRun> = Vec::new();
    let mut cur_w = 0.0f32;

    let flush_line = |lines: &mut Vec<WrappedLine>, cur_runs: &mut Vec<InlineRun>, cur_w: &mut f32| {
        lines.push(WrappedLine {
            runs: std::mem::take(cur_runs),
            height: line_height,
        });
        *cur_w = 0.0;
    };

    // 런을 토큰(개행, 공백, 영문 단어, 한글/기타 1음절) 단위로 쪼개어 줄 나눔
    for run in runs {
        let mut token = String::new();
        let mut chars = run.text.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\n' {
                if !token.is_empty() {
                    push_token(&token, &run.style, font_size, max_width, &mut cur_runs, &mut cur_w, &mut lines, line_height);
                    token.clear();
                }
                flush_line(&mut lines, &mut cur_runs, &mut cur_w);
                continue;
            }
            if c.is_ascii_alphanumeric() || c == '_' {
                token.push(c);
                if chars.peek().is_some_and(|n| n.is_ascii_alphanumeric() || *n == '_') {
                    continue;
                }
                push_token(&token, &run.style, font_size, max_width, &mut cur_runs, &mut cur_w, &mut lines, line_height);
                token.clear();
            } else {
                if !token.is_empty() {
                    push_token(&token, &run.style, font_size, max_width, &mut cur_runs, &mut cur_w, &mut lines, line_height);
                    token.clear();
                }
                let mut single = [0u8; 4];
                let s = c.encode_utf8(&mut single);
                push_token(s, &run.style, font_size, max_width, &mut cur_runs, &mut cur_w, &mut lines, line_height);
            }
        }
        if !token.is_empty() {
            push_token(&token, &run.style, font_size, max_width, &mut cur_runs, &mut cur_w, &mut lines, line_height);
        }
    }

    if !cur_runs.is_empty() || lines.is_empty() {
        flush_line(&mut lines, &mut cur_runs, &mut cur_w);
    }
    lines
}

/// 단일 토큰을 현재 줄에 붙이거나 넘치면 다음 줄로 넘긴다.
#[allow(clippy::too_many_arguments)]
fn push_token(
    token: &str,
    style: &InlineStyle,
    font_size: f32,
    max_width: f32,
    cur_runs: &mut Vec<InlineRun>,
    cur_w: &mut f32,
    lines: &mut Vec<WrappedLine>,
    line_height: f32,
) {
    let w: f32 = token.chars().map(|c| approx_char_width(c, font_size)).sum();
    if *cur_w > 0.0 && *cur_w + w > max_width && !token.trim().is_empty() {
        lines.push(WrappedLine {
            runs: std::mem::take(cur_runs),
            height: line_height,
        });
        *cur_w = 0.0;
    }
    if *cur_w == 0.0 && token == " " {
        return;
    }
    if let Some(last) = cur_runs.last_mut()
        && &last.style == style
    {
        last.text.push_str(token);
    } else {
        cur_runs.push(InlineRun { text: token.to_string(), style: style.clone() });
    }
    *cur_w += w;
}

/// 디코딩된 로컬 이미지 캐시 항목 (RGBA8, 예산: `DocumentRender`)
#[derive(Clone)]
pub struct CachedImage {
    /// 픽셀 너비
    pub width: u32,
    /// 픽셀 높이
    pub height: u32,
    /// RGBA8 바이트
    pub rgba: Arc<Vec<u8>>,
}

/// 로컬 이미지 축소 디코딩 및 LRU 예산 캐시 (PLAN.md 5.4)
pub struct ImageCache {
    items: HashMap<(PathBuf, u32), CachedImage>,
    lru: VecDeque<(PathBuf, u32)>,
    budget: Arc<BudgetTracker>,
    reserved: u64,
}

impl Drop for ImageCache {
    fn drop(&mut self) {
        if self.reserved > 0 {
            self.budget.release(self.reserved);
            self.reserved = 0;
        }
    }
}

impl ImageCache {
    /// `BudgetKind::DocumentRender` 예산으로 이미지 캐시를 만든다.
    pub fn new(budget: Arc<BudgetTracker>) -> Self {
        ImageCache {
            items: HashMap::new(),
            lru: VecDeque::new(),
            budget,
            reserved: 0,
        }
    }

    /// 로컬 이미지를 읽어 최대 폭(`max_width_px`) 이하로 축소 디코딩한 뒤 캐시한다.
    pub fn load_local(&mut self, path: &Path, max_width_px: u32) -> Result<CachedImage, String> {
        let max_w = max_width_px.max(64);
        let key = (path.to_path_buf(), max_w);
        if let Some(found) = self.items.get(&key).cloned() {
            if let Some(pos) = self.lru.iter().position(|k| k == &key) {
                self.lru.remove(pos);
                self.lru.push_back(key);
            }
            return Ok(found);
        }

        let dyn_img = image::open(path).map_err(|e| format!("이미지 디코딩 실패: {e}"))?;
        let resized = if dyn_img.width() > max_w {
            let new_h = (dyn_img.height() as f64 * max_w as f64 / dyn_img.width() as f64).round().max(1.0) as u32;
            dyn_img.resize(max_w, new_h, image::imageops::FilterType::Triangle)
        } else {
            dyn_img
        };
        let rgba8 = resized.to_rgba8();
        let (width, height) = rgba8.dimensions();
        let bytes = rgba8.into_raw();
        let cost = bytes.len() as u64;
        let cached = CachedImage { width, height, rgba: Arc::new(bytes) };

        if cost <= self.budget.limit() {
            while !self.budget.try_reserve(cost) {
                let Some(old_key) = self.lru.pop_front() else { break };
                if let Some(old) = self.items.remove(&old_key) {
                    let rel = (old.rgba.len() as u64).min(self.reserved);
                    self.budget.release(rel);
                    self.reserved -= rel;
                }
            }
            self.reserved += cost;
            self.items.insert(key.clone(), cached.clone());
            self.lru.push_back(key);
        }

        Ok(cached)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_markdown;

    #[test]
    fn korean_paragraph_wraps_and_generates_print_metrics() {
        let md = "\
# 한글 제목

가나다라마바사아자차카타파하 가나다라마바사아자차카타파하 가나다라마바사아자차카타파하

```rust
fn main() {}
```
";
        let doc = parse_markdown(md);
        let engine = SyntaxEngine::new();
        let layout = layout_markdown(
            &doc,
            LayoutOptions { max_width: 240.0, base_font_size: 14.0 },
            &engine,
            &mut |_, w| (w.min(200.0), 100.0),
            &mut |_, w| (w.min(200.0), 120.0),
        );
        assert!(matches!(&layout.blocks[0].item, LayoutItem::Heading { .. }));
        assert!(layout.blocks[0].keep_with_next);
        if let LayoutItem::Paragraph { lines, .. } = &layout.blocks[1].item {
            assert!(lines.len() >= 2, "한글 문단이 폭에 맞게 줄 나눔되어야 함");
        } else {
            panic!("두 번째 블록은 문단이어야 함");
        }
        let metrics = layout.print_metrics();
        assert_eq!(metrics.len(), 3);
    }

    #[test]
    fn markdown_sql_code_block_is_syntax_highlighted() {
        let md = "```sql\nSELECT id, name FROM users WHERE active = TRUE;\n```\n";
        let doc = parse_markdown(md);
        let engine = SyntaxEngine::new();
        let layout = layout_markdown(
            &doc,
            LayoutOptions { max_width: 480.0, base_font_size: 14.0 },
            &engine,
            &mut |_, w| (w, 100.0),
            &mut |_, w| (w, 100.0),
        );
        if let LayoutItem::CodeBlock { lines, .. } = &layout.blocks[0].item {
            assert_eq!(lines.len(), 1);
            assert!(
                lines[0].spans.iter().any(|s| s.kind == mdx_syntax::TokenKind::Keyword),
                "Markdown SQL 코드 블록의 SELECT/FROM/WHERE 키워드가 강조되어야 함"
            );
        } else {
            panic!("첫 블록은 CodeBlock 이어야 함");
        }
    }

    #[test]
    fn image_cache_downscales_and_respects_budget() {
        let dir = std::env::temp_dir().join(format!("mdx_img_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let img_path = dir.join("wide.png");

        let img = image::RgbaImage::new(800, 400);
        img.save(&img_path).unwrap();

        let budget = Arc::new(BudgetTracker::new(BudgetKind::DocumentRender));
        let mut cache = ImageCache::new(Arc::clone(&budget));
        let loaded = cache.load_local(&img_path, 200).unwrap();
        assert_eq!(loaded.width, 200);
        assert_eq!(loaded.height, 100);
        assert_eq!(budget.used(), 200 * 100 * 4);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
