//! 파일 확장자/파일명/셔뱅(#!) 기반 프로그래밍 언어 탐지.
//!
//! 언어 ID 는 가능한 한 VS Code 의 언어 식별자와 맞춘다. (확장 기능/MCP 에서 같은 이름을 쓰기 위함)
//! 확장 기능이 언어를 추가하는 기능은 Phase 10 에서 이 내장 표 위에 덧붙이는 레지스트리로 구현한다.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, OnceLock, RwLock};

/// 일반 텍스트 언어 ID (탐지 실패 시 기본값)
pub const PLAIN_TEXT: &str = "plaintext";

/// 마크다운 언어 ID (문서 모드/텍스트 모드 전환 대상)
pub const MARKDOWN: &str = "markdown";

/// 언어 정의
#[derive(Debug)]
pub struct LanguageDef {
    /// 언어 ID (예: "rust")
    pub id: &'static str,
    /// 화면 표시 이름 (예: "Rust")
    pub display_name: &'static str,
    /// 확장자 목록 (점 제외, 소문자)
    pub extensions: &'static [&'static str],
    /// 확장자와 무관하게 이 언어로 볼 파일 이름 (대소문자 무시)
    pub file_names: &'static [&'static str],
}

/// `LanguageDef` 를 간결하게 선언하기 위한 내부 매크로
macro_rules! lang {
    ($id:expr, $name:expr, [$($ext:expr),* $(,)?], [$($file:expr),* $(,)?]) => {
        LanguageDef { id: $id, display_name: $name, extensions: &[$($ext),*], file_names: &[$($file),*] }
    };
}

/// 내장 언어 표.
/// 문법 강조 정의(HISTORY.md D-07)가 없는 언어도 탐지는 해 두고, 강조는 일반 텍스트로 처리한다.
pub static LANGUAGES: &[LanguageDef] = &[
    lang!(PLAIN_TEXT, "Plain Text", ["txt", "text", "log"], []),
    lang!(MARKDOWN, "Markdown", ["md", "markdown", "mdown", "mkd", "mkdn"], []),
    lang!("rust", "Rust", ["rs"], []),
    lang!("c", "C", ["c", "h"], []),
    lang!("cpp", "C++", ["cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx", "h++", "inl", "ipp"], []),
    lang!("csharp", "C#", ["cs", "csx"], []),
    lang!("java", "Java", ["java"], []),
    lang!("kotlin", "Kotlin", ["kt", "kts"], []),
    lang!("go", "Go", ["go"], []),
    lang!("python", "Python", ["py", "pyw", "pyi"], []),
    lang!("javascript", "JavaScript", ["js", "mjs", "cjs", "jsx"], []),
    lang!("typescript", "TypeScript", ["ts", "mts", "cts", "tsx"], []),
    lang!("json", "JSON", ["json", "jsonc"], [".prettierrc", ".eslintrc"]),
    lang!("yaml", "YAML", ["yaml", "yml"], []),
    lang!("toml", "TOML", ["toml"], ["Cargo.lock"]),
    lang!("xml", "XML", ["xml", "xsd", "xsl", "xslt", "svg", "plist", "csproj", "vcxproj", "props", "targets", "resx", "xaml"], []),
    lang!("html", "HTML", ["html", "htm", "xhtml"], []),
    lang!("css", "CSS", ["css"], []),
    lang!("scss", "SCSS", ["scss"], []),
    lang!("less", "Less", ["less"], []),
    lang!("sql", "SQL", ["sql", "ddl", "dml", "psql", "pgsql", "mysql", "sqlite"], []),
    lang!("shellscript", "Shell Script", ["sh", "bash", "zsh", "ksh"], [".bashrc", ".bash_profile", ".profile", ".zshrc"]),
    lang!("powershell", "PowerShell", ["ps1", "psm1", "psd1"], []),
    lang!("bat", "Batch", ["bat", "cmd"], []),
    lang!("lua", "Lua", ["lua"], []),
    lang!("ruby", "Ruby", ["rb", "rake", "gemspec"], ["Gemfile", "Rakefile"]),
    lang!("php", "PHP", ["php", "phtml"], []),
    lang!("swift", "Swift", ["swift"], []),
    lang!("dart", "Dart", ["dart"], []),
    lang!("perl", "Perl", ["pl", "pm"], []),
    lang!("r", "R", ["r"], []),
    lang!("scala", "Scala", ["scala", "sc"], []),
    lang!("haskell", "Haskell", ["hs"], []),
    lang!("fsharp", "F#", ["fs", "fsx", "fsi"], []),
    lang!("vb", "Visual Basic", ["vb", "vbs"], []),
    lang!("objective-c", "Objective-C", ["m"], []),
    lang!("objective-cpp", "Objective-C++", ["mm"], []),
    lang!("zig", "Zig", ["zig"], []),
    lang!("asm", "Assembly", ["asm", "s"], []),
    lang!("proto", "Protocol Buffers", ["proto"], []),
    lang!("latex", "LaTeX", ["tex", "sty", "cls"], []),
    lang!("makefile", "Makefile", ["mk", "mak"], ["Makefile", "GNUmakefile"]),
    lang!("dockerfile", "Dockerfile", ["dockerfile"], ["Dockerfile", "Containerfile"]),
    lang!("cmake", "CMake", ["cmake"], ["CMakeLists.txt"]),
    lang!("ini", "INI", ["ini", "cfg", "conf"], [".editorconfig", ".gitconfig", ".gitmodules"]),
    lang!("properties", "Properties", ["properties"], []),
    lang!("diff", "Diff", ["diff", "patch"], []),
    lang!("ignore", "Ignore", [], [".gitignore", ".dockerignore", ".npmignore"]),
    lang!("csv", "CSV", ["csv", "tsv"], []),
];

