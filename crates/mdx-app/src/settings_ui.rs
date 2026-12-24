//! 별도 OS 창(독립 뷰포트) 설정 UI 및 기본 글꼴 선택 (PLAN.md Phase 13 / HISTORY.md D-18).
//!
//! - `egui::Context::show_viewport_immediate` 를 사용해 설정 창을 메인 창과 분리된 별도 OS 창으로 표시한다.
//! - 다중 뷰포트를 지원하지 않는 백엔드(`ViewportClass::Embedded`)에서는 내부 `egui::Window` 로 안전하게 폴백한다.

use eframe::egui;
use egui::{Key, RichText, Ui};
use mdx_core::config::{MAX_TAB_SIZE, MIN_TAB_SIZE};
use mdx_core::i18n::UiLanguage;
use mdx_core::theme::ThemePreference;

use crate::assoc::{self, AssocOs, AssocState};
use crate::fonts::{discover_available_fonts, to_color32};
use crate::state::{AppState, SettingsTab};

/// 설정 창 뷰포트 고정 식별자
const SETTINGS_VIEWPORT_SALT: &str = "mdx_settings_separate_window";

/// 설정 창 초기 너비 (pt)
const SETTINGS_DEFAULT_WIDTH: f32 = 540.0;

/// 설정 창 초기 높이 (pt)
const SETTINGS_DEFAULT_HEIGHT: f32 = 640.0;

/// 설정 창이 열려 있으면 별도 OS 창으로 렌더링한다. (PLAN.md 13.1, 13.4)
pub fn show_settings_window(ctx: &egui::Context, state: &mut AppState) -> bool {
    if !state.settings_open {
        return false;
    }
    let mut extensions_changed = false;

    // 설정 창이 처음 열릴 때 시스템 글꼴 메타데이터를 1회 지연 스캔한다 (시작 속도 영향 없음)
    if state.available_fonts.is_none() {
        let bundled = bundled_fonts_dir();
        let user = state.paths.config_dir.join("fonts");
        state.available_fonts = Some(discover_available_fonts(bundled.as_deref(), Some(&user)));
    }

    let viewport_id = egui::ViewportId::from_hash_of(SETTINGS_VIEWPORT_SALT);
    let title = format!("{} — {}", state.i18n.get("cmd_view_settings"), mdx_core::APP_NAME);
    let builder = egui::ViewportBuilder::default()
        .with_title(title.clone())
        .with_inner_size([SETTINGS_DEFAULT_WIDTH, SETTINGS_DEFAULT_HEIGHT])
        .with_min_inner_size([400.0, 420.0]);

    ctx.show_viewport_immediate(viewport_id, builder, |ui, class| {
        let sub_ctx = ui.ctx().clone();
        if class == egui::ViewportClass::EmbeddedWindow {
            // 다중 뷰포트 미지원 환경 폴백
            let mut open = true;
            egui::Window::new(&title)
                .open(&mut open)
                .collapsible(false)
                .default_width(SETTINGS_DEFAULT_WIDTH)
                .show(&sub_ctx, |ui| {
                    extensions_changed |= draw_settings_body(ui, state);
                });
            if !open {
                state.settings_open = false;
            }
        } else {
            if state.settings_focus_requested {
                sub_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                state.settings_focus_requested = false;
            }
            if sub_ctx.input(|i| i.viewport().close_requested()) || sub_ctx.input(|i| i.key_pressed(Key::Escape)) {
                state.settings_open = false;
                return;
            }
            let panel_fill = to_color32(state.active_theme().ui.panel_background);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(panel_fill).inner_margin(egui::Margin::same(14)))
                .show(ui, |ui| {
                    extensions_changed |= draw_settings_body(ui, state);
                });
        }
    });
    extensions_changed
}

/// 실행 파일 옆 번들 폰트 폴더 경로(`assets/fonts`)를 반환한다.
pub fn bundled_fonts_dir() -> Option<std::path::PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("assets").join("fonts")))
}

