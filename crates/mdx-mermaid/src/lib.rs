//! # mdx-mermaid
//!
//! Markdown 의 ```mermaid 코드 블록을 순수 Rust 로 SVG/래스터 도표로 렌더링한다.
//!
//! - 평가 및 채택 (PLAN.md 6.1 / D-03): `mermaid-rs-renderer` (MIT, 23종 도표, 순수 Rust) + `resvg 0.50`
//! - (원문 해시, 테마, 폭) 키 기반 LRU 캐시 및 `BudgetKind::Mermaid`(32MB) 예산 관리 (6.3)
//! - 문법 오류 또는 미지원 도표는 원문 코드 블록 + 오류 메시지 표시용 오류 반환 (6.4)
//! - 밝은/어두운 테마 색상 자동 적용 (6.5)

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, VecDeque};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, OnceLock};

use mdx_core::memory::{BudgetKind, BudgetTracker};
use mermaid_rs_renderer::{LayoutConfig, RenderOptions, Theme as MmdTheme, render_with_options};
use resvg::{tiny_skia, usvg};
use thiserror::Error;

/// 한 번에 래스터화할 최대 픽셀 변 길이 (과도한 메모리 사용 방지)
const MAX_RASTER_DIM_PX: u32 = 2400;

/// 도표 종류 (Mermaid 첫 키워드 기준)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiagramKind {
    /// flowchart / graph
    Flowchart,
    /// sequenceDiagram
    Sequence,
    /// classDiagram
    Class,
    /// stateDiagram / stateDiagram-v2
    State,
    /// erDiagram
    EntityRelationship,
    /// gantt
    Gantt,
    /// pie
    Pie,
    /// journey
    Journey,
    /// gitGraph
    GitGraph,
    /// mindmap
    Mindmap,
    /// timeline
    Timeline,
    /// 그 외 (quadrantChart, xychart-beta, block-beta 등)
    Other,
}

/// 도표 색상 테마
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiagramTheme {
    /// 밝은 테마
    Light,
    /// 어두운 테마
    Dark,
}

/// 렌더링 오류
#[derive(Debug, Error)]
pub enum DiagramError {
    /// Mermaid 문법 오류
    #[error("Mermaid 문법 오류: {0}")]
    Syntax(String),
    /// 아직 지원하지 않는 도표 종류
    #[error("지원하지 않는 도표 종류: {0}")]
    Unsupported(String),
    /// 렌더러 내부 오류
    #[error("도표 렌더링 실패: {0}")]
    Render(String),
}

/// 도표 렌더러 인터페이스
pub trait DiagramRenderer {
    /// Mermaid 원문을 SVG 문자열로 렌더링한다.
    fn render_svg(&self, source: &str, theme: DiagramTheme) -> Result<String, DiagramError>;
}

/// `mermaid-rs-renderer` 기반 순수 Rust 도표 렌더러 (PLAN.md 6.2)
#[derive(Default, Clone, Copy, Debug)]
pub struct PureRustMermaidRenderer;

impl DiagramRenderer for PureRustMermaidRenderer {
    fn render_svg(&self, source: &str, theme: DiagramTheme) -> Result<String, DiagramError> {
        if detect_kind(source).is_none() {
            return Err(DiagramError::Syntax("빈 Mermaid 블록입니다".into()));
        }
        let opts = RenderOptions {
            theme: build_mmd_theme(theme),
            layout: LayoutConfig::default(),
        };
        let svg = render_with_options(source, opts).map_err(|e| DiagramError::Render(e.to_string()))?;
        if !svg.contains("<svg") {
            return Err(DiagramError::Unsupported("유효한 SVG 를 생성하지 못했습니다".into()));
        }
        Ok(svg)
    }
}

/// 밝은/어두운 테마에 맞는 Mermaid 색상표를 만든다. (PLAN.md 6.5)
fn build_mmd_theme(theme: DiagramTheme) -> MmdTheme {
    let korean_font_stack = "'Malgun Gothic', 'Apple SD Gothic Neo', 'Noto Sans CJK KR', 'NanumGothic', sans-serif";
    match theme {
        DiagramTheme::Light => {
            let mut t = MmdTheme::modern();
            t.font_family = korean_font_stack.to_string();
            t.background = "#FFFFFF".to_string();
            t
        }
        DiagramTheme::Dark => {
            let mut t = MmdTheme::modern();
            t.font_family = korean_font_stack.to_string();
            t.background = "#1E1E1E".to_string();
            t.primary_color = "#264F78".to_string();
            t.primary_text_color = "#E6EDF3".to_string();
            t.primary_border_color = "#3794FF".to_string();
            t.secondary_color = "#2D2D30".to_string();
            t.tertiary_color = "#252526".to_string();
            t.line_color = "#8B949E".to_string();
            t.text_color = "#D4D4D4".to_string();
            t.edge_label_background = "#252526".to_string();
            t.cluster_background = "#252526".to_string();
            t.cluster_border = "#3C3C3C".to_string();
            t.sequence_actor_fill = "#2D2D30".to_string();
            t.sequence_actor_border = "#3794FF".to_string();
            t.sequence_actor_line = "#8B949E".to_string();
            t.sequence_note_fill = "#3A3320".to_string();
            t.sequence_note_border = "#E2C08D".to_string();
            t
        }
    }
}