/// 확장 기능이 추가한 커스텀 언어 정의 입력 (`set_custom_languages` 용)
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CustomLanguageInput {
    /// 언어 ID
    pub id: String,
    /// 표시 이름
    pub name: String,
    /// 확장자 목록 (소문자, 점 제외)
    pub extensions: Vec<String>,
    /// 파일 이름 목록
    pub file_names: Vec<String>,
}

/// 동일 스펙의 커스텀 언어가 재로드 시 중복 할당되지 않도록 인터닝하는 캐시
static INTERNED_CUSTOM: OnceLock<Mutex<HashMap<CustomLanguageInput, &'static LanguageDef>>> = OnceLock::new();
/// 현재 활성화된 확장 언어 목록
static ACTIVE_CUSTOM: OnceLock<RwLock<Vec<&'static LanguageDef>>> = OnceLock::new();

fn intern_language(spec: CustomLanguageInput) -> &'static LanguageDef {
    let cache = INTERNED_CUSTOM.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(mut guard) = cache.lock() {
        if let Some(existing) = guard.get(&spec) {
            return existing;
        }
        let id: &'static str = Box::leak(spec.id.clone().into_boxed_str());
        let display_name: &'static str = Box::leak(spec.name.clone().into_boxed_str());
        let exts: Vec<&'static str> = spec
            .extensions
            .iter()
            .map(|e| -> &'static str { Box::leak(e.to_ascii_lowercase().into_boxed_str()) })
            .collect();
        let files: Vec<&'static str> = spec
            .file_names
            .iter()
            .map(|f| -> &'static str { Box::leak(f.clone().into_boxed_str()) })
            .collect();
        let def: &'static LanguageDef = Box::leak(Box::new(LanguageDef {
            id,
            display_name,
            extensions: Box::leak(exts.into_boxed_slice()),
            file_names: Box::leak(files.into_boxed_slice()),
        }));
        guard.insert(spec, def);
        def
    } else {
        plain_text()
    }
}

/// 확장 기능에서 기여한 언어 목록으로 동적 오버레이를 교체한다. (10.2)
pub fn set_custom_languages(specs: Vec<CustomLanguageInput>) {
    let active = ACTIVE_CUSTOM.get_or_init(|| RwLock::new(Vec::new()));
    let interned: Vec<&'static LanguageDef> = specs.into_iter().map(intern_language).collect();
    if let Ok(mut guard) = active.write() {
        *guard = interned;
    }
}

/// 내장 언어와 현재 활성 확장 언어를 모두 반환한다.
pub fn all_languages() -> Vec<&'static LanguageDef> {
    let mut out: Vec<&'static LanguageDef> = LANGUAGES.iter().collect();
    if let Some(active) = ACTIVE_CUSTOM.get()
        && let Ok(guard) = active.read()
    {
        for lang in guard.iter() {
            if !out.iter().any(|l| l.id == lang.id) {
                out.push(lang);
            }
        }
    }
    out
}

/// ID 로 언어 정의를 찾는다. (확장 언어 우선 확인)
pub fn language_by_id(id: &str) -> Option<&'static LanguageDef> {
    if let Some(active) = ACTIVE_CUSTOM.get()
        && let Ok(guard) = active.read()
        && let Some(found) = guard.iter().copied().find(|l| l.id == id)
    {
        return Some(found);
    }
    LANGUAGES.iter().find(|l| l.id == id)
}

/// 일반 텍스트 언어 정의
pub fn plain_text() -> &'static LanguageDef {
    language_by_id(PLAIN_TEXT).expect("내장 표에 plaintext 가 있어야 함")
}

