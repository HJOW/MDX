//! Linux(XDG) 파일 기본 프로그램 등록·해제·상태 조회 모듈 (PLAN.md Phase 17.5).
//!
//! - 관리자 권한 없이 사용자 영역만 바꾼다.
//!   - `$XDG_DATA_HOME/applications/mdx-editor.desktop` : MDX 가 만드는 전용 `.desktop` 항목
//!   - `$XDG_CONFIG_HOME/mimeapps.list` : MIME 유형별 기본 앱 지정
//!   - `$XDG_DATA_HOME/mime/packages/mdx-<언어>.xml` : 쓸 만한 표준 MIME 유형이 없는 확장자의 유형 정의
//!   - `$XDG_DATA_HOME/mdx/file-associations.json` : MDX 가 추가한 항목 기록 (해제 시 이것만 되돌린다)
//! - 파일만 다루는 모듈이라 XDG 경로를 인자로 받아 Windows 에서도 단위 테스트할 수 있다.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::assoc::{self, AssocOs, AssocState, AssocStatus};

/// MDX 가 만들고 삭제하는 `.desktop` 파일 이름 (사용자가 직접 복사한 `mdx.desktop` 과 구분한다)
pub const DESKTOP_ID: &str = "mdx-editor.desktop";

/// MDX 가 정의하는 MIME 유형 접두사
const OWN_MIME_PREFIX: &str = "text/x-mdx-ext-";

/// 전용 MIME 유형 glob 의 기본 가중치 (shared-mime-info 기본값 50 보다 높게)
const OWN_GLOB_WEIGHT: u32 = 60;

/// `mimeapps.list` 섹션 이름
const DEFAULTS: &str = "Default Applications";
const ADDED: &str = "Added Associations";
const REMOVED: &str = "Removed Associations";

/// 편집기 기본 앱으로 함께 묶으면 안 되는 확장자 (실행 파일, 모든 텍스트 파일)
const BLOCKED_BUNDLED_EXTENSIONS: &[&str] = &[
    "exe", "com", "msi", "dll", "run", "bin", "appimage", "desktop", "jar", "txt", "text", "log",
];

/// `text/` 로 시작하지 않지만 내용이 텍스트인 MIME 유형
const TEXTUAL_APPLICATION_TYPES: &[&str] = &[
    "application/javascript",
    "application/json",
    "application/xml",
    "application/x-yaml",
    "application/yaml",
    "application/toml",
    "application/sql",
    "application/x-perl",
    "application/x-php",
    "application/x-ruby",
    "application/x-powershell",
];

/// 사용자/시스템 XDG 경로
#[derive(Clone, Debug)]
pub struct XdgPaths {
    /// `$XDG_DATA_HOME` (기본 `~/.local/share`)
    pub data_home: PathBuf,
    /// `$XDG_CONFIG_HOME` (기본 `~/.config`)
    pub config_home: PathBuf,
    /// `$XDG_DATA_DIRS` (기본 `/usr/local/share`, `/usr/share`)
    pub data_dirs: Vec<PathBuf>,
}

impl XdgPaths {
    /// 환경 변수에서 XDG 경로를 결정한다. 상대 경로 값은 규격에 따라 무시한다.
    pub fn from_env() -> Result<Self, String> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let resolve = |var: &str, fallback: &str| -> Result<PathBuf, String> {
            if let Some(v) = std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()) {
                return Ok(v);
            }
            home.as_ref()
                .map(|h| h.join(fallback))
                .ok_or_else(|| "HOME 환경 변수가 없어 사용자 설정 위치를 알 수 없습니다.".to_string())
        };
        let data_dirs = std::env::var_os("XDG_DATA_DIRS")
            .filter(|v| !v.is_empty())
            .map(|v| std::env::split_paths(&v).filter(|p| p.is_absolute()).collect())
            .unwrap_or_else(|| vec![PathBuf::from("/usr/local/share"), PathBuf::from("/usr/share")]);
        Ok(XdgPaths {
            data_home: resolve("XDG_DATA_HOME", ".local/share")?,
            config_home: resolve("XDG_CONFIG_HOME", ".config")?,
            data_dirs,
        })
    }

    /// MDX 전용 `.desktop` 파일 경로
    fn desktop_file(&self) -> PathBuf {
        self.data_home.join("applications").join(DESKTOP_ID)
    }

    /// 사용자 `mimeapps.list` 경로
    fn mimeapps_file(&self) -> PathBuf {
        self.config_home.join("mimeapps.list")
    }

    /// 언어별 MIME 유형 정의 파일 경로
    fn package_file(&self, language_id: &str) -> PathBuf {
        self.data_home.join("mime").join("packages").join(format!("mdx-{language_id}.xml"))
    }

    /// MDX 등록 기록 파일 경로
    fn state_file(&self) -> PathBuf {
        self.data_home.join("mdx").join("file-associations.json")
    }
}

