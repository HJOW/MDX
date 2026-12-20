//! 애플리케이션 설정 파일(TOML) 및 휴대용 모드 지원 (PLAN.md 1.14).
//!
//! - 실행 파일 옆에 `mdx.portable` 파일이 있으면 **휴대용 모드**로 동작해
//!   설정과 사용자 확장 폴더를 실행 파일 폴더(`mdx-data/`)에 저장한다.
//! - 일반 모드에서는 Windows `%APPDATA%\MDX`, Linux `$XDG_CONFIG_HOME/mdx` 또는 `~/.config/mdx` 를 사용한다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::i18n::UiLanguage;
use crate::theme::ThemePreference;

/// 휴대용 모드 전환 표지 파일 이름
pub const PORTABLE_MARKER_FILE: &str = "mdx.portable";

/// 설정 파일 이름
pub const CONFIG_FILE_NAME: &str = "config.toml";

/// 기본 편집기 글꼴 크기
pub const DEFAULT_FONT_SIZE: f32 = 14.0;

/// 기본 탭 너비 (공백 칸 수)
pub const DEFAULT_TAB_SIZE: usize = 4;

/// 설정 화면에서 선택 가능한 최소 Tab 공백 개수
pub const MIN_TAB_SIZE: usize = 1;

/// 설정 화면에서 선택 가능한 최대 Tab 공백 개수
pub const MAX_TAB_SIZE: usize = 16;

/// 렌더러 선택 설정
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RendererPreference {
    /// OpenGL(glow) 기본 + 실패 시 wgpu 자동 전환
    #[default]
    Auto,
    /// OpenGL(glow) 고정
    Glow,
    /// wgpu(DX12/Vulkan) 고정
    Wgpu,
}

/// 편집기 전체 설정 (TOML 직렬화)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// UI 언어 ("ko" | "en")
    pub language: UiLanguage,
    /// 테마 설정 ("system" | "light" | "dark")
    pub theme: ThemePreference,
    /// 커스텀 테마 이름 (확장 기능 테마 등, 비어 있으면 내장 테마)
    pub custom_theme: Option<String>,
    /// 렌더러 선택
    pub renderer: RendererPreference,
    /// 기본 글꼴 패밀리 이름 (`None` 또는 빈 문자열이면 시스템 기본 글꼴 체인 사용, Phase 13)
    pub font_family: Option<String>,
    /// 편집기 글꼴 크기 (pt)
    pub font_size: f32,
    /// 탭 너비
    pub tab_size: usize,
    /// 탭 입력 시 공백 삽입 여부
    pub insert_spaces: bool,
    /// 줄 바꿈 표시 (word wrap)
    pub word_wrap: bool,
    /// 좌측 줄 번호 표시
    pub show_line_numbers: bool,
    /// Markdown 문서 모드에서 원격 이미지(http/https) 허용 여부 (D-16: 기본 false)
    pub allow_remote_images: bool,
    /// git 실행 파일 사용자 지정 경로 (없으면 PATH 탐색)
    pub git_path: Option<String>,
    /// git 자동 fetch 간격 (분, 0이면 비활성)
    pub git_auto_fetch_minutes: u64,
    /// MCP 요청 시 에디터 미실행이면 자동 실행 여부 (D-09)
    pub mcp_auto_launch: bool,
    /// MCP 파괴적 커맨드 실행 시 확인 요청 여부
    pub mcp_confirm_destructive: bool,
    /// 미저장 새 문서의 종료 시 자동 보존 및 다음 실행 복원 여부 (Phase 18.3)
    pub memo_enabled: bool,
    /// 비활성화된 확장 ID 목록
    pub disabled_extensions: Vec<String>,
    /// 사용자가 실행을 승인한 네이티브(DLL/SO) 확장 ID 목록. 사용자 폴더의 네이티브 확장은 여기 있어야 로드한다 (21.4)
    pub approved_native_extensions: Vec<String>,
    /// 우측 사이드바 표시 여부 (확장이 화면을 제공할 때만 나타남, 21.3)
    pub right_sidebar_open: bool,
    /// 사용자 단축키 재정의 (`command_id` -> `"Ctrl+..."`)
    pub keybindings: BTreeMap<String, String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        AppConfig {
            language: UiLanguage::Ko,
            theme: ThemePreference::System,
            custom_theme: None,
            renderer: RendererPreference::Auto,
            font_family: None,
            font_size: DEFAULT_FONT_SIZE,
            tab_size: DEFAULT_TAB_SIZE,
            insert_spaces: true,
            word_wrap: false,
            show_line_numbers: true,
            allow_remote_images: false,
            git_path: None,
            git_auto_fetch_minutes: 0,
            mcp_auto_launch: true,
            mcp_confirm_destructive: true,
            memo_enabled: false,
            disabled_extensions: Vec::new(),
            approved_native_extensions: Vec::new(),
            right_sidebar_open: false,
            keybindings: BTreeMap::new(),
        }
    }
}

