//! 네이티브 플러그인이 데이터로 넘긴 화면([`View`])을 egui 로 그린다. (PLAN.md 21.3)
//!
//! 플러그인은 egui 를 모르고, 본체는 플러그인이 무엇을 하는지 모른다. 사용자의 조작은 [`UiEvent`] 로 모아
//! 호출자에게 돌려주며, 호출자가 플러그인에 전달한다.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use eframe::egui::collapsing_header::{CollapsingState, paint_default_icon};
use eframe::egui::{self, Align, Color32, FontId, Id, Key, Layout, RichText, TextEdit, Ui};
use mdx_core::config::AppConfig;
use mdx_core::theme::{Theme, ThemeKind};
use mdx_ext_api::ui::{SelectOption, TextStyle, UiEvent, View, Widget};
use mdx_markdown::DocumentLayout;
use mdx_syntax::SyntaxEngine;

use crate::fonts::to_color32;
use crate::markdown_view::{layout_snippet, show_snippet};
use crate::platform;

/// 선택 상자 항목이 이보다 많으면 검색 칸을 함께 표시한다
const SELECT_FILTER_THRESHOLD: usize = 12;

/// 선택 상자 목록의 최대 높이
const SELECT_POPUP_HEIGHT: f32 = 320.0;

/// 주의 글자 색 (밝은 테마, 어두운 테마). 밝은 바탕에서는 짙게 해야 읽힌다
const WARNING_COLORS: [Color32; 2] = [Color32::from_rgb(150, 90, 0), Color32::from_rgb(235, 168, 52)];

/// 오류 글자 색 (밝은 테마, 어두운 테마)
const ERROR_COLORS: [Color32; 2] = [Color32::from_rgb(190, 30, 30), Color32::from_rgb(240, 110, 110)];

/// 화면이 놓이는 곳
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// 우측 사이드바 (위·아래 고정 부분과 스크롤 본문)
    Sidebar,
    /// 설정 탭 (설정 창이 이미 스크롤하므로 차례로 이어 그림)
    Settings,
}

/// 플러그인 화면의 Markdown 배치 결과 보관함. 화면에서 사라진 글은 바로 버린다.
#[derive(Default)]
pub struct MarkdownSnippets {
    /// 내용·폭·글꼴·테마로 만든 키 → (배치, 마지막으로 그린 프레임에 쓰였는지)
    entries: HashMap<u64, (DocumentLayout, bool)>,
}

impl MarkdownSnippets {
    /// 이번에 그리지 않은 배치를 버리고 다음 프레임을 준비한다.
    fn end_frame(&mut self) {
        self.entries.retain(|_, (_, used)| std::mem::take(used));
    }
}

/// 화면을 그릴 때 필요한 본체 자원
pub struct DrawContext<'a> {
    /// 화면 ID (위젯 ID 가 다른 화면과 겹치지 않게 함)
    pub view_id: &'a str,
    /// 현재 테마
    pub theme: &'a Theme,
    /// 편집기 설정 (글꼴 크기)
    pub config: &'a AppConfig,
    /// 코드 블록 문법 강조
    pub syntax_engine: &'a SyntaxEngine,
    /// Markdown 배치 보관함
    pub snippets: &'a mut MarkdownSnippets,
}

