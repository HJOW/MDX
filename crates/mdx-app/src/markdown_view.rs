//! Markdown 문서 모드 뷰어 (PLAN.md Phase 5).
//!
//! - 편집 불가(읽기 전용), 모든 문단/제목/코드/표 텍스트는 선택 및 복사 가능(5.7)
//! - 텍스트 모드에서 수정 후 전환 시 즉시 재파싱/재배치(5.6)
//! - 로컬 이미지 축소 디코딩 + 원격 이미지 기본 차단(5.4, D-16)
//! - 외부 URL / 상대 .md 링크 / `#앵커` 이동(5.5)

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui;
use egui::{
    Color32, ColorImage, CornerRadius, FontId, RichText, ScrollArea, Stroke, TextureHandle, TextureOptions, Ui,
    Vec2, text::{LayoutJob, TextFormat},
};
use mdx_core::config::AppConfig;
use mdx_core::theme::{Theme, ThemeKind};
use mdx_markdown::{
    DocumentLayout, ImageCache, InlineRun, LayoutItem, LayoutOptions, WrappedLine, layout_markdown, parse_markdown,
};
use mdx_mermaid::{DiagramTheme, MermaidCache};
use mdx_syntax::SyntaxEngine;

use crate::document::DocumentTab;
use crate::fonts::to_color32;

/// 문서 모드에서 클릭한 링크 동작
#[derive(Clone, Debug)]
pub enum MarkdownAction {
    /// 외부 브라우저로 URL 열기
    OpenUrl(String),
    /// 에디터에서 상대 경로 Markdown 파일 열기 (선택적 `#앵커`)
    OpenRelativeMarkdown { path: PathBuf, anchor: Option<String> },
    /// 인쇄 / PDF 내보내기 등 알림
    Notify(String),
}

/// 문서 탭에 연결되는 Markdown 캐시 상태
#[derive(Default)]
pub struct MarkdownCache {
    /// 마지막 배치 시점의 버퍼 편집 세대
    pub generation: u64,
    /// 마지막 배치 시점의 문서 폭 (정수 반올림)
    pub width_key: u32,
    /// 마지막 배치 시점의 글꼴 크기 (정수 반올림)
    pub font_key: u32,
    /// 마지막 배치 시점의 테마 밝기
    pub theme_kind: Option<ThemeKind>,
    /// 배치 결과
    pub layout: Option<DocumentLayout>,
    /// 앵커 ID -> 스크롤 Y 위치 보정용 추적
    pub anchor_rects: HashMap<String, f32>,
    /// 다음 프레임에 이동할 앵커
    pub pending_anchor: Option<String>,
    /// GPU 텍스처 캐시 (로컬 이미지/Mermaid 래스터 공용)
    pub textures: HashMap<String, TextureHandle>,
}

