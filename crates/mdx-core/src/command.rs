//! 커맨드 레지스트리 — 에디터의 "모든 기능"을 하나의 목록으로 관리한다.
//!
//! 설계 원칙 (PLAN.md "핵심 설계 원칙" 참고):
//! - 에디터의 모든 기능은 커맨드로 등록한다. 메뉴, 단축키, 커맨드 팔레트, MCP 도구, 확장 기능이
//!   모두 같은 커맨드를 호출하므로 "MCP 로 이 에디터의 모든 기능 제공" 요구사항이 자동으로 충족된다.
//! - 인자/결과는 JSON(`serde_json::Value`) 으로 주고받는다. 인자 스키마(JSON Schema)는 MCP 도구의
//!   `inputSchema` 로 그대로 노출된다.
//! - 레지스트리는 실행 컨텍스트 타입 `C` 에 대해 제네릭이다. GUI 앱은 자신의 상태 타입을 `C` 로 쓰고,
//!   헤드리스(MCP 단독 실행) 모드는 다른 컨텍스트를 쓸 수 있다.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use thiserror::Error;

/// 커맨드의 부작용 종류. MCP 도구 annotations(readOnlyHint/destructiveHint) 및 확인 대화상자 판단에 사용.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CommandKind {
    /// 상태를 바꾸지 않음 (조회)
    ReadOnly,
    /// 상태를 바꾸지만 되돌릴 수 있음 (편집, 탭 전환 등)
    Mutating,
    /// 되돌리기 어려운 변경 (파일 덮어쓰기, git discard/push 등)
    Destructive,
}

/// 커맨드 메타데이터
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandMeta {
    /// 커맨드 ID (예: "file.save"). 확장 기능은 "확장ID.이름" 형식을 쓴다.
    pub id: String,
    /// 메뉴/팔레트 표시 이름
    pub title: String,
    /// 설명 (MCP 도구 description 으로도 사용)
    pub description: String,
    /// 부작용 종류
    pub kind: CommandKind,
    /// 인자 JSON Schema
    pub args_schema: Value,
    /// MCP 도구로 노출할지 여부
    pub expose_to_mcp: bool,
    /// 기본 단축키 (예: "Ctrl+S"). 실제 바인딩은 설정/확장에서 덮어쓸 수 있다.
    pub default_keybinding: Option<String>,
}

impl CommandMeta {
    /// 기본값으로 메타데이터를 만든다. (인자 없음, 조회용, MCP 노출)
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        CommandMeta {
            id: id.into(),
            title: title.into(),
            description: String::new(),
            kind: CommandKind::ReadOnly,
            args_schema: serde_json::json!({ "type": "object", "properties": {} }),
            expose_to_mcp: true,
            default_keybinding: None,
        }
    }

    /// 설명 지정
    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = text.into();
        self
    }

    /// 부작용 종류 지정
    pub fn kind(mut self, kind: CommandKind) -> Self {
        self.kind = kind;
        self
    }

    /// 인자 스키마 지정
    pub fn args_schema(mut self, schema: Value) -> Self {
        self.args_schema = schema;
        self
    }

    /// 기본 단축키 지정
    pub fn keybinding(mut self, key: impl Into<String>) -> Self {
        self.default_keybinding = Some(key.into());
        self
    }

    /// MCP 에 노출하지 않음 (UI 전용 커맨드)
    pub fn hide_from_mcp(mut self) -> Self {
        self.expose_to_mcp = false;
        self
    }
}

/// 커맨드 실행 오류
#[derive(Debug, Error, PartialEq, Eq)]
pub enum CommandError {
    /// 등록되지 않은 커맨드
    #[error("알 수 없는 커맨드: {0}")]
    NotFound(String),
    /// 같은 ID 가 이미 등록됨
    #[error("이미 등록된 커맨드: {0}")]
    Duplicate(String),
    /// 인자 오류
    #[error("잘못된 인자: {0}")]
    InvalidArgs(String),
    /// 현재 상태에서 실행 불가 (예: 열린 문서 없음, git 미설치)
    #[error("실행할 수 없음: {0}")]
    Unavailable(String),
    /// 실행 중 실패
    #[error("실행 실패: {0}")]
    Failed(String),
}

/// 커맨드 처리 함수 타입: (컨텍스트, 인자) → 결과 JSON
pub type CommandHandler<C> = Box<dyn Fn(&mut C, Value) -> Result<Value, CommandError> + Send + Sync>;

/// 등록 항목 (메타데이터 + 처리 함수)
struct Entry<C> {
    meta: CommandMeta,
    handler: CommandHandler<C>,
}