/// `globs2` 의 한 항목
#[derive(Debug)]
struct Glob {
    weight: u32,
    mime: String,
    pattern: String,
    case_sensitive: bool,
}

impl Glob {
    /// `*.ext` 형태의 glob 이면 확장자 부분을 돌려준다.
    fn extension(&self) -> Option<&str> {
        self.pattern.strip_prefix("*.")
    }

    /// 이 glob 이 소문자 확장자 `ext` 파일에 해당하는지 확인한다.
    fn matches(&self, ext: &str) -> bool {
        self.extension().is_some_and(|e| {
            if self.case_sensitive { e == ext } else { e.eq_ignore_ascii_case(ext) }
        })
    }
}

/// 사용자·시스템의 `mime/globs2` 를 읽는다. MDX 가 정의한 유형은 제외한다.
fn load_globs(paths: &XdgPaths) -> Vec<Glob> {
    let mut out = Vec::new();
    // 사용자 영역을 먼저, 그다음 시스템 데이터 폴더를 순서대로 읽는다
    for dir in std::iter::once(&paths.data_home).chain(paths.data_dirs.iter()) {
        let Ok(text) = fs::read_to_string(dir.join("mime").join("globs2")) else {
            continue;
        };
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let mut parts = line.split(':');
            let (Some(weight), Some(mime), Some(pattern)) = (parts.next(), parts.next(), parts.next()) else {
                continue;
            };
            if mime.starts_with(OWN_MIME_PREFIX) || pattern == "__NOGLOBS__" {
                continue;
            }
            out.push(Glob {
                weight: weight.parse().unwrap_or(50),
                mime: mime.to_string(),
                pattern: pattern.to_string(),
                case_sensitive: parts.next().is_some_and(|flags| flags.split(',').any(|f| f == "cs")),
            });
        }
    }
    // 대소문자 구분(`cs`) 패턴에는 옛 구현을 위한 플래그 없는 사본이 함께 적히므로 사본을 버린다
    let case_sensitive: BTreeSet<(String, String)> = out
        .iter()
        .filter(|g| g.case_sensitive)
        .map(|g| (g.mime.clone(), g.pattern.clone()))
        .collect();
    out.retain(|g| g.case_sensitive || !case_sensitive.contains(&(g.mime.clone(), g.pattern.clone())));
    out
}

/// 내용이 텍스트인 MIME 유형인지 확인한다. 영상·음성 같은 유형은 편집기 기본 앱으로 바꾸지 않는다.
fn is_textual_mime(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.ends_with("+xml")
        || mime.ends_with("+json")
        || TEXTUAL_APPLICATION_TYPES.contains(&mime)
}

/// 제외 대상·실행 파일·모든 텍스트 파일까지 함께 묶는 유형인지 확인한다.
fn bundles_blocked_extension(globs: &[Glob], mime: &str) -> bool {
    let excluded = AssocOs::Linux.directly_executed_extensions();
    mime == "text/plain"
        || globs.iter().filter(|g| g.mime == mime).filter_map(Glob::extension).any(|e| {
            let lower = e.to_ascii_lowercase();
            excluded.contains(&lower.as_str()) || BLOCKED_BUNDLED_EXTENSIONS.contains(&lower.as_str())
        })
}

/// 확장자에 지정할 MIME 유형 선택 결과
#[derive(Debug, PartialEq, Eq)]
enum MimeChoice {
    /// 시스템에 있는 유형을 그대로 사용
    System(Vec<String>),
    /// MDX 전용 유형을 지정 가중치로 정의
    Own { mime: String, weight: u32 },
}

/// 확장자에 해당하는 안전한 시스템 MIME 유형을 고르고, 없으면 전용 유형을 만든다.
fn choose_mime_types(globs: &[Glob], ext: &str) -> MimeChoice {
    let matched: Vec<&Glob> = globs.iter().filter(|g| g.matches(ext)).collect();
    let mut types: Vec<String> = Vec::new();
    for g in &matched {
        if is_textual_mime(&g.mime) && !bundles_blocked_extension(globs, &g.mime) && !types.contains(&g.mime) {
            types.push(g.mime.clone());
        }
    }
    if !types.is_empty() {
        return MimeChoice::System(types);
    }
    // 기존 유형보다 우선 판정되도록 가중치를 올린다 (규격 상한 100)
    let weight = matched.iter().map(|g| g.weight + 10).max().unwrap_or(0).clamp(OWN_GLOB_WEIGHT, 100);
    let safe_ext = ext.replace('+', "plus");
    MimeChoice::Own { mime: format!("{OWN_MIME_PREFIX}{safe_ext}"), weight }
}