/// 시스템 폰트 DB (1회만 초기화해 메모리/시간 절약)
fn shared_fontdb() -> &'static Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(db)
    })
}

/// 래스터화된 도표 결과 (RGBA8 비선형 sRGB, 비선행 곱)
#[derive(Clone, Debug)]
pub struct RasterizedDiagram {
    /// 픽셀 너비
    pub width: u32,
    /// 픽셀 높이
    pub height: u32,
    /// 논리 너비 (pt)
    pub logical_width: f32,
    /// 논리 높이 (pt)
    pub logical_height: f32,
    /// RGBA8 바이트 (unmultiplied)
    pub rgba: Arc<Vec<u8>>,
}

/// SVG 문자열을 `resvg` 로 래스터화한다.
pub fn rasterize_svg(svg: &str, max_width: f32) -> Result<RasterizedDiagram, DiagramError> {
    let opt = usvg::Options {
        fontdb: Arc::clone(shared_fontdb()),
        ..Default::default()
    };
    let tree = usvg::Tree::from_str(svg, &opt).map_err(|e| DiagramError::Render(format!("SVG 파싱 실패: {e}")))?;

    let sz = tree.size();
    let svg_w = sz.width().max(1.0);
    let svg_h = sz.height().max(1.0);
    let fit_scale = (max_width.max(64.0) / svg_w).min(1.5);
    let logical_w = (svg_w * fit_scale).max(1.0);
    let logical_h = (svg_h * fit_scale).max(1.0);

    // 2배 슈퍼샘플링으로 선명도 확보하되 최대 변 길이 제한
    let raw_px_w = (logical_w * 1.5).round().max(1.0) as u32;
    let raw_px_h = (logical_h * 1.5).round().max(1.0) as u32;
    let clamp_ratio = if raw_px_w.max(raw_px_h) > MAX_RASTER_DIM_PX {
        MAX_RASTER_DIM_PX as f32 / raw_px_w.max(raw_px_h) as f32
    } else {
        1.0
    };
    let px_w = ((raw_px_w as f32 * clamp_ratio).round().max(1.0)) as u32;
    let px_h = ((raw_px_h as f32 * clamp_ratio).round().max(1.0)) as u32;

    let mut pixmap = tiny_skia::Pixmap::new(px_w, px_h)
        .ok_or_else(|| DiagramError::Render("픽스맵 할당 실패".into()))?;
    let sx = px_w as f32 / svg_w;
    let sy = px_h as f32 / svg_h;
    resvg::render(&tree, tiny_skia::Transform::from_scale(sx, sy), &mut pixmap.as_mut());

    // tiny_skia 의 premultiplied RGBA 를 일반 RGBA 로 복원
    let mut unmult = pixmap.take();
    for px in unmult.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = a as f32 / 255.0;
            px[0] = ((px[0] as f32 / af).round().min(255.0)) as u8;
            px[1] = ((px[1] as f32 / af).round().min(255.0)) as u8;
            px[2] = ((px[2] as f32 / af).round().min(255.0)) as u8;
        }
    }

    Ok(RasterizedDiagram {
        width: px_w,
        height: px_h,
        logical_width: logical_w,
        logical_height: logical_h,
        rgba: Arc::new(unmult),
    })
}

/// 캐시된 Mermaid 렌더링 결과 (SVG + 래스터)
#[derive(Clone)]
pub struct CachedMermaid {
    /// 생성된 SVG (인쇄 PDF 벡터 출력 공용)
    pub svg: String,
    /// 화면용 래스터화 결과
    pub raster: RasterizedDiagram,
}

/// 캐시 키: (원문 해시, 테마, 양자화 폭)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct CacheKey {
    hash: u64,
    theme: DiagramTheme,
    width_px: u32,
}

/// Mermaid 렌더링 결과 LRU 캐시 (`BudgetKind::Mermaid`, 32MB) (PLAN.md 6.3)
pub struct MermaidCache {
    renderer: PureRustMermaidRenderer,
    entries: HashMap<CacheKey, Result<Arc<CachedMermaid>, String>>,
    lru: VecDeque<CacheKey>,
    budget: Arc<BudgetTracker>,
    reserved: u64,
}

impl Drop for MermaidCache {
    fn drop(&mut self) {
        if self.reserved > 0 {
            self.budget.release(self.reserved);
            self.reserved = 0;
        }
    }
}

impl MermaidCache {
    /// 기본 `BudgetKind::Mermaid` 예산(32MB)으로 캐시를 만든다.
    pub fn new(budget: Arc<BudgetTracker>) -> Self {
        MermaidCache {
            renderer: PureRustMermaidRenderer,
            entries: HashMap::new(),
            lru: VecDeque::new(),
            budget,
            reserved: 0,
        }
    }