/// 커맨드 레지스트리
pub struct CommandRegistry<C> {
    /// ID 순으로 정렬되어 MCP tools/list 결과가 항상 같은 순서가 되도록 BTreeMap 사용
    entries: BTreeMap<String, Entry<C>>,
}

impl<C> Default for CommandRegistry<C> {
    fn default() -> Self {
        CommandRegistry { entries: BTreeMap::new() }
    }
}

impl<C> CommandRegistry<C> {
    /// 빈 레지스트리
    pub fn new() -> Self {
        Self::default()
    }

    /// 커맨드를 등록한다. 같은 ID 가 있으면 오류.
    pub fn register<F>(&mut self, meta: CommandMeta, handler: F) -> Result<(), CommandError>
    where
        F: Fn(&mut C, Value) -> Result<Value, CommandError> + Send + Sync + 'static,
    {
        if self.entries.contains_key(&meta.id) {
            return Err(CommandError::Duplicate(meta.id));
        }
        self.entries.insert(meta.id.clone(), Entry { meta, handler: Box::new(handler) });
        Ok(())
    }

    /// 커맨드를 제거한다. (확장 기능 비활성화 시 사용)
    pub fn unregister(&mut self, id: &str) -> Option<CommandMeta> {
        self.entries.remove(id).map(|e| e.meta)
    }

    /// 커맨드를 실행한다.
    pub fn execute(&self, ctx: &mut C, id: &str, args: Value) -> Result<Value, CommandError> {
        let entry = self.entries.get(id).ok_or_else(|| CommandError::NotFound(id.to_string()))?;
        (entry.handler)(ctx, args)
    }

    /// 메타데이터 조회
    pub fn get(&self, id: &str) -> Option<&CommandMeta> {
        self.entries.get(id).map(|e| &e.meta)
    }

    /// 등록된 모든 커맨드 메타데이터 (ID 순)
    pub fn list(&self) -> impl Iterator<Item = &CommandMeta> {
        self.entries.values().map(|e| &e.meta)
    }

    /// 등록된 커맨드 수
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// 비어 있는지 여부
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// 내장 커맨드 ID 목록. (구현은 각 Phase 에서 추가하며, 여기 ID 가 기능 목록의 기준이 된다)
pub mod ids {
    // ── 파일 ──
    /// 새 파일
    pub const FILE_NEW: &str = "file.new";
    /// 파일 열기
    pub const FILE_OPEN: &str = "file.open";
    /// 폴더(작업 영역) 열기 — git 기능의 기준 폴더
    pub const FILE_OPEN_FOLDER: &str = "file.openFolder";
    /// 저장
    pub const FILE_SAVE: &str = "file.save";
    /// 다른 이름으로 저장
    pub const FILE_SAVE_AS: &str = "file.saveAs";
    /// 다른 캐릭터셋으로 다시 열기
    pub const FILE_REOPEN_WITH_ENCODING: &str = "file.reopenWithEncoding";
    /// 캐릭터셋을 지정하여 저장
    pub const FILE_SAVE_WITH_ENCODING: &str = "file.saveWithEncoding";
    /// 줄바꿈 형식 변환 (LF / CRLF)
    pub const FILE_CONVERT_LINE_ENDING: &str = "file.convertLineEnding";
    /// 파일 닫기
    pub const FILE_CLOSE: &str = "file.close";
    /// 파일 정보 조회 (용량, 줄 수, 캐릭터셋 등)
    pub const FILE_INFO: &str = "file.info";