/// 문서 모드 뷰를 그린다.
#[allow(clippy::too_many_arguments)]
pub fn show_markdown_view(
    ui: &mut Ui,
    doc: &mut DocumentTab,
    theme: &Theme,
    config: &AppConfig,
    syntax_engine: &SyntaxEngine,
    image_cache: &mut ImageCache,
    mermaid_cache: &mut MermaidCache,
) -> Option<MarkdownAction> {
    let mut action: Option<MarkdownAction> = None;
    let avail = ui.available_rect_before_wrap();
    let content_max_w = (avail.width() - 48.0).clamp(240.0, 920.0);
    let width_key = content_max_w.round() as u32;
    let font_key = config.font_size.round() as u32;
    let cur_gen = doc.buffer.generation();
    let diag_theme = match theme.kind {
        ThemeKind::Light => DiagramTheme::Light,
        ThemeKind::Dark => DiagramTheme::Dark,
    };

    // 내용/폭/글꼴/테마가 달라졌을 때만 다시 파싱 및 배치한다 (5.6)
    let needs_relayout = doc.md_cache.layout.is_none()
        || doc.md_cache.generation != cur_gen
        || doc.md_cache.width_key != width_key
        || doc.md_cache.font_key != font_key
        || doc.md_cache.theme_kind != Some(theme.kind);

    if needs_relayout {
        let source = doc.buffer.to_full_string().unwrap_or_default();
        let parsed = parse_markdown(&source);
        let base_dir = doc.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let allow_remote = config.allow_remote_images;

        let layout = layout_markdown(
            &parsed,
            LayoutOptions { max_width: content_max_w, base_font_size: config.font_size },
            syntax_engine,
            &mut |url, max_w| {
                resolve_image_dimensions(url, base_dir.as_deref(), max_w, allow_remote, image_cache)
            },
            &mut |code, max_w| match mermaid_cache.get_or_render(code, diag_theme, max_w) {
                Ok(rendered) => (rendered.raster.logical_width, rendered.raster.logical_height),
                Err(_) => (max_w.min(480.0), 120.0),
            },
        );
        doc.md_cache.layout = Some(layout);
        doc.md_cache.generation = cur_gen;
        doc.md_cache.width_key = width_key;
        doc.md_cache.font_key = font_key;
        doc.md_cache.theme_kind = Some(theme.kind);
    }

    let bg = to_color32(theme.ui.background);
    let fg = to_color32(theme.ui.foreground);
    let panel_bg = to_color32(theme.ui.panel_background);
    let border = to_color32(theme.ui.border);
    let accent = to_color32(theme.ui.accent);
    let link_color = to_color32(theme.syntax.link);
    let heading_color = to_color32(theme.syntax.heading);

    ui.painter().rect_filled(avail, CornerRadius::ZERO, bg);

    // 앵커 이동 요청이 있으면 스크롤 오프셋 적용
    let mut scroll = ScrollArea::vertical()
        .id_salt(("mdx_md_scroll", doc.id))
        .auto_shrink([false, false]);
    if let Some(target_anchor) = doc.md_cache.pending_anchor.take()
        && let Some(&y) = doc.md_cache.anchor_rects.get(&target_anchor)
    {
        scroll = scroll.vertical_scroll_offset((y - 16.0).max(0.0));
    }

    let base_dir = doc.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    let mut next_anchor_jump: Option<String> = None;

    scroll.show(ui, |ui| {
        let side_pad = ((avail.width() - content_max_w) * 0.5).max(16.0);
        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: side_pad as i8,
                right: side_pad as i8,
                top: 18,
                bottom: 28,
            })
            .show(ui, |ui| {
                ui.set_max_width(content_max_w);
                let top_origin_y = ui.min_rect().top();
                doc.md_cache.anchor_rects.clear();

                let Some(layout) = doc.md_cache.layout.clone() else { return };

                // 배치된 블록을 순서대로 그린다 (모든 텍스트는 selectable)
                for (block_idx, block) in layout.blocks.iter().enumerate() {
                    if block_idx > 0 && block.space_before > 0.0 {
                        ui.add_space(block.space_before);
                    }
                    match &block.item {
                        LayoutItem::Heading { level, anchor, font_size, lines } => {
                            let y_rel = (ui.cursor().top() - top_origin_y).max(0.0);
                            doc.md_cache.anchor_rects.insert(anchor.clone(), y_rel);
                            draw_wrapped_lines(
                                ui,
                                lines,
                                *font_size,
                                true,
                                heading_color,
                                link_color,
                                panel_bg,
                                base_dir.as_deref(),
                                &mut next_anchor_jump,
                                &mut action,
                            );
                            if *level <= 2 {
                                ui.separator();
                            }
                        }
                        LayoutItem::Paragraph { indent, quote_depth, prefix, lines } => {
                            ui.horizontal(|ui| {
                                if *indent > 0.0 {
                                    ui.add_space(*indent);
                                }
                                if *quote_depth > 0 {
                                    let rect = ui.allocate_space(Vec2::new(4.0, (lines.len() as f32 * config.font_size * 1.45).max(18.0))).1;
                                    ui.painter().rect_filled(rect, CornerRadius::ZERO, accent);
                                    ui.add_space(8.0);
                                }
                                ui.vertical(|ui| {
                                    if let Some(pref) = prefix {
                                        let mut merged = lines.clone();
                                        if let Some(first) = merged.first_mut() {
                                            first.runs.insert(
                                                0,
                                                InlineRun {
                                                    text: pref.clone(),
                                                    style: Default::default(),
                                                },
                                            );
                                        }
                                        draw_wrapped_lines(
                                            ui,
                                            &merged,
                                            config.font_size,
                                            false,
                                            fg,
                                            link_color,
                                            panel_bg,
                                            base_dir.as_deref(),
                                            &mut next_anchor_jump,
                                            &mut action,
                                        );
                                    } else {
                                        draw_wrapped_lines(
                                            ui,
                                            lines,
                                            config.font_size,
                                            false,
                                            fg,
                                            link_color,
                                            panel_bg,
                                            base_dir.as_deref(),
                                            &mut next_anchor_jump,
                                            &mut action,
                                        );
                                    }
                                });
                            });
                        }
                        LayoutItem::CodeBlock { language, indent, lines } => {
                            ui.horizontal(|ui| {
                                if *indent > 0.0 {
                                    ui.add_space(*indent);
                                }
                                egui::Frame::NONE
                                    .fill(panel_bg)
                                    .stroke(Stroke::new(1.0, border))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.set_min_width((content_max_w - *indent - 24.0).max(120.0));
                                        if let Some(lang) = language {
                                            ui.small(RichText::new(lang).color(to_color32(theme.ui.gutter_foreground)));
                                        }
                                        let mono = FontId::monospace((config.font_size * 0.92).max(10.0));
                                        let mut job = LayoutJob::default();
                                        for (li, line) in lines.iter().enumerate() {
                                            if li > 0 {
                                                job.append("\n", 0.0, TextFormat::simple(mono.clone(), fg));
                                            }
                                            if line.spans.is_empty() {
                                                job.append(&line.text, 0.0, TextFormat::simple(mono.clone(), fg));
                                            } else {
                                                let mut cur = 0usize;
                                                for sp in &line.spans {
                                                    let s = sp.range.start.clamp(cur, line.text.len());
                                                    let e = sp.range.end.clamp(s, line.text.len());
                                                    if s > cur {
                                                        job.append(&line.text[cur..s], 0.0, TextFormat::simple(mono.clone(), fg));
                                                    }
                                                    if e > s {
                                                        let c = to_color32(theme.token_color(sp.kind));
                                                        job.append(&line.text[s..e], 0.0, TextFormat::simple(mono.clone(), c));
                                                    }
                                                    cur = e;
                                                }
                                                if cur < line.text.len() {
                                                    job.append(&line.text[cur..], 0.0, TextFormat::simple(mono.clone(), fg));
                                                }
                                            }
                                        }
                                        ui.add(egui::Label::new(job).selectable(true));
                                    });
                            });
                        }
                        LayoutItem::Mermaid { source, width, .. } => {
                            match mermaid_cache.get_or_render(source, diag_theme, *width) {
                                Ok(rendered) => {
                                    use std::hash::{Hash, Hasher};
                                    let mut hasher = std::collections::hash_map::DefaultHasher::new();
                                    source.hash(&mut hasher);
                                    let tex_key = format!(
                                        "mmd:{:x}:{:?}:{}",
                                        hasher.finish(),
                                        diag_theme,
                                        rendered.raster.width
                                    );
                                    let tex = doc
                                        .md_cache
                                        .textures
                                        .entry(tex_key.clone())
                                        .or_insert_with(|| {
                                            let ci = ColorImage::from_rgba_unmultiplied(
                                                [rendered.raster.width as usize, rendered.raster.height as usize],
                                                &rendered.raster.rgba,
                                            );
                                            ui.ctx().load_texture(tex_key, ci, TextureOptions::LINEAR)
                                        })
                                        .clone();
                                    ui.image((
                                        tex.id(),
                                        Vec2::new(rendered.raster.logical_width, rendered.raster.logical_height),
                                    ));
                                }
                                Err(err_msg) => {
                                    egui::Frame::NONE
                                        .fill(panel_bg)
                                        .stroke(Stroke::new(1.0, Color32::from_rgb(210, 90, 90)))
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(egui::Margin::same(10))
                                        .show(ui, |ui| {
                                            ui.colored_label(
                                                Color32::from_rgb(230, 110, 110),
                                                format!("Mermaid 렌더링 오류: {err_msg}"),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(source)
                                                        .font(FontId::monospace(config.font_size * 0.9))
                                                        .color(fg),
                                                )
                                                .selectable(true),
                                            );
                                        });
                                }
                            }
                        }
                        LayoutItem::Table { indent, col_widths, headers, rows, .. } => {
                            ui.horizontal(|ui| {
                                if *indent > 0.0 {
                                    ui.add_space(*indent);
                                }
                                egui::Frame::NONE
                                    .stroke(Stroke::new(1.0, border))
                                    .show(ui, |ui| {
                                        egui::Grid::new(("md_tbl", doc.id, block_idx))
                                            .striped(true)
                                            .spacing([12.0, 6.0])
                                            .show(ui, |ui| {
                                                for (ci, cell) in headers.iter().enumerate() {
                                                    let cw = col_widths.get(ci).copied().unwrap_or(120.0);
                                                    ui.allocate_ui(Vec2::new(cw, 0.0), |ui| {
                                                        draw_wrapped_lines(
                                                            ui,
                                                            cell,
                                                            config.font_size,
                                                            true,
                                                            fg,
                                                            link_color,
                                                            panel_bg,
                                                            base_dir.as_deref(),
                                                            &mut next_anchor_jump,
                                                            &mut action,
                                                        );
                                                    });
                                                }
                                                ui.end_row();
                                                for row in rows {
                                                    for (ci, cell) in row.iter().enumerate() {
                                                        let cw = col_widths.get(ci).copied().unwrap_or(120.0);
                                                        ui.allocate_ui(Vec2::new(cw, 0.0), |ui| {
                                                            draw_wrapped_lines(
                                                                ui,
                                                                cell,
                                                                config.font_size,
                                                                false,
                                                                fg,
                                                                link_color,
                                                                panel_bg,
                                                                base_dir.as_deref(),
                                                                &mut next_anchor_jump,
                                                                &mut action,
                                                            );
                                                        });
                                                    }
                                                    ui.end_row();
                                                }
                                            });
                                    });
                            });
                        }
                        LayoutItem::ThematicBreak { .. } => {
                            ui.separator();
                        }
                        LayoutItem::Image { url, alt, width, height } => {
                            let is_remote = url.starts_with("http://") || url.starts_with("https://");
                            if is_remote && !config.allow_remote_images {
                                ui.small(RichText::new(format!("[원격 이미지 차단됨: {url}] ({alt})")).color(fg));
                            } else if let Some(tex) = ensure_local_image_texture(
                                ui.ctx(),
                                url,
                                base_dir.as_deref(),
                                *width as u32,
                                image_cache,
                                &mut doc.md_cache.textures,
                            ) {
                                ui.image((tex.id(), Vec2::new(*width, *height)));
                            } else {
                                ui.small(RichText::new(format!("[이미지: {alt} ({url})]")).color(fg));
                            }
                        }
                        LayoutItem::DetailsHeader { summary, .. } => {
                            ui.label(RichText::new(format!("▸ {summary}")).strong().color(accent));
                        }
                        LayoutItem::RawHtml { lines } => {
                            draw_wrapped_lines(
                                ui,
                                lines,
                                config.font_size * 0.9,
                                false,
                                to_color32(theme.ui.gutter_foreground),
                                link_color,
                                panel_bg,
                                base_dir.as_deref(),
                                &mut next_anchor_jump,
                                &mut action,
                            );
                        }
                    }
                }
            });
    });

    if let Some(a) = next_anchor_jump {
        doc.md_cache.pending_anchor = Some(a);
    }
    action
}