/// 설정 창 본문을 6개 기본 탭과 확장이 기여한 탭으로 렌더링하고 변경 시 즉시 저장한다.
///
/// 확장 목록·활성 상태가 바뀌면 호출자가 런타임을 다시 로드하도록 `true` 를 반환한다.
fn draw_settings_body(ui: &mut Ui, state: &mut AppState) -> bool {
    let mut changed = false;
    let mut extensions_changed = false;
    let mut lang_changed: Option<UiLanguage> = None;

    ui.horizontal_wrapped(|ui| {
        // 고정 순서의 6개 탭 중 현재 선택 항목만 본문에 표시한다.
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::General,
            state.i18n.get("settings_section_general"),
        );
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::Font,
            state.i18n.get("settings_section_font"),
        );
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::Editor,
            state.i18n.get("settings_section_editor"),
        );
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::GitMcp,
            state.i18n.get("settings_section_git_mcp"),
        );
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::DefaultPrograms,
            state.i18n.get("settings_section_default_programs"),
        );
        ui.selectable_value(
            &mut state.settings_tab,
            SettingsTab::Extensions,
            state.i18n.get("settings_section_extensions"),
        );
        // 네이티브 플러그인이 기여한 설정 탭 (21.3)
        for (index, tab) in state.ext.settings_tabs.iter().enumerate() {
            ui.selectable_value(&mut state.settings_tab, SettingsTab::ExtensionView(index), tab.title.as_str());
        }
    });
    ui.separator();

    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        match state.settings_tab {
            SettingsTab::General => {
                // 일반 탭은 설치 모드, UI 언어, 테마만 표시한다.
                ui.heading(state.i18n.get("settings_section_general"));
                ui.label(format!(
                    "모드: {}",
                    if state.paths.portable { "휴대용 (Portable)" } else { "일반" }
                ));
                ui.small(format!("설정 파일: {}", state.paths.config_file.display()));
                ui.add_space(6.0);

                let old_memo_enabled = state.config.memo_enabled;
                if ui
                    .checkbox(&mut state.config.memo_enabled, state.i18n.get("settings_memo_enabled"))
                    .changed()
                {
                    let enabled = state.config.memo_enabled;
                    state.config.memo_enabled = old_memo_enabled;
                    match state.set_memo_enabled(enabled) {
                        Ok((count, warnings)) => {
                            if count > 0 {
                                state.notify(state.i18n.format("memo_restored", &[("count", &count.to_string())]));
                            }
                            if !warnings.is_empty() {
                                state.notify(format!("{} {}", state.i18n.get("memo_restore_warning"), warnings.join(" | ")));
                            }
                        }
                        Err(error) => {
                            state.notify(state.i18n.format("memo_setting_failed", &[("error", &error)]));
                        }
                    }
                }
                ui.small(state.i18n.format(
                    "settings_memo_path",
                    &[("path", &crate::recovery::recovery_dir(&state.paths).display().to_string())],
                ));

                ui.horizontal(|ui| {
                    ui.label("UI 언어:");
                    if ui
                        .selectable_label(state.config.language == UiLanguage::Ko, "한국어")
                        .clicked()
                    {
                        lang_changed = Some(UiLanguage::Ko);
                    }
                    if ui
                        .selectable_label(state.config.language == UiLanguage::En, "English")
                        .clicked()
                    {
                        lang_changed = Some(UiLanguage::En);
                    }
                });

                let active_custom_name = state.active_custom_theme().map(|t| t.display_name.clone());
                ui.horizontal(|ui| {
                    ui.label(format!("{}:", state.i18n.get("menu_view_theme")));
                    // 내장 테마 3종 선택
                    for (pref, key) in [
                        (ThemePreference::System, "theme_system"),
                        (ThemePreference::Light, "theme_light"),
                        (ThemePreference::Dark, "theme_dark"),
                    ] {
                        let active = active_custom_name.is_none() && state.config.theme == pref;
                        if ui.selectable_label(active, state.i18n.get(key)).clicked() {
                            state.config.custom_theme = None;
                            state.config.theme = pref;
                            state.theme_dirty = true;
                            changed = true;
                        }
                    }
                });

                if !state.ext.custom_themes.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(format!("{}:", state.i18n.get("theme_extensions_label")));
                        let names: Vec<String> =
                            state.ext.custom_themes.iter().map(|t| t.display_name.clone()).collect();
                        // 활성화된 확장이 기여한 커스텀 테마 선택 버튼을 순서대로 렌더링한다
                        for name in names {
                            let active = active_custom_name.as_deref() == Some(name.as_str());
                            if ui.selectable_label(active, &name).clicked() {
                                state.config.custom_theme = Some(name);
                                state.theme_dirty = true;
                                changed = true;
                            }
                        }
                    });
                }
            }
            SettingsTab::Font => {
                // 글꼴 탭은 선택, 검색, 미리보기 설정만 표시한다.
                ui.heading(state.i18n.get("settings_section_font"));
                let current_label = state
                    .config
                    .font_family
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| state.i18n.get("settings_font_system_default"))
                    .to_string();

                ui.horizontal(|ui| {
                    ui.label(format!("{}:", state.i18n.get("settings_font_family")));
                    ui.strong(current_label);
                    if state.config.font_family.is_some()
                        && ui.small_button(state.i18n.get("settings_font_system_default")).clicked()
                    {
                        state.config.font_family = None;
                        state.font_dirty = true;
                        changed = true;
                    }
                });

                if ui
                    .add(egui::Slider::new(&mut state.config.font_size, 10.0..=28.0).text("글꼴 크기"))
                    .changed()
                {
                    state.theme_dirty = true;
                    changed = true;
                }

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut state.settings_font_filter)
                            .hint_text(state.i18n.get("settings_font_search_placeholder"))
                            .desired_width(240.0),
                    );
                    if ui.button(state.i18n.get("settings_font_refresh")).clicked() {
                        let bundled = bundled_fonts_dir();
                        let user = state.paths.config_dir.join("fonts");
                        state.available_fonts = Some(discover_available_fonts(bundled.as_deref(), Some(&user)));
                    }
                    let total = state.available_fonts.as_ref().map_or(0, Vec::len);
                    ui.small(state.i18n.format("settings_font_count", &[("count", &total.to_string())]));
                });

                let filter = state.settings_font_filter.trim().to_lowercase();
                let mut chosen_font: Option<Option<String>> = None;
                let bg = to_color32(state.active_theme().ui.background);
                let border = to_color32(state.active_theme().ui.border);

                egui::Frame::NONE
                    .fill(bg)
                    .stroke(egui::Stroke::new(1.0, border))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("settings_font_list")
                            .max_height(150.0)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                let sys_label = state.i18n.get("settings_font_system_default");
                                if filter.is_empty() || sys_label.to_lowercase().contains(&filter) {
                                    let is_sys = state.config.font_family.is_none();
                                    let prefix = if is_sys { "✓ " } else { "   " };
                                    if ui
                                        .add_sized(
                                            [ui.available_width(), 22.0],
                                            egui::Button::selectable(is_sys, ())
                                                .left_text(format!("{prefix}{sys_label}")),
                                        )
                                        .clicked()
                                    {
                                        chosen_font = Some(None);
                                    }
                                }

                                if let Some(list) = &state.available_fonts {
                                    // 검색어와 일치하는 글꼴 후보만 렌더링
                                    for cand in list {
                                        if !filter.is_empty() && !cand.family.to_lowercase().contains(&filter) {
                                            continue;
                                        }
                                        let active = state
                                            .config
                                            .font_family
                                            .as_deref()
                                            .is_some_and(|f| f.eq_ignore_ascii_case(&cand.family));
                                        let prefix = if active { "✓ " } else { "   " };
                                        if ui
                                            .add_sized(
                                                [ui.available_width(), 22.0],
                                                egui::Button::selectable(active, ())
                                                    .left_text(format!("{prefix}{}", cand.family)),
                                            )
                                            .clicked()
                                        {
                                            chosen_font = Some(Some(cand.family.clone()));
                                        }
                                    }
                                }
                            });
                    });

                if let Some(selected) = chosen_font {
                    state.config.font_family = selected;
                    state.font_dirty = true;
                    changed = true;
                }

                // 실시간 글꼴 미리보기
                ui.add_space(4.0);
                ui.small(state.i18n.get("settings_font_preview"));
                egui::Frame::NONE
                    .fill(bg)
                    .stroke(egui::Stroke::new(1.0, border))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("가나다라마바사 ABCabc 0123 !@# SELECT * FROM users;")
                                .monospace()
                                .size(state.config.font_size.clamp(10.0, 24.0)),
                        );
                        ui.label(
                            RichText::new("MDX 문서 모드 미리보기 — Markdown & Code Editor")
                                .size((state.config.font_size * 0.95).clamp(10.0, 22.0)),
                        );
                    });
            }
            SettingsTab::Editor => {
                // 편집기 탭은 입력과 표시 동작 설정만 표시한다.
                ui.heading(state.i18n.get("settings_section_editor"));
                if ui.checkbox(&mut state.config.show_line_numbers, "줄 번호 표시").changed() {
                    changed = true;
                }
                if ui.checkbox(&mut state.config.insert_spaces, "Tab 입력 시 공백 삽입").changed() {
                    changed = true;
                }
                ui.horizontal(|ui| {
                    ui.label("Tab 공백 개수:");
                    if ui
                        .add_enabled(
                            state.config.insert_spaces,
                            egui::DragValue::new(&mut state.config.tab_size)
                                .range(MIN_TAB_SIZE..=MAX_TAB_SIZE)
                                .speed(0.1)
                                .suffix("개"),
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });
                if ui.checkbox(&mut state.config.word_wrap, "긴 줄 자동 줄 바꿈 (Word Wrap)").changed() {
                    changed = true;
                }
                if ui
                    .checkbox(&mut state.config.allow_remote_images, "Markdown 원격 이미지 허용")
                    .changed()
                {
                    changed = true;
                }
            }
            SettingsTab::GitMcp => {
                // Git / MCP 탭은 외부 연동 및 자동 갱신 설정만 표시한다.
                ui.heading(state.i18n.get("settings_section_git_mcp"));
                if ui
                    .add(
                        egui::Slider::new(&mut state.config.git_auto_fetch_minutes, 0..=60)
                            .text("Git 자동 Fetch 주기(분, 0=끔)"),
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut state.config.mcp_auto_launch, "MCP 요청 시 에디터 자동 실행")
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut state.config.mcp_confirm_destructive, "MCP 파괴적 커맨드 실행 전 확인")
                    .changed()
                {
                    changed = true;
                }
            }
            SettingsTab::DefaultPrograms => {
                // 기본 프로그램 탭은 언어별 파일 연결 등록을 표시한다.
                draw_default_programs_tab(ui, state);
            }
            SettingsTab::Extensions => {
                // 확장 기능 관리는 사이드바 대신 설정 창에서 활성 상태와 오류를 함께 표시한다.
                ui.heading(state.i18n.get("settings_section_extensions"));
                extensions_changed = crate::ext_ui::draw_extensions_settings(ui, state);
            }
            SettingsTab::ExtensionView(index) => {
                if let Some(tab) = state.ext.settings_tabs.get(index).cloned() {
                    crate::ext_ui::draw_extension_view(ui, state, &tab, crate::native_ui::Placement::Settings);
                }
            }
        }
    });

    if let Some(lang) = lang_changed {
        state.set_ui_language(lang);
    }
    if changed {
        let _ = state.config.save(&state.paths.config_file);
    }
    extensions_changed
}