/// 설정 및 확장 저장 경로 정보
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppPaths {
    /// 휴대용 모드 여부
    pub portable: bool,
    /// 설정 루트 폴더
    pub config_dir: PathBuf,
    /// `config.toml` 전체 경로
    pub config_file: PathBuf,
    /// 기본 제공 확장 폴더 (`<exe_dir>/extensions`)
    pub bundled_extensions_dir: PathBuf,
    /// 사용자 확장 폴더 (`<config_dir>/extensions`)
    pub user_extensions_dir: PathBuf,
}

impl AppPaths {
    /// 현재 실행 파일 위치를 기준으로 경로를 계산한다.
    pub fn resolve() -> Self {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("."));
        Self::from_exe_dir(&exe_dir)
    }

    /// 지정된 실행 파일 폴더 기준으로 경로를 계산한다. (테스트용)
    pub fn from_exe_dir(exe_dir: &Path) -> Self {
        let portable = exe_dir.join(PORTABLE_MARKER_FILE).exists();
        let config_dir = if portable {
            exe_dir.join("mdx-data")
        } else {
            system_config_dir()
        };
        let config_file = config_dir.join(CONFIG_FILE_NAME);
        let bundled_extensions_dir = exe_dir.join("extensions");
        let user_extensions_dir = config_dir.join("extensions");
        AppPaths {
            portable,
            config_dir,
            config_file,
            bundled_extensions_dir,
            user_extensions_dir,
        }
    }
}

/// 운영체제 기본 설정 디렉터리 (`%APPDATA%\MDX` 또는 `~/.config/mdx`)
fn system_config_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            return PathBuf::from(appdata).join("MDX");
        }
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME")
            && !xdg.is_empty()
        {
            return PathBuf::from(xdg).join("mdx");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(".config").join("mdx");
        }
    }
    PathBuf::from(".mdx")
}

impl AppConfig {
    /// 외부 TOML 설정값도 포함해 Tab 공백 개수를 안전한 범위로 보정한다.
    pub fn effective_tab_size(&self) -> usize {
        self.tab_size.clamp(MIN_TAB_SIZE, MAX_TAB_SIZE)
    }

    /// 지정 경로에서 TOML 설정을 읽는다. 파일이 없으면 기본 설정을 돌려준다.
    pub fn load_or_default(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("설정 파일 읽기 실패: {e}"))?;
        let mut config: Self = toml::from_str(&text).map_err(|e| format!("설정 파일 구문 오류: {e}"))?;
        config.tab_size = config.effective_tab_size();
        Ok(config)
    }

    /// 설정을 TOML 파일로 원자적으로 저장한다.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("설정 폴더 생성 실패: {e}"))?;
        }
        let mut normalized = self.clone();
        normalized.tab_size = normalized.effective_tab_size();
        let text = toml::to_string_pretty(&normalized).map_err(|e| format!("설정 직렬화 실패: {e}"))?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(|e| format!("임시 설정 파일 쓰기 실패: {e}"))?;
        #[cfg(windows)]
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        std::fs::rename(&tmp, path).map_err(|e| format!("설정 파일 교체 실패: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_mode_detected_when_marker_exists() {
        let dir = std::env::temp_dir().join(format!("mdx_cfg_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let normal = AppPaths::from_exe_dir(&dir);
        assert!(!normal.portable);

        std::fs::write(dir.join(PORTABLE_MARKER_FILE), "").unwrap();
        let portable = AppPaths::from_exe_dir(&dir);
        assert!(portable.portable);
        assert_eq!(portable.config_dir, dir.join("mdx-data"));

        let cfg = AppConfig {
            font_family: Some("Consolas".into()),
            font_size: 16.0,
            tab_size: 2,
            word_wrap: true,
            ..Default::default()
        };
        cfg.save(&portable.config_file).unwrap();
        let loaded = AppConfig::load_or_default(&portable.config_file).unwrap();
        assert_eq!(loaded, cfg);

        // 구버전 TOML(font_family 필드 누락)도 하위 호환되어 None 으로 로드되어야 한다
        std::fs::write(&portable.config_file, "font_size = 15.0\n").unwrap();
        let legacy = AppConfig::load_or_default(&portable.config_file).unwrap();
        assert_eq!(legacy.font_family, None);
        assert_eq!(legacy.font_size, 15.0);
        assert_eq!(legacy.tab_size, DEFAULT_TAB_SIZE);
        assert!(!legacy.memo_enabled);

        // 외부에서 잘못 지정한 Tab 공백 개수는 안전한 범위로 보정되어 저장·복원된다
        std::fs::write(&portable.config_file, "tab_size = 0\n").unwrap();
        let too_small = AppConfig::load_or_default(&portable.config_file).unwrap();
        assert_eq!(too_small.tab_size, MIN_TAB_SIZE);
        too_small.save(&portable.config_file).unwrap();
        let mut restored = AppConfig::load_or_default(&portable.config_file).unwrap();
        assert_eq!(restored.tab_size, MIN_TAB_SIZE);
        restored.memo_enabled = true;
        restored.save(&portable.config_file).unwrap();
        assert!(AppConfig::load_or_default(&portable.config_file).unwrap().memo_enabled);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