/// 화면 하나를 그리고 사용자의 조작을 돌려준다.
///
/// 글자 입력은 `view` 안의 값을 바로 고치므로, 플러그인이 새 화면을 주기 전에도 입력이 끊기지 않는다.
pub fn draw_view(ui: &mut Ui, view: &mut View, placement: Placement, cx: &mut DrawContext<'_>) -> Vec<UiEvent> {
    let mut events = Vec::new();
    match placement {
        Placement::Settings => {
            for widget in view.header.iter_mut().chain(&mut view.body).chain(&mut view.footer) {
                draw_widget(ui, widget, cx, &mut events);
            }
        }
        Placement::Sidebar => {
            draw_all(ui, &mut view.header, cx, &mut events);
            if !view.header.is_empty() {
                ui.separator();
            }
            if !view.footer.is_empty() {
                // 입력창이 길어져도 대화 내용이 완전히 가려지지 않게 한다
                let max_height = (ui.available_height() * 0.7).max(120.0);
                egui::Panel::bottom(Id::unique(("mdx_ext_footer", cx.view_id)))
                    .resizable(false)
                    .frame(egui::Frame::NONE.inner_margin(egui::Margin { top: 6, ..Default::default() }))
                    .max_size(max_height)
                    .show(ui, |ui| {
                        draw_all(ui, &mut view.footer, cx, &mut events);
                    });
            }
            egui::ScrollArea::vertical()
                .id_salt(("mdx_ext_body", cx.view_id))
                .auto_shrink([false, false])
                .stick_to_bottom(view.stick_to_bottom)
                .show(ui, |ui| draw_all(ui, &mut view.body, cx, &mut events));
        }
    }
    cx.snippets.end_frame();
    events
}

/// 위젯 목록을 차례로 그린다.
fn draw_all(ui: &mut Ui, widgets: &mut [Widget], cx: &mut DrawContext<'_>, events: &mut Vec<UiEvent>) {
    for widget in widgets {
        draw_widget(ui, widget, cx, events);
    }
}

/// 위젯 하나를 그린다.
fn draw_widget(ui: &mut Ui, widget: &mut Widget, cx: &mut DrawContext<'_>, events: &mut Vec<UiEvent>) {
    match widget {
        Widget::Label { text, style } => draw_label(ui, text, *style, cx),
        Widget::Markdown { text } => draw_markdown(ui, text, cx),
        Widget::Button { id, text, enabled, primary } => {
            let mut button = egui::Button::new(text.as_str());
            if *primary {
                button = button.fill(ui.visuals().selection.bg_fill);
            }
            if ui.add_enabled(*enabled, button).clicked() {
                events.push(UiEvent::Click { id: id.clone() });
            }
        }
        Widget::TextInput { id, value, hint, rows, password, enabled } => {
            let widget_id = Id::unique(("mdx_ext_widget", cx.view_id, id.as_str()));
            let before = value.clone();
            let response = if *rows > 1 {
                let row_height = ui.text_style_height(&egui::TextStyle::Body);
                // 긴 글을 붙여 넣으면 입력창 안에서 스크롤한다
                egui::ScrollArea::vertical()
                    .id_salt(widget_id)
                    .max_height(row_height * (*rows as f32 * 2.5))
                    .show(ui, |ui| {
                        let edit = TextEdit::multiline(value)
                            .id(widget_id)
                            .desired_rows(*rows as usize)
                            .desired_width(f32::INFINITY)
                            .hint_text(hint.as_str());
                        ui.add_enabled(*enabled, edit)
                    })
                    .inner
            } else {
                let edit = TextEdit::singleline(value)
                    .id(widget_id)
                    .password(*password)
                    .desired_width(f32::INFINITY)
                    .hint_text(hint.as_str());
                ui.add_enabled(*enabled, edit)
            };
            // 한글 조합처럼 changed 로 알 수 없는 변화도 빠뜨리지 않도록 값을 직접 비교한다
            if *value != before {
                events.push(UiEvent::Text { id: id.clone(), value: value.clone() });
            }
            let enter = ui.input(|i| i.key_pressed(Key::Enter));
            let submitted = if *rows > 1 {
                response.has_focus() && enter && ui.input(|i| i.modifiers.command)
            } else {
                response.lost_focus() && enter
            };
            if submitted {
                events.push(UiEvent::Submit { id: id.clone() });
            }
        }
        Widget::Select { id, label, value, options, enabled } => {
            ui.horizontal(|ui| {
                if !label.is_empty() {
                    ui.label(label.as_str());
                }
                if let Some(picked) = ui.add_enabled_ui(*enabled, |ui| draw_select(ui, id, value, options, cx)).inner {
                    *value = picked.clone();
                    events.push(UiEvent::Select { id: id.clone(), value: picked });
                }
            });
        }
        Widget::Checkbox { id, text, checked, enabled } => {
            if ui.add_enabled(*enabled, egui::Checkbox::new(checked, text.as_str())).changed() {
                events.push(UiEvent::Toggle { id: id.clone(), checked: *checked });
            }
        }
        Widget::Row { children } => {
            ui.horizontal_wrapped(|ui| draw_all(ui, children, cx, events));
        }
        Widget::Group { children } => {
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                draw_all(ui, children, cx, events);
            });
        }
        Widget::Collapsible { id, title, default_open, children } => {
            let state_id = Id::unique(("mdx_ext_widget", cx.view_id, id.as_str()));
            let mut state = CollapsingState::load_with_default_open(ui.ctx(), state_id, *default_open);
            // 기본 제목은 줄지 않아 긴 글이 사이드바를 밀어 넓히므로, 폭에 맞춰 줄이는 제목을 직접 그린다
            let header = ui.horizontal(|ui| {
                state.show_toggle_button(ui, paint_default_icon);
                let text = RichText::new(title.as_str()).size((cx.config.font_size * 0.86).max(11.0));
                if ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click())).clicked() {
                    state.toggle(ui);
                }
            });
            state.show_body_indented(&header.response, ui, |ui| draw_all(ui, children, cx, events));
        }
        Widget::Separator => {
            ui.separator();
        }
        Widget::Space { height } => ui.add_space(height.clamp(0.0, 200.0)),
        // 더 새로운 SDK 의 위젯은 표시하지 않는다
        Widget::Unknown => {}
    }
}