/// 전용 MIME 유형 정의 XML
fn package_xml(display_name: &str, types: &[(String, String, u32)]) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n",
    );
    let name = display_name.replace('&', "&amp;").replace('<', "&lt;");
    for (mime, ext, weight) in types {
        xml.push_str(&format!(
            "  <mime-type type=\"{mime}\">\n    <comment>{name} (.{ext})</comment>\n    <sub-class-of type=\"text/plain\"/>\n    <glob pattern=\"*.{ext}\" weight=\"{weight}\"/>\n  </mime-type>\n"
        ));
    }
    xml.push_str("</mime-info>\n");
    xml
}

/// `.desktop` 의 `Exec` 값. 규격의 인용 규칙과 문자열 이스케이프를 순서대로 적용한다.
fn exec_value(exe_path: &Path) -> Result<String, String> {
    let raw = exe_path.to_string_lossy();
    if raw.chars().any(char::is_control) {
        return Err("실행 파일 경로에 제어 문자가 있어 등록할 수 없습니다.".to_string());
    }
    // GLib 은 `%%` 를 풀기 전에 실행 파일 존재를 확인하므로, `%` 가 든 경로의 항목은 통째로 무시된다
    if raw.contains('%') {
        return Err("실행 파일 경로에 `%` 가 있으면 Linux 데스크톱이 인식하지 못합니다. MDX 폴더 이름을 바꾼 뒤 등록해 주세요.".to_string());
    }
    let mut quoted = String::from("\"");
    for c in raw.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    Ok(format!("{} %F", quoted.replace('\\', r"\\")))
}

/// MDX 전용 `.desktop` 파일 내용
fn desktop_entry(exec: &str, mimes: &BTreeSet<String>) -> String {
    let mime_list: String = mimes.iter().map(|m| format!("{m};")).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName=MDX\nGenericName=Text & Markdown Editor\nExec={exec}\nTerminal=false\nCategories=Utility;TextEditor;Development;\nMimeType={mime_list}\nStartupNotify=true\n"
    )
}

/// `mimeapps.list` 를 줄 단위로 보존하면서 편집한다.
#[derive(Default)]
struct IniFile {
    lines: Vec<String>,
}

impl IniFile {
    /// 파일을 읽는다. 없으면 빈 내용, 읽기 실패는 덮어쓰지 않도록 오류.
    fn load(path: &Path) -> Result<Self, String> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(IniFile { lines: text.lines().map(str::to_string).collect() }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(IniFile::default()),
            Err(e) => Err(format!("{} 읽기 실패: {e}", path.display())),
        }
    }

    /// 파일 내용 문자열
    fn text(&self) -> String {
        self.lines.iter().map(|l| format!("{l}\n")).collect()
    }

    /// 섹션 본문의 줄 범위 `[start, end)`
    fn section(&self, name: &str) -> Option<(usize, usize)> {
        let header = format!("[{name}]");
        let start = self.lines.iter().position(|l| l.trim() == header)? + 1;
        let end = self.lines[start..]
            .iter()
            .position(|l| l.trim_start().starts_with('['))
            .map_or(self.lines.len(), |i| start + i);
        Some((start, end))
    }

    /// 섹션에서 키가 있는 줄 번호
    fn key_line(&self, section: &str, key: &str) -> Option<usize> {
        let (start, end) = self.section(section)?;
        (start..end).find(|&i| self.lines[i].split_once('=').is_some_and(|(k, _)| k.trim() == key))
    }

    /// 세미콜론 목록 값을 읽는다.
    fn list(&self, section: &str, key: &str) -> Vec<String> {
        self.key_line(section, key)
            .and_then(|i| self.lines[i].split_once('='))
            .map(|(_, v)| v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect())
            .unwrap_or_default()
    }

    /// 빈 줄만 남은 섹션은 머리글까지 지운다. (MDX 가 만든 섹션을 남기지 않는다)
    fn remove_section_if_empty(&mut self, section: &str) {
        let Some((start, end)) = self.section(section) else {
            return;
        };
        if self.lines[start..end].iter().any(|l| !l.trim().is_empty()) {
            return;
        }
        self.lines.drain(start - 1..end);
        // 섹션 앞에 넣었던 구분용 빈 줄도 지운다
        while self.lines.last().is_some_and(|l| l.trim().is_empty()) {
            self.lines.pop();
        }
    }

    /// 목록 값을 기록한다. 빈 목록이면 키를 지우고, 섹션이 비면 섹션도 지운다.
    fn set_list(&mut self, section: &str, key: &str, values: &[String]) {
        let line = format!("{key}={};", values.join(";"));
        match (self.key_line(section, key), values.is_empty()) {
            (Some(i), true) => {
                self.lines.remove(i);
                self.remove_section_if_empty(section);
            }
            (Some(i), false) => self.lines[i] = line,
            (None, true) => {}
            (None, false) => {
                if let Some((_, end)) = self.section(section) {
                    // 섹션 끝의 빈 줄 앞에 넣는다
                    let mut at = end;
                    while at > 0 && self.lines[at - 1].trim().is_empty() {
                        at -= 1;
                    }
                    self.lines.insert(at, line);
                } else {
                    if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
                        self.lines.push(String::new());
                    }
                    self.lines.push(format!("[{section}]"));
                    self.lines.push(line);
                }
            }
        }
    }
}