/// 언어 목록에서 선택해 기본 프로그램으로 등록·해제하는 탭을 그린다. (PLAN.md 17.6)
fn draw_default_programs_tab(ui: &mut Ui, state: &mut AppState) {
    let os = AssocOs::current();
    let languages = assoc::registrable_languages(os);

    ui.heading(state.i18n.get("settings_section_default_programs"));
    let excluded = assoc::dotted_extensions(os.directly_executed_extensions());
    ui.small(state.i18n.format("assoc_excluded_hint", &[("exts", &excluded)]));
    ui.add_space(4.0);

    let bg = to_color32(state.active_theme().ui.background);
    let border = to_color32(state.active_theme().ui.border);
    egui::Frame::NONE
        .fill(bg)
        .stroke(egui::Stroke::new(1.0, border))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("settings_assoc_languages")
                // 상태와 버튼이 들어갈 높이를 남기고 창 높이를 따라간다
                .max_height((ui.available_height() - 130.0).max(160.0))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // Markdown 최상단, 나머지는 이름순. 등록될 확장자를 함께 표시한다
                    for lang in &languages {
                        let active = state.assoc_selected == lang.id;
                        let label =
                            format!("{} — {}", lang.display_name, assoc::dotted_extensions(&lang.extensions));
                        if ui
                            .add_sized(
                                [ui.available_width(), 22.0],
                                egui::Button::selectable(active, ()).left_text(label).truncate(),
                            )
                            .clicked()
                        {
                            state.assoc_selected = lang.id;
                        }
                    }
                });
        });
    ui.add_space(6.0);

    let Some(selected) = languages.iter().find(|l| l.id == state.assoc_selected) else {
        return;
    };
    // 선택이 바뀌었거나 캐시가 비었을 때만 시스템 상태를 조회한다
    if state.assoc_status.as_ref().is_none_or(|(id, _)| *id != selected.id) {
        state.assoc_status = Some((selected.id, assoc::query(selected.id)));
    }
    // 목록을 스크롤해도 아래 상태와 버튼의 대상이 보이도록 선택 언어를 표시한다
    ui.strong(format!("{} — {}", selected.display_name, assoc::dotted_extensions(&selected.extensions)));
    let registered = draw_association_status(ui, state);

    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(state.i18n.get("assoc_register")).clicked() {
            match state.register_file_association(selected.id) {
                // Windows 는 확정이 남아 있으면 MDX 의 기본 앱 설정 페이지를 연다
                Ok(status) if !status.pending.is_empty() => open_default_apps(state),
                Ok(_) => {}
                Err(error) => notify_association_error(state, &error),
            }
        }
        if ui
            .add_enabled(registered, egui::Button::new(state.i18n.get("assoc_unregister")))
            .clicked()
            && let Err(error) = state.unregister_file_association(selected.id)
        {
            notify_association_error(state, &error);
        }
        if os == AssocOs::Windows && ui.button(state.i18n.get("assoc_open_default_apps")).clicked() {
            open_default_apps(state);
        }
    });
}

