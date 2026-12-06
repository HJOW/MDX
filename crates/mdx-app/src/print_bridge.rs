//! 문서 배치 → A4 페이지 분할 → 인쇄 미리보기 / PDF / 프린터 출력 연결 (PLAN.md Phase 7).
//!
//! 어두운 테마를 사용 중이어도 인쇄/PDF 출력은 항상 흰 바탕([`Theme::builtin_light`], [`DiagramTheme::Light`]) 을 사용한다. (7.7)

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use eframe::egui;
use egui::{Color32, ColorImage, CornerRadius, FontId, Pos2, Rect, RichText, Stroke, TextureHandle, TextureOptions, Ui, Vec2};
use image::ImageEncoder;
use mdx_core::theme::Theme;
use mdx_markdown::{ImageCache, LayoutBlock, LayoutItem, LayoutOptions, layout_markdown, parse_markdown};
use mdx_mermaid::{DiagramTheme, MermaidCache};
use mdx_print::page::{PageSetup, mm_to_pt};
use mdx_print::paginate::{BlockMetrics, PaginateOptions, paginate};
use mdx_print::pdf::PdfPrintBackend;
use mdx_print::printer;
use mdx_print::scene::{PrintColor, PrintDrawCmd, PrintPage};
use mdx_syntax::SyntaxEngine;

use crate::document::DocumentTab;

/// 인쇄 미리보기 창 상태
#[derive(Default)]
pub struct PrintPreviewState {
    /// 미리보기 창 열림 여부
    pub open: bool,
    /// 대상 문서 제목
    pub title: String,
    /// A4 페이지 설정
    pub setup: PageSetup,
    /// 분할 완료된 페이지 목록
    pub pages: Vec<PrintPage>,
    /// 현재 보고 있는 페이지 (0부터)
    pub current_page: usize,
    /// Linux CUPS 프린터 목록 / 선택 / 매수
    pub linux_printers: Vec<String>,
    pub selected_printer: Option<String>,
    pub copies: u32,
    /// 미리보기 내 이미지/Mermaid 텍스처 캐시
    pub textures: HashMap<usize, TextureHandle>,
}

impl PrintPreviewState {
    /// 미리보기 초기화 (복사 매수 기본 1)
    pub fn reset_for(&mut self, title: String, setup: PageSetup, pages: Vec<PrintPage>) {
        self.open = true;
        self.title = title;
        self.setup = setup;
        self.pages = pages;
        self.current_page = 0;
        self.copies = 1;
        self.textures.clear();
        self.linux_printers = printer::list_printers();
        if self.selected_printer.is_none() {
            self.selected_printer = self.linux_printers.first().cloned();
        }
    }
}