/// MDX 가 `mimeapps.list` 에 가한 변경 (MIME 유형별)
#[derive(Clone, Copy, Debug, Default)]
struct MimeEdit {
    /// 기본 앱 목록에 MDX 를 새로 넣었는지
    added_default: bool,
    /// 연결 목록에 MDX 를 새로 넣었는지
    added_association: bool,
    /// 「제거한 연결」에서 MDX 를 지웠는지 (해제 시 되돌린다)
    restored_removed: bool,
}

/// MDX 등록 기록
#[derive(Debug, Default)]
struct Record {
    /// 언어 ID → 확장자 → MIME 유형 목록
    languages: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    /// MIME 유형 → 변경 내역
    mimes: BTreeMap<String, MimeEdit>,
}

impl Record {
    /// 기록 파일을 읽는다. 손상된 기록은 덮어쓰지 않고 오류로 알린다.
    fn load(path: &Path) -> Result<Self, String> {
        let text = match fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Record::default()),
            Err(e) => return Err(format!("{} 읽기 실패: {e}", path.display())),
        };
        let value: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{} 형식 오류: {e}", path.display()))?;
        let mut record = Record::default();
        if let Some(langs) = value.get("languages").and_then(Value::as_object) {
            for (id, exts) in langs {
                let map = exts.as_object().map(|o| {
                    o.iter()
                        .map(|(ext, list)| {
                            let mimes = list
                                .as_array()
                                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                                .unwrap_or_default();
                            (ext.clone(), mimes)
                        })
                        .collect()
                });
                record.languages.insert(id.clone(), map.unwrap_or_default());
            }
        }
        if let Some(mimes) = value.get("mimes").and_then(Value::as_object) {
            for (mime, flags) in mimes {
                let flag = |name: &str| flags.get(name).and_then(Value::as_bool).unwrap_or(false);
                record.mimes.insert(
                    mime.clone(),
                    MimeEdit {
                        added_default: flag("addedDefault"),
                        added_association: flag("addedAssociation"),
                        restored_removed: flag("restoredRemoved"),
                    },
                );
            }
        }
        Ok(record)
    }

    /// JSON 문자열로 직렬화한다.
    fn to_json(&self) -> String {
        let mimes: Map<String, Value> = self
            .mimes
            .iter()
            .map(|(m, e)| {
                let v = json!({
                    "addedDefault": e.added_default,
                    "addedAssociation": e.added_association,
                    "restoredRemoved": e.restored_removed,
                });
                (m.clone(), v)
            })
            .collect();
        json!({ "languages": self.languages, "mimes": mimes }).to_string()
    }

    /// 등록된 언어들이 사용하는 모든 MIME 유형
    fn referenced_mimes(&self) -> BTreeSet<String> {
        self.languages.values().flat_map(|exts| exts.values().flatten().cloned()).collect()
    }
}

/// 상위 폴더를 만들고 임시 파일을 거쳐 원자적으로 쓴다.
fn write_file(path: &Path, content: &str) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{} 쓰기 실패: {e}", path.display());
    // 사용자가 심볼릭 링크로 관리하는 설정 파일은 링크를 유지하고 대상에 쓴다
    let target = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    let mut tmp_name = target.file_name().unwrap_or_default().to_os_string();
    tmp_name.push(".mdx-tmp");
    let tmp = target.with_file_name(tmp_name);
    fs::write(&tmp, content).map_err(err)?;
    fs::rename(&tmp, &target).map_err(err)
}

/// 파일을 삭제한다. 없으면 성공으로 본다.
fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{} 삭제 실패: {e}", path.display())),
        _ => Ok(()),
    }
}

