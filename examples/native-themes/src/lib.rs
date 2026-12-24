//! MDX 추가 테마(베이지·빨강) 네이티브 플러그인 예제 (PLAN.md Phase 23.3).
//!
//! 이 크레이트는 테마 데이터를 에디터 본체(`mdx-core` / `mdx-app`)에 하드코딩하지 않고,
//! [`mdx_ext_api`] 의 네이티브 플러그인 인터페이스를 통해 런타임에 제공하는 방법을 보여 준다.
//!
//! - [`ThemePackPlugin::themes`]: 플러그인이 로드될 때 **베이지**(`beige`)와 **빨강**(`red`) 테마를 등록한다.
//! - [`ThemePackPlugin::execute_command`]: 커맨드 팔레트나 로컬 MCP 에서 각 테마를 즉시 적용하거나 목록을 조회한다.

use mdx_ext_api::sdk::{Host, InitContext, NativePlugin};
use mdx_ext_api::theme::{SyntaxColors, ThemeDefinition, ThemeKind, UiColors};
use serde_json::{Value, json};

/// 베이지 테마 고유 ID
pub const THEME_ID_BEIGE: &str = "beige";

/// 베이지 테마 표시 이름
pub const THEME_NAME_BEIGE: &str = "베이지";

/// 빨강 테마 고유 ID
pub const THEME_ID_RED: &str = "red";

/// 빨강 테마 표시 이름
pub const THEME_NAME_RED: &str = "빨강";

/// 베이지 테마 즉시 적용 커맨드 ID (`extension.toml` 과 일치해야 함)
pub const CMD_APPLY_BEIGE: &str = "mdx.example-themes.applyBeige";

/// 빨강 테마 즉시 적용 커맨드 ID (`extension.toml` 과 일치해야 함)
pub const CMD_APPLY_RED: &str = "mdx.example-themes.applyRed";

/// 제공 테마 목록 조회 커맨드 ID (`extension.toml` 과 일치해야 함)
pub const CMD_LIST_THEMES: &str = "mdx.example-themes.list";

/// 따뜻한 종이 질감의 밝은 베이지(Beige) 테마 정의를 생성한다.
pub fn beige_theme() -> ThemeDefinition {
    ThemeDefinition {
        id: Some(THEME_ID_BEIGE.into()),
        name: THEME_NAME_BEIGE.into(),
        kind: ThemeKind::Light,
        ui: UiColors {
            background: "#FBF6EC".into(),
            foreground: "#3A2F25".into(),
            gutter_background: "#F4ECE0".into(),
            gutter_foreground: "#8C7B68".into(),
            current_line: "#F3EADB".into(),
            selection: "#E2CFAF".into(),
            cursor: "#9A4416".into(),
            panel_background: "#F2E9D8".into(),
            border: "#D8C9B0".into(),
            accent: "#8C3B14".into(),
            status_bar_background: "#E7DAC3".into(),
            status_bar_foreground: "#3A2F25".into(),
            tab_active_background: "#FBF6EC".into(),
            tab_inactive_background: "#EAE0CC".into(),
            git_added: "#2B6E3F".into(),
            git_modified: "#945D00".into(),
            git_deleted: "#B82828".into(),
        },
        syntax: SyntaxColors {
            comment: "#7D6E5D".into(),
            keyword: "#9E2A2B".into(),
            string: "#285943".into(),
            number: "#8C3B14".into(),
            type_name: "#7A4E08".into(),
            function: "#5B3E96".into(),
            variable: "#3A2F25".into(),
            constant: "#1B5E7A".into(),
            operator: "#4F3F31".into(),
            punctuation: "#6B5B4B".into(),
            tag: "#245C36".into(),
            attribute: "#1B5E7A".into(),
            macro_name: "#6C3B8C".into(),
            heading: "#7C2D12".into(),
            link: "#1D5B8C".into(),
            invalid: "#A61B1B".into(),
        },
    }
}

/// 깊이 있는 크림슨·버건디 톤의 어두운 빨강(Red) 테마 정의를 생성한다.
pub fn red_theme() -> ThemeDefinition {
    ThemeDefinition {
        id: Some(THEME_ID_RED.into()),
        name: THEME_NAME_RED.into(),
        kind: ThemeKind::Dark,
        ui: UiColors {
            background: "#340C12".into(),
            foreground: "#F8E8EA".into(),
            gutter_background: "#2C0A0F".into(),
            gutter_foreground: "#B87E87".into(),
            current_line: "#46121A".into(),
            selection: "#6E1D2A".into(),
            cursor: "#FF7A85".into(),
            panel_background: "#26080D".into(),
            border: "#5E1C26".into(),
            accent: "#FF7A85".into(),
            status_bar_background: "#54141E".into(),
            status_bar_foreground: "#FCECEF".into(),
            tab_active_background: "#340C12".into(),
            tab_inactive_background: "#3F1018".into(),
            git_added: "#7CE09B".into(),
            git_modified: "#FFD07B".into(),
            git_deleted: "#FF7575".into(),
        },
        syntax: SyntaxColors {
            comment: "#B07680".into(),
            keyword: "#FF8E99".into(),
            string: "#FFD485".into(),
            number: "#A8E6CF".into(),
            type_name: "#8CE0F5".into(),
            function: "#FFE2A8".into(),
            variable: "#F8C8CE".into(),
            constant: "#FFB085".into(),
            operator: "#F8E8EA".into(),
            punctuation: "#C9939B".into(),
            tag: "#FF9AA2".into(),
            attribute: "#FFD485".into(),
            macro_name: "#E0B0FF".into(),
            heading: "#FFB870".into(),
            link: "#8CD4FF".into(),
            invalid: "#FFF066".into(),
        },
    }
}