/// 현재 문서를 A4 본문 폭으로 배치한 뒤 `mdx_print::paginate` 로 페이지 분할하여 [`PrintPage`] 목록을 생성한다. (7.2, 7.7)
pub fn build_print_pages(
    doc: &DocumentTab,
    syntax_engine: &SyntaxEngine,
    image_cache: &mut ImageCache,
    mermaid_cache: &mut MermaidCache,
) -> (PageSetup, Vec<PrintPage>) {
    let setup = PageSetup::a4();
    let content_w = setup.content_width_pt();
    let content_h = setup.content_height_pt();
    let margin_x = mm_to_pt(setup.margins.left);
    let margin_y = mm_to_pt(setup.margins.top);
    let light = Theme::builtin_light();
    let base_font_size = 10.5f32;

    let text = doc.buffer.to_full_string().unwrap_or_default();
    if !doc.supports_markdown_modes() {
        return build_plain_text_print_pages(&text, setup, &light, base_font_size);
    }

    let parsed = parse_markdown(&text);
    let base_dir = doc.path.as_deref().and_then(Path::parent);
    let mut img_assets: HashMap<String, Arc<Vec<u8>>> = HashMap::new();
    let mut mmd_assets: HashMap<String, Arc<Vec<u8>>> = HashMap::new();

    let layout = layout_markdown(
        &parsed,
        LayoutOptions { max_width: content_w, base_font_size },
        syntax_engine,
        &mut |url, max_w| {
            if url.starts_with("http://") || url.starts_with("https://") {
                return (max_w.min(240.0), 22.0);
            }
            let p = base_dir.map(|d| d.join(url)).unwrap_or_else(|| url.into());
            if let Ok(img) = image_cache.load_local(&p, (max_w * 2.0) as u32) {
                if let Some(png) = encode_rgba_png(img.width, img.height, &img.rgba) {
                    img_assets.insert(format!("img:{url}"), Arc::new(png));
                }
                let w = (img.width as f32 * 0.5).min(max_w);
                let h = img.height as f32 * 0.5 * (w / (img.width.max(1) as f32 * 0.5));
                (w, h)
            } else {
                (max_w.min(240.0), 22.0)
            }
        },
        &mut |code, max_w| match mermaid_cache.get_or_render(code, DiagramTheme::Light, max_w) {
            Ok(rendered) => {
                if let Some(png) = encode_rgba_png(rendered.raster.width, rendered.raster.height, &rendered.raster.rgba) {
                    mmd_assets.insert(format!("mmd:{code}"), Arc::new(png));
                }
                (rendered.raster.logical_width.min(max_w), rendered.raster.logical_height)
            }
            Err(_) => (max_w.min(content_w), 36.0),
        },
    );
    let mut png_assets = img_assets;
    png_assets.extend(mmd_assets);

    let metrics = layout.print_metrics();
    let paginated = paginate(
        &metrics,
        &PaginateOptions {
            content_height: content_h,
            orphans: 2,
            widows: 2,
        },
    );
    let total_pages = paginated.len();
    let mut out_pages = Vec::with_capacity(total_pages);

    // 페이지 분할 결과(Placement)마다 실제 그리기 명령을 생성 (남은 공간은 자동 공백 유지)
    for (p_idx, page) in paginated.iter().enumerate() {
        let mut cmds = Vec::new();
        for pl in &page.placements {
            let block = &layout.blocks[pl.block];
            emit_block_cmds(
                block,
                pl.lines.clone(),
                margin_x,
                margin_y + pl.y,
                pl.height,
                pl.scale,
                content_w,
                &light,
                base_font_size,
                &png_assets,
                &mut cmds,
            );
        }
        // 페이지 하단 여백에 페이지 번호 출력
        cmds.push(PrintDrawCmd::Text {
            x: setup.width_pt() * 0.5 - 12.0,
            y: setup.height_pt() - mm_to_pt(setup.margins.bottom) * 0.6,
            font_size: 8.5,
            bold: false,
            italic: false,
            monospace: false,
            color: PrintColor::rgb(120, 120, 120),
            text: format!("{} / {}", p_idx + 1, total_pages),
        });
        out_pages.push(PrintPage {
            page_number: p_idx + 1,
            total_pages,
            setup,
            cmds,
        });
    }

    (setup, out_pages)
}

/// 일반 텍스트/코드 문서용 A4 인쇄 페이지 생성
fn build_plain_text_print_pages(
    text: &str,
    setup: PageSetup,
    light: &Theme,
    font_size: f32,
) -> (PageSetup, Vec<PrintPage>) {
    let margin_x = mm_to_pt(setup.margins.left);
    let margin_y = mm_to_pt(setup.margins.top);
    let line_h = (font_size * 1.38).ceil();
    let raw_lines: Vec<String> = if text.is_empty() {
        vec![String::new()]
    } else {
        text.lines().map(str::to_string).collect()
    };
    let metrics = vec![BlockMetrics::lines(vec![line_h; raw_lines.len()])];
    let paginated = paginate(
        &metrics,
        &PaginateOptions {
            content_height: setup.content_height_pt(),
            orphans: 2,
            widows: 2,
        },
    );
    let total_pages = paginated.len();
    let mut pages = Vec::with_capacity(total_pages);
    for (p_idx, page) in paginated.iter().enumerate() {
        let mut cmds = Vec::new();
        for pl in &page.placements {
            if let Some(range) = &pl.lines {
                for (i, line_idx) in range.clone().enumerate() {
                    if let Some(txt) = raw_lines.get(line_idx) {
                        cmds.push(PrintDrawCmd::Text {
                            x: margin_x,
                            y: margin_y + pl.y + i as f32 * line_h,
                            font_size,
                            bold: false,
                            italic: false,
                            monospace: true,
                            color: PrintColor::from(light.ui.foreground),
                            text: txt.clone(),
                        });
                    }
                }
            }
        }
        pages.push(PrintPage {
            page_number: p_idx + 1,
            total_pages,
            setup,
            cmds,
        });
    }
    (setup, pages)
}