/// MIME 유형 하나에 MDX 를 기본 앱으로 넣고 변경 내역을 갱신한다.
fn apply_mime(ini: &mut IniFile, mime: &str, edit: &mut MimeEdit) {
    let mut defaults = ini.list(DEFAULTS, mime);
    edit.added_default |= !defaults.iter().any(|d| d == DESKTOP_ID);
    defaults.retain(|d| d != DESKTOP_ID);
    defaults.insert(0, DESKTOP_ID.to_string());
    ini.set_list(DEFAULTS, mime, &defaults);

    let mut added = ini.list(ADDED, mime);
    if !added.iter().any(|d| d == DESKTOP_ID) {
        edit.added_association = true;
        added.push(DESKTOP_ID.to_string());
        ini.set_list(ADDED, mime, &added);
    }

    let mut removed = ini.list(REMOVED, mime);
    if removed.iter().any(|d| d == DESKTOP_ID) {
        edit.restored_removed = true;
        removed.retain(|d| d != DESKTOP_ID);
        ini.set_list(REMOVED, mime, &removed);
    }
}

/// MIME 유형 하나에서 MDX 가 추가한 항목만 되돌린다.
fn revert_mime(ini: &mut IniFile, mime: &str, edit: MimeEdit) {
    for (section, added) in [(DEFAULTS, edit.added_default), (ADDED, edit.added_association)] {
        if added {
            let mut list = ini.list(section, mime);
            list.retain(|d| d != DESKTOP_ID);
            ini.set_list(section, mime, &list);
        }
    }
    if edit.restored_removed {
        let mut removed = ini.list(REMOVED, mime);
        removed.push(DESKTOP_ID.to_string());
        ini.set_list(REMOVED, mime, &removed);
    }
}

/// 언어의 등록 가능한 모든 확장자를 MDX 에 연결한다. `refresh` 는 데스크톱 캐시 갱신 함수다.
fn register_under(
    paths: &XdgPaths,
    language_id: &str,
    exe_path: &Path,
    refresh: impl Fn(&XdgPaths) -> Result<(), String>,
) -> Result<(), String> {
    let lang = assoc::ensure_registrable(AssocOs::Linux, language_id)?;
    let exec = exec_value(exe_path)?;
    let mut record = Record::load(&paths.state_file())?;
    let mut ini = IniFile::load(&paths.mimeapps_file())?;
    let globs = load_globs(paths);

    let mut ext_mimes = BTreeMap::new();
    let mut own_types = Vec::new();
    for ext in &lang.extensions {
        let mimes = match choose_mime_types(&globs, ext) {
            MimeChoice::System(types) => types,
            MimeChoice::Own { mime, weight } => {
                own_types.push((mime.clone(), (*ext).to_string(), weight));
                vec![mime]
            }
        };
        ext_mimes.insert((*ext).to_string(), mimes);
    }
    let selected: BTreeSet<String> = ext_mimes.values().flatten().cloned().collect();
    record.languages.insert(lang.id.to_string(), ext_mimes);

    let package = paths.package_file(lang.id);
    if own_types.is_empty() {
        remove_file(&package)?;
    } else {
        write_file(&package, &package_xml(lang.display_name, &own_types))?;
    }
    commit(paths, record, &mut ini, Some((&exec, &selected)))?;

    // 전용 유형은 MIME 캐시를 갱신해야 인식되므로, 그때만 갱신 실패를 오류로 알린다
    match refresh(paths) {
        Err(e) if !own_types.is_empty() => Err(e),
        _ => Ok(()),
    }
}

/// 언어 하나의 연결을 해제한다. 다른 언어가 쓰는 MIME 유형은 그대로 둔다.
fn unregister_under(
    paths: &XdgPaths,
    language_id: &str,
    refresh: impl Fn(&XdgPaths) -> Result<(), String>,
) -> Result<(), String> {
    let lang = assoc::ensure_registrable(AssocOs::Linux, language_id)?;
    let mut record = Record::load(&paths.state_file())?;
    if record.languages.remove(lang.id).is_none() {
        return Ok(());
    }
    let mut ini = IniFile::load(&paths.mimeapps_file())?;
    remove_file(&paths.package_file(lang.id))?;
    commit(paths, record, &mut ini, None)?;
    // 해제는 파일 삭제로 끝났으므로 캐시 갱신 실패는 무시한다
    let _ = refresh(paths);
    Ok(())
}

