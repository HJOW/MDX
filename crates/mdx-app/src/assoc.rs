//! 기본 프로그램 등록의 OS 공통 규칙과 진입점 (PLAN.md Phase 17.4 ~ 17.6).
//!
//! - 등록 대상: 편집기에서 실제로 문법 강조되는 내장 언어 중 확장자가 있는 언어.
//! - OS 가 직접 실행하는 확장자는 목록과 등록에서 제외한다. (`.js` 는 D-23 에 따라 허용)
//! - 실제 등록은 Windows 는 `win_assoc`, Linux 는 [`crate::linux_assoc`] 가 담당하며
//!   GUI/커맨드는 이 모듈의 [`query`] / [`register`] / [`unregister`] 만 사용한다.

use mdx_core::language::{self, LanguageDef};

/// 문법 강조는 하지만 기본 프로그램으로는 등록하지 않는 확장자 (D-24).
/// `.sqlite` 는 보통 SQLite 바이너리 데이터베이스 파일이라 편집기에 연결하지 않는다.
const UNREGISTERED_EXTENSIONS: &[&str] = &["sqlite"];

/// 파일 연결 규칙을 적용할 운영체제
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssocOs {
    /// Windows (레지스트리 `HKCU`)
    Windows,
    /// Linux (XDG 사용자 영역)
    Linux,
}

impl AssocOs {
    /// 현재 빌드 대상의 운영체제 (Windows 가 아니면 XDG 규칙을 따른다)
    pub const fn current() -> Self {
        if cfg!(windows) { AssocOs::Windows } else { AssocOs::Linux }
    }

    /// 이 OS 가 더블클릭 등으로 직접 실행하는 확장자. 편집기 연결로 바꾸면 실행이 가려지므로 제외한다.
    pub const fn directly_executed_extensions(self) -> &'static [&'static str] {
        match self {
            AssocOs::Windows => &["bat", "cmd"],
            AssocOs::Linux => &["sh", "bash", "zsh", "ksh"],
        }
    }
}

/// 등록 대상 언어와 그 OS 에서 실제로 등록할 확장자
#[derive(Clone, Debug)]
pub struct AssocLanguage {
    /// 언어 ID
    pub id: &'static str,
    /// 화면 표시 이름
    pub display_name: &'static str,
    /// 등록 가능한 확장자 (점 제외)
    pub extensions: Vec<&'static str>,
}

/// 내장 언어 정의에서 해당 OS 의 등록 대상 정보를 만든다. 대상이 아니면 `None`.
fn to_assoc_language(os: AssocOs, def: &'static LanguageDef) -> Option<AssocLanguage> {
    if !mdx_syntax::supports_highlighting(def.id) {
        return None;
    }
    let excluded = os.directly_executed_extensions();
    let extensions: Vec<&'static str> = def
        .extensions
        .iter()
        .copied()
        .filter(|e| !excluded.contains(e) && !UNREGISTERED_EXTENSIONS.contains(e))
        .collect();
    if extensions.is_empty() {
        return None;
    }
    Some(AssocLanguage { id: def.id, display_name: def.display_name, extensions })
}

/// 해당 OS 에서 기본 프로그램으로 등록할 수 있는 언어 목록 (Markdown 최상단, 나머지는 이름순).
pub fn registrable_languages(os: AssocOs) -> Vec<AssocLanguage> {
    let mut list: Vec<AssocLanguage> = language::LANGUAGES
        .iter()
        .filter_map(|def| to_assoc_language(os, def))
        .collect();
    list.sort_by_key(|l| (l.id != language::MARKDOWN, l.display_name.to_ascii_lowercase()));
    list
}

/// 등록 가능한 언어인지 확인한다. 화면을 거치지 않는 등록 요청(커맨드/MCP)도 여기서 거부한다.
pub fn ensure_registrable(os: AssocOs, language_id: &str) -> Result<AssocLanguage, String> {
    language::LANGUAGES
        .iter()
        .find(|def| def.id.eq_ignore_ascii_case(language_id.trim()))
        .and_then(|def| to_assoc_language(os, def))
        .ok_or_else(|| format!("기본 프로그램으로 등록할 수 없는 언어입니다: {language_id}"))
}

/// 언어 하나의 등록 여부
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssocState {
    /// MDX 가 등록되어 있지 않음
    Unregistered,
    /// 현재 실행 파일로 등록되어 있음
    Registered,
    /// 등록되어 있으나 다른 경로의 실행 파일을 가리킴 (폴더 이동 등)
    RegisteredOtherPath,
}

/// 언어 하나의 등록 상태
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssocStatus {
    /// 등록 여부
    pub state: AssocState,
    /// 등록 상태인데 아직 등록되지 않은 확장자 (이전 버전에서 등록한 경우 등)
    pub missing: Vec<String>,
    /// 등록은 했지만 MDX 가 기본 앱이 아닌 확장자
    pub pending: Vec<String>,
}