    // ── 편집 ──
    /// 실행 취소
    pub const EDIT_UNDO: &str = "edit.undo";
    /// 다시 실행
    pub const EDIT_REDO: &str = "edit.redo";
    /// 잘라내기
    pub const EDIT_CUT: &str = "edit.cut";
    /// 복사
    pub const EDIT_COPY: &str = "edit.copy";
    /// 붙여넣기
    pub const EDIT_PASTE: &str = "edit.paste";
    /// 모두 선택
    pub const EDIT_SELECT_ALL: &str = "edit.selectAll";
    /// 찾기
    pub const EDIT_FIND: &str = "edit.find";
    /// 바꾸기
    pub const EDIT_REPLACE: &str = "edit.replace";
    /// 폴더 내 전체 파일 검색
    pub const EDIT_FIND_IN_FILES: &str = "edit.findInFiles";
    /// 폴더 내 전체 파일 검색의 진행 상태와 결과 조회 — MCP·확장용
    pub const EDIT_GET_SEARCH_RESULTS: &str = "edit.getSearchResults";
    /// 줄로 이동
    pub const EDIT_GOTO_LINE: &str = "edit.gotoLine";
    /// 각 줄 양 끝 공백 제거
    pub const EDIT_TRIM_LINE_ENDS: &str = "edit.trimLineEnds";
    /// 문서/선택 양 끝 공백 제거
    pub const EDIT_TRIM_DOCUMENT: &str = "edit.trimDocument";
    /// 줄 끝 공백 제거
    pub const EDIT_TRIM_TRAILING: &str = "edit.trimTrailingWhitespace";
    /// 비정상 공백 문자를 일반 공백으로 치환
    pub const EDIT_NORMALIZE_WHITESPACE: &str = "edit.normalizeWhitespace";
    /// 텍스트 읽기 (줄 범위) — MCP 용
    pub const EDIT_GET_TEXT: &str = "edit.getText";
    /// 범위 텍스트 교체 — MCP 용
    pub const EDIT_REPLACE_RANGE: &str = "edit.replaceRange";
    /// 현재 선택 영역 조회 — MCP 용
    pub const EDIT_GET_SELECTION: &str = "edit.getSelection";
    /// 수직(열) 블록 선택 — Alt+드래그와 같은 선택을 MCP/커맨드로 지정 (18.1)
    pub const EDIT_COLUMN_SELECT: &str = "edit.columnSelect";

    // ── 보기 ──
    /// 밝은/어두운 테마 전환
    pub const VIEW_TOGGLE_THEME: &str = "view.toggleTheme";
    /// 테마 지정 (`"system"`, `"light"`, `"dark"` 또는 확장 테마 ID/이름, Phase 23.2)
    pub const VIEW_SET_THEME: &str = "view.setTheme";
    /// 선택 가능한 테마 목록과 현재 활성 테마 조회 (Phase 23.2)
    pub const VIEW_LIST_THEMES: &str = "view.listThemes";
    /// 언어(문법 강조) 수동 지정
    pub const VIEW_SET_LANGUAGE: &str = "view.setLanguage";
    /// 사이드바 표시/숨기기
    pub const VIEW_TOGGLE_SIDEBAR: &str = "view.toggleSidebar";
    /// 우측 사이드바(확장 화면) 표시/숨기기 (21.3)
    pub const VIEW_TOGGLE_RIGHT_SIDEBAR: &str = "view.toggleRightSidebar";
    /// 설정 열기
    pub const VIEW_SETTINGS: &str = "view.settings";

    // ── 작업 공간 ──
    /// 커맨드 팔레트 열기
    pub const WORKBENCH_COMMAND_PALETTE: &str = "workbench.commandPalette";
    /// 열린 탭 목록 — MCP 용
    pub const WORKBENCH_LIST_TABS: &str = "workbench.listTabs";
    /// 탭 활성화
    pub const WORKBENCH_ACTIVATE_TAB: &str = "workbench.activateTab";

    // ── 앱 / 플랫폼 ──
    /// 프로그램 자체 라이선스와 써드파티 고지 팝업 열기 (Phase 18.2)
    pub const APP_SHOW_LICENSE_NOTICES: &str = "app.showLicenseNotices";
    /// Windows 전용: `.md` 파일 기본 프로그램으로 등록 (Phase 14)
    pub const APP_REGISTER_MD_ASSOCIATION: &str = "app.registerMdAssociation";
    /// Windows 전용: `.md` 파일 기본 프로그램 등록 해제 (Phase 14)
    pub const APP_UNREGISTER_MD_ASSOCIATION: &str = "app.unregisterMdAssociation";

    /// 언어의 소스 파일 확장자를 MDX 에 연결 (Phase 17.4, 17.5)
    pub const APP_REGISTER_FILE_ASSOCIATION: &str = "app.registerFileAssociation";
    /// 언어의 MDX 파일 연결 해제
    pub const APP_UNREGISTER_FILE_ASSOCIATION: &str = "app.unregisterFileAssociation";
    /// 언어별 파일 연결 상태 조회
    pub const APP_FILE_ASSOCIATION_STATUS: &str = "app.fileAssociationStatus";

    // ── 마크다운 ──
    /// 문서 모드/텍스트 모드 전환
    pub const MARKDOWN_TOGGLE_MODE: &str = "markdown.toggleMode";
    /// 문서 모드/텍스트 모드 지정
    pub const MARKDOWN_SET_MODE: &str = "markdown.setMode";
    /// 인쇄 (A4)
    pub const MARKDOWN_PRINT: &str = "markdown.print";
    /// PDF 로 내보내기 (A4)
    pub const MARKDOWN_EXPORT_PDF: &str = "markdown.exportPdf";