/// 경로(파일명 → 확장자 순)로 언어를 탐지한다. 실패하면 None.
pub fn detect_by_path(path: &Path) -> Option<&'static LanguageDef> {
    let file_name = path.file_name()?.to_str()?;
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);

    // 1) 활성 확장 언어 우선 확인
    if let Some(active) = ACTIVE_CUSTOM.get()
        && let Ok(guard) = active.read()
    {
        if let Some(def) = guard
            .iter()
            .copied()
            .find(|l| l.file_names.iter().any(|f| f.eq_ignore_ascii_case(file_name)))
        {
            return Some(def);
        }
        if let Some(e) = &ext
            && let Some(def) = guard.iter().copied().find(|l| l.extensions.contains(&e.as_str()))
        {
            return Some(def);
        }
    }

    // 2) 내장 표: 파일 이름 완전 일치 (Makefile, Dockerfile, .gitignore 등)
    if let Some(def) = LANGUAGES
        .iter()
        .find(|l| l.file_names.iter().any(|f| f.eq_ignore_ascii_case(file_name)))
    {
        return Some(def);
    }

    // 3) 내장 표: 확장자 일치 (대소문자 무시)
    let ext = ext?;
    LANGUAGES.iter().find(|l| l.extensions.contains(&ext.as_str()))
}

/// 첫 줄의 셔뱅(#!)으로 언어를 탐지한다. 예: `#!/usr/bin/env python3`
pub fn detect_by_first_line(first_line: &str) -> Option<&'static LanguageDef> {
    let rest = first_line.strip_prefix("#!")?;
    // "/usr/bin/env python3 -u" → 인터프리터 이름 "python3"
    let mut parts = rest.split_whitespace();
    let mut program = parts.next()?.rsplit('/').next()?;
    if program == "env" {
        program = parts.find(|p| !p.starts_with('-'))?;
    }
    // 버전 숫자 제거: python3.12 → python
    let name = program.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    let id = match name {
        "sh" | "bash" | "zsh" | "ksh" | "dash" => "shellscript",
        "python" => "python",
        "node" | "nodejs" => "javascript",
        "ruby" => "ruby",
        "perl" => "perl",
        "php" => "php",
        "lua" => "lua",
        "pwsh" | "powershell" => "powershell",
        _ => return None,
    };
    language_by_id(id)
}

/// 경로와 첫 줄을 종합하여 언어를 결정한다. (경로 우선, 실패 시 셔뱅, 최종적으로 일반 텍스트)
pub fn detect_language(path: Option<&Path>, first_line: Option<&str>) -> &'static LanguageDef {
    path.and_then(detect_by_path)
        .or_else(|| first_line.and_then(detect_by_first_line))
        .unwrap_or_else(plain_text)
}

/// 마크다운 파일인지 여부 (불러온 직후 문서 모드로 열지 판단)
pub fn is_markdown_path(path: &Path) -> bool {
    detect_by_path(path).is_some_and(|l| l.id == MARKDOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_extension_case_insensitive() {
        assert_eq!(detect_language(Some(Path::new("src/main.RS")), None).id, "rust");
        assert_eq!(detect_language(Some(Path::new("README.md")), None).id, MARKDOWN);
        assert_eq!(detect_language(Some(Path::new("a/b/App.tsx")), None).id, "typescript");
    }

    #[test]
    fn detects_by_file_name() {
        assert_eq!(detect_language(Some(Path::new("Makefile")), None).id, "makefile");
        assert_eq!(detect_language(Some(Path::new("x/.gitignore")), None).id, "ignore");
        assert_eq!(detect_language(Some(Path::new("CMakeLists.txt")), None).id, "cmake");
    }

    #[test]
    fn detects_by_shebang_when_no_extension() {
        assert_eq!(detect_language(Some(Path::new("run")), Some("#!/usr/bin/env python3")).id, "python");
        assert_eq!(detect_language(None, Some("#!/bin/bash -e")).id, "shellscript");
        assert_eq!(detect_language(None, Some("hello")).id, PLAIN_TEXT);
    }

    #[test]
    fn language_ids_are_unique() {
        let mut ids: Vec<_> = LANGUAGES.iter().map(|l| l.id).collect();
        ids.sort_unstable();
        let before = ids.len();
        ids.dedup();
        assert_eq!(before, ids.len(), "언어 ID 중복");
    }

    #[test]
    fn markdown_check() {
        assert!(is_markdown_path(Path::new("docs/PLAN.md")));
        assert!(!is_markdown_path(Path::new("main.rs")));
    }

    #[test]
    fn custom_language_overlay_detects_and_lists() {
        set_custom_languages(vec![CustomLanguageInput {
            id: "hello".into(),
            name: "Hello".into(),
            extensions: vec!["hello".into()],
            file_names: vec![],
        }]);
        assert_eq!(detect_language(Some(Path::new("demo.hello")), None).id, "hello");
        assert!(all_languages().iter().any(|l| l.id == "hello"));
        set_custom_languages(Vec::new());
    }
}