impl AssocStatus {
    /// 등록되지 않은 상태
    pub fn unregistered() -> Self {
        AssocStatus { state: AssocState::Unregistered, missing: Vec::new(), pending: Vec::new() }
    }

    /// 모든 확장자가 현재 실행 파일로 등록되었고 기본 앱까지 MDX 인지 여부
    pub fn is_complete(&self) -> bool {
        self.state == AssocState::Registered && self.missing.is_empty() && self.pending.is_empty()
    }
}

/// 확장자 목록을 `.a .b` 형태의 표시 문자열로 만든다.
pub fn dotted_extensions<S: AsRef<str>>(extensions: &[S]) -> String {
    extensions.iter().map(|e| format!(".{}", e.as_ref())).collect::<Vec<_>>().join(" ")
}

/// 현재 실행 파일(`mdx` / `mdx.exe`) 경로
fn current_exe() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|e| format!("실행 파일 경로를 알 수 없습니다: {e}"))
}

/// 현재 OS 에서 언어의 등록 상태를 조회한다.
pub fn query(language_id: &str) -> Result<AssocStatus, String> {
    let exe = current_exe()?;
    #[cfg(windows)]
    {
        crate::win_assoc::query_language_association(language_id, &exe)
    }
    #[cfg(not(windows))]
    {
        crate::linux_assoc::query_language_association(language_id, &exe)
    }
}

/// 현재 OS 에서 언어의 등록 가능한 모든 확장자를 MDX 에 연결한다.
pub fn register(language_id: &str) -> Result<AssocStatus, String> {
    let exe = current_exe()?;
    #[cfg(windows)]
    {
        crate::win_assoc::register_language_association(language_id, &exe)
    }
    #[cfg(not(windows))]
    {
        crate::linux_assoc::register_language_association(language_id, &exe)
    }
}

/// 현재 OS 에서 언어의 MDX 연결을 해제한다.
pub fn unregister(language_id: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        crate::win_assoc::unregister_language_association(language_id)
    }
    #[cfg(not(windows))]
    {
        crate::linux_assoc::unregister_language_association(language_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 지정 OS 목록에서 언어를 찾는다.
    fn find(os: AssocOs, id: &str) -> Option<AssocLanguage> {
        registrable_languages(os).into_iter().find(|l| l.id == id)
    }

    #[test]
    fn markdown_is_first_and_rest_sorted_by_name() {
        for os in [AssocOs::Windows, AssocOs::Linux] {
            let list = registrable_languages(os);
            assert_eq!(list[0].id, "markdown");
            let names: Vec<String> = list[1..].iter().map(|l| l.display_name.to_ascii_lowercase()).collect();
            let mut sorted = names.clone();
            sorted.sort();
            assert_eq!(names, sorted);
            // 강조 미지원 언어는 목록에 없다
            assert!(!list.iter().any(|l| l.id == "plaintext" || l.id == "swift" || l.id == "csv"));
        }
    }

    #[test]
    fn excludes_directly_executed_extensions_per_os() {
        // Windows: Batch 는 남는 확장자가 없어 숨기고, 셸 스크립트는 등록 가능
        assert!(find(AssocOs::Windows, "bat").is_none());
        assert_eq!(find(AssocOs::Windows, "shellscript").unwrap().extensions, ["sh", "bash", "zsh", "ksh"]);
        assert!(ensure_registrable(AssocOs::Windows, "bat").is_err());

        // Linux: 셸 스크립트는 숨기고, Batch 는 등록 가능
        assert!(find(AssocOs::Linux, "shellscript").is_none());
        assert_eq!(find(AssocOs::Linux, "bat").unwrap().extensions, ["bat", "cmd"]);
        assert!(ensure_registrable(AssocOs::Linux, "shellscript").is_err());

        // D-23: `.js` 는 두 OS 모두 허용
        for os in [AssocOs::Windows, AssocOs::Linux] {
            assert!(find(os, "javascript").unwrap().extensions.contains(&"js"));
        }
        assert!(ensure_registrable(AssocOs::Linux, "no-such-language").is_err());
    }

    #[test]
    fn keeps_database_files_out_of_sql_registration() {
        for os in [AssocOs::Windows, AssocOs::Linux] {
            let sql = find(os, "sql").unwrap();
            assert!(sql.extensions.contains(&"sql") && !sql.extensions.contains(&"sqlite"));
        }
        // 등록에서만 빼고 문법 강조를 위한 언어 탐지는 유지한다
        let detected = language::detect_by_path(std::path::Path::new("a.sqlite"));
        assert_eq!(detected.map(|l| l.id), Some("sql"));
    }
}