/// 줄 나눔된 인라인 런 목록을 선택/링크 가능한 형태로 그린다.
#[allow(clippy::too_many_arguments)]
fn draw_wrapped_lines(
    ui: &mut Ui,
    lines: &[WrappedLine],
    font_size: f32,
    force_bold: bool,
    fg: Color32,
    link_color: Color32,
    code_bg: Color32,
    base_dir: Option<&Path>,
    anchor_jump: &mut Option<String>,
    action: &mut Option<MarkdownAction>,
) {
    let has_links = lines.iter().any(|l| l.runs.iter().any(|r| r.style.link.is_some()));
    if !has_links {
        let mut job = LayoutJob::default();
        for (li, line) in lines.iter().enumerate() {
            if li > 0 {
                job.append("\n", 0.0, TextFormat::simple(FontId::proportional(font_size), fg));
            }
            for run in &line.runs {
                let fmt = text_format_for(&run.style, font_size, force_bold, fg, link_color, code_bg);
                job.append(&run.text, 0.0, fmt);
            }
        }
        ui.add(egui::Label::new(job).selectable(true));
        return;
    }

    // 링크가 포함된 줄은 클릭 가능 링크와 일반 텍스트를 함께 배치한다
    ui.vertical(|ui| {
        for line in lines {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for run in &line.runs {
                    if let Some(dest) = &run.style.link {
                        let rich = RichText::new(&run.text).size(font_size).color(link_color).underline();
                        if ui.link(rich).clicked() {
                            resolve_link_click(dest, base_dir, anchor_jump, action);
                        }
                    } else {
                        let mut job = LayoutJob::default();
                        job.append(
                            &run.text,
                            0.0,
                            text_format_for(&run.style, font_size, force_bold, fg, link_color, code_bg),
                        );
                        ui.add(egui::Label::new(job).selectable(true));
                    }
                }
            });
        }
    });
}