/// 단일 배치 블록(또는 분할된 줄 범위)을 [`PrintDrawCmd`] 로 변환한다.
#[allow(clippy::too_many_arguments)]
fn emit_block_cmds(
    block: &LayoutBlock,
    line_range: Option<std::ops::Range<usize>>,
    x: f32,
    y: f32,
    placed_h: f32,
    scale: f32,
    content_w: f32,
    light: &Theme,
    base_font_size: f32,
    png_assets: &HashMap<String, Arc<Vec<u8>>>,
    cmds: &mut Vec<PrintDrawCmd>,
) {
    let fg = PrintColor::from(light.ui.foreground);
    let border = PrintColor::from(light.ui.border);
    let panel_bg = PrintColor::from(light.ui.panel_background);
    let heading_c = PrintColor::from(light.syntax.heading);
    let accent = PrintColor::from(light.ui.accent);

    match &block.item {
        LayoutItem::Heading { level, font_size, lines, .. } => {
            let mut cy = y;
            for l in lines {
                let text: String = l.runs.iter().map(|r| r.text.as_str()).collect();
                cmds.push(PrintDrawCmd::Text {
                    x,
                    y: cy,
                    font_size: *font_size,
                    bold: true,
                    italic: false,
                    monospace: false,
                    color: heading_c,
                    text,
                });
                cy += l.height;
            }
            if *level <= 2 {
                cmds.push(PrintDrawCmd::Line {
                    x1: x,
                    y1: y + placed_h - 2.0,
                    x2: x + content_w,
                    y2: y + placed_h - 2.0,
                    color: border,
                    width: 0.75,
                });
            }
        }
        LayoutItem::Paragraph { indent, quote_depth, prefix, lines } => {
            let range = line_range.unwrap_or(0..lines.len());
            if *quote_depth > 0 {
                cmds.push(PrintDrawCmd::Line {
                    x1: x + *indent - 8.0,
                    y1: y + 1.0,
                    x2: x + *indent - 8.0,
                    y2: y + placed_h - 1.0,
                    color: accent,
                    width: 2.0,
                });
            }
            let mut cy = y;
            for line_idx in range {
                let Some(line) = lines.get(line_idx) else { continue };
                let mut line_txt = String::new();
                if line_idx == 0
                    && let Some(p) = prefix
                {
                    line_txt.push_str(p);
                }
                for r in &line.runs {
                    line_txt.push_str(&r.text);
                }
                let has_bold = line.runs.iter().any(|r| r.style.bold);
                let has_italic = line.runs.iter().any(|r| r.style.italic);
                let has_code = line.runs.iter().all(|r| r.style.code);
                cmds.push(PrintDrawCmd::Text {
                    x: x + *indent,
                    y: cy,
                    font_size: base_font_size,
                    bold: has_bold,
                    italic: has_italic,
                    monospace: has_code,
                    color: fg,
                    text: line_txt,
                });
                cy += line.height;
            }
        }
        LayoutItem::CodeBlock { indent, lines, .. } => {
            let range = line_range.unwrap_or(0..lines.len());
            cmds.push(PrintDrawCmd::Rect {
                x: x + *indent,
                y,
                w: (content_w - *indent).max(40.0),
                h: placed_h.max(14.0),
                fill: Some(panel_bg),
                stroke: Some((border, 0.5)),
            });
            let mut cy = y + 3.0;
            for line_idx in range {
                let Some(line) = lines.get(line_idx) else { continue };
                cmds.push(PrintDrawCmd::Text {
                    x: x + *indent + 6.0,
                    y: cy,
                    font_size: base_font_size * 0.9,
                    bold: false,
                    italic: false,
                    monospace: true,
                    color: fg,
                    text: line.text.clone(),
                });
                cy += line.height;
            }
        }
        LayoutItem::Mermaid { source, width, height } => {
            if let Some(png) = png_assets.get(&format!("mmd:{source}")) {
                cmds.push(PrintDrawCmd::ImagePng {
                    x,
                    y,
                    w: *width * scale,
                    h: *height * scale,
                    png_bytes: Arc::clone(png),
                });
            } else {
                cmds.push(PrintDrawCmd::Rect {
                    x,
                    y,
                    w: content_w,
                    h: placed_h,
                    fill: Some(panel_bg),
                    stroke: Some((border, 0.75)),
                });
                cmds.push(PrintDrawCmd::Text {
                    x: x + 6.0,
                    y: y + 6.0,
                    font_size: 9.0,
                    bold: false,
                    italic: false,
                    monospace: true,
                    color: fg,
                    text: format!("[Mermaid 도표] {}", source.lines().next().unwrap_or("")),
                });
            }
        }
        LayoutItem::Image { url, alt, width, height } => {
            if let Some(png) = png_assets.get(&format!("img:{url}")) {
                cmds.push(PrintDrawCmd::ImagePng {
                    x,
                    y,
                    w: *width * scale,
                    h: *height * scale,
                    png_bytes: Arc::clone(png),
                });
            } else {
                cmds.push(PrintDrawCmd::Text {
                    x,
                    y,
                    font_size: base_font_size * 0.9,
                    bold: false,
                    italic: true,
                    monospace: false,
                    color: fg,
                    text: format!("[이미지: {alt}]"),
                });
            }
        }
        LayoutItem::Table { indent, col_widths, headers, rows, row_heights, .. } => {
            let range = line_range.unwrap_or(0..row_heights.len());
            let mut cy = y;
            for r_idx in range {
                let rh = row_heights.get(r_idx).copied().unwrap_or(18.0);
                let cells = if r_idx == 0 {
                    headers
                } else if let Some(row) = rows.get(r_idx - 1) {
                    row
                } else {
                    continue;
                };
                let mut cx = x + *indent;
                for (ci, cell_lines) in cells.iter().enumerate() {
                    let cw = col_widths.get(ci).copied().unwrap_or(80.0);
                    cmds.push(PrintDrawCmd::Rect {
                        x: cx,
                        y: cy,
                        w: cw,
                        h: rh,
                        fill: if r_idx == 0 { Some(panel_bg) } else { None },
                        stroke: Some((border, 0.5)),
                    });
                    let mut text_y = cy + 3.0;
                    for wl in cell_lines {
                        let cell_txt: String = wl.runs.iter().map(|r| r.text.as_str()).collect();
                        cmds.push(PrintDrawCmd::Text {
                            x: cx + 4.0,
                            y: text_y,
                            font_size: base_font_size * 0.92,
                            bold: r_idx == 0,
                            italic: false,
                            monospace: false,
                            color: fg,
                            text: cell_txt,
                        });
                        text_y += wl.height;
                    }
                    cx += cw;
                }
                cy += rh;
            }
        }
        LayoutItem::ThematicBreak { .. } => {
            cmds.push(PrintDrawCmd::Line {
                x1: x,
                y1: y + 4.0,
                x2: x + content_w,
                y2: y + 4.0,
                color: border,
                width: 0.75,
            });
        }
        LayoutItem::DetailsHeader { summary, .. } => {
            cmds.push(PrintDrawCmd::Text {
                x,
                y,
                font_size: base_font_size,
                bold: true,
                italic: false,
                monospace: false,
                color: fg,
                text: format!("▸ {summary}"),
            });
        }
        LayoutItem::RawHtml { lines } => {
            let range = line_range.unwrap_or(0..lines.len());
            let mut cy = y;
            for line_idx in range {
                if let Some(l) = lines.get(line_idx) {
                    let txt: String = l.runs.iter().map(|r| r.text.as_str()).collect();
                    cmds.push(PrintDrawCmd::Text {
                        x,
                        y: cy,
                        font_size: base_font_size * 0.9,
                        bold: false,
                        italic: false,
                        monospace: true,
                        color: fg,
                        text: txt,
                    });
                    cy += l.height;
                }
            }
        }
    }
}