/// 기록에 맞춰 `mimeapps.list`, `.desktop`, 기록 파일을 일치시킨다.
/// `registering` 은 새로 등록하는 경우의 (실행 명령, 그 언어의 MIME 유형) 이다.
/// `None`(해제) 이면 기본 앱을 지정하지 않고 기존 `.desktop` 의 실행 명령을 유지한다.
fn commit(
    paths: &XdgPaths,
    mut record: Record,
    ini: &mut IniFile,
    registering: Option<(&str, &BTreeSet<String>)>,
) -> Result<(), String> {
    let before = ini.text();
    let used = record.referenced_mimes();

    // 더 이상 쓰지 않는 유형에서 MDX 항목을 되돌린다
    let stale: Vec<String> = record.mimes.keys().filter(|m| !used.contains(*m)).cloned().collect();
    for mime in stale {
        if let Some(edit) = record.mimes.remove(&mime) {
            revert_mime(ini, &mime, edit);
        }
    }
    // 이번에 등록하는 언어의 유형에만 기본 앱을 지정한다 (다른 언어에 대한 사용자의 이후 변경은 덮어쓰지 않는다)
    if let Some((_, selected)) = registering {
        for mime in selected {
            apply_mime(ini, mime, record.mimes.entry(mime.clone()).or_default());
        }
    }

    let desktop = paths.desktop_file();
    let state = paths.state_file();
    let exec = registering.map(|(e, _)| e.to_string()).or_else(|| desktop_exec(&desktop));

    // 기록을 먼저 남겨, 이후 단계가 실패해도 해제로 되돌릴 수 있게 한다
    if !record.languages.is_empty() {
        write_file(&state, &record.to_json())?;
    }
    if ini.text() != before {
        write_file(&paths.mimeapps_file(), &ini.text())?;
    }
    if record.languages.is_empty() {
        remove_file(&desktop)?;
        remove_file(&state)?;
    } else if let Some(exec) = exec {
        write_file(&desktop, &desktop_entry(&exec, &used))?;
    }
    Ok(())
}

/// `.desktop` 파일의 `Exec` 값을 읽는다.
fn desktop_exec(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| l.strip_prefix("Exec=")).map(str::to_string)
}

/// 언어의 등록 상태를 조회한다.
fn query_under(paths: &XdgPaths, language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    let lang = assoc::ensure_registrable(AssocOs::Linux, language_id)?;
    let record = Record::load(&paths.state_file())?;
    let Some(ext_mimes) = record.languages.get(lang.id) else {
        return Ok(AssocStatus::unregistered());
    };
    let expected = exec_value(exe_path).ok();
    let state = if expected.is_some() && desktop_exec(&paths.desktop_file()) == expected {
        AssocState::Registered
    } else {
        AssocState::RegisteredOtherPath
    };
    let ini = IniFile::load(&paths.mimeapps_file())?;

    let mut missing = Vec::new();
    let mut pending = Vec::new();
    // 확장자의 모든 MIME 유형에서 MDX 가 첫 번째 기본 앱인지 확인한다
    for ext in &lang.extensions {
        match ext_mimes.get(*ext) {
            None => missing.push((*ext).to_string()),
            Some(mimes) => {
                if mimes.iter().any(|m| ini.list(DEFAULTS, m).first().map(String::as_str) != Some(DESKTOP_ID)) {
                    pending.push((*ext).to_string());
                }
            }
        }
    }
    Ok(AssocStatus { state, missing, pending })
}