/// 인라인 서식 -> `egui::TextFormat`
fn text_format_for(
    style: &mdx_markdown::InlineStyle,
    font_size: f32,
    force_bold: bool,
    fg: Color32,
    link_color: Color32,
    code_bg: Color32,
) -> TextFormat {
    let size = if style.subscript || style.superscript {
        (font_size * 0.78).max(9.0)
    } else if style.code || style.kbd {
        (font_size * 0.92).max(10.0)
    } else {
        font_size
    };
    let family = if style.code || style.kbd {
        egui::FontFamily::Monospace
    } else {
        egui::FontFamily::Proportional
    };
    let color = if style.link.is_some() { link_color } else { fg };
    let mut fmt = TextFormat::simple(FontId::new(size, family), color);
    fmt.italics = style.italic;
    fmt.strikethrough = if style.strikethrough { Stroke::new(1.0, color) } else { Stroke::NONE };
    fmt.underline = if style.link.is_some() { Stroke::new(1.0, link_color) } else { Stroke::NONE };
    if style.code || style.kbd {
        fmt.background = code_bg;
    }
    if style.bold || force_bold {
        fmt.extra_letter_spacing = 0.2;
    }
    fmt
}

/// 링크 클릭 시 외부 브라우저 / 상대 `.md` 파일 / `#앵커` 이동 분기 (5.5)
fn resolve_link_click(
    dest: &str,
    base_dir: Option<&Path>,
    anchor_jump: &mut Option<String>,
    action: &mut Option<MarkdownAction>,
) {
    let trimmed = dest.trim();
    if let Some(anchor) = trimmed.strip_prefix('#') {
        *anchor_jump = Some(anchor.to_string());
        return;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:") {
        *action = Some(MarkdownAction::OpenUrl(trimmed.to_string()));
        return;
    }
    let (rel_part, anchor_part) = match trimmed.split_once('#') {
        Some((p, a)) => (p, Some(a.to_string())),
        None => (trimmed, None),
    };
    let target = match base_dir {
        Some(dir) => dir.join(rel_part),
        None => PathBuf::from(rel_part),
    };
    if target.is_file() {
        *action = Some(MarkdownAction::OpenRelativeMarkdown {
            path: target,
            anchor: anchor_part,
        });
    } else {
        *action = Some(MarkdownAction::Notify(format!("링크 대상 파일을 찾을 수 없습니다: {trimmed}")));
    }
}

