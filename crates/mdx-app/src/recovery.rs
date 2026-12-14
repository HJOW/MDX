//! 미저장 새 문서의 종료 보존·다음 실행 복원 (PLAN.md 18.3).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mdx_core::buffer::{Position, Selection, TextBuffer};
use mdx_core::config::AppPaths;
use mdx_core::encoding::Charset;
use mdx_core::lines::LineEnding;
use serde::{Deserialize, Serialize};

use crate::document::{DocumentTab, atomic_write_bytes};

/// 설정 디렉터리 아래 메모 복원본을 두는 하위 디렉터리.
const RECOVERY_DIR_NAME: &str = "recovery";

/// 복원본 파일 형식 버전.
const RECOVERY_FORMAT_VERSION: u32 = 1;

/// 이 프로그램이 만든 복원 파일 이름 접두사.
const RECOVERY_FILE_PREFIX: &str = "memo-";

/// JSON 한 파일의 최대 크기. 128MB 문서 예산을 넘는 복원본은 자동 로드하지 않는다.
const MAX_RECOVERY_FILE_BYTES: u64 = 128 * 1024 * 1024;

/// 탭 하나의 복원 직렬화 모델.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct RecoveryRecord {
    version: u32,
    id: String,
    order: usize,
    active: bool,
    title: String,
    text: String,
    charset: String,
    line_ending: String,
    language: String,
    manual_language: bool,
    selection: StoredSelection,
}

/// 커서/선택 위치를 독립 직렬화 형식으로 보존한다.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct StoredPosition {
    line: u64,
    column: u32,
}

/// 문서 탭의 커서/선택 범위.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct StoredSelection {
    anchor: StoredPosition,
    head: StoredPosition,
}

/// 로드 후 검증까지 끝난 메모 복원 항목.
#[derive(Clone, Debug)]
pub(crate) struct LoadedMemo {
    pub id: String,
    pub order: usize,
    pub active: bool,
    pub title: String,
    pub text: String,
    pub charset: Charset,
    pub line_ending: LineEnding,
    pub language: String,
    pub manual_language: bool,
    pub selection: Selection,
}

/// 현재 설정 모드에 맞는 복원 디렉터리 경로를 계산한다.
pub fn recovery_dir(paths: &AppPaths) -> PathBuf {
    paths.config_dir.join(RECOVERY_DIR_NAME)
}

/// 실행마다 충돌하지 않는 메모 복원 ID 를 만든다.
pub fn new_recovery_id(tab_id: u64) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{RECOVERY_FILE_PREFIX}{:x}-{}-{tab_id}", nanos, std::process::id())
}

/// 복원 파일 경로를 벗어나지 않는 안전한 ID 인지 검사한다.
fn is_safe_id(id: &str) -> bool {
    id.starts_with(RECOVERY_FILE_PREFIX)
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// ID 에 대응하는 JSON 파일 경로를 만든다.
fn recovery_file(paths: &AppPaths, id: &str) -> Result<PathBuf, String> {
    if !is_safe_id(id) {
        return Err(format!("잘못된 메모 복원 ID: {id}"));
    }
    Ok(recovery_dir(paths).join(format!("{id}.json")))
}

/// Charset 을 설정·파일 형식 변경 없이 복원 가능한 안정 라벨로 바꾼다.
fn charset_label(charset: Charset) -> String {
    match charset {
        Charset::Utf8 => "utf-8".into(),
        Charset::Utf8Bom => "utf-8-bom".into(),
        Charset::Utf16Le { bom: false } => "utf-16le".into(),
        Charset::Utf16Le { bom: true } => "utf-16le-bom".into(),
        Charset::Utf16Be { bom: false } => "utf-16be".into(),
        Charset::Utf16Be { bom: true } => "utf-16be-bom".into(),
        Charset::Legacy(enc) => enc.name().into(),
    }
}

/// 줄바꿈을 안정 라벨로 바꾼다.
fn line_ending_label(line_ending: LineEnding) -> &'static str {
    match line_ending {
        LineEnding::Lf => "LF",
        LineEnding::CrLf => "CRLF",
        LineEnding::Cr => "CR",
    }
}

/// 저장된 줄바꿈 라벨을 열거형으로 되돌린다.
fn parse_line_ending(label: &str) -> Result<LineEnding, String> {
    match label {
        "LF" => Ok(LineEnding::Lf),
        "CRLF" => Ok(LineEnding::CrLf),
        "CR" => Ok(LineEnding::Cr),
        other => Err(format!("알 수 없는 줄바꿈: {other}")),
    }
}