/// 글자를 모양에 맞게 그린다. (선택·복사 가능)
fn draw_label(ui: &mut Ui, text: &str, style: TextStyle, cx: &DrawContext<'_>) {
    let rich = RichText::new(text);
    let dark = usize::from(cx.theme.kind == ThemeKind::Dark);
    let rich = match style {
        TextStyle::Normal | TextStyle::Unknown => rich,
        TextStyle::Heading => rich.heading(),
        TextStyle::Strong => rich.strong(),
        // egui 의 작은 글자(9pt)는 한글을 읽기 어려워 본문보다 조금만 줄인다
        TextStyle::Muted => {
            rich.size((cx.config.font_size * 0.86).max(11.0)).color(to_color32(cx.theme.ui.gutter_foreground))
        }
        TextStyle::Warning => rich.color(WARNING_COLORS[dark]),
        TextStyle::Error => rich.color(ERROR_COLORS[dark]),
        TextStyle::Code => {
            egui::Frame::NONE
                .fill(to_color32(cx.theme.ui.background))
                .inner_margin(egui::Margin::same(6))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    let font = FontId::monospace((cx.config.font_size * 0.88).max(10.0));
                    ui.add(egui::Label::new(rich.font(font)).wrap().selectable(true));
                });
            return;
        }
    };
    ui.add(egui::Label::new(rich).wrap().selectable(true));
}

/// Markdown 본문을 그린다. 같은 내용과 폭이면 배치를 다시 계산하지 않는다.
fn draw_markdown(ui: &mut Ui, text: &str, cx: &mut DrawContext<'_>) {
    let width = ui.available_width().max(80.0);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (text, width.round() as u32, cx.config.font_size.to_bits(), cx.theme.kind as u8).hash(&mut hasher);
    let (layout, used) = cx
        .snippets
        .entries
        .entry(hasher.finish())
        .or_insert_with(|| (layout_snippet(text, width, cx.config.font_size, cx.syntax_engine), true));
    *used = true;
    if let Some(url) = show_snippet(ui, layout, cx.theme, cx.config.font_size)
        && let Err(e) = platform::open_external_url(&url)
    {
        eprintln!("[mdx] {e}");
    }
}