/// RGBA8 픽셀 배열을 PNG 바이트열로 인코딩한다.
fn encode_rgba_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut buf = Vec::new();
    let enc = image::codecs::png::PngEncoder::new(&mut buf);
    enc.write_image(rgba, w, h, image::ExtendedColorType::Rgba8).ok()?;
    Some(buf)
}

/// A4 인쇄 미리보기 창을 그린다. (7.3, 7.4, 7.5, 7.6)
pub fn show_print_preview_modal(ctx: &egui::Context, preview: &mut PrintPreviewState) -> Option<String> {
    if !preview.open {
        return None;
    }
    let mut open = true;
    let mut status_out: Option<String> = None;

    egui::Window::new(format!("인쇄 미리보기 (A4) — {}", preview.title))
        .open(&mut open)
        .default_size([700.0, 820.0])
        .resizable(true)
        .show(ctx, |ui| {
            let total = preview.pages.len().max(1);
            ui.horizontal(|ui| {
                if ui.button("◀ 이전").clicked() && preview.current_page > 0 {
                    preview.current_page -= 1;
                }
                ui.label(format!("{} / {} 페이지 (A4 210×297mm, 흰 바탕)", preview.current_page + 1, total));
                if ui.button("다음 ▶").clicked() && preview.current_page + 1 < total {
                    preview.current_page += 1;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("인쇄…").clicked() {
                        #[cfg(windows)]
                        let res = printer::print_pages(&preview.title, &preview.setup, &preview.pages);
                        #[cfg(not(windows))]
                        let res = printer::print_pages_linux_with_options(
                            &preview.title,
                            &preview.setup,
                            &preview.pages,
                            preview.selected_printer.as_deref(),
                            preview.copies.max(1),
                        );
                        match res {
                            Ok(()) => status_out = Some("인쇄 작업을 전송했습니다.".to_string()),
                            Err(e) => status_out = Some(e.to_string()),
                        }
                    }
                    if ui.button("PDF 로 내보내기…").clicked() {
                        let suggested = format!("{}.pdf", preview.title.trim_end_matches(".md"));
                        if let Some(path) = rfd::FileDialog::new()
                            .add_filter("PDF", &["pdf"])
                            .set_file_name(&suggested)
                            .save_file()
                        {
                            match PdfPrintBackend::export_to_file(&preview.title, &preview.setup, &preview.pages, &path) {
                                Ok(()) => status_out = Some(format!("PDF 저장 완료: {}", path.display())),
                                Err(e) => status_out = Some(format!("PDF 저장 실패: {e}")),
                            }
                        }
                    }
                });
            });

            #[cfg(not(windows))]
            {
                ui.horizontal(|ui| {
                    ui.label("CUPS 프린터:");
                    if preview.linux_printers.is_empty() {
                        ui.small("기본 프린터 사용");
                    } else {
                        for p in &preview.linux_printers {
                            let selected = preview.selected_printer.as_deref() == Some(p.as_str());
                            if ui.selectable_label(selected, p).clicked() {
                                preview.selected_printer = Some(p.clone());
                            }
                        }
                    }
                    ui.add(egui::DragValue::new(&mut preview.copies).range(1..=99).prefix("매수: "));
                });
            }

            ui.separator();
            if let Some(page) = preview.pages.get(preview.current_page).cloned() {
                draw_preview_page(ui, &page, preview.current_page, &mut preview.textures);
            }
        });

    if !open {
        preview.open = false;
    }
    status_out
}