/// 문서 탭 상태에서 직렬화 기록을 만든다. 저장된 파일과 빈 새 문서는 제외한다.
fn record_from_tab(tab: &DocumentTab, order: usize, active: bool) -> Result<Option<RecoveryRecord>, String> {
    if tab.path.is_some() || tab.buffer.len_bytes() == 0 {
        return Ok(None);
    }
    let id = tab
        .recovery_id
        .as_deref()
        .ok_or_else(|| format!("메모 탭 ID 누락 (tab {})", tab.id))?;
    if !is_safe_id(id) {
        return Err(format!("잘못된 메모 복원 ID: {id}"));
    }
    let text = tab.buffer.to_full_string().map_err(|e| e.to_string())?;
    Ok(Some(RecoveryRecord {
        version: RECOVERY_FORMAT_VERSION,
        id: id.to_string(),
        order,
        active,
        title: tab.title.clone(),
        text,
        charset: charset_label(tab.charset),
        line_ending: line_ending_label(tab.line_ending).into(),
        language: tab.language.id.into(),
        manual_language: tab.manual_language,
        selection: StoredSelection {
            anchor: StoredPosition { line: tab.selection.anchor.line, column: tab.selection.anchor.column },
            head: StoredPosition { line: tab.selection.head.line, column: tab.selection.head.column },
        },
    }))
}

/// 내용이 있는 미저장 새 문서를 모두 임시 파일에 쓴 뒤 각각 원자적으로 교체한다.
pub fn persist_memos(paths: &AppPaths, tabs: &[DocumentTab], active_tab: usize) -> Result<usize, String> {
    let dir = recovery_dir(paths);
    std::fs::create_dir_all(&dir).map_err(|e| format!("메모 복원 폴더 생성 실패: {e}"))?;

    let mut records = Vec::new();
    let mut ids = HashSet::new();
    // 문서 탭 순서를 그대로 순회해 다음 실행의 탭 순서를 보존한다.
    for (order, tab) in tabs.iter().enumerate() {
        if let Some(record) = record_from_tab(tab, order, order == active_tab)? {
            if !ids.insert(record.id.clone()) {
                return Err(format!("중복 메모 복원 ID: {}", record.id));
            }
            records.push(record);
        }
    }

    // 각 기록을 독립 파일로 써서 한 문서의 오류가 다른 문서의 기존 복원본을 덮어쓰지 않게 한다.
    for record in &records {
        let bytes = serde_json::to_vec(record).map_err(|e| format!("메모 복원 직렬화 실패: {e}"))?;
        if bytes.len() as u64 > MAX_RECOVERY_FILE_BYTES {
            return Err(format!("메모 복원 파일이 128MB 제한을 초과합니다: {}", record.title));
        }
        let path = recovery_file(paths, &record.id)?;
        atomic_write_bytes(&path, &bytes)?;
    }

    // 현재 탭에 더 이상 없는 이전 세션 복원본만 정리한다.
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("메모 복원 폴더 읽기 실패: {e}"))? {
        let entry = entry.map_err(|e| format!("메모 복원 항목 읽기 실패: {e}"))?;
        let path = entry.path();
        let Some(id) = recovery_id_from_path(&path) else { continue };
        if !ids.contains(id) {
            std::fs::remove_file(&path)
                .map_err(|e| format!("오래된 메모 복원본 삭제 실패 ({}): {e}", path.display()))?;
        }
    }
    Ok(records.len())
}

/// 파일 이름에서 안전한 복원 ID 를 얻는다.
fn recovery_id_from_path(path: &Path) -> Option<&str> {
    if path.extension().and_then(|v| v.to_str()) != Some("json") {
        return None;
    }
    let id = path.file_stem().and_then(|v| v.to_str())?;
    is_safe_id(id).then_some(id)
}

/// 특정 새 문서의 복원본을 삭제한다.
pub fn delete_memo(paths: &AppPaths, recovery_id: &str) -> Result<(), String> {
    let path = recovery_file(paths, recovery_id)?;
    match std::fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("메모 복원본 삭제 실패: {e}")),
    }
}