    /// 원문·테마·폭에 대한 렌더링 결과를 반환한다. (오류 결과도 캐시해 매 프레임 재시도 방지)
    pub fn get_or_render(&mut self, source: &str, theme: DiagramTheme, max_width: f32) -> Result<Arc<CachedMermaid>, String> {
        let mut hasher = DefaultHasher::new();
        source.hash(&mut hasher);
        let key = CacheKey {
            hash: hasher.finish(),
            theme,
            width_px: (max_width.max(64.0) / 16.0).round() as u32 * 16,
        };

        if let Some(found) = self.entries.get(&key).cloned() {
            if let Some(pos) = self.lru.iter().position(|k| k == &key) {
                self.lru.remove(pos);
                self.lru.push_back(key);
            }
            return found;
        }

        let res = self
            .renderer
            .render_svg(source, theme)
            .and_then(|svg| {
                let raster = rasterize_svg(&svg, max_width)?;
                Ok(Arc::new(CachedMermaid { svg, raster }))
            })
            .map_err(|e| e.to_string());

        let cost = match &res {
            Ok(item) => (item.svg.len() + item.raster.rgba.len() + 128) as u64,
            Err(e) => (e.len() + 64) as u64,
        };

        if cost <= self.budget.limit() {
            while !self.budget.try_reserve(cost) {
                let Some(old_key) = self.lru.pop_front() else { break };
                if let Some(old_val) = self.entries.remove(&old_key) {
                    let old_cost = match &old_val {
                        Ok(item) => (item.svg.len() + item.raster.rgba.len() + 128) as u64,
                        Err(e) => (e.len() + 64) as u64,
                    }
                    .min(self.reserved);
                    self.budget.release(old_cost);
                    self.reserved -= old_cost;
                }
            }
            self.reserved += cost;
            self.entries.insert(key, res.clone());
            self.lru.push_back(key);
        }

        res
    }
}

/// 기본 `BudgetKind::Mermaid` 추적기 생성 도우미
pub fn new_mermaid_budget() -> Arc<BudgetTracker> {
    Arc::new(BudgetTracker::new(BudgetKind::Mermaid))
}

/// 원문 첫 의미 있는 줄의 키워드로 도표 종류를 판별한다.
/// 주석(`%%`)과 front matter(`---` 블록)는 건너뛴다.
pub fn detect_kind(source: &str) -> Option<DiagramKind> {
    let mut in_front_matter = false;
    // 의미 있는 첫 줄을 찾을 때까지 반복
    for (i, raw) in source.lines().enumerate() {
        let line = raw.trim();
        if i == 0 && line == "---" {
            in_front_matter = true;
            continue;
        }
        if in_front_matter {
            if line == "---" {
                in_front_matter = false;
            }
            continue;
        }
        if line.is_empty() || line.starts_with("%%") {
            continue;
        }
        let keyword = line.split_whitespace().next().unwrap_or("");
        return Some(match keyword {
            "flowchart" | "graph" => DiagramKind::Flowchart,
            "sequenceDiagram" => DiagramKind::Sequence,
            "classDiagram" | "classDiagram-v2" => DiagramKind::Class,
            "stateDiagram" | "stateDiagram-v2" => DiagramKind::State,
            "erDiagram" => DiagramKind::EntityRelationship,
            "gantt" => DiagramKind::Gantt,
            "pie" => DiagramKind::Pie,
            "journey" => DiagramKind::Journey,
            "gitGraph" => DiagramKind::GitGraph,
            "mindmap" => DiagramKind::Mindmap,
            "timeline" => DiagramKind::Timeline,
            _ => DiagramKind::Other,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_diagram_kinds() {
        assert_eq!(detect_kind("graph TD\n A-->B"), Some(DiagramKind::Flowchart));
        assert_eq!(detect_kind("%% 주석\n\nsequenceDiagram\n A->>B: hi"), Some(DiagramKind::Sequence));
        assert_eq!(detect_kind("---\ntitle: x\n---\npie\n \"a\": 1"), Some(DiagramKind::Pie));
        assert_eq!(detect_kind("xychart-beta"), Some(DiagramKind::Other));
        assert_eq!(detect_kind("  \n"), None);
    }

    #[test]
    fn renders_flowchart_and_sequence_to_svg_and_raster() {
        let mut cache = MermaidCache::new(new_mermaid_budget());
        let flow = cache
            .get_or_render("flowchart LR\n  A[시작] --> B[완료]", DiagramTheme::Light, 500.0)
            .unwrap();
        assert!(flow.svg.contains("<svg"));
        assert!(flow.raster.width > 0 && flow.raster.height > 0);

        let seq = cache
            .get_or_render("sequenceDiagram\n  Alice->>Bob: 안녕", DiagramTheme::Dark, 500.0)
            .unwrap();
        assert!(seq.svg.contains("#1E1E1E"));
    }

    #[test]
    fn invalid_diagram_returns_error_for_fallback() {
        let mut cache = MermaidCache::new(new_mermaid_budget());
        let err = cache.get_or_render("   \n", DiagramTheme::Light, 400.0);
        assert!(err.is_err());
    }
}