/// 선택 언어의 등록 상태를 표시하고, 등록되어 있는지 돌려준다.
fn draw_association_status(ui: &mut Ui, state: &AppState) -> bool {
    let Some((_, result)) = &state.assoc_status else {
        return false;
    };
    let ok_color = egui::Color32::from_rgb(76, 175, 80);
    let warn_color = egui::Color32::from_rgb(235, 168, 52);
    let mut lines: Vec<(String, egui::Color32)> = Vec::new();
    let mut registered = true;
    match result {
        Err(error) => {
            lines.push((state.i18n.format("assoc_failed", &[("error", error)]), warn_color));
        }
        Ok(status) if status.state == AssocState::Unregistered => {
            registered = false;
            lines.push((state.i18n.get("assoc_status_unregistered").to_string(), ui.visuals().text_color()));
        }
        Ok(status) => {
            if status.is_complete() {
                lines.push((state.i18n.get("assoc_status_registered").to_string(), ok_color));
            }
            if status.state == AssocState::RegisteredOtherPath {
                lines.push((state.i18n.get("assoc_status_path_mismatch").to_string(), warn_color));
            }
            let pending_key = match AssocOs::current() {
                AssocOs::Windows => "assoc_status_pending_windows",
                AssocOs::Linux => "assoc_status_pending_linux",
            };
            for (key, exts) in [("assoc_status_missing", &status.missing), (pending_key, &status.pending)] {
                if !exts.is_empty() {
                    let text = state.i18n.format(key, &[("exts", &assoc::dotted_extensions(exts))]);
                    lines.push((text, warn_color));
                }
            }
        }
    }
    // 상태 줄을 순서대로 표시한다
    for (text, color) in lines {
        ui.add(egui::Label::new(RichText::new(text).color(color)).wrap());
    }
    registered
}