/// 메모 기능을 끌 때 이 프로그램이 만든 복원 파일만 모두 제거한다.
pub fn clear_memos(paths: &AppPaths) -> Result<(), String> {
    let dir = recovery_dir(paths);
    if !dir.exists() {
        return Ok(());
    }
    // 프로그램 복원 파일만 순회하며 삭제하고 다른 임의 파일은 건드리지 않는다.
    for entry in std::fs::read_dir(&dir).map_err(|e| format!("메모 복원 폴더 읽기 실패: {e}"))? {
        let entry = entry.map_err(|e| format!("메모 복원 항목 읽기 실패: {e}"))?;
        let path = entry.path();
        if recovery_id_from_path(&path).is_some() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("메모 복원본 삭제 실패 ({}): {e}", path.display()))?;
        }
    }
    match std::fs::remove_dir(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) if dir.read_dir().is_ok_and(|mut it| it.next().is_some()) => {
            return Err(format!("메모 복원 폴더에 다른 파일이 있어 정리하지 못했습니다: {e}"));
        }
        Err(e) => return Err(format!("메모 복원 폴더 삭제 실패: {e}")),
    }
    Ok(())
}

/// 디스크의 복원본을 읽고 손상·호환 불가 항목은 건너뛴다.
pub(crate) fn load_memos(paths: &AppPaths) -> Result<(Vec<LoadedMemo>, Vec<String>), String> {
    let dir = recovery_dir(paths);
    if !dir.exists() {
        return Ok((Vec::new(), Vec::new()));
    }
    let mut memos = Vec::new();
    let mut warnings = Vec::new();
    let mut seen_ids = HashSet::new();
    let entries = std::fs::read_dir(&dir).map_err(|e| format!("메모 복원 폴더 읽기 실패: {e}"))?;
    // 순서를 JSON 의 order 로 정렬하므로 디스크 열거 순서와 무관하게 복원한다.
    for entry in entries {
        let entry = entry.map_err(|e| format!("메모 복원 항목 읽기 실패: {e}"))?;
        let path = entry.path();
        let Some(file_id) = recovery_id_from_path(&path) else { continue };
        let metadata = std::fs::metadata(&path)
            .map_err(|e| format!("메모 복원본 메타데이터 읽기 실패 ({}): {e}", path.display()))?;
        if metadata.len() > MAX_RECOVERY_FILE_BYTES {
            warnings.push(format!("{}: 복원 파일이 128MB 제한을 초과해 건너뜀", path.display()));
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => {
                warnings.push(format!("{}: 읽기 실패 ({e})", path.display()));
                continue;
            }
        };
        let record: RecoveryRecord = match serde_json::from_slice(&bytes) {
            Ok(record) => record,
            Err(e) => {
                warnings.push(format!("{}: 손상된 복원 파일 ({e})", path.display()));
                continue;
            }
        };
        if record.version != RECOVERY_FORMAT_VERSION {
            warnings.push(format!("{}: 지원하지 않는 메모 형식 버전 {}", path.display(), record.version));
            continue;
        }
        if record.id != file_id || !is_safe_id(&record.id) {
            warnings.push(format!("{}: ID 가 파일 이름과 일치하지 않음", path.display()));
            continue;
        }
        if !seen_ids.insert(record.id.clone()) {
            warnings.push(format!("{}: 중복 복원 ID {}", path.display(), record.id));
            continue;
        }
        let charset = match Charset::from_label(&record.charset) {
            Some(charset) => charset,
            None => {
                warnings.push(format!("{}: 알 수 없는 캐릭터셋 {}", path.display(), record.charset));
                continue;
            }
        };
        let line_ending = match parse_line_ending(&record.line_ending) {
            Ok(value) => value,
            Err(error) => {
                warnings.push(format!("{}: {error}", path.display()));
                continue;
            }
        };
        if record.text.is_empty() {
            warnings.push(format!("{}: 빈 메모 복원 파일을 건너뜀", path.display()));
            continue;
        }
        memos.push(LoadedMemo {
            id: record.id,
            order: record.order,
            active: record.active,
            title: record.title,
            text: record.text,
            charset,
            line_ending,
            language: record.language,
            manual_language: record.manual_language,
            selection: Selection {
                anchor: Position { line: record.selection.anchor.line, column: record.selection.anchor.column },
                head: Position { line: record.selection.head.line, column: record.selection.head.column },
            },
        });
    }
    memos.sort_by_key(|memo| memo.order);
    Ok((memos, warnings))
}

#[cfg(test)]
mod tests {
    use mdx_core::buffer::TextBuffer;

    use super::*;

    fn temp_exe_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("mdx_memo_{label}_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(mdx_core::config::PORTABLE_MARKER_FILE), "").unwrap();
        dir
    }

    fn isolated_state(dir: &Path) -> crate::state::AppState {
        let mut state = crate::state::AppState::new(false);
        state.paths = AppPaths::from_exe_dir(dir);
        state.config.memo_enabled = true;
        state.tabs.clear();
        state.next_tab_id = 1;
        state.new_untitled_tab();
        state
    }

