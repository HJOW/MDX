//! 가상화된 코드/텍스트 편집기 위젯 (PLAN.md 1.3, 1.4, 1.5).
//!
//! - 화면에 보이는 줄만 `TextBuffer::read_line` 으로 읽어 그린다.
//! - 좌측에 줄 번호 영역(gutter)을 고정 배치한다. (가로 스크롤과 무관하게 유지)
//! - 마우스 클릭/드래그/더블클릭/트리플클릭, 키보드 이동/선택, Tab/Shift+Tab,
//!   복사/잘라내기/붙여넣기, 한글 IME 조합(Preedit 밑줄 + 후보 창 위치 지정)을 직접 처리한다.
//! - 수직(열) 선택 (18.1): `Alt`+드래그 또는 `Alt`+`Shift`+방향키로 직사각형 블록을 고르고,
//!   입력·삭제·붙여넣기·IME 확정을 블록의 모든 줄에 같은 표시 열로 적용한다. 편집은 `mdx_core::column` 이 맡는다.

use eframe::egui;
use egui::{
    Color32, CornerRadius, FontId, Key, Pos2, Rect, ScrollArea, Sense, Stroke, Ui, Vec2,
    output::IMEOutput,
    text::{CCursor, LayoutJob, TextFormat},
};
use mdx_core::buffer::{Position, Selection, TextBuffer};
use mdx_core::column::{self, ColumnPos, ColumnSelection, MAX_COLUMN};
use mdx_core::config::AppConfig;
use mdx_core::theme::Theme;

use crate::document::{DocumentTab, EDITOR_TABS};
use crate::fonts::to_color32;

/// 편집기 줄 번호 영역의 Git 변경 표시 종류 (Phase 8 연동용)
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GutterMark {
    /// 추가된 줄
    Added,
    /// 수정된 줄
    Modified,
    /// 삭제된 지점
    Deleted,
}

/// 편집기 위젯의 프레임별 렌더링 옵션
pub struct EditorDrawOptions<'a> {
    /// 적용할 테마
    pub theme: &'a Theme,
    /// 앱 설정 (글꼴 크기, 탭 크기, 줄 번호 등)
    pub config: &'a AppConfig,
    /// 읽기 전용 여부 (문서 모드 등)
    pub read_only: bool,
    /// 클릭 없이 바로 입력할 수 있도록 이번 프레임에 편집기에 키보드 포커스를 줄지 여부
    pub request_focus: bool,
    /// 키보드/IME 입력 처리 여부 (확인 창이 열려 있으면 뒤쪽 문서가 바뀌지 않도록 false)
    pub accept_input: bool,
    /// 문법 강조 사용 여부
    pub highlight_enabled: bool,
    /// 줄별 Git 변경 표시 조회 (줄 번호 -> 표시)
    pub gutter_mark: Option<&'a dyn Fn(u64) -> Option<GutterMark>>,
}

/// 편집기 위젯 출력 상태
#[derive(Default)]
pub struct EditorOutput {
    /// 이번 프레임에 텍스트가 변경되었는지
    pub changed: bool,
    /// 포커스 보유 여부
    pub has_focus: bool,
}

/// 편집기가 포커스를 가진 동안 egui 의 포커스 이동에 쓰지 않고 직접 처리할 키
const EDITOR_KEY_FILTER: egui::EventFilter = egui::EventFilter {
    tab: true,
    horizontal_arrows: true,
    vertical_arrows: true,
    escape: true,
};