/// Windows 의 기본 앱 설정 페이지를 연다. 다른 OS 에는 해당 화면이 없다.
fn open_default_apps(state: &mut AppState) {
    #[cfg(windows)]
    if let Err(error) = crate::win_assoc::open_default_apps_settings() {
        notify_association_error(state, &error);
    }
    #[cfg(not(windows))]
    let _ = state;
}

/// 파일 연결 처리 오류를 알린다.
fn notify_association_error(state: &mut AppState, error: &str) {
    let message = state.i18n.format("assoc_failed", &[("error", error)]);
    state.notify(message);
}

#[cfg(test)]
mod tests {
    use super::draw_settings_body;
    use crate::state::{AppState, SettingsTab};
    use eframe::egui::{self, Pos2, RawInput, Rect, Vec2};

    /// 설정 탭 6개를 차례로 한 프레임씩 그려 각 분기가 패닉 없이 동작하는지 확인한다.
    #[test]
    fn renders_every_settings_tab() {
        let mut state = AppState::new(false);
        let ctx = egui::Context::default();

        for tab in [
            SettingsTab::General,
            SettingsTab::Font,
            SettingsTab::Editor,
            SettingsTab::GitMcp,
            SettingsTab::DefaultPrograms,
            SettingsTab::Extensions,
        ] {
            state.settings_tab = tab;
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(600.0, 500.0))),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let _ = draw_settings_body(ui, &mut state);
            });
            output.textures_delta.clear();
        }
    }
}