/// 이미지 표시 치수를 계산한다. (로컬 파일 축소 디코딩)
fn resolve_image_dimensions(
    url: &str,
    base_dir: Option<&Path>,
    max_width: f32,
    allow_remote: bool,
    image_cache: &mut ImageCache,
) -> (f32, f32) {
    if url.starts_with("http://") || url.starts_with("https://") {
        return if allow_remote { (max_width.min(320.0), 180.0) } else { (max_width.min(280.0), 28.0) };
    }
    let path = match base_dir {
        Some(dir) => dir.join(url),
        None => PathBuf::from(url),
    };
    if let Ok(img) = image_cache.load_local(&path, max_width as u32) {
        let w = (img.width as f32).min(max_width);
        let h = img.height as f32 * (w / img.width.max(1) as f32);
        (w, h)
    } else {
        (max_width.min(280.0), 32.0)
    }
}

/// 로컬 이미지를 egui `TextureHandle` 로 캐싱해 반환한다.
fn ensure_local_image_texture(
    ctx: &egui::Context,
    url: &str,
    base_dir: Option<&Path>,
    max_width: u32,
    image_cache: &mut ImageCache,
    textures: &mut HashMap<String, TextureHandle>,
) -> Option<TextureHandle> {
    let key = format!("img:{url}:{max_width}");
    if let Some(t) = textures.get(&key) {
        return Some(t.clone());
    }
    let path = match base_dir {
        Some(dir) => dir.join(url),
        None => PathBuf::from(url),
    };
    let loaded = image_cache.load_local(&path, max_width).ok()?;
    let color_img = ColorImage::from_rgba_unmultiplied(
        [loaded.width as usize, loaded.height as usize],
        &loaded.rgba,
    );
    let tex = ctx.load_texture(key.clone(), color_img, TextureOptions::LINEAR);
    textures.insert(key, tex.clone());
    Some(tex)
}