    #[test]
    fn persists_and_restores_order_active_tab_cursor_and_document_settings() {
        let dir = temp_exe_dir("roundtrip");
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = isolated_state(&dir);
        state.tabs[0].title = "첫 메모".into();
        state.tabs[0].buffer.insert(0, "첫 번째\n문서").unwrap();
        state.tabs[0].line_ending = LineEnding::CrLf;
        state.tabs[0].selection = Selection::caret(Position { line: 1, column: 3 });
        state.new_untitled_tab();
        state.tabs[1].title = "두번째".into();
        state.tabs[1].buffer.insert(0, "second memo").unwrap();
        state.tabs[1].manual_language = true;
        state.tabs[1].language = mdx_core::language::language_by_id("rust").unwrap();
        state.active_tab = 0;

        assert_eq!(persist_memos(&state.paths, &state.tabs, state.active_tab).unwrap(), 2);

        let mut restored = isolated_state(&dir);
        let (count, warnings) = restored.restore_memos().unwrap();
        assert_eq!(count, 2, "복원 경고: {warnings:?}");
        assert!(warnings.is_empty());
        assert_eq!(restored.tabs.len(), 2);
        assert_eq!(restored.tabs[0].title, "첫 메모");
        assert_eq!(restored.tabs[0].buffer.to_full_string().unwrap(), "첫 번째\n문서");
        assert_eq!(restored.tabs[0].line_ending, LineEnding::CrLf);
        assert_eq!(restored.tabs[0].selection, Selection::caret(Position { line: 1, column: 3 }));
        assert_eq!(restored.tabs[1].language.id, "rust");
        assert_eq!(restored.active_tab, 0);
        assert!(restored.tabs.iter().all(|tab| tab.buffer.is_dirty()));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn empty_unsaved_tabs_are_not_persisted_and_stale_files_are_removed() {
        let dir = temp_exe_dir("empty");
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = isolated_state(&dir);
        state.tabs[0].buffer.insert(0, "gone").unwrap();
        persist_memos(&state.paths, &state.tabs, 0).unwrap();
        state.tabs[0].buffer.delete(0..4).unwrap();
        assert!(!state.needs_save_prompt_on_quit());
        assert_eq!(state.persist_memos_for_exit().unwrap(), 0);
        assert!(load_memos(&state.paths).unwrap().0.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_or_discarding_a_memo_removes_its_snapshot() {
        let dir = temp_exe_dir("cleanup");
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = isolated_state(&dir);
        state.tabs[0].buffer.insert(0, "save me").unwrap();
        state.persist_memos_for_exit().unwrap();
        let saved = dir.join("saved.txt");
        assert!(state.save_tab_to_path(0, &saved, Charset::Utf8, false).unwrap());
        assert!(load_memos(&state.paths).unwrap().0.is_empty());

        state.new_untitled_tab();
        state.tabs[1].buffer.insert(0, "discard me").unwrap();
        state.persist_memos_for_exit().unwrap();
        let discarded_id = state.tabs[1].id;
        state.force_close_tab_by_id(discarded_id).unwrap();
        assert!(load_memos(&state.paths).unwrap().0.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_recovery_file_is_reported_without_blocking_valid_memos() {
        let dir = temp_exe_dir("corrupt");
        let paths = AppPaths::from_exe_dir(&dir);
        std::fs::create_dir_all(recovery_dir(&paths)).unwrap();
        let mut state = isolated_state(&dir);
        state.tabs[0].buffer.insert(0, "valid").unwrap();
        state.persist_memos_for_exit().unwrap();
        std::fs::write(recovery_dir(&paths).join("memo-broken.json"), "{broken").unwrap();

        let (memos, warnings) = load_memos(&paths).unwrap();
        assert_eq!(memos.len(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("손상된 복원 파일"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn portable_mode_uses_data_directory_and_memo_setting_controls_quit_prompt() {
        let dir = temp_exe_dir("portable");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(mdx_core::config::PORTABLE_MARKER_FILE), "").unwrap();
        let mut state = isolated_state(&dir);
        assert!(state.paths.portable);
        assert_eq!(recovery_dir(&state.paths), dir.join("mdx-data").join(RECOVERY_DIR_NAME));

        state.tabs[0].buffer.insert(0, "memo").unwrap();
        assert!(!state.needs_save_prompt_on_quit());
        state.config.memo_enabled = false;
        assert!(state.needs_save_prompt_on_quit());
        let _ = std::fs::remove_dir_all(dir);
    }
}