/// 가상화 텍스트 편집기 위젯을 그린다.
pub fn show_editor(ui: &mut Ui, doc: &mut DocumentTab, opts: EditorDrawOptions<'_>) -> EditorOutput {
    let mut output = EditorOutput::default();
    let theme = opts.theme;
    let font_id = FontId::monospace(opts.config.font_size.clamp(9.0, 36.0));
    let row_height = (opts.config.font_size * 1.45).round().max(16.0);
    let total_lines = doc.buffer.len_lines().unwrap_or(1).max(1);

    let bg = to_color32(theme.ui.background);
    let fg = to_color32(theme.ui.foreground);
    let gutter_bg = to_color32(theme.ui.gutter_background);
    let gutter_fg = to_color32(theme.ui.gutter_foreground);
    let current_line_bg = to_color32(theme.ui.current_line);
    let selection_bg = to_color32(theme.ui.selection);
    let cursor_color = to_color32(theme.ui.cursor);
    let border_color = to_color32(theme.ui.border);

    let editor_id = ui.make_persistent_id(("mdx_editor", doc.id));
    let avail_rect = ui.available_rect_before_wrap();
    // 실행 취소·찾기·MCP 등 다른 기능이 커서나 문서를 바꿨으면 수직 선택을 끝낸다
    doc.drop_stale_column_mode();

    // 배경 채우기
    ui.painter().rect_filled(avail_rect, CornerRadius::ZERO, bg);

    // 줄 번호 영역 폭 계산
    let approx_char_w = ui.fonts_mut(|f| f.glyph_width(&font_id, '0')).max(6.0);
    let digits = total_lines.to_string().len().max(3);
    let gutter_w = if opts.config.show_line_numbers {
        (digits as f32 * approx_char_w + 26.0).ceil()
    } else {
        12.0
    };

    let mut max_line_width = 0.0f32;
    // 마우스 포인터가 가리키는 (일반 위치, 표시 열 위치)
    let mut pointer_hit: Option<(Position, ColumnPos)> = None;
    // 이번 프레임에 드래그가 시작되었다면 눌렀던 지점의 위치
    let mut origin_hit: Option<(Position, ColumnPos)> = None;
    let mut caret_screen_rect: Option<Rect> = None;

    // 외부에서 scroll_to_line 요청이 있으면 해당 줄이 중앙 근처에 오도록 오프셋 계산
    let mut scroll_area = ScrollArea::vertical()
        .id_salt(("mdx_editor_vscroll", doc.id))
        .auto_shrink([false, false]);
    if let Some(target_line) = doc.scroll_to_line.take() {
        let target_y = (target_line as f32 * row_height - avail_rect.height() * 0.35).max(0.0);
        scroll_area = scroll_area.vertical_scroll_offset(target_y);
    } else if doc.scroll_to_cursor {
        // 커서 줄로 스크롤(세로)은 show_viewport 내부에서도 보정 가능하지만 scroll_to_rect 사용
    }

    let scroll_out = scroll_area.show_viewport(ui, |ui, viewport| {
        let content_width = (avail_rect.width() - gutter_w - 14.0).max(120.0);
        // f32 정밀도 한계를 고려한 전체 가상 높이
        let total_height = (total_lines as f32 * row_height).max(avail_rect.height());
        let (_, full_rect) = ui.allocate_space(Vec2::new(avail_rect.width(), total_height));
        // egui 는 화면에 없는 ID 의 포커스를 다음 프레임에 해제하므로, `editor_id` 로 실제 위젯을 등록한다
        let response = ui.interact(full_rect, editor_id, Sense::click_and_drag());

        if response.clicked() || response.drag_started() {
            ui.memory_mut(|m| m.request_focus(editor_id));
        }

        let has_focus = ui.memory(|m| m.has_focus(editor_id));
        output.has_focus = has_focus;

        // 방향키/Tab/Esc 를 눌러도 포커스가 다른 위젯으로 넘어가지 않게 한다
        if has_focus {
            ui.memory_mut(|m| m.set_focus_lock_filter(editor_id, EDITOR_KEY_FILTER));
        }

        // 포커스가 있을 때 키보드/IME 입력 처리
        if has_focus && opts.accept_input {
            let events = ui.input(|i| i.events.clone());
            let modifiers = ui.input(|i| i.modifiers);
            let edit_from_line = doc.selection.anchor.line.min(doc.selection.head.line);
            if process_editor_events(
                ui,
                doc,
                &events,
                modifiers,
                opts.config,
                opts.read_only,
                (avail_rect.height() / row_height).floor().max(1.0) as u64,
            ) {
                doc.highlighter.invalidate_from(edit_from_line.min(doc.selection.head.line));
                output.changed = true;
            }
        }

        // 가로 스크롤(트랙패드/Shift+휠) 처리
        let scroll_delta = ui.input(|i| i.smooth_scroll_delta);
        if response.hovered() && scroll_delta.x.abs() > 0.1 {
            doc.scroll_x = (doc.scroll_x - scroll_delta.x).max(0.0);
        }

        // 화면에 보이는 줄 범위 계산
        let first_line = ((viewport.min.y / row_height).floor().max(0.0) as u64).min(total_lines - 1);
        let visible_count = (viewport.height() / row_height).ceil() as u64 + 2;
        let end_line = (first_line + visible_count).min(total_lines);

        let visible_rect = Rect::from_min_size(
            Pos2::new(full_rect.min.x, full_rect.min.y + viewport.min.y),
            Vec2::new(avail_rect.width(), viewport.height()),
        );
        let gutter_rect = Rect::from_min_max(
            Pos2::new(visible_rect.min.x, visible_rect.min.y),
            Pos2::new(visible_rect.min.x + gutter_w, visible_rect.max.y),
        );
        let text_clip_rect = Rect::from_min_max(
            Pos2::new(gutter_rect.max.x, visible_rect.min.y),
            Pos2::new(visible_rect.max.x, visible_rect.max.y),
        );

        let text_painter = ui.painter_at(text_clip_rect);
        let gutter_painter = ui.painter_at(gutter_rect);
        gutter_painter.rect_filled(gutter_rect, CornerRadius::ZERO, gutter_bg);
        gutter_painter.line_segment(
            [
                Pos2::new(gutter_rect.max.x - 0.5, gutter_rect.min.y),
                Pos2::new(gutter_rect.max.x - 0.5, gutter_rect.max.y),
            ],
            Stroke::new(1.0, border_color),
        );

        let (sel_start, sel_end) = doc.selection.ordered();
        // 입력 처리를 마친 뒤의 수직 선택 블록 (없으면 일반 선택을 그린다)
        let column_sel = doc.column_selection();
        let preedit = doc.ime_preedit.as_deref().filter(|p| !p.is_empty());
        let text_origin_x = gutter_rect.max.x + 8.0 - doc.scroll_x;
        let pointer_pos = ui.input(|i| i.pointer.interact_pos());
        let press_origin = ui.input(|i| i.pointer.press_origin());
        let modifiers_now = ui.input(|i| i.modifiers);
        // 포커스 상태의 Space/Enter 는 `clicked()` 로도 잡히므로 마우스 클릭만 위치 지정에 쓴다
        let is_primary_clicked = response.clicked_by(egui::PointerButton::Primary);
        let is_double_clicked = response.double_clicked();
        let is_triple_clicked = response.triple_clicked();
        let is_dragged = response.dragged();
        let drag_started = response.drag_started();
        let drag_stopped = response.drag_stopped();

        let mut line_buf = String::with_capacity(256);
        let mut cursor_row_rect: Option<Rect> = None;
        /// 긴 줄(수 MB 한 줄) 가로 가상화 창 크기 (바이트)
        const LONG_LINE_WINDOW_BYTES: usize = 8192;

        // 화면에 보이는 줄만 버퍼에서 읽어 그린다
        for line_idx in first_line..end_line {
            line_buf.clear();
            let total_line_bytes = doc
                .buffer
                .read_line_window(line_idx, 0, LONG_LINE_WINDOW_BYTES, &mut line_buf)
                .unwrap_or(0);
            let mut window_byte_start = 0usize;
            let mut window_x_shift = 0.0f32;
            if total_line_bytes > LONG_LINE_WINDOW_BYTES as u64 {
                let est_byte = ((doc.scroll_x / approx_char_w).floor() as u64).saturating_sub(128);
                if est_byte > 0 && est_byte < total_line_bytes {
                    line_buf.clear();
                    let _ = doc.buffer.read_line_window(line_idx, est_byte, LONG_LINE_WINDOW_BYTES, &mut line_buf);
                    window_byte_start = est_byte as usize;
                    window_x_shift = est_byte as f32 * approx_char_w;
                }
            }

            let row_y = full_rect.min.y + line_idx as f32 * row_height;
            let row_rect = Rect::from_min_size(
                Pos2::new(text_clip_rect.min.x, row_y),
                Vec2::new(text_clip_rect.width(), row_height),
            );

            // 현재 줄 배경 강조
            if line_idx == doc.selection.head.line {
                text_painter.rect_filled(row_rect, CornerRadius::ZERO, current_line_bg);
                cursor_row_rect = Some(row_rect);
            }

            // Git 변경 표시 (있으면)
            if let Some(mark_fn) = opts.gutter_mark
                && let Some(mark) = mark_fn(line_idx)
            {
                let c = match mark {
                    GutterMark::Added => to_color32(theme.ui.git_added),
                    GutterMark::Modified => to_color32(theme.ui.git_modified),
                    GutterMark::Deleted => to_color32(theme.ui.git_deleted),
                };
                let bar = Rect::from_min_size(
                    Pos2::new(gutter_rect.max.x - 4.0, row_y + 1.0),
                    Vec2::new(3.0, (row_height - 2.0).max(2.0)),
                );
                gutter_painter.rect_filled(bar, CornerRadius::ZERO, c);
            }

            // 줄 번호 그리기
            if opts.config.show_line_numbers {
                let num_text = format!("{}", line_idx + 1);
                let is_cur = line_idx == doc.selection.head.line;
                let num_color = if is_cur { fg } else { gutter_fg };
                gutter_painter.text(
                    Pos2::new(gutter_rect.max.x - 10.0, row_y + row_height * 0.5),
                    egui::Align2::RIGHT_CENTER,
                    num_text,
                    font_id.clone(),
                    num_color,
                );
            }

            // 줄 전체가 읽혔는지 (긴 줄 가상화 창이면 false: 줄 끝 뒤 가상 공간을 판정하지 않는다)
            let line_complete = window_byte_start == 0 && total_line_bytes <= line_buf.len() as u64;
            // 이 줄에서 수직 선택 블록이 차지하는 범위 (긴 줄을 가로로 가상화한 창에서는 생략)
            let block_span = column_sel.filter(|c| c.contains_line(line_idx) && window_byte_start == 0).map(|c| {
                let mut span = column::line_span(&line_buf, c.left(), c.right(), EDITOR_TABS);
                if !line_complete {
                    span.pad = 0;
                    span.end_virtual = 0;
                }
                span
            });
            // 커서(와 IME 조합 문자열)를 놓을 위치: (줄 버퍼 안 바이트, 줄 끝 뒤 가상 칸 수).
            // 수직 선택이면 블록의 모든 줄에서 커서 모서리 쪽 경계, 아니면 커서 줄 하나.
            let caret_at: Option<(usize, u32)> = match (column_sel, block_span) {
                (Some(c), Some(span)) if c.head.col >= c.anchor.col => Some((span.end, span.end_virtual)),
                (Some(_), Some(span)) => Some((span.start, span.pad)),
                (Some(_), None) => None,
                (None, _) if line_idx == doc.selection.head.line => Some((
                    (doc.selection.head.column as usize).saturating_sub(window_byte_start).min(line_buf.len()),
                    0,
                )),
                (None, _) => None,
            };

            // IME 조합 문자열은 커서 위치에 시각적으로 끼워 넣어 배치한다 (가상 공간이면 공백을 채운 뒤)
            let preedit_at = preedit.and(caret_at);
            let display_line: std::borrow::Cow<'_, str> = if let (Some(pre), Some((at, pad))) = (preedit, preedit_at) {
                let mut combined = String::with_capacity(line_buf.len() + pad as usize + pre.len());
                combined.push_str(&line_buf[..at]);
                combined.extend(std::iter::repeat_n(' ', pad as usize));
                combined.push_str(pre);
                combined.push_str(&line_buf[at..]);
                std::borrow::Cow::Owned(combined)
            } else {
                std::borrow::Cow::Borrowed(line_buf.as_str())
            };

            // 문법 강조 Span 생성 (없으면 단색, 긴 줄 가상화 구간은 단색으로 제한)
            let job = if opts.highlight_enabled
                && preedit_at.is_none()
                && window_byte_start == 0
                && total_line_bytes <= LONG_LINE_WINDOW_BYTES as u64
            {
                let spans = doc.highlighter.highlight_visible_line(&doc.buffer, line_idx, &line_buf);
                build_layout_job(&line_buf, &spans, &font_id, theme, fg)
            } else {
                let mut job = LayoutJob::default();
                job.append(&display_line, 0.0, TextFormat::simple(font_id.clone(), fg));
                job
            };

            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let est_full_width = if total_line_bytes > LONG_LINE_WINDOW_BYTES as u64 {
                total_line_bytes as f32 * approx_char_w
            } else {
                galley.size().x
            };
            max_line_width = max_line_width.max(est_full_width + 32.0);
            let galley_pos = Pos2::new(
                text_origin_x + window_x_shift,
                row_y + (row_height - galley.size().y) * 0.5,
            );

            // 배치 결과에서 문자 인덱스의 화면 x 좌표
            let galley_x = |char_idx: usize| galley_pos.x + galley.pos_from_cursor(CCursor::new(char_idx)).min.x;

            // 검색 일치 강조 그리기 (1.11)
            if !doc.search_matches.is_empty() {
                let target_line1 = line_idx as usize + 1;
                let line_start_off = doc
                    .buffer
                    .offset_of(Position { line: line_idx, column: 0 })
                    .unwrap_or(0) as usize;
                let line_end_off = line_start_off + line_buf.len();
                for (m_idx, m) in doc.search_matches.iter().enumerate() {
                    if m.line == target_line1 && m.start >= line_start_off && m.end <= line_end_off {
                        let rel_s = m.start - line_start_off;
                        let rel_e = m.end - line_start_off;
                        let cc_s = CCursor::new(line_buf[..rel_s].chars().count());
                        let cc_e = CCursor::new(line_buf[..rel_e].chars().count());
                        let hx1 = galley_pos.x + galley.pos_from_cursor(cc_s).min.x;
                        let hx2 = galley_pos.x + galley.pos_from_cursor(cc_e).min.x;
                        let h_color = if m_idx == doc.active_match {
                            Color32::from_rgba_unmultiplied(255, 180, 40, 120)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 220, 80, 60)
                        };
                        text_painter.rect_filled(
                            Rect::from_min_max(Pos2::new(hx1, row_y), Pos2::new(hx2, row_y + row_height)),
                            CornerRadius::ZERO,
                            h_color,
                        );
                    }
                }
            }

            // 선택 영역 배경 그리기
            if let Some(span) = block_span {
                // 수직 선택 블록: 줄 끝을 넘는 가상 공간은 글자 폭 단위로 이어 그린다
                if preedit_at.is_none() {
                    let x1 = galley_x(line_buf[..span.start].chars().count()) + span.pad as f32 * approx_char_w;
                    let x2 = galley_x(line_buf[..span.end].chars().count()) + span.end_virtual as f32 * approx_char_w;
                    if x2 > x1 {
                        let s_rect = Rect::from_min_max(Pos2::new(x1, row_y), Pos2::new(x2, row_y + row_height));
                        text_painter.rect_filled(s_rect, CornerRadius::ZERO, selection_bg);
                    }
                }
            } else if column_sel.is_none() && !doc.selection.is_empty() && line_idx >= sel_start.line && line_idx <= sel_end.line {
                let start_byte = if line_idx == sel_start.line {
                    (sel_start.column as usize)
                        .saturating_sub(window_byte_start)
                        .min(line_buf.len())
                } else {
                    0
                };
                let end_byte = if line_idx == sel_end.line {
                    (sel_end.column as usize)
                        .saturating_sub(window_byte_start)
                        .min(line_buf.len())
                } else {
                    line_buf.len()
                };
                let start_cc = CCursor::new(line_buf[..start_byte].chars().count());
                let end_cc = CCursor::new(line_buf[..end_byte].chars().count());
                let x1 = galley_pos.x + galley.pos_from_cursor(start_cc).min.x;
                let mut x2 = galley_pos.x + galley.pos_from_cursor(end_cc).min.x;
                if line_idx < sel_end.line {
                    x2 = (x2 + approx_char_w * 0.6).max(x1 + approx_char_w * 0.6);
                }
                if x2 > x1 {
                    let s_rect = Rect::from_min_max(Pos2::new(x1, row_y), Pos2::new(x2, row_y + row_height));
                    text_painter.rect_filled(s_rect, CornerRadius::ZERO, selection_bg);
                }
            }

            // 글자 그리기
            text_painter.galley(galley_pos, galley.clone(), fg);

            // IME 조합 밑줄 및 커서 그리기 (수직 선택이면 블록의 모든 줄에 커서를 그린다)
            if let Some((at, pad)) = caret_at {
                let base_chars = line_buf[..at].chars().count();
                let caret_x = if let Some(pre) = preedit {
                    let pre_start = base_chars + pad as usize;
                    let pre_start_x = galley_x(pre_start);
                    let caret_x = galley_x(pre_start + pre.chars().count());
                    let under_y = row_y + row_height - 2.0;
                    text_painter.line_segment(
                        [Pos2::new(pre_start_x, under_y), Pos2::new(caret_x, under_y)],
                        Stroke::new(1.5, to_color32(theme.ui.accent)),
                    );
                    caret_x
                } else {
                    galley_x(base_chars) + pad as f32 * approx_char_w
                };
                let c_rect = Rect::from_min_size(
                    Pos2::new(caret_x, row_y + 2.0),
                    Vec2::new(2.0, (row_height - 4.0).max(10.0)),
                );
                if line_idx == doc.selection.head.line {
                    caret_screen_rect = Some(c_rect);
                }
                if has_focus {
                    text_painter.rect_filled(c_rect, CornerRadius::ZERO, cursor_color);
                }
            }

            // 마우스 위치 → (일반 위치, 표시 열 위치). 줄 끝 오른쪽은 가상 공간 열로 본다.
            let locate = |pt: Pos2| -> (Position, ColumnPos) {
                let rel = Vec2::new((pt.x - galley_pos.x).max(0.0), (pt.y - galley_pos.y).max(0.0));
                let cc = galley.cursor_from_pos(rel);
                let rel_byte = byte_offset_for_char_idx(&line_buf, cc.index.into());
                // 긴 줄 가상화 창은 창 앞부분을 한 바이트 한 칸으로 어림한다 (가로 배치와 같은 기준)
                let mut col = (window_byte_start as u32)
                    .saturating_add(column::column_of_byte(&line_buf, rel_byte, EDITOR_TABS));
                if line_complete && rel.x > galley.size().x {
                    col = col.saturating_add(((rel.x - galley.size().x) / approx_char_w).round() as u32);
                }
                (
                    Position { line: line_idx, column: (window_byte_start + rel_byte) as u32 },
                    ColumnPos { line: line_idx, col: col.min(MAX_COLUMN) },
                )
            };
            let in_row = |pt: Pos2| row_y <= pt.y && pt.y < row_y + row_height;
            if let Some(pt) = pointer_pos
                && in_row(pt)
                && pt.x >= gutter_rect.min.x
            {
                pointer_hit = Some(locate(pt));
            }
            if drag_started
                && let Some(origin) = press_origin
                && in_row(origin)
            {
                origin_hit = Some(locate(origin));
            }
        }

        // 마우스 선택 반영
        let (alt, shift) = (modifiers_now.alt, modifiers_now.shift);
        if is_triple_clicked && let Some((pos, _)) = pointer_hit {
            doc.exit_column_mode();
            let mut l = String::new();
            let _ = doc.buffer.read_line(pos.line, &mut l);
            doc.selection = Selection {
                anchor: Position { line: pos.line, column: 0 },
                head: Position { line: pos.line, column: l.len() as u32 },
            };
        } else if is_double_clicked && let Some((pos, _)) = pointer_hit {
            doc.exit_column_mode();
            doc.selection = select_word_at(doc, pos);
        } else if is_primary_clicked && let Some((pos, cpos)) = pointer_hit {
            if alt && shift {
                // Alt+Shift+클릭: 수직 선택 시작 모서리(없으면 현재 커서)부터 클릭 위치까지 블록으로 고른다
                let anchor = match doc.column_selection() {
                    Some(c) => c.anchor,
                    None => column_pos_or_line_start(doc, doc.selection.head),
                };
                doc.set_column_selection(ColumnSelection::new(anchor, cpos));
            } else {
                doc.exit_column_mode();
                if shift {
                    doc.selection.head = pos;
                } else {
                    doc.selection = Selection::caret(pos);
                }
            }
            doc.desired_x = None;
        } else if is_dragged {
            if drag_started {
                // 드래그 시작점을 기억한다 (Shift 를 누르고 시작하면 기존 선택 시작점에서 넓힌다)
                doc.drag_origin = if shift && !alt {
                    Some((doc.selection.anchor, column_pos_or_line_start(doc, doc.selection.anchor)))
                } else {
                    origin_hit.or(pointer_hit)
                };
            }
            if let Some((pos, cpos)) = pointer_hit {
                if alt {
                    // Alt 를 누른 채 드래그: 수직 선택 (드래그 중에 Alt 를 누르면 그때부터 수직 선택)
                    let anchor = doc.drag_origin.map_or(cpos, |origin| origin.1);
                    doc.set_column_selection(ColumnSelection::new(anchor, cpos));
                } else {
                    // 일반 드래그 (드래그 중에 Alt 를 떼면 일반 선택으로 돌아온다)
                    doc.column_mode = None;
                    let anchor = doc.drag_origin.map_or(doc.selection.anchor, |origin| origin.0);
                    doc.selection = Selection { anchor, head: pos };
                }
                doc.desired_x = None;
            }
        }
        if drag_stopped {
            doc.drag_origin = None;
        }

        // IME 후보 창 위치 지정 (Phase 1.4)
        if has_focus && !opts.read_only {
            let to_global = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
            let c_rect = caret_screen_rect.unwrap_or_else(|| {
                Rect::from_min_size(Pos2::new(text_clip_rect.min.x + 8.0, text_clip_rect.min.y + 4.0), Vec2::new(2.0, row_height))
            });
            ui.output_mut(|o| {
                o.ime = Some(IMEOutput {
                    purpose: egui::IMEPurpose::Normal,
                    rect: to_global * text_clip_rect,
                    cursor_rect: to_global * c_rect,
                    should_interrupt_composition: false,
                });
            });
        }

        // 커서 가로/세로 따라가기
        if doc.scroll_to_cursor {
            doc.scroll_to_cursor = false;
            if let Some(c_rect) = caret_screen_rect {
                let left_bound = text_clip_rect.min.x + 12.0;
                let right_bound = text_clip_rect.max.x - 24.0;
                if c_rect.min.x < left_bound {
                    doc.scroll_x = (doc.scroll_x - (left_bound - c_rect.min.x)).max(0.0);
                } else if c_rect.max.x > right_bound {
                    doc.scroll_x += c_rect.max.x - right_bound;
                }
            }
            let target_y = doc.selection.head.line as f32 * row_height;
            let scroll_target_rect = Rect::from_min_size(
                Pos2::new(full_rect.min.x, full_rect.min.y + target_y),
                Vec2::new(10.0, row_height * 2.0),
            );
            ui.scroll_to_rect(scroll_target_rect, None);
            let _ = cursor_row_rect;
        }

        // 가로 스크롤 범위 제한
        let max_scroll_x = (max_line_width - content_width).max(0.0);
        if doc.scroll_x > max_scroll_x && doc.scroll_x > 0.0 {
            doc.scroll_x = doc.scroll_x.min(max_scroll_x.max(doc.scroll_x));
        }
    });

    let _ = scroll_out;

    // 입력 처리가 끝난 뒤에 포커스를 준다. 이번 프레임의 키 입력(Ctrl+Tab 등)은 이전 화면의 것이다.
    if opts.request_focus {
        ui.memory_mut(|m| m.request_focus(editor_id));
        // 커서와 IME 후보 창 위치가 바로 반영되도록 한 번 더 그린다
        ui.ctx().request_repaint();
    }
    output
}