    // ── Git ──
    /// 저장소 상태 조회
    pub const GIT_STATUS: &str = "git.status";
    /// 변경 내용 스테이징
    pub const GIT_STAGE: &str = "git.stage";
    /// 모든 변경 스테이징
    pub const GIT_STAGE_ALL: &str = "git.stageAll";
    /// 스테이징 취소
    pub const GIT_UNSTAGE: &str = "git.unstage";
    /// 모든 스테이징 취소
    pub const GIT_UNSTAGE_ALL: &str = "git.unstageAll";
    /// 변경 내용 버리기
    pub const GIT_DISCARD: &str = "git.discard";
    /// 커밋
    pub const GIT_COMMIT: &str = "git.commit";
    /// 차이 보기
    pub const GIT_DIFF: &str = "git.diff";
    /// 선택 헝크/줄 스테이징
    pub const GIT_STAGE_HUNK: &str = "git.stageHunk";
    /// 선택 헝크/줄 되돌리기
    pub const GIT_REVERT_HUNK: &str = "git.revertHunk";
    /// 브랜치 체크아웃
    pub const GIT_CHECKOUT: &str = "git.checkout";
    /// 브랜치 생성
    pub const GIT_CREATE_BRANCH: &str = "git.createBranch";
    /// 브랜치 이름 변경
    pub const GIT_RENAME_BRANCH: &str = "git.renameBranch";
    /// 브랜치 삭제
    pub const GIT_DELETE_BRANCH: &str = "git.deleteBranch";
    /// 원격에서 가져오기
    pub const GIT_FETCH: &str = "git.fetch";
    /// 끌어오기
    pub const GIT_PULL: &str = "git.pull";
    /// 밀어넣기
    pub const GIT_PUSH: &str = "git.push";
    /// 원격 동기화 (pull 후 push)
    pub const GIT_SYNC: &str = "git.sync";
    /// 스태시 저장
    pub const GIT_STASH: &str = "git.stash";
    /// 스태시 적용
    pub const GIT_STASH_APPLY: &str = "git.stashApply";
    /// 스태시 꺼내기
    pub const GIT_STASH_POP: &str = "git.stashPop";
    /// 스태시 삭제
    pub const GIT_STASH_DROP: &str = "git.stashDrop";
    /// 커밋 기록
    pub const GIT_LOG: &str = "git.log";
    /// 파일 기록
    pub const GIT_FILE_HISTORY: &str = "git.fileHistory";
    /// 특정 커밋과 현재 버전 비교
    pub const GIT_COMPARE_COMMIT: &str = "git.compareCommit";
    /// 줄별 작성자(Blame) 조회
    pub const GIT_BLAME: &str = "git.blame";
    /// 병합 충돌 수락
    pub const GIT_RESOLVE_CONFLICT: &str = "git.resolveConflict";
    /// 저장소 초기화
    pub const GIT_INIT: &str = "git.init";
    /// 원격 저장소 복제
    pub const GIT_CLONE: &str = "git.clone";
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// 테스트용 컨텍스트
    #[derive(Default)]
    struct Ctx {
        counter: i64,
    }

    #[test]
    fn register_execute_and_list() {
        let mut reg: CommandRegistry<Ctx> = CommandRegistry::new();
        reg.register(
            CommandMeta::new("test.add", "더하기").kind(CommandKind::Mutating),
            |ctx, args| {
                let n = args.get("n").and_then(Value::as_i64).ok_or_else(|| CommandError::InvalidArgs("n".into()))?;
                ctx.counter += n;
                Ok(json!({ "counter": ctx.counter }))
            },
        )
        .unwrap();

        let mut ctx = Ctx::default();
        assert_eq!(reg.execute(&mut ctx, "test.add", json!({ "n": 3 })).unwrap(), json!({ "counter": 3 }));
        assert!(matches!(reg.execute(&mut ctx, "test.add", json!({})), Err(CommandError::InvalidArgs(_))));
        assert!(matches!(reg.execute(&mut ctx, "nope", json!({})), Err(CommandError::NotFound(_))));
        assert_eq!(reg.list().count(), 1);
    }

    #[test]
    fn duplicate_registration_fails() {
        let mut reg: CommandRegistry<Ctx> = CommandRegistry::new();
        reg.register(CommandMeta::new("a", "A"), |_, _| Ok(Value::Null)).unwrap();
        let err = reg.register(CommandMeta::new("a", "A2"), |_, _| Ok(Value::Null)).unwrap_err();
        assert_eq!(err, CommandError::Duplicate("a".into()));
    }
}