/// 사용자 MIME 캐시와 `.desktop` 캐시를 갱신한다.
fn refresh_desktop_databases(paths: &XdgPaths) -> Result<(), String> {
    let run = |program: &str, dir: PathBuf| -> Result<(), String> {
        let status = std::process::Command::new(program)
            .arg(&dir)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map_err(|e| format!("{program} 실행 실패: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("{program} 실패 ({status})")) }
    };
    // `.desktop` 캐시는 없어도 `mimeapps.list` 지정이 동작하므로 실패를 무시한다
    let _ = run("update-desktop-database", paths.data_home.join("applications"));
    let mime_dir = paths.data_home.join("mime");
    if !mime_dir.join("packages").is_dir() {
        return Ok(());
    }
    run("update-mime-database", mime_dir)
        .map_err(|e| format!("{e}. 새 파일 유형을 쓰려면 shared-mime-info 패키지가 필요합니다."))
}

/// 언어의 모든 등록 가능 확장자를 현재 사용자에게 등록한다.
pub fn register_language_association(language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    let paths = XdgPaths::from_env()?;
    register_under(&paths, language_id, exe_path, refresh_desktop_databases)?;
    query_under(&paths, language_id, exe_path)
}

/// 언어의 MDX 연결 등록을 해제한다.
pub fn unregister_language_association(language_id: &str) -> Result<(), String> {
    unregister_under(&XdgPaths::from_env()?, language_id, refresh_desktop_databases)
}

/// 언어의 등록 상태를 조회한다.
pub fn query_language_association(language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    query_under(&XdgPaths::from_env()?, language_id, exe_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 테스트 시스템의 `globs2` 발췌 (Ubuntu 22.04 의 실제 매핑 형태)
    const SYSTEM_GLOBS: &str = "\
# test
50:text/markdown:*.md
50:text/markdown:*.markdown
50:text/rust:*.rs
50:text/x-csrc:*.c
50:text/x-c++src:*.C:cs
50:text/x-c++src:*.C
50:text/x-c++src:*.cpp
50:video/mp2t:*.ts
50:video/mp2t:*.mts
50:video/mp2t:*.m2ts
50:text/vnd.trolltech.linguist:*.ts
50:application/x-mixed-script:*.lua
50:application/x-mixed-script:*.sh
50:text/plain:*.txt
50:text/plain:*.conf
";

    /// 격리된 XDG 경로. 테스트가 끝나면 삭제한다.
    struct Sandbox {
        root: PathBuf,
        paths: XdgPaths,
    }

    impl Sandbox {
        /// 시스템 `globs2` 를 갖춘 임시 XDG 폴더를 만든다.
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("mdx_xdg_{}_{name}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let system = root.join("system");
            write_file(&system.join("mime").join("globs2"), SYSTEM_GLOBS).unwrap();
            let paths = XdgPaths {
                data_home: root.join("data"),
                config_home: root.join("config"),
                data_dirs: vec![system],
            };
            Sandbox { root, paths }
        }

        /// 현재 `mimeapps.list` 파싱 결과
        fn ini(&self) -> IniFile {
            IniFile::load(&self.paths.mimeapps_file()).unwrap()
        }
    }

    impl Drop for Sandbox {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// 캐시 갱신을 하지 않는 갱신 함수
    fn no_refresh(_: &XdgPaths) -> Result<(), String> {
        Ok(())
    }

    const EXE: &str = "/opt/mdx/mdx";

    /// 샌드박스에 언어를 등록한다.
    fn register(sb: &Sandbox, id: &str) {
        register_under(&sb.paths, id, Path::new(EXE), no_refresh).unwrap();
    }

    /// 샌드박스에서 언어 상태를 조회한다.
    fn status(sb: &Sandbox, id: &str) -> AssocStatus {
        query_under(&sb.paths, id, Path::new(EXE)).unwrap()
    }

    #[test]
    fn chooses_system_type_only_when_safe() {
        let sb = Sandbox::new("choose");
        let globs = load_globs(&sb.paths);
        let system = |m: &str| MimeChoice::System(vec![m.to_string()]);
        let own = |ext: &str| MimeChoice::Own { mime: format!("{OWN_MIME_PREFIX}{ext}"), weight: 60 };
        assert_eq!(choose_mime_types(&globs, "rs"), system("text/rust"));
        // 대소문자 구분 glob `*.C` 는 `.c` 에 해당하지 않는다
        assert_eq!(choose_mime_types(&globs, "c"), system("text/x-csrc"));
        // 텍스트 유형이 있으면 영상 유형은 건드리지 않는다
        assert_eq!(choose_mime_types(&globs, "ts"), system("text/vnd.trolltech.linguist"));
        // 영상 유형뿐이면 전용 유형
        assert_eq!(choose_mime_types(&globs, "mts"), own("mts"));
        // 셸 스크립트까지 묶는 유형, `text/plain` 은 사용하지 않는다
        assert_eq!(choose_mime_types(&globs, "lua"), own("lua"));
        assert_eq!(choose_mime_types(&globs, "conf"), own("conf"));
        assert_eq!(choose_mime_types(&globs, "h++"), own("hplusplus"));
    }

    #[test]
    fn registers_and_unregisters_without_touching_other_entries() {
        let sb = Sandbox::new("keep");
        let original = "# 사용자 설정\n[Default Applications]\ntext/rust=other.desktop;\nimage/png=viewer.desktop;\n\n[Added Associations]\nimage/png=viewer.desktop;\n";
        write_file(&sb.paths.mimeapps_file(), original).unwrap();

        register(&sb, "rust");
        assert!(status(&sb, "rust").is_complete());
        assert_eq!(sb.ini().list(DEFAULTS, "text/rust"), [DESKTOP_ID, "other.desktop"]);
        assert_eq!(sb.ini().list(DEFAULTS, "image/png"), ["viewer.desktop"]);
        let desktop = fs::read_to_string(sb.paths.desktop_file()).unwrap();
        assert!(desktop.contains("Exec=\"/opt/mdx/mdx\" %F\n"));
        assert!(desktop.contains("MimeType=text/rust;\n"));
        // 표준 유형이 있으면 전용 정의를 만들지 않는다
        assert!(!sb.paths.package_file("rust").exists());

        unregister_under(&sb.paths, "rust", no_refresh).unwrap();
        assert_eq!(status(&sb, "rust"), AssocStatus::unregistered());
        assert_eq!(sb.ini().list(DEFAULTS, "text/rust"), ["other.desktop"]);
        // 해제 후 사용자 파일은 등록 전과 같다
        assert_eq!(sb.ini().text(), original);
        assert!(!sb.paths.desktop_file().exists());
        assert!(!sb.paths.state_file().exists());
    }

    #[test]
    fn keeps_shared_types_while_other_language_remains() {
        let sb = Sandbox::new("multi");
        register(&sb, "markdown");
        register(&sb, "typescript");
        // 전용 유형 정의 파일에는 표준 유형이 없는 확장자만 들어간다
        let xml = fs::read_to_string(sb.paths.package_file("typescript")).unwrap();
        assert!(xml.contains("*.mts") && xml.contains("*.tsx") && !xml.contains("*.ts\""));

        unregister_under(&sb.paths, "typescript", no_refresh).unwrap();
        assert!(!sb.paths.package_file("typescript").exists());
        assert!(status(&sb, "markdown").is_complete());
        assert!(sb.ini().list(DEFAULTS, "text/vnd.trolltech.linguist").is_empty());
        assert!(sb.ini().list(DEFAULTS, "video/mp2t").is_empty());
        let desktop = fs::read_to_string(sb.paths.desktop_file()).unwrap();
        assert!(desktop.contains("text/markdown;") && !desktop.contains("linguist"));
        assert!(desktop.contains("Exec=\"/opt/mdx/mdx\" %F\n"));
    }

    #[test]
    fn reports_other_default_and_moved_executable() {
        let sb = Sandbox::new("status");
        register(&sb, "rust");
        let moved = query_under(&sb.paths, "rust", Path::new("/home/u/mdx/mdx")).unwrap();
        assert_eq!(moved.state, AssocState::RegisteredOtherPath);

        // 사용자가 다른 앱으로 바꾼 경우는 미확정으로 알리고, 해제해도 그 선택을 남긴다
        let mut ini = sb.ini();
        ini.set_list(DEFAULTS, "text/rust", &["other.desktop".to_string()]);
        write_file(&sb.paths.mimeapps_file(), &ini.text()).unwrap();
        assert_eq!(status(&sb, "rust").pending, ["rs"]);

        // 다른 언어를 등록해도 사용자가 바꾼 Rust 기본 앱은 그대로다
        register(&sb, "markdown");
        assert_eq!(sb.ini().list(DEFAULTS, "text/rust"), ["other.desktop"]);

        unregister_under(&sb.paths, "rust", no_refresh).unwrap();
        assert_eq!(sb.ini().list(DEFAULTS, "text/rust"), ["other.desktop"]);
    }

    #[test]
    fn restores_removed_association_on_unregister() {
        let sb = Sandbox::new("removed");
        write_file(&sb.paths.mimeapps_file(), "[Removed Associations]\ntext/rust=mdx-editor.desktop;\n").unwrap();
        register(&sb, "rust");
        assert!(sb.ini().list(REMOVED, "text/rust").is_empty());
        unregister_under(&sb.paths, "rust", no_refresh).unwrap();
        assert_eq!(sb.ini().list(REMOVED, "text/rust"), [DESKTOP_ID]);
    }

    #[test]
    fn rejects_shell_scripts_and_quotes_exec_path() {
        let sb = Sandbox::new("reject");
        assert!(register_under(&sb.paths, "shellscript", Path::new(EXE), no_refresh).is_err());
        assert!(!sb.paths.mimeapps_file().exists());
        assert_eq!(exec_value(Path::new("/a b/$x/mdx")).unwrap(), r#""/a b/\\$x/mdx" %F"#);
        // `%` 가 든 경로는 GLib 이 인식하지 못하므로 아무것도 바꾸지 않고 거부한다
        assert!(register_under(&sb.paths, "rust", Path::new("/opt/50%/mdx"), no_refresh).is_err());
        assert!(!sb.paths.mimeapps_file().exists() && !sb.paths.state_file().exists());
    }

    #[test]
    fn refuses_to_overwrite_corrupted_record() {
        let sb = Sandbox::new("corrupt");
        write_file(&sb.paths.state_file(), "not json").unwrap();
        assert!(register_under(&sb.paths, "rust", Path::new(EXE), no_refresh).is_err());
        assert_eq!(fs::read_to_string(sb.paths.state_file()).unwrap(), "not json");
    }
}