/// 미리보기 캔버스에 A4 종이 한 장을 축소 렌더링한다.
fn draw_preview_page(
    ui: &mut Ui,
    page: &PrintPage,
    page_idx: usize,
    textures: &mut HashMap<usize, TextureHandle>,
) {
    egui::ScrollArea::both().show(ui, |ui| {
        let avail_w = (ui.available_width() - 24.0).max(260.0);
        let scale = (avail_w / page.setup.width_pt()).min(1.25);
        let paper_size = Vec2::new(page.setup.width_pt() * scale, page.setup.height_pt() * scale);
        let (paper_rect, _) = ui.allocate_exact_size(paper_size, egui::Sense::hover());

        let painter = ui.painter_at(paper_rect);
        painter.rect_filled(paper_rect, CornerRadius::ZERO, Color32::WHITE);
        painter.rect_stroke(
            paper_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_rgb(170, 170, 170)),
            egui::StrokeKind::Inside,
        );

        // 여백 안내선 (페이지 분리 공백 확인용)
        let mx = mm_to_pt(page.setup.margins.left) * scale;
        let my = mm_to_pt(page.setup.margins.top) * scale;
        let mr = mm_to_pt(page.setup.margins.right) * scale;
        let mb = mm_to_pt(page.setup.margins.bottom) * scale;
        let margin_rect = Rect::from_min_max(
            Pos2::new(paper_rect.min.x + mx, paper_rect.min.y + my),
            Pos2::new(paper_rect.max.x - mr, paper_rect.max.y - mb),
        );
        painter.rect_stroke(
            margin_rect,
            CornerRadius::ZERO,
            Stroke::new(0.5, Color32::from_rgba_unmultiplied(180, 200, 230, 140)),
            egui::StrokeKind::Inside,
        );

        for (cmd_idx, cmd) in page.cmds.iter().enumerate() {
            match cmd {
                PrintDrawCmd::Rect { x, y, w, h, fill, stroke } => {
                    let r = Rect::from_min_size(
                        Pos2::new(paper_rect.min.x + *x * scale, paper_rect.min.y + *y * scale),
                        Vec2::new(*w * scale, *h * scale),
                    );
                    if let Some(c) = fill {
                        painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a));
                    }
                    if let Some((c, sw)) = stroke {
                        painter.rect_stroke(
                            r,
                            CornerRadius::ZERO,
                            Stroke::new(*sw * scale, Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                PrintDrawCmd::Line { x1, y1, x2, y2, color, width } => {
                    painter.line_segment(
                        [
                            Pos2::new(paper_rect.min.x + *x1 * scale, paper_rect.min.y + *y1 * scale),
                            Pos2::new(paper_rect.min.x + *x2 * scale, paper_rect.min.y + *y2 * scale),
                        ],
                        Stroke::new(
                            (*width * scale).max(0.5),
                            Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a),
                        ),
                    );
                }
                PrintDrawCmd::Text { x, y, font_size, monospace, color, text, .. } => {
                    let family = if *monospace {
                        egui::FontFamily::Monospace
                    } else {
                        egui::FontFamily::Proportional
                    };
                    painter.text(
                        Pos2::new(paper_rect.min.x + *x * scale, paper_rect.min.y + *y * scale),
                        egui::Align2::LEFT_TOP,
                        text,
                        FontId::new((*font_size * scale).max(5.0), family),
                        Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a),
                    );
                }
                PrintDrawCmd::ImagePng { x, y, w, h, png_bytes } => {
                    let tex_key = (page_idx << 20) | cmd_idx;
                    let tex = textures.entry(tex_key).or_insert_with(|| {
                        let ci = image::load_from_memory(png_bytes)
                            .map(|img| {
                                let rgba = img.to_rgba8();
                                let (iw, ih) = rgba.dimensions();
                                ColorImage::from_rgba_unmultiplied([iw as usize, ih as usize], &rgba.into_raw())
                            })
                            .unwrap_or_else(|_| ColorImage::new([1, 1], vec![Color32::TRANSPARENT]));
                        ui.ctx().load_texture(format!("print_prev_{tex_key}"), ci, TextureOptions::LINEAR)
                    });
                    let r = Rect::from_min_size(
                        Pos2::new(paper_rect.min.x + *x * scale, paper_rect.min.y + *y * scale),
                        Vec2::new(*w * scale, *h * scale),
                    );
                    painter.image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }
            }
        }
        let _ = RichText::new("");
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_core::memory::{BudgetKind, BudgetTracker};

    #[test]
    fn builds_multipage_a4_and_exports_pdf() {
        let mut md = String::from("# 인쇄 테스트 제목\n\n");
        for i in 0..80 {
            md.push_str(&format!(
                "문단 {i}: **MDX** 마크다운 A4 인쇄 및 PDF 내보내기 테스트입니다.\n\n"
            ));
        }
        md.push_str("```rust\nfn main() { println!(\"hello\"); }\n```\n\n");
        md.push_str("```mermaid\ngraph LR\n    A[Start] --> B[End]\n```\n");

        let md_path = std::env::temp_dir().join("mdx_phase7_sample.md");
        std::fs::write(&md_path, &md).expect("샘플 마크다운 쓰기");
        let syntax = SyntaxEngine::new();
        let undo_b = Arc::new(BudgetTracker::new(BudgetKind::Undo));
        let doc_b = Arc::new(BudgetTracker::new(BudgetKind::DocumentRender));
        let blk_b = Arc::new(BudgetTracker::new(BudgetKind::LargeFileBlocks));
        let hl_b = Arc::new(BudgetTracker::new(BudgetKind::Highlight));
        let mmd_b = Arc::new(BudgetTracker::new(BudgetKind::Mermaid));

        let tab = DocumentTab::open_file(1, md_path.clone(), None, undo_b, doc_b.clone(), blk_b, &syntax, hl_b)
            .expect("샘플 파일 열기");
        let _ = std::fs::remove_file(&md_path);

        let mut img_cache = ImageCache::new(doc_b);
        let mut mmd_cache = MermaidCache::new(mmd_b);

        let (setup, pages) = build_print_pages(&tab, &syntax, &mut img_cache, &mut mmd_cache);
        assert!(pages.len() >= 2, "긴 문서는 여러 A4 페이지로 분할되어야 함");
        assert!(pages.iter().any(|p| p.cmds.iter().any(|c| matches!(c, PrintDrawCmd::ImagePng { .. }))));

        let tmp = std::env::temp_dir().join("mdx_phase7_print_bridge.pdf");
        PdfPrintBackend::export_to_file("테스트", &setup, &pages, &tmp).expect("PDF 내보내기 성공");
        let bytes = std::fs::read(&tmp).expect("PDF 읽기");
        let _ = std::fs::remove_file(&tmp);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(bytes.len() > 500);
    }
}
