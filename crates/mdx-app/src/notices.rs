//! 프로그램 라이선스와 써드파티 고지 팝업.

use eframe::egui::{self, RichText};
use mdx_core::i18n::I18nCatalog;

/// MDX 자체 라이선스 원문. 저장소 루트 파일을 직접 포함해 화면과 배포 고지의 불일치를 막는다.
pub const MDX_LICENSE: &str = include_str!("../../../LICENSE");

/// 자동 생성된 써드파티 고지 원문. 생성 스크립트 출력 파일 자체를 실행 파일에 포함한다.
pub const THIRD_PARTY_NOTICES: &str = include_str!("../../../THIRD_PARTY_NOTICES.md");

/// 팝업의 「전체 복사」 버튼에 사용할 두 고지 원문을 합친다.
fn copyable_notices() -> String {
    let mut text = String::with_capacity(MDX_LICENSE.len() + THIRD_PARTY_NOTICES.len() + 32);
    text.push_str("# MDX License\n\n");
    text.push_str(MDX_LICENSE);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("\n\n");
    text.push_str(THIRD_PARTY_NOTICES);
    text
}

/// 프로그램 및 써드파티 고지를 스크롤 가능한 모달 창으로 표시한다.
pub fn show_license_notices_modal(ctx: &egui::Context, open: &mut bool, i18n: &I18nCatalog) {
    if !*open {
        return;
    }

    let mut close_requested = false;
    egui::Window::new(i18n.get("notices_window_title"))
        .id(egui::Id::unique("mdx_license_notices_window"))
        .open(open)
        .collapsible(false)
        .resizable(true)
        .default_width(680.0)
        .default_height(580.0)
        .min_width(420.0)
        .min_height(320.0)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.label(i18n.get("notices_intro"));
            ui.horizontal(|ui| {
                if ui.button(i18n.get("notices_copy_all")).clicked() {
                    ui.ctx().copy_text(copyable_notices());
                }
                if ui.button(i18n.get("notices_close")).clicked() {
                    close_requested = true;
                }
            });
            ui.separator();

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::CollapsingHeader::new(i18n.get("notices_mdx_license"))
                        .default_open(true)
                        .show(ui, |ui| {
                            ui.add(egui::Label::new(RichText::new(MDX_LICENSE).monospace().size(12.0)));
                        });

                    ui.add_space(8.0);
                    ui.heading(i18n.get("notices_third_party"));
                    let (preamble, sections) = THIRD_PARTY_NOTICES
                        .split_once("\n## ")
                        .unwrap_or((THIRD_PARTY_NOTICES, ""));
                    ui.add(egui::Label::new(RichText::new(preamble).monospace().size(12.0)));

                    // 각 고지 섹션은 접어 두어 520개 크레이트 문서의 배치 부하를 피한다.
                    for (index, section) in sections.split("\n## ").enumerate() {
                        let (heading, body) = section.split_once('\n').unwrap_or((section, ""));
                        egui::CollapsingHeader::new(heading)
                            .id_salt(format!("license_notice_section_{index}_{heading}"))
                            .default_open(index == 0)
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(RichText::new(body.trim()).monospace().size(12.0)));
                            });
                    }
                });
        });
    if close_requested {
        *open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::AppState;
    use egui::{Pos2, RawInput, Rect, Vec2};

    /// 실행 파일에 포함할 원문이 프로젝트 고지 파일과 법적 식별자를 유지하는지 확인한다.
    #[test]
    fn embedded_notices_keep_license_and_generated_sections() {
        assert!(MDX_LICENSE.contains("Apache License"));
        assert!(MDX_LICENSE.contains("Version 2.0"));
        assert!(THIRD_PARTY_NOTICES.contains("scripts/gen_notices.ps1"));
        assert!(THIRD_PARTY_NOTICES.contains("Visual Studio Code"));
        assert!(THIRD_PARTY_NOTICES.contains("Google Material Icons"));
        assert!(THIRD_PARTY_NOTICES.contains("Rust 크레이트 의존성"));

        let copied = copyable_notices();
        assert!(copied.starts_with("# MDX License\n\n"));
        assert!(copied.contains(MDX_LICENSE));
        assert!(copied.contains(THIRD_PARTY_NOTICES));
    }

    /// 라이선스 본문과 접힌 써드파티 섹션이 실제 egui 프레임에서 패닉 없이 렌더링되는지 확인한다.
    #[test]
    fn renders_license_notices_window() {
        let state = AppState::new(false);
        let ctx = egui::Context::default();
        let mut open = true;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 700.0))),
            ..Default::default()
        };

        let mut output = ctx.run_ui(input, |ui| {
            show_license_notices_modal(ui.ctx(), &mut open, &state.i18n);
        });
        assert!(open);
        output.textures_delta.clear();
    }
}