/// 선택 상자를 그리고 새로 고른 값을 돌려준다.
fn draw_select(ui: &mut Ui, id: &str, value: &str, options: &[SelectOption], cx: &DrawContext<'_>) -> Option<String> {
    let widget_id = Id::unique(("mdx_ext_widget", cx.view_id, id));
    let selected = options.iter().find(|o| o.value == value).map_or(value, |o| o.label.as_str());
    let filtering = options.len() > SELECT_FILTER_THRESHOLD;
    let mut combo = egui::ComboBox::from_id_salt(widget_id)
        .width(ui.available_width())
        .height(SELECT_POPUP_HEIGHT)
        .truncate()
        .selected_text(if selected.is_empty() { "—" } else { selected });
    if filtering {
        // 검색 칸을 눌러도 목록이 닫히지 않게 한다
        combo = combo.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    }
    combo
        .show_ui(ui, |ui| {
            let mut filter = String::new();
            if filtering {
                filter = ui.data_mut(|d| d.get_temp::<String>(widget_id)).unwrap_or_default();
                let edit = ui.add(TextEdit::singleline(&mut filter).desired_width(f32::INFINITY).hint_text("🔍"));
                if edit.changed() {
                    ui.data_mut(|d| d.insert_temp(widget_id, filter.clone()));
                }
            }
            let filter = filter.trim().to_lowercase();
            let mut picked = None;
            ui.with_layout(Layout::top_down_justified(Align::LEFT), |ui| {
                for option in options {
                    let matches = |text: &str| text.to_lowercase().contains(&filter);
                    if !filter.is_empty() && !matches(&option.label) && !matches(&option.value) {
                        continue;
                    }
                    if ui.selectable_label(option.value == value, option.label.as_str()).clicked() {
                        picked = Some(option.value.clone());
                        ui.data_mut(|d| d.remove::<String>(widget_id));
                        ui.close();
                    }
                }
            });
            picked
        })
        .inner
        .flatten()
        .filter(|picked| picked != value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, Pos2, RawInput, Rect, Vec2};

    /// 모든 위젯이 들어 있는 시험용 화면
    fn sample() -> View {
        let options = (0..20).map(|n| SelectOption::new(format!("v{n}"), format!("항목 {n}"))).collect();
        let text_input = |id: &str, rows| Widget::TextInput {
            id: id.into(),
            value: String::new(),
            hint: "안내".into(),
            rows,
            password: false,
            enabled: true,
        };
        View {
            header: vec![Widget::row(vec![Widget::button("new", "새로"), Widget::styled("상태", TextStyle::Muted)])],
            body: vec![
                Widget::styled("제목", TextStyle::Heading),
                Widget::styled("코드", TextStyle::Code),
                Widget::styled("경고", TextStyle::Warning),
                Widget::markdown("# 제목\n\n**굵게** [링크](https://example.com)\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```rust\nfn main() {}\n```\n\n![그림](https://example.com/a.png)\n\n```mermaid\ngraph TD; A-->B\n```"),
                Widget::group(vec![Widget::checkbox("c", "확인", true), Widget::Separator, Widget::Space { height: 4.0 }]),
                Widget::Collapsible { id: "r".into(), title: "접기".into(), default_open: true, children: vec![Widget::label("안")] },
                Widget::Unknown,
            ],
            footer: vec![text_input("prompt", 3), text_input("line", 1), Widget::select("s", "선택", "v1", options)],
            stick_to_bottom: true,
        }
    }

    /// 화면을 한 프레임 그린다.
    fn frame(ctx: &egui::Context, view: &mut View, placement: Placement, mut events: Vec<Event>, modifiers: Modifiers) -> Vec<UiEvent> {
        events.insert(0, Event::ModifiersChanged(modifiers));
        let (theme, config, engine) = (Theme::builtin_dark(), AppConfig::default(), SyntaxEngine::new());
        let mut snippets = MarkdownSnippets::default();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(340.0, 700.0))),
            events,
            ..Default::default()
        };
        let mut out = Vec::new();
        let mut output = ctx.run_ui(input, |ui| {
            let mut cx = DrawContext { view_id: "v", theme: &theme, config: &config, syntax_engine: &engine, snippets: &mut snippets };
            out.extend(draw_view(ui, view, placement, &mut cx));
        });
        output.textures_delta.clear();
        assert!(snippets.entries.len() == 1, "Markdown 배치는 쓰는 동안 보관한다");
        out
    }

    #[test]
    fn long_content_does_not_widen_the_view() {
        let ctx = egui::Context::default();
        let long = "아주 긴 제목 ".repeat(40);
        let mut view = View {
            header: vec![Widget::row(vec![Widget::button("a", "버튼"), Widget::styled(&long, TextStyle::Muted)])],
            body: vec![
                Widget::Collapsible { id: "c".into(), title: long.clone(), default_open: true, children: vec![Widget::styled(&long, TextStyle::Code)] },
                Widget::group(vec![Widget::styled("C:/".to_string() + &"x".repeat(400), TextStyle::Strong)]),
                Widget::markdown(format!("{long}\n\n```\n{}\n```\n\n| a |\n|---|\n| {long} |", "y".repeat(400))),
            ],
            footer: vec![Widget::select("s", "모델", "v", vec![SelectOption::new("v", &long)])],
            stick_to_bottom: true,
        };
        let (theme, config, engine) = (Theme::builtin_light(), AppConfig::default(), SyntaxEngine::new());
        let mut snippets = MarkdownSnippets::default();
        let mut width = 0.0;
        for _ in 0..3 {
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0)));
            let mut output = ctx.run_ui(RawInput { screen_rect, ..Default::default() }, |ui| {
                let panel = egui::Panel::right("side").default_size(330.0).show(ui, |ui| {
                    let mut cx = DrawContext { view_id: "v", theme: &theme, config: &config, syntax_engine: &engine, snippets: &mut snippets };
                    draw_view(ui, &mut view, Placement::Sidebar, &mut cx);
                });
                width = panel.response.rect.width();
            });
            output.textures_delta.clear();
        }
        assert!(width < 350.0, "사이드바가 {width} 까지 넓어졌다");
    }

    #[test]
    fn draws_every_widget_and_reports_text_and_submit() {
        let ctx = egui::Context::default();
        let mut view = sample();
        for placement in [Placement::Settings, Placement::Sidebar] {
            assert!(frame(&ctx, &mut view, placement, vec![], Modifiers::NONE).is_empty());
        }

        // 여러 줄 입력: 글자는 바로 반영되고 Ctrl+Enter 로 보낸다. Enter 만 누르면 줄을 바꾼다
        ctx.memory_mut(|m| m.request_focus(Id::unique(("mdx_ext_widget", "v", "prompt"))));
        let key = |modifiers| Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers };
        frame(&ctx, &mut view, Placement::Sidebar, vec![], Modifiers::NONE);
        let events = frame(&ctx, &mut view, Placement::Sidebar, vec![Event::Text("안녕".into())], Modifiers::NONE);
        assert_eq!(events, [UiEvent::Text { id: "prompt".into(), value: "안녕".into() }]);
        let events = frame(&ctx, &mut view, Placement::Sidebar, vec![key(Modifiers::NONE)], Modifiers::NONE);
        assert_eq!(events, [UiEvent::Text { id: "prompt".into(), value: "안녕\n".into() }]);
        let events = frame(&ctx, &mut view, Placement::Sidebar, vec![key(Modifiers::COMMAND)], Modifiers::COMMAND);
        assert_eq!(events, [UiEvent::Submit { id: "prompt".into() }]);
        assert!(ctx.text_edit_focused());
    }
}