/// 문법 강조 구간을 `LayoutJob` 으로 변환한다.
fn build_layout_job(
    line: &str,
    spans: &[mdx_syntax::HighlightSpan],
    font_id: &FontId,
    theme: &Theme,
    default_fg: Color32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    if spans.is_empty() {
        job.append(line, 0.0, TextFormat::simple(font_id.clone(), default_fg));
        return job;
    }
    let mut cursor = 0usize;
    // 정렬된 강조 구간을 순서대로 append 하고 빈틈은 일반 글자색으로 채운다
    for span in spans {
        let start = span.range.start.clamp(cursor, line.len());
        let end = span.range.end.clamp(start, line.len());
        if start > cursor {
            job.append(&line[cursor..start], 0.0, TextFormat::simple(font_id.clone(), default_fg));
        }
        if end > start {
            let color = to_color32(theme.token_color(span.kind));
            job.append(&line[start..end], 0.0, TextFormat::simple(font_id.clone(), color));
        }
        cursor = end;
    }
    if cursor < line.len() {
        job.append(&line[cursor..], 0.0, TextFormat::simple(font_id.clone(), default_fg));
    }
    job
}

/// egui 입력 이벤트(키보드, 클립보드, 한글 IME)를 처리한다.
fn process_editor_events(
    ui: &mut Ui,
    doc: &mut DocumentTab,
    events: &[egui::Event],
    modifiers: egui::Modifiers,
    config: &AppConfig,
    read_only: bool,
    page_lines: u64,
) -> bool {
    let mut changed = false;

    // 이벤트 순서대로 편집/이동/IME 적용
    for ev in events {
        match ev {
            egui::Event::Ime(ime) if !read_only => match ime {
                egui::ImeEvent::Preedit { text, active_range_chars } => {
                    if text.is_empty() {
                        doc.ime_preedit = None;
                        doc.ime_active_range = None;
                    } else {
                        if doc.ime_preedit.is_none() && has_selected_content(doc) {
                            delete_selection(doc);
                            changed = true;
                        }
                        doc.ime_preedit = Some(text.clone());
                        doc.ime_active_range = active_range_chars.clone();
                        doc.scroll_to_cursor = true;
                    }
                }
                egui::ImeEvent::Commit(text) => {
                    let was_composing = doc.ime_preedit.take().is_some();
                    doc.ime_active_range = None;
                    if text.is_empty() && !was_composing {
                        continue;
                    }
                    if !text.is_empty() {
                        replace_selection_with(doc, text);
                        changed = true;
                    }
                }
                _ => {}
            },
            egui::Event::Text(text) if !read_only => {
                // 제어 문자나 개행은 Key::Enter 등 키 이벤트로 처리하므로 무시
                if text.is_empty() || text.chars().all(|c| c.is_control()) {
                    continue;
                }
                // Ctrl+문자 단축키 입력으로 들어온 제어 텍스트 차단
                if modifiers.ctrl || modifiers.command {
                    continue;
                }
                doc.ime_preedit = None;
                replace_selection_with(doc, text);
                changed = true;
            }
            egui::Event::Copy => {
                if let Some(s) = selected_text(doc) {
                    ui.ctx().copy_text(s);
                }
            }
            egui::Event::Cut if !read_only => {
                if let Some(s) = selected_text(doc) {
                    ui.ctx().copy_text(s);
                    delete_selection(doc);
                    changed = true;
                }
            }
            egui::Event::Paste(text) if !read_only => {
                if !text.is_empty() {
                    doc.ime_preedit = None;
                    replace_selection_with(doc, text);
                    changed = true;
                }
            }
            egui::Event::Key { key, pressed: true, modifiers: km, .. } => {
                // IME 조합 중에는 키보드 이동/삭제를 OS IME 가 먼저 처리해야 하는 경우가 많으므로
                // 조합 문자열이 남아있을 때는 Backspace/Arrow 등을 건드리지 않는다.
                if doc.ime_preedit.is_some() {
                    continue;
                }
                let shift = km.shift;
                let ctrl = km.ctrl || km.command;

                // Alt+Shift+방향키/PageUp/PageDown: 수직 선택을 시작하거나 넓힌다
                if km.alt
                    && shift
                    && !ctrl
                    && let Some((line_delta, col_step)) = column_key_delta(*key, page_lines)
                {
                    extend_column_selection(doc, line_delta, col_step);
                    continue;
                }

                // 수직 선택 중 키 처리: 편집 키는 블록 전체에 적용하고, 커서 이동 키는 수직 선택을 끝낸 뒤 일반 동작
                if doc.column_selection().is_some() {
                    match key {
                        Key::Escape => {
                            doc.exit_column_mode();
                            continue;
                        }
                        Key::Backspace if !read_only => {
                            changed |= doc.column_backspace();
                            continue;
                        }
                        Key::Delete if !read_only => {
                            changed |= doc.column_delete_forward();
                            continue;
                        }
                        Key::Tab if !read_only && !ctrl && !shift => {
                            changed |= doc.column_insert(&tab_insertion_unit(config));
                            continue;
                        }
                        // Shift+Tab 은 블록이 걸친 줄 전체를 내어쓴다 (줄 전체 일반 선택으로 바꾼 뒤 아래 일반 동작)
                        Key::Tab if !ctrl && shift => select_block_lines(doc),
                        Key::ArrowLeft
                        | Key::ArrowRight
                        | Key::ArrowUp
                        | Key::ArrowDown
                        | Key::PageUp
                        | Key::PageDown
                        | Key::Home
                        | Key::End
                        | Key::Enter => doc.exit_column_mode(),
                        Key::A if ctrl => doc.exit_column_mode(),
                        _ => {}
                    }
                }

                match key {
                    Key::ArrowLeft => move_horizontal(doc, -1, ctrl, shift),
                    Key::ArrowRight => move_horizontal(doc, 1, ctrl, shift),
                    Key::ArrowUp => move_vertical(doc, -1, shift),
                    Key::ArrowDown => move_vertical(doc, 1, shift),
                    Key::PageUp => move_vertical(doc, -(page_lines as isize), shift),
                    Key::PageDown => move_vertical(doc, page_lines as isize, shift),
                    Key::Home => move_line_edge(doc, true, ctrl, shift),
                    Key::End => move_line_edge(doc, false, ctrl, shift),
                    Key::A if ctrl => select_all(doc),
                    Key::Backspace if !read_only => {
                        if backspace_action(doc) {
                            changed = true;
                        }
                    }
                    Key::Delete if !read_only => {
                        if delete_action(doc) {
                            changed = true;
                        }
                    }
                    Key::Enter if !read_only => {
                        let nl = doc.line_ending.as_str().to_string();
                        replace_selection_with(doc, &nl);
                        changed = true;
                    }
                    // Ctrl+Tab 은 탭 전환 단축키이므로 들여쓰기하지 않는다
                    Key::Tab if !read_only && !ctrl && handle_tab_key(doc, shift, config) => {
                        changed = true;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    changed
}

/// 선택 영역 문자열을 반환한다. 수직 선택이면 블록의 줄들을 문서 줄바꿈으로 이은 글자다.
pub fn selected_text(doc: &DocumentTab) -> Option<String> {
    if doc.column_selection().is_some() {
        return doc.column_text();
    }
    if doc.selection.is_empty() {
        return None;
    }
    let (a, b) = doc.selection.ordered();
    let start = doc.buffer.offset_of(a).ok()?;
    let end = doc.buffer.offset_of(b).ok()?;
    let mut out = String::new();
    doc.buffer.read_range(start..end, &mut out).ok()?;
    Some(out)
}

/// 선택 영역을 삭제하고 커서를 시작점으로 맞춘다. 수직 선택이면 블록 내용을 지운다.
pub fn delete_selection(doc: &mut DocumentTab) {
    if doc.column_selection().is_some() {
        doc.column_delete();
        return;
    }
    if doc.selection.is_empty() {
        return;
    }
    let (a, b) = doc.selection.ordered();
    if let (Ok(s), Ok(e)) = (doc.buffer.offset_of(a), doc.buffer.offset_of(b)) {
        let _ = doc.buffer.delete(s..e);
        doc.selection = Selection::caret(a);
        doc.desired_x = None;
        doc.scroll_to_cursor = true;
    }
}

/// 선택 영역을 `text` 로 교체(또는 커서 위치에 삽입)한다. 수직 선택이면 블록의 모든 줄에 넣는다.
pub fn replace_selection_with(doc: &mut DocumentTab, text: &str) {
    if doc.column_selection().is_some() {
        doc.column_insert(text);
        return;
    }
    if !doc.selection.is_empty() {
        delete_selection(doc);
    }
    if let Ok(off) = doc.buffer.offset_of(doc.selection.head)
        && doc.buffer.insert(off, text).is_ok()
    {
        let new_off = off + text.len() as u64;
        if let Ok(new_pos) = doc.buffer.position_of(new_off) {
            doc.selection = Selection::caret(new_pos);
        }
        doc.desired_x = None;
        doc.scroll_to_cursor = true;
    }
}

/// 모두 선택
pub fn select_all(doc: &mut DocumentTab) {
    doc.column_mode = None;
    let last_line = doc.buffer.len_lines().unwrap_or(1).saturating_sub(1);
    let mut line = String::new();
    let _ = doc.buffer.read_line(last_line, &mut line);
    doc.selection = Selection {
        anchor: Position { line: 0, column: 0 },
        head: Position { line: last_line, column: line.len() as u32 },
    };
}

/// 지울 선택 내용이 있는지 (수직 선택은 블록 폭이 있을 때)
fn has_selected_content(doc: &DocumentTab) -> bool {
    match doc.column_selection() {
        Some(block) => !block.is_zero_width(),
        None => !doc.selection.is_empty(),
    }
}

/// 일반 위치의 표시 열 위치. 읽을 수 없으면 줄 맨 앞.
fn column_pos_or_line_start(doc: &DocumentTab, pos: Position) -> ColumnPos {
    column::column_pos_of(&doc.buffer, pos, EDITOR_TABS).unwrap_or(ColumnPos { line: pos.line, col: 0 })
}

/// 수직 선택을 끝내고 블록이 걸친 줄 전체(첫 줄 처음 ~ 마지막 줄 끝)를 일반 선택으로 고른다.
fn select_block_lines(doc: &mut DocumentTab) {
    let Some(block) = doc.column_selection() else { return };
    let mut last = String::new();
    let _ = doc.buffer.read_line(block.last_line(), &mut last);
    doc.column_mode = None;
    doc.selection = Selection {
        anchor: Position { line: block.first_line(), column: 0 },
        head: Position { line: block.last_line(), column: last.len() as u32 },
    };
}

/// 수직 선택 확장 키의 이동량: (줄 변화, 열 방향 -1/0/+1)
fn column_key_delta(key: Key, page_lines: u64) -> Option<(i64, i32)> {
    let page = page_lines.min(i64::MAX as u64) as i64;
    match key {
        Key::ArrowUp => Some((-1, 0)),
        Key::ArrowDown => Some((1, 0)),
        Key::ArrowLeft => Some((0, -1)),
        Key::ArrowRight => Some((0, 1)),
        Key::PageUp => Some((-page, 0)),
        Key::PageDown => Some((page, 0)),
        _ => None,
    }
}

/// Alt+Shift+방향키로 수직 선택을 시작하거나 커서 모서리를 옮긴다.
///
/// 수직 선택이 아니면 현재 선택(또는 커서)을 블록으로 바꿔 시작한다. 좌우 이동은 커서 줄의 문자 경계 단위
/// (넓은 문자는 2칸)이고, 줄 끝을 넘으면 가상 공간에서 한 칸씩 움직인다.
fn extend_column_selection(doc: &mut DocumentTab, line_delta: i64, col_step: i32) {
    let current = doc.column_selection().unwrap_or_else(|| {
        ColumnSelection::new(
            column_pos_or_line_start(doc, doc.selection.anchor),
            column_pos_or_line_start(doc, doc.selection.head),
        )
    });
    let last_line = doc.buffer.len_lines().unwrap_or(1).saturating_sub(1);
    let mut head = current.head;
    head.line = head.line.saturating_add_signed(line_delta).min(last_line);
    if col_step != 0 {
        // 커서 줄에서 목표 열 근처까지만 읽어 다음/이전 문자 경계를 찾는다
        let mut prefix = String::new();
        let want = (head.col as usize).saturating_add(64).saturating_mul(4);
        let _ = doc.buffer.read_line_window(head.line, 0, want, &mut prefix);
        head.col = column::step_column(&prefix, head.col, col_step > 0, EDITOR_TABS);
    }
    doc.set_column_selection(ColumnSelection::new(current.anchor, head));
    doc.scroll_to_cursor = true;
}

/// Backspace 처리
fn backspace_action(doc: &mut DocumentTab) -> bool {
    if !doc.selection.is_empty() {
        delete_selection(doc);
        return true;
    }
    let head = doc.selection.head;
    let Ok(off) = doc.buffer.offset_of(head) else { return false };
    if off == 0 {
        return false;
    }
    let del_start = if head.column > 0 {
        let mut line = String::new();
        let _ = doc.buffer.read_line(head.line, &mut line);
        let prev = prev_char_boundary(&line, head.column as usize);
        off - (head.column as usize - prev) as u64
    } else {
        // 줄 처음이면 직전 줄 끝의 개행(`\r\n` 또는 `\n`/`\r`)을 한 번에 지운다
        let mut l = String::new();
        if doc.buffer.read_line(head.line - 1, &mut l).is_ok() {
            doc.buffer
                .offset_of(Position { line: head.line - 1, column: l.len() as u32 })
                .unwrap_or(off - 1)
        } else {
            off - 1
        }
    };
    if doc.buffer.delete(del_start..off).is_ok() {
        if let Ok(new_pos) = doc.buffer.position_of(del_start) {
            doc.selection = Selection::caret(new_pos);
        }
        doc.desired_x = None;
        doc.scroll_to_cursor = true;
        return true;
    }
    false
}

/// Delete 처리
fn delete_action(doc: &mut DocumentTab) -> bool {
    if !doc.selection.is_empty() {
        delete_selection(doc);
        return true;
    }
    let head = doc.selection.head;
    let Ok(off) = doc.buffer.offset_of(head) else { return false };
    if off >= doc.buffer.len_bytes() {
        return false;
    }
    let mut line = String::new();
    let _ = doc.buffer.read_line(head.line, &mut line);
    let del_end = if (head.column as usize) < line.len() {
        let next = next_char_boundary(&line, head.column as usize);
        off + (next - head.column as usize) as u64
    } else {
        doc.buffer
            .offset_of(Position { line: head.line + 1, column: 0 })
            .unwrap_or(off + 1)
    };
    if doc.buffer.delete(off..del_end).is_ok() {
        doc.desired_x = None;
        doc.scroll_to_cursor = true;
        return true;
    }
    false
}

/// Tab / Shift+Tab 들여쓰기 및 내어쓰기
fn handle_tab_key(doc: &mut DocumentTab, shift: bool, config: &AppConfig) -> bool {
    let tab_unit = tab_insertion_unit(config);
    let tab_size = config.effective_tab_size();

    if !shift && doc.selection.is_empty() {
        replace_selection_with(doc, &tab_unit);
        return true;
    }

    let (start, end) = doc.selection.ordered();
    let last_line = if end.line > start.line && end.column == 0 {
        end.line - 1
    } else {
        end.line
    };

    // 선택된 줄 범위를 위에서 아래로 들여쓰기/내어쓰기
    let mut changed = false;
    for line_idx in start.line..=last_line {
        let mut line = String::new();
        if doc.buffer.read_line(line_idx, &mut line).is_err() {
            continue;
        }
        let Ok(line_off) = doc.buffer.offset_of(Position { line: line_idx, column: 0 }) else {
            continue;
        };
        if shift {
            let remove_bytes = if line.starts_with('\t') {
                1usize
            } else {
                line.bytes()
                    .take(tab_size)
                    .take_while(|&b| b == b' ')
                    .count()
            };
            if remove_bytes > 0 && doc.buffer.delete(line_off..line_off + remove_bytes as u64).is_ok() {
                changed = true;
            }
        } else if doc.buffer.insert(line_off, &tab_unit).is_ok() {
            changed = true;
        }
    }
    if changed {
        doc.clamp_selection();
        doc.scroll_to_cursor = true;
    }
    changed
}

/// 설정에 따라 한 번의 Tab 입력에서 삽입할 문자열을 만든다.
fn tab_insertion_unit(config: &AppConfig) -> String {
    if config.insert_spaces {
        " ".repeat(config.effective_tab_size())
    } else {
        "\t".to_string()
    }
}

/// 좌우 커서 이동
fn move_horizontal(doc: &mut DocumentTab, dir: isize, word: bool, shift: bool) {
    let mut pos = doc.selection.head;
    let total_lines = doc.buffer.len_lines().unwrap_or(1).max(1);
    let mut line = String::new();
    let _ = doc.buffer.read_line(pos.line, &mut line);

    if dir < 0 {
        if pos.column > 0 {
            let next_col = if word {
                prev_word_boundary(&line, pos.column as usize)
            } else {
                prev_char_boundary(&line, pos.column as usize)
            };
            pos.column = next_col as u32;
        } else if pos.line > 0 {
            pos.line -= 1;
            line.clear();
            let _ = doc.buffer.read_line(pos.line, &mut line);
            pos.column = line.len() as u32;
        }
    } else if (pos.column as usize) < line.len() {
        let next_col = if word {
            next_word_boundary(&line, pos.column as usize)
        } else {
            next_char_boundary(&line, pos.column as usize)
        };
        pos.column = next_col as u32;
    } else if pos.line + 1 < total_lines {
        pos.line += 1;
        pos.column = 0;
    }

    apply_cursor_move(doc, pos, shift);
    doc.desired_x = None;
}

/// 상하 커서 이동
fn move_vertical(doc: &mut DocumentTab, delta: isize, shift: bool) {
    let total_lines = doc.buffer.len_lines().unwrap_or(1).max(1);
    let cur = doc.selection.head;
    let char_col = {
        let mut line = String::new();
        let _ = doc.buffer.read_line(cur.line, &mut line);
        let c = (cur.column as usize).min(line.len());
        line[..c].chars().count()
    };
    let target_col_chars = doc.desired_x.map(|v| v as usize).unwrap_or(char_col);
    doc.desired_x = Some(target_col_chars as f32);

    let new_line = if delta < 0 {
        cur.line.saturating_sub((-delta) as u64)
    } else {
        (cur.line + delta as u64).min(total_lines - 1)
    };

    let mut target_line = String::new();
    let _ = doc.buffer.read_line(new_line, &mut target_line);
    let byte_col = byte_offset_for_char_idx(&target_line, target_col_chars);
    apply_cursor_move(doc, Position { line: new_line, column: byte_col as u32 }, shift);
}

/// Home / End 이동
fn move_line_edge(doc: &mut DocumentTab, start: bool, doc_edge: bool, shift: bool) {
    let pos = if doc_edge {
        if start {
            Position { line: 0, column: 0 }
        } else {
            let last_line = doc.buffer.len_lines().unwrap_or(1).saturating_sub(1);
            let mut l = String::new();
            let _ = doc.buffer.read_line(last_line, &mut l);
            Position { line: last_line, column: l.len() as u32 }
        }
    } else if start {
        Position { line: doc.selection.head.line, column: 0 }
    } else {
        let mut l = String::new();
        let _ = doc.buffer.read_line(doc.selection.head.line, &mut l);
        Position { line: doc.selection.head.line, column: l.len() as u32 }
    };
    apply_cursor_move(doc, pos, shift);
    doc.desired_x = None;
}

/// 이동 후 선택 영역 갱신
fn apply_cursor_move(doc: &mut DocumentTab, new_head: Position, shift: bool) {
    if shift {
        doc.selection.head = new_head;
    } else {
        doc.selection = Selection::caret(new_head);
    }
    doc.scroll_to_cursor = true;
}

/// 더블클릭 시 해당 위치의 단어 선택
fn select_word_at(doc: &DocumentTab, pos: Position) -> Selection {
    let mut line = String::new();
    let _ = doc.buffer.read_line(pos.line, &mut line);
    let col = (pos.column as usize).min(line.len());
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut start = col;
    while start > 0 {
        let prev = prev_char_boundary(&line, start);
        let ch = line[prev..start].chars().next().unwrap();
        if !is_word(ch) {
            break;
        }
        start = prev;
    }
    let mut end = col;
    while end < line.len() {
        let ch = line[end..].chars().next().unwrap();
        if !is_word(ch) {
            break;
        }
        end += ch.len_utf8();
    }
    Selection {
        anchor: Position { line: pos.line, column: start as u32 },
        head: Position { line: pos.line, column: end as u32 },
    }
}

/// 문자 인덱스 → UTF-8 바이트 오프셋
fn byte_offset_for_char_idx(line: &str, char_idx: usize) -> usize {
    line.char_indices().nth(char_idx).map(|(b, _)| b).unwrap_or(line.len())
}

/// 직전 UTF-8 문자 경계
fn prev_char_boundary(s: &str, byte_idx: usize) -> usize {
    let mut i = byte_idx.min(s.len()).saturating_sub(1);
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// 다음 UTF-8 문자 경계
fn next_char_boundary(s: &str, byte_idx: usize) -> usize {
    let mut i = (byte_idx + 1).min(s.len());
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

/// 이전 단어 경계
fn prev_word_boundary(s: &str, byte_idx: usize) -> usize {
    let mut i = byte_idx.min(s.len());
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    while i > 0 {
        let p = prev_char_boundary(s, i);
        if is_word(s[p..i].chars().next().unwrap()) {
            break;
        }
        i = p;
    }
    while i > 0 {
        let p = prev_char_boundary(s, i);
        if !is_word(s[p..i].chars().next().unwrap()) {
            break;
        }
        i = p;
    }
    i
}

/// 다음 단어 경계
fn next_word_boundary(s: &str, byte_idx: usize) -> usize {
    let mut i = byte_idx.min(s.len());
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    while i < s.len() {
        let ch = s[i..].chars().next().unwrap();
        if is_word(ch) {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    while i < s.len() {
        let ch = s[i..].chars().next().unwrap();
        if !is_word(ch) {
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    i
}

#[cfg(test)]
mod tests {
    use super::{EditorDrawOptions, show_editor, tab_insertion_unit};
    use crate::state::AppState;
    use eframe::egui::{self, Event, FontId, Key, Modifiers, OutputCommand, PointerButton, Pos2, RawInput, Rect, Vec2};
    use mdx_core::buffer::{Position, TextBuffer};
    use mdx_core::column::{ColumnPos, ColumnSelection};
    use mdx_core::config::{AppConfig, MAX_TAB_SIZE};

    #[test]
    fn tab_insertion_uses_configured_space_count_or_tab_character() {
        let mut config = AppConfig {
            insert_spaces: true,
            tab_size: 2,
            ..Default::default()
        };
        assert_eq!(tab_insertion_unit(&config), "  ");

        config.insert_spaces = false;
        assert_eq!(tab_insertion_unit(&config), "\t");

        config.insert_spaces = true;
        config.tab_size = 0;
        assert_eq!(tab_insertion_unit(&config), " ");

        config.tab_size = MAX_TAB_SIZE + 10;
        assert_eq!(tab_insertion_unit(&config).len(), MAX_TAB_SIZE);
    }

    /// 편집기에 프레임 단위로 입력을 넣어 보는 시험 도구
    struct Harness {
        ctx: egui::Context,
        state: AppState,
        /// 다음 프레임에 자동 포커스를 요청할지 여부
        request_focus: bool,
        /// 키 입력 처리 여부
        accept_input: bool,
        /// 마지막으로 클립보드에 복사된 글자
        copied: Option<String>,
    }

    impl Harness {
        /// 본문이 `text` 인 새 문서 하나로 시작한다.
        fn new(text: &str) -> Self {
            let mut state = AppState::new(false);
            state.tabs[0].buffer.insert(0, text).unwrap();
            Harness { ctx: egui::Context::default(), state, request_focus: false, accept_input: true, copied: None }
        }

        /// 한 프레임을 그린다.
        fn frame(&mut self, modifiers: Modifiers, mut events: Vec<Event>) {
            events.insert(0, Event::ModifiersChanged(modifiers));
            let theme = self.state.active_theme().clone();
            let config = self.state.config.clone();
            let doc = &mut self.state.tabs[0];
            let request_focus = std::mem::take(&mut self.request_focus);
            let accept_input = self.accept_input;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                events,
                ..Default::default()
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                show_editor(
                    ui,
                    doc,
                    EditorDrawOptions {
                        theme: &theme,
                        config: &config,
                        read_only: false,
                        request_focus,
                        accept_input,
                        highlight_enabled: true,
                        gutter_mark: None,
                    },
                );
            });
            out.textures_delta.clear();
            for cmd in out.platform_output.commands {
                if let OutputCommand::CopyText(text) = cmd {
                    self.copied = Some(text);
                }
            }
        }

        /// 아무 입력 없는 프레임을 몇 번 그린다.
        fn idle(&mut self) {
            for _ in 0..3 {
                self.frame(Modifiers::NONE, vec![]);
            }
        }

        /// 글자를 하나씩 별도 프레임으로 입력한다.
        fn type_text(&mut self, text: &str) {
            for c in text.chars() {
                self.frame(Modifiers::NONE, vec![Event::Text(c.to_string())]);
                self.idle();
            }
        }

        /// 키를 한 번 누른다.
        fn press(&mut self, key: Key, modifiers: Modifiers) {
            let ev = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
            self.frame(modifiers, vec![ev]);
            self.idle();
        }

        /// 지정 위치를 마우스로 클릭한다.
        fn click(&mut self, pos: Pos2) {
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.frame(Modifiers::NONE, vec![Event::PointerMoved(pos)]);
            self.frame(Modifiers::NONE, vec![button(true)]);
            self.frame(Modifiers::NONE, vec![button(false)]);
            self.idle();
        }

        /// 현재 본문
        fn text(&self) -> String {
            self.state.tabs[0].buffer.to_full_string().unwrap()
        }

        /// 줄·표시 열의 화면 좌표 (글자 칸 왼쪽 경계보다 조금 오른쪽, 줄 높이 가운데)
        fn point(&self, line: u64, col: u32) -> Pos2 {
            let config = &self.state.config;
            let font_id = FontId::monospace(config.font_size.clamp(9.0, 36.0));
            let row_height = (config.font_size * 1.45).round().max(16.0);
            let char_w = self.ctx.fonts_mut(|f| f.glyph_width(&font_id, '0')).max(6.0);
            let lines = self.state.tabs[0].buffer.len_lines().unwrap_or(1);
            let gutter_w = (lines.to_string().len().max(3) as f32 * char_w + 26.0).ceil();
            Pos2::new(gutter_w + 8.0 + (col as f32 + 0.2) * char_w, (line as f32 + 0.5) * row_height)
        }

        /// 마우스 왼쪽 버튼으로 `from` 에서 `to` 까지 끈다. 끄는 도중 수정 키는 `moves` 마다 따로 줄 수 있다.
        fn drag_with(&mut self, from: Pos2, to: Pos2, press_mods: Modifiers, moves: &[Modifiers]) {
            let button = |pos, pressed, modifiers| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers,
            };
            self.frame(press_mods, vec![Event::PointerMoved(from)]);
            self.frame(press_mods, vec![button(from, true, press_mods)]);
            // 여러 프레임에 걸쳐 끌어 드래그로 판정되게 한다
            for (i, mods) in moves.iter().enumerate() {
                let t = (i + 1) as f32 / moves.len() as f32;
                self.frame(*mods, vec![Event::PointerMoved(from + (to - from) * t)]);
            }
            let last = moves.last().copied().unwrap_or(press_mods);
            self.frame(last, vec![button(to, false, last)]);
            self.idle();
        }

        /// 같은 수정 키를 누른 채 끈다.
        fn drag(&mut self, from: Pos2, to: Pos2, modifiers: Modifiers) {
            self.drag_with(from, to, modifiers, &[modifiers; 4]);
        }

        /// 현재 수직 선택 블록
        fn block(&self) -> Option<ColumnSelection> {
            self.state.tabs[0].column_selection()
        }
    }

    /// 수직 선택 블록 (줄, 열, 줄, 열)
    fn block(l1: u64, c1: u32, l2: u64, c2: u32) -> ColumnSelection {
        ColumnSelection::new(ColumnPos { line: l1, col: c1 }, ColumnPos { line: l2, col: c2 })
    }

    #[test]
    fn alt_drag_selects_block_and_typing_fills_every_line() {
        let mut h = Harness::new("abcdef\nab\nabcdef\nxyz");
        h.request_focus = true;
        h.idle();

        h.drag(h.point(0, 2), h.point(2, 4), Modifiers::ALT);
        assert_eq!(h.block(), Some(block(0, 2, 2, 4)));

        // Alt 를 뗀 뒤에도 블록이 유지되어 입력이 모든 줄에 들어간다 (짧은 줄은 걸친 부분만 바뀜)
        h.type_text("X");
        assert_eq!(h.text(), "abXef\nabX\nabXef\nxyz");
        h.type_text("Y");
        assert_eq!(h.text(), "abXYef\nabXY\nabXYef\nxyz");
        assert_eq!(h.block(), Some(block(0, 4, 2, 4)));

        // 이어진 입력은 실행 취소 한 번에 모두 돌아가고, 수직 선택은 끝난다
        h.state.tabs[0].buffer.undo().unwrap();
        h.idle();
        assert_eq!(h.text(), "abcdef\nab\nabcdef\nxyz");
        assert_eq!(h.block(), None);
        h.state.tabs[0].buffer.redo().unwrap();
        assert_eq!(h.text(), "abXYef\nabXY\nabXYef\nxyz");
    }

    #[test]
    fn vertical_alt_drag_past_line_ends_pads_short_and_empty_lines() {
        let mut h = Harness::new("abcdef\n\nab\nuntouched");
        h.request_focus = true;
        h.idle();

        h.drag(h.point(0, 4), h.point(2, 4), Modifiers::ALT);
        assert_eq!(h.block(), Some(block(0, 4, 2, 4)));
        h.type_text("|");
        assert_eq!(h.text(), "abcd|ef\n    |\nab  |\nuntouched");

        // Backspace 는 방금 넣은 글자를 모든 줄에서 지운다 (채운 공백은 남음)
        h.press(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.text(), "abcdef\n    \nab  \nuntouched");
        // 블록 열 앞에 글자가 없는 줄(가상 공간)은 건드리지 않는다
        h.state.tabs[0].set_column_selection(block(0, 6, 2, 6));
        h.press(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.text(), "abcde\n    \nab  \nuntouched");
    }

    #[test]
    fn releasing_alt_during_drag_returns_to_normal_selection() {
        let mut h = Harness::new("abcdef\nabcdef\nabcdef");
        h.request_focus = true;
        h.idle();

        let alt = Modifiers::ALT;
        let none = Modifiers::NONE;
        h.drag_with(h.point(0, 1), h.point(2, 3), alt, &[alt, alt, none, none]);
        assert_eq!(h.block(), None);
        let sel = h.state.tabs[0].selection;
        assert_eq!(sel.anchor, Position { line: 0, column: 1 });
        assert_eq!(sel.head, Position { line: 2, column: 3 });

        // 반대로 드래그 도중 Alt 를 누르면 그때부터 수직 선택이 된다
        h.drag_with(h.point(0, 1), h.point(2, 3), none, &[none, alt, alt]);
        assert_eq!(h.block(), Some(block(0, 1, 2, 3)));
    }

    #[test]
    fn plain_drag_starts_at_press_point() {
        let mut h = Harness::new("abcdef\nabcdef");
        h.request_focus = true;
        h.idle();

        h.click(h.point(1, 5));
        h.drag(h.point(0, 1), h.point(0, 4), Modifiers::NONE);
        let sel = h.state.tabs[0].selection;
        assert_eq!((sel.anchor, sel.head), (Position { line: 0, column: 1 }, Position { line: 0, column: 4 }));

        // Shift 를 누르고 끌면 기존 선택 시작점에서 넓힌다
        h.drag(h.point(1, 2), h.point(1, 3), Modifiers::SHIFT);
        let sel = h.state.tabs[0].selection;
        assert_eq!((sel.anchor, sel.head), (Position { line: 0, column: 1 }, Position { line: 1, column: 3 }));
    }

    #[test]
    fn normal_click_escape_and_arrows_end_column_mode() {
        let mut h = Harness::new("abc\nabc\nabc");
        h.request_focus = true;
        h.idle();

        h.drag(h.point(0, 1), h.point(2, 1), Modifiers::ALT);
        assert!(h.block().is_some());
        h.click(h.point(1, 2));
        assert_eq!(h.block(), None);
        h.type_text("!");
        assert_eq!(h.text(), "abc\nab!c\nabc");

        h.drag(h.point(0, 1), h.point(2, 1), Modifiers::ALT);
        h.press(Key::Escape, Modifiers::NONE);
        assert_eq!(h.block(), None);
        h.type_text("?");
        assert_eq!(h.text(), "abc\nab!c\na?bc");

        h.drag(h.point(0, 1), h.point(2, 1), Modifiers::ALT);
        h.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(h.block(), None);
        assert_eq!(h.state.tabs[0].selection.head, Position { line: 2, column: 2 });
    }

    #[test]
    fn alt_shift_arrows_extend_block_and_edit_keys_apply_to_all_lines() {
        let mut h = Harness::new("abc\nabc\nabc\nabc");
        h.request_focus = true;
        h.idle();
        h.click(h.point(0, 1));

        let alt_shift = Modifiers::ALT | Modifiers::SHIFT;
        h.press(Key::ArrowDown, alt_shift);
        h.press(Key::ArrowDown, alt_shift);
        assert_eq!(h.block(), Some(block(0, 1, 2, 1)));
        h.press(Key::ArrowRight, alt_shift);
        assert_eq!(h.block(), Some(block(0, 1, 2, 2)));

        // 폭이 있는 블록의 Backspace 는 블록 내용을 지운다
        h.press(Key::Backspace, Modifiers::NONE);
        assert_eq!(h.text(), "ac\nac\nac\nabc");
        assert_eq!(h.block(), Some(block(0, 1, 2, 1)));
        // 폭 0 블록의 Delete 는 줄마다 오른쪽 글자 하나를 지운다
        h.press(Key::Delete, Modifiers::NONE);
        assert_eq!(h.text(), "a\na\na\nabc");
        // Tab 은 모든 줄에 들여쓰기 단위를 넣는다
        h.press(Key::Tab, Modifiers::NONE);
        let indent = tab_insertion_unit(&h.state.config);
        assert_eq!(h.text(), format!("a{indent}\na{indent}\na{indent}\nabc"));
    }

    #[test]
    fn shift_tab_outdents_every_block_line() {
        let mut h = Harness::new("        a\n        b\n        c\nd");
        h.request_focus = true;
        h.idle();
        // 0열 폭 0 블록이어도 마지막 줄까지 내어쓴다
        h.state.tabs[0].set_column_selection(block(0, 0, 2, 0));
        h.press(Key::Tab, Modifiers::SHIFT);
        let unit = h.state.config.effective_tab_size();
        let rest = " ".repeat(8 - unit.min(8));
        assert_eq!(h.text(), format!("{rest}a\n{rest}b\n{rest}c\nd"));
        assert_eq!(h.block(), None);
    }

    #[test]
    fn ime_composition_is_shown_and_committed_on_every_block_line() {
        let mut h = Harness::new("ab\nab\nab");
        h.request_focus = true;
        h.idle();
        h.state.tabs[0].set_column_selection(block(0, 1, 2, 1));

        let preedit = |t: &str| Event::Ime(egui::ImeEvent::Preedit { text: t.to_string(), active_range_chars: None });
        h.frame(Modifiers::NONE, vec![preedit("ㅎ")]);
        h.idle();
        assert_eq!(h.text(), "ab\nab\nab", "조합 중에는 문서를 바꾸지 않는다");
        h.frame(Modifiers::NONE, vec![Event::Ime(egui::ImeEvent::Commit("한".to_string()))]);
        h.idle();
        assert_eq!(h.text(), "a한b\na한b\na한b");
        assert_eq!(h.block(), Some(block(0, 3, 2, 3)));

        // 폭이 있는 블록에서 조합을 시작하면 블록 내용을 먼저 지운다
        h.state.tabs[0].set_column_selection(block(0, 0, 2, 1));
        h.frame(Modifiers::NONE, vec![preedit("ㄱ")]);
        h.idle();
        assert_eq!(h.text(), "한b\n한b\n한b");
        h.frame(Modifiers::NONE, vec![Event::Ime(egui::ImeEvent::Commit("가".to_string()))]);
        h.idle();
        assert_eq!(h.text(), "가한b\n가한b\n가한b");

        // 확정 / 조합 시작 시 블록 지우기 / 확정이 각각 실행 취소 한 번씩이다
        for expected in ["한b\n한b\n한b", "a한b\na한b\na한b", "ab\nab\nab"] {
            h.state.tabs[0].buffer.undo().unwrap();
            assert_eq!(h.text(), expected);
        }
    }

    #[test]
    fn copy_cut_and_paste_use_block_text() {
        let mut h = Harness::new("abcd\nab\nabcd");
        h.request_focus = true;
        h.idle();
        let eol = h.state.tabs[0].line_ending.as_str().to_string();

        h.state.tabs[0].set_column_selection(block(0, 1, 2, 3));
        h.frame(Modifiers::NONE, vec![Event::Copy]);
        assert_eq!(h.copied.as_deref(), Some(["bc", "b", "bc"].join(&eol).as_str()));
        h.frame(Modifiers::NONE, vec![Event::Cut]);
        assert_eq!(h.text(), "ad\na\nad");
        assert_eq!(h.block(), Some(block(0, 1, 2, 1)));

        // 블록 줄 수와 같은 여러 줄 글자는 한 줄씩 나눠 넣는다
        h.frame(Modifiers::NONE, vec![Event::Paste("X\r\nY\r\nZ\r\n".to_string())]);
        assert_eq!(h.text(), "aXd\naY\naZd");
        // 줄 수가 다르면 블록 왼쪽 위에 그대로 붙여넣고 수직 선택을 끝낸다
        h.frame(Modifiers::NONE, vec![Event::Paste("1\n2".to_string())]);
        assert_eq!(h.text(), "aX1\n2d\naY\naZd");
        assert_eq!(h.block(), None);
        h.state.tabs[0].buffer.undo().unwrap();
        assert_eq!(h.text(), "aXd\naY\naZd");
    }

    #[test]
    fn block_taller_than_viewport_edits_lines_outside_screen() {
        let lines: Vec<String> = (0..3000).map(|i| format!("{i:04}")).collect();
        let mut h = Harness::new(&lines.join("\n"));
        h.request_focus = true;
        h.idle();
        h.state.tabs[0].set_column_selection(block(0, 4, 2999, 4));
        h.type_text(";");
        let text = h.text();
        assert!(text.lines().all(|l| l.ends_with(';')), "화면 밖 줄도 편집되어야 한다");
        assert_eq!(text.lines().count(), 3000);
        h.state.tabs[0].buffer.undo().unwrap();
        assert_eq!(h.text(), lines.join("\n"));
    }

    #[test]
    fn focus_stays_after_click_so_typing_continues() {
        let mut h = Harness::new("");
        h.idle();
        h.type_text("x");
        assert_eq!(h.text(), "", "클릭도 자동 포커스도 없으면 입력되지 않는다");

        h.click(Pos2::new(300.0, 10.0));
        h.type_text("abcd");
        assert_eq!(h.text(), "abcd");
    }

    #[test]
    fn requested_focus_accepts_typing_and_ime_without_click() {
        let mut h = Harness::new("");
        h.request_focus = true;
        // 포커스를 주는 프레임의 입력은 이전 화면의 것이므로 처리하지 않는다
        h.frame(Modifiers::NONE, vec![Event::Text("z".to_string())]);
        h.idle();
        assert_eq!(h.text(), "");

        h.type_text("ab");
        h.frame(Modifiers::NONE, vec![Event::Ime(egui::ImeEvent::Commit("한글".to_string()))]);
        h.idle();
        assert_eq!(h.text(), "ab한글");
    }

    #[test]
    fn editing_keys_stay_in_editor() {
        let mut h = Harness::new("one\ntwo");
        h.request_focus = true;
        h.idle();

        h.press(Key::ArrowDown, Modifiers::NONE);
        h.press(Key::ArrowRight, Modifiers::NONE);
        h.press(Key::Escape, Modifiers::NONE);
        h.press(Key::Tab, Modifiers::NONE);
        h.type_text("!");
        let indent = tab_insertion_unit(&h.state.config);
        assert_eq!(h.text(), format!("one\nt{indent}!wo"));
    }

    #[test]
    fn ctrl_tab_and_space_do_not_disturb_document() {
        let mut h = Harness::new("hello\nworld");
        h.request_focus = true;
        h.idle();

        h.press(Key::Tab, Modifiers::CTRL);
        assert_eq!(h.text(), "hello\nworld");

        // 마우스가 둘째 줄 위에 있어도 Space 는 커서 위치를 옮기지 않는다
        h.frame(Modifiers::NONE, vec![Event::PointerMoved(Pos2::new(300.0, 30.0))]);
        h.press(Key::Space, Modifiers::NONE);
        h.type_text(" ");
        assert_eq!(h.text(), " hello\nworld");
    }

    #[test]
    fn input_is_ignored_while_not_accepting() {
        let mut h = Harness::new("");
        h.request_focus = true;
        h.idle();

        h.accept_input = false;
        h.type_text("x");
        assert_eq!(h.text(), "");

        h.accept_input = true;
        h.type_text("y");
        assert_eq!(h.text(), "y");
    }
}