/// 플러그인이 제공하는 전체 테마 목록을 순서대로 반환한다.
pub fn bundled_themes() -> Vec<ThemeDefinition> {
    vec![beige_theme(), red_theme()]
}

/// 베이지·빨강 추가 테마를 제공하는 네이티브 플러그인 인스턴스
pub struct ThemePackPlugin;

impl NativePlugin for ThemePackPlugin {
    /// 플러그인 인스턴스를 초기화한다.
    fn new(_init: InitContext, _host: &Host) -> Result<Self, String> {
        Ok(ThemePackPlugin)
    }

    /// 본체가 플러그인을 로드할 때 호출하여 베이지·빨강 테마를 수집한다.
    fn themes(&mut self) -> Vec<ThemeDefinition> {
        bundled_themes()
    }

    /// 커맨드 팔레트·단축키·로컬 MCP 를 통해 요청된 테마 전환 또는 목록 조회를 수행한다.
    fn execute_command(&mut self, host: &Host, id: &str, _args: Value) -> Result<Value, String> {
        match id {
            CMD_APPLY_BEIGE => {
                let applied = host.set_theme(THEME_ID_BEIGE)?;
                host.notify("베이지 테마를 적용했습니다.");
                Ok(applied)
            }
            CMD_APPLY_RED => {
                let applied = host.set_theme(THEME_ID_RED)?;
                host.notify("빨강 테마를 적용했습니다.");
                Ok(applied)
            }
            CMD_LIST_THEMES => {
                let mut list = Vec::new();
                // 제공하는 각 테마의 식별자·이름·밝기·대표 배경색 요약을 수집한다
                for theme in bundled_themes() {
                    list.push(json!({
                        "id": theme.id,
                        "name": theme.name,
                        "kind": theme.kind,
                        "background": theme.ui.background,
                        "accent": theme.ui.accent,
                    }));
                }
                Ok(json!({ "themes": list }))
            }
            _ => Err(format!("알 수 없는 커맨드: {id}")),
        }
    }
}

mdx_ext_api::export_native_plugin!(ThemePackPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_ext_api::ExtensionManifest;

    /// 16진수 색상 문자열(`#RRGGBB` 또는 `#RRGGBBAA`) 형식인지 검사한다.
    fn is_valid_hex_color(s: &str) -> bool {
        let Some(hex) = s.strip_prefix('#') else { return false };
        (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
    }

    #[test]
    fn beige_and_red_themes_have_valid_hex_colors_and_manifests_match() {
        let themes = bundled_themes();
        assert_eq!(themes.len(), 2);
        assert_eq!(themes[0].id.as_deref(), Some("beige"));
        assert_eq!(themes[0].name, "베이지");
        assert_eq!(themes[0].kind, ThemeKind::Light);
        assert_eq!(themes[1].id.as_deref(), Some("red"));
        assert_eq!(themes[1].name, "빨강");
        assert_eq!(themes[1].kind, ThemeKind::Dark);

        // 각 테마의 모든 색상 필드가 유효한 #RRGGBB 형식이며 TOML 직렬화가 가능한지 확인한다
        for t in &themes {
            let toml_text = t.to_toml().unwrap();
            let reparsed = ThemeDefinition::from_toml(&toml_text).unwrap();
            assert_eq!(&reparsed, t);
            for color in [
                &t.ui.background,
                &t.ui.foreground,
                &t.ui.gutter_background,
                &t.ui.gutter_foreground,
                &t.ui.current_line,
                &t.ui.selection,
                &t.ui.cursor,
                &t.ui.panel_background,
                &t.ui.border,
                &t.ui.accent,
                &t.ui.status_bar_background,
                &t.ui.status_bar_foreground,
                &t.ui.tab_active_background,
                &t.ui.tab_inactive_background,
                &t.ui.git_added,
                &t.ui.git_modified,
                &t.ui.git_deleted,
                &t.syntax.comment,
                &t.syntax.keyword,
                &t.syntax.string,
                &t.syntax.number,
                &t.syntax.type_name,
                &t.syntax.function,
                &t.syntax.variable,
                &t.syntax.constant,
                &t.syntax.operator,
                &t.syntax.punctuation,
                &t.syntax.tag,
                &t.syntax.attribute,
                &t.syntax.macro_name,
                &t.syntax.heading,
                &t.syntax.link,
                &t.syntax.invalid,
            ] {
                assert!(is_valid_hex_color(color), "{} 의 잘못된 색상: {color}", t.name);
            }
        }

        // 예제 폴더와 번들 확장 폴더의 extension.toml 이 일치하고 유효한지 확인한다
        let example_manifest = include_str!("../extension.toml");
        let bundled_manifest = include_str!("../../../extensions/example-themes/extension.toml");
        assert_eq!(example_manifest, bundled_manifest);
        let parsed = ExtensionManifest::parse(bundled_manifest).unwrap();
        assert_eq!(parsed.id, "mdx.example-themes");
        assert_eq!(parsed.native.as_deref(), Some("mdx_example_themes"));
        assert_eq!(parsed.contributes.commands.len(), 3);
    }
}
