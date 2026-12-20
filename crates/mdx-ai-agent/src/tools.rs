//! 모델이 쓸 수 있는 에디터 도구 (PLAN.md 22.4).
//!
//! 모델의 출력은 신뢰할 수 없다. 문서나 검색 결과에 숨은 지시가 들어 있을 수도 있다. 그래서 쓸 수 있는 도구를
//! 아래 목록으로 고정하고, 문서·파일을 바꾸거나 임의의 파일을 여는 도구와 터미널 명령은 민감한 작업으로 표시한다. 권한 설정이
//! 「수동」이면 민감한 작업마다 사용자 승인을 받는다.

use std::path::{Path, PathBuf};
use std::time::Duration;

use mdx_ext_api::sdk::{ActiveDocument, Host};
use serde_json::{Map, Value, json};

use crate::lang::Lang;
use crate::protocol::{ToolCall, ToolSpec};
use crate::shell;

/// 한 번에 읽는 최대 줄 수
const MAX_READ_LINES: u64 = 2000;

/// 모델에 돌려주는 도구 결과의 최대 크기
const MAX_RESULT_BYTES: usize = 64 * 1024;

/// 글자 바꾸기를 할 수 있는 문서의 최대 크기
const MAX_EDIT_BYTES: u64 = 8 * 1024 * 1024;

/// 폴더 검색 결과 최대 개수
const MAX_SEARCH_HITS: u64 = 200;

/// 인자 없는 도구의 스키마
fn no_arguments() -> Value {
    json!({ "type": "object", "properties": {} })
}

/// 터미널 명령 도구 설명 (셸이 OS 마다 다름)
const RUN_COMMAND_DESCRIPTION: &str = if cfg!(windows) {
    "Run a command with Windows PowerShell 5.1 in the workspace folder and return its exit code and output. It runs without a terminal or input, so interactive commands do not work. Every call starts a new shell: cd and variables do not carry over. The user may have to approve this."
} else {
    "Run a command with /bin/sh in the workspace folder and return its exit code and output. It runs without a terminal or input, so interactive commands do not work. Every call starts a new shell: cd and variables do not carry over. The user may have to approve this."
};

/// 모델에 알려 주는 도구 목록. 대화 중 순서가 바뀌면 공급자의 프롬프트 캐시가 무효가 되므로 순서를 고정한다.
pub const TOOLS: &[ToolSpec] = &[
    ToolSpec {
        name: "list_tabs",
        description: "List the documents open in the editor and which one is active.",
        schema: no_arguments,
    },
    ToolSpec {
        name: "activate_tab",
        description: "Make an open document the active one. The read and edit tools work on the active document.",
        schema: || json!({ "type": "object", "properties": { "index": { "type": "integer", "description": "Tab index from list_tabs" } }, "required": ["index"] }),
    },
    ToolSpec {
        name: "read_document",
        description: "Read lines from the active document, including unsaved changes. Returns at most 2000 lines; use startLine to continue.",
        schema: || json!({ "type": "object", "properties": {
            "startLine": { "type": "integer", "description": "First line to read, starting at 1 (default 1)" },
            "endLine": { "type": "integer", "description": "Last line to read, inclusive" }
        } }),
    },
    ToolSpec {
        name: "get_selection",
        description: "Get the cursor position and the selected text of the active document.",
        schema: no_arguments,
    },
    ToolSpec {
        name: "search_files",
        description: "Search the text of all files in the open workspace folder. Returns paths relative to the workspace folder, line numbers and matching lines.",
        schema: || json!({ "type": "object", "properties": {
            "query": { "type": "string" },
            "caseSensitive": { "type": "boolean" },
            "regex": { "type": "boolean", "description": "Treat query as a regular expression" }
        }, "required": ["query"] }),
    },
    ToolSpec {
        name: "open_file",
        description: "Open a file in a new tab and make it active. The user may have to approve this.",
        schema: || json!({ "type": "object", "properties": { "path": { "type": "string", "description": "Absolute path" } }, "required": ["path"] }),
    },
    ToolSpec {
        name: "new_document",
        description: "Create a new unsaved document with the given text in a new tab. The user may have to approve this.",
        schema: || json!({ "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] }),
    },
    ToolSpec {
        name: "replace_text",
        description: "Replace text in the active document. oldText must match exactly one place, including whitespace; include surrounding lines to make it unique. To fill an empty document, pass an empty oldText. The user may have to approve this.",
        schema: || json!({ "type": "object", "properties": {
            "oldText": { "type": "string" },
            "newText": { "type": "string" }
        }, "required": ["oldText", "newText"] }),
    },
    ToolSpec {
        name: "save_document",
        description: "Save the active document. Pass path to save it as a different file. The user may have to approve this.",
        schema: || json!({ "type": "object", "properties": { "path": { "type": "string", "description": "Absolute path (optional)" } } }),
    },
    ToolSpec {
        name: "git_status",
        description: "Get the branch and the changed files of the git repository of the workspace.",
        schema: no_arguments,
    },
    ToolSpec {
        name: "git_diff",
        description: "Get the diff of the working tree, or of the staged changes.",
        schema: || json!({ "type": "object", "properties": {
            "path": { "type": "string", "description": "Limit to one file, relative to the repository root" },
            "staged": { "type": "boolean" }
        } }),
    },
    ToolSpec {
        name: "git_log",
        description: "Get the recent commits.",
        schema: || json!({ "type": "object", "properties": { "limit": { "type": "integer", "description": "Default 20" } } }),
    },
    ToolSpec {
        name: "run_command",
        description: RUN_COMMAND_DESCRIPTION,
        schema: || json!({ "type": "object", "properties": {
            "command": { "type": "string" },
            "timeoutSeconds": { "type": "integer", "description": "Default 120, maximum 600" }
        }, "required": ["command"] }),
    },
];

/// 도구가 실제로 할 일
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// 에디터 커맨드 하나를 실행하고 결과를 돌려준다
    Command {
        /// 커맨드 ID
        command: &'static str,
        /// 커맨드 인자
        args: Value,
    },
    /// 폴더 검색을 시작하고 끝날 때까지 결과를 확인한다
    Search(Value),
    /// 새 문서를 만들고 글자를 넣는다
    NewDocument(String),
    /// 활성 문서의 글자를 바꾼다
    ReplaceText {
        /// 바꿀 글자
        old: String,
        /// 새 글자
        new: String,
    },
    /// 터미널 명령을 실행한다
    Shell {
        /// 명령
        command: String,
        /// 실행할 폴더
        folder: PathBuf,
        /// 제한 시간
        timeout: Duration,
    },
}

/// 실행 준비가 끝난 도구 호출
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// 할 일
    pub action: Action,
    /// 화면에 보여 줄 설명
    pub title: String,
    /// 승인 전에 확인할 내용
    pub detail: String,
    /// 민감한 작업인지 여부 (권한이 수동이면 사용자 승인이 필요)
    pub sensitive: bool,
    /// 작업 대상 탭. 승인을 기다리는 동안 활성 탭이 바뀌면 다른 문서를 바꾸지 않도록 실행 직전에 확인한다
    pub target_tab: Option<u64>,
}

/// 도구가 작업할 대상
#[derive(Clone, Copy, Debug, Default)]
pub struct Target<'a> {
    /// 활성 문서
    pub document: Option<&'a ActiveDocument>,
    /// 열린 작업 폴더
    pub workspace: Option<&'a str>,
}

impl Target<'_> {
    /// 터미널 명령을 실행할 폴더: 작업 폴더 → 활성 문서가 있는 폴더 → 홈 폴더
    fn folder(&self) -> Option<PathBuf> {
        let document = || Path::new(self.document?.path.as_deref()?).parent().map(Path::to_path_buf);
        self.workspace.map(PathBuf::from).or_else(document).or_else(std::env::home_dir)
    }
}

/// 보이지 않거나 글자 순서를 바꿔 보이게 하는 문자를 눈에 보이게 바꾼다.
///
/// 승인 화면에 보이는 내용과 실제로 실행되는 내용이 달라 보이게 속이지 못하게 한다.
fn reveal_hidden(text: &str) -> String {
    let hidden = |c: char| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{00AD}' | '\u{061C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{E0000}'..='\u{E007F}')
    };
    let mut out = String::with_capacity(text.len());
    // CRLF 는 일반적인 줄바꿈이므로 그대로 둔다
    for c in text.replace("\r\n", "\n").chars() {
        if hidden(c) { out.extend(c.escape_unicode()) } else { out.push(c) }
    }
    out
}

/// 모델의 도구 호출을 확인하고 할 일로 바꾼다. 오류 문장은 모델에 그대로 돌려준다.
pub fn plan(call: &ToolCall, target: Target<'_>, lang: Lang) -> Result<Plan, String> {
    let mut plan = plan_action(call, target, lang)?;
    if plan.sensitive {
        plan.title = reveal_hidden(&plan.title);
        plan.detail = reveal_hidden(&plan.detail);
    }
    Ok(plan)
}

/// [`plan`] 의 도구별 처리
fn plan_action(call: &ToolCall, target: Target<'_>, lang: Lang) -> Result<Plan, String> {
    let document = target.document;
    // 인자가 없는 도구는 빈 문자열을 보내는 서버가 있다
    let arguments = if call.arguments.trim().is_empty() { "{}" } else { &call.arguments };
    let args: Map<String, Value> =
        serde_json::from_str(arguments).map_err(|e| format!("Arguments are not a valid JSON object: {e}"))?;
    let text = |key: &str| args.get(key).and_then(Value::as_str);
    let required = |key: &str| text(key).ok_or_else(|| format!("Missing string argument: {key}"));
    let number = |key: &str| args.get(key).and_then(Value::as_u64);
    let flag = |key: &str| args.get(key).and_then(Value::as_bool).unwrap_or(false);

    let auto = |command, args, title: &str| Plan {
        action: Action::Command { command, args },
        title: title.to_string(),
        detail: String::new(),
        sensitive: false,
        target_tab: None,
    };
    let active = || document.ok_or("No document is open.".to_string());
    // 좁은 화면의 제목에는 파일 이름만, 확인할 내용에는 전체 경로를 쓴다
    let path = |doc: &ActiveDocument| doc.path.clone().unwrap_or_else(|| doc.title.clone());
    let name = |doc: &ActiveDocument| path(doc).rsplit(['/', '\\']).next().unwrap_or_default().to_string();

    Ok(match call.name.as_str() {
        "list_tabs" => auto("workbench.listTabs", json!({}), lang.t("열린 탭 조회", "List open tabs")),
        "activate_tab" => {
            let index = number("index").ok_or("Missing integer argument: index")?;
            auto("workbench.activateTab", json!({ "index": index }), lang.t("탭 전환", "Switch tab"))
        }
        "read_document" => {
            let start = number("startLine").unwrap_or(1).max(1);
            // 대용량 문서를 통째로 읽어 메모리를 쓰지 않도록 줄 수를 제한한다
            let last = start.saturating_add(MAX_READ_LINES - 1);
            let end = number("endLine").map_or(last, |end| end.clamp(start, last));
            let title = format!("{}: {}", lang.t("문서 읽기", "Read document"), name(active()?));
            auto("edit.getText", json!({ "startLine": start, "endLine": end }), &title)
        }
        "get_selection" => auto("edit.getSelection", json!({}), lang.t("선택 영역 조회", "Get selection")),
        "search_files" => {
            let query = required("query")?;
            if query.is_empty() {
                return Err("query must not be empty".into());
            }
            let args = json!({
                "query": query,
                "caseSensitive": flag("caseSensitive"),
                "useRegex": flag("regex"),
                "show": false,
            });
            let title = format!("{}: {query}", lang.t("폴더 검색", "Search files"));
            Plan { action: Action::Search(args), ..auto("", Value::Null, &title) }
        }
        "open_file" => {
            let path = required("path")?;
            Plan {
                detail: path.to_string(),
                sensitive: true,
                ..auto("file.open", json!({ "path": path }), lang.t("파일 열기", "Open file"))
            }
        }
        "new_document" => {
            let text = required("text")?;
            Plan {
                action: Action::NewDocument(text.to_string()),
                detail: text.to_string(),
                sensitive: true,
                ..auto("", Value::Null, lang.t("새 문서 만들기", "Create document"))
            }
        }
        "replace_text" => {
            let (old, new) = (required("oldText")?, required("newText")?);
            let doc = active()?;
            let title = format!("{}: {}", lang.t("문서 수정", "Edit document"), name(doc));
            Plan {
                action: Action::ReplaceText { old: old.to_string(), new: new.to_string() },
                detail: format!("{}\n--- {}\n{old}\n+++ {}\n{new}", path(doc), lang.t("기존", "old"), lang.t("변경", "new")),
                sensitive: true,
                target_tab: Some(doc.tab_id),
                ..auto("", Value::Null, &title)
            }
        }
        "save_document" => {
            let doc = active()?;
            let (command, args, target) = match text("path").filter(|p| !p.is_empty()) {
                Some(path) => ("file.saveAs", json!({ "path": path }), path.to_string()),
                None => ("file.save", json!({}), path(doc)),
            };
            Plan {
                detail: target,
                sensitive: true,
                target_tab: Some(doc.tab_id),
                ..auto(command, args, lang.t("파일 저장", "Save file"))
            }
        }
        "git_status" => auto("git.status", json!({}), lang.t("Git 상태 조회", "Git status")),
        "git_diff" => {
            let mut params = json!({ "staged": flag("staged"), "show": false });
            if let Some(path) = text("path").filter(|p| !p.is_empty()) {
                params["path"] = json!(path);
            }
            auto("git.diff", params, lang.t("Git 변경 내용 조회", "Git diff"))
        }
        "git_log" => {
            let limit = number("limit").unwrap_or(20).clamp(1, 100);
            auto("git.log", json!({ "limit": limit, "show": false }), lang.t("Git 기록 조회", "Git log"))
        }
        "run_command" => {
            let command = required("command")?.trim();
            if command.is_empty() || command.contains('\0') {
                return Err("command must not be empty".into());
            }
            let seconds = number("timeoutSeconds").unwrap_or(shell::DEFAULT_TIMEOUT_SECS);
            let folder = target.folder().ok_or("There is no folder to run the command in.")?;
            Plan {
                detail: format!("{command}\n\n# {}: {}", lang.t("실행 폴더", "Folder"), folder.display()),
                action: Action::Shell {
                    command: command.to_string(),
                    folder,
                    timeout: Duration::from_secs(seconds.clamp(1, shell::MAX_TIMEOUT_SECS)),
                },
                sensitive: true,
                ..auto("", Value::Null, lang.t("터미널 명령 실행", "Run terminal command"))
            }
        }
        other => return Err(format!("Unknown tool: {other}")),
    })
}

/// 폴더 검색 결과를 확인하는 커맨드 인자
pub fn search_results_args() -> Value {
    json!({ "limit": MAX_SEARCH_HITS })
}

/// 활성 문서의 글자를 바꾼다. (실행 취소 한 번으로 되돌릴 수 있음)
pub fn replace_text(host: &Host, old: &str, new: &str) -> Result<String, String> {
    let document = host.active_document(Some(MAX_EDIT_BYTES))?.ok_or("No document is open.")?;
    let text = document.text.ok_or("The document is too large to edit.")?;
    let (start, end, new) = locate_replacement(&text, old, new)?;
    host.replace_range(start as u64, end as u64, &new)?;
    Ok("The document was edited. It is not saved yet.".to_string())
}

/// 바꿀 위치와 넣을 글자를 정한다. 문서가 CRLF 이면 모델이 쓴 LF 를 문서에 맞춘다.
fn locate_replacement(text: &str, old: &str, new: &str) -> Result<(usize, usize, String), String> {
    let crlf = text.contains("\r\n");
    let convert = |s: &str| if crlf { s.replace("\r\n", "\n").replace('\n', "\r\n") } else { s.to_string() };
    let (old, new) = (convert(old), convert(new));
    if old.is_empty() {
        return if text.is_empty() {
            Ok((0, 0, new))
        } else {
            Err("oldText is empty but the document is not.".to_string())
        };
    }
    let mut matches = text.match_indices(&old);
    match (matches.next(), matches.next()) {
        (Some((start, _)), None) => Ok((start, start + old.len(), new)),
        (None, _) => Err("oldText was not found. Read the document again and copy the text exactly.".to_string()),
        (Some(_), Some(_)) => {
            Err("oldText matches more than one place. Include more surrounding text to make it unique.".to_string())
        }
    }
}

/// 터미널 명령의 결과를 모델에 돌려줄 글자로 만든다. 종료 코드가 0 이 아니면 실패로 본다.
pub fn shell_result(outcome: shell::Outcome, timeout: Duration) -> Result<String, String> {
    let output = outcome.output.trim_end();
    let output = if output.is_empty() { "(no output)" } else { output };
    match outcome.exit_code {
        _ if outcome.timed_out => {
            Err(format!("Stopped after the {} second time limit. Output so far:\n{output}", timeout.as_secs()))
        }
        Some(0) => Ok(format!("Exit code: 0\n{output}")),
        Some(code) => Err(format!("Exit code: {code}\n{output}")),
        None => Err(format!("The command was terminated.\n{output}")),
    }
}

/// 커맨드 결과를 모델에 돌려줄 글자로 만든다. 너무 길면 자르고 잘렸다고 알린다.
pub fn result_text(value: &Value) -> String {
    let mut text = value.as_str().map_or_else(|| value.to_string(), str::to_string);
    if text.len() > MAX_RESULT_BYTES {
        let total = text.len();
        text.truncate(text.floor_char_boundary(MAX_RESULT_BYTES));
        text.push_str(&format!("\n[truncated: showing the first {MAX_RESULT_BYTES} of {total} bytes; request a smaller range]"));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 도구 호출
    fn call(name: &str, arguments: &str) -> ToolCall {
        ToolCall { id: "1".into(), name: name.into(), arguments: arguments.into() }
    }

    /// 시험용 활성 문서
    fn document() -> ActiveDocument {
        ActiveDocument {
            tab_id: 7,
            title: "a.txt".into(),
            path: Some("C:/w/a.txt".into()),
            language: "plaintext".into(),
            bytes: 3,
            selection_bytes: 0,
            selection: None,
            text: None,
        }
    }

    /// 활성 문서만 있는 대상
    fn target(document: &ActiveDocument) -> Target<'_> {
        Target { document: Some(document), workspace: None }
    }

    #[test]
    fn every_tool_except_reading_is_sensitive() {
        let doc = document();
        let sample = |name: &str| match name {
            "activate_tab" => r#"{"index":0}"#,
            "search_files" => r#"{"query":"x"}"#,
            "open_file" => r#"{"path":"C:/secret"}"#,
            "new_document" => r#"{"text":"x"}"#,
            "replace_text" => r#"{"oldText":"a","newText":"b"}"#,
            "run_command" => r#"{"command":"git push"}"#,
            _ => "",
        };
        // 목록에 도구를 추가하면 민감한 작업인지 여기서도 정하게 한다
        for tool in TOOLS {
            let plan = plan(&call(tool.name, sample(tool.name)), target(&doc), Lang::Ko).unwrap();
            let reading = [
                "list_tabs", "activate_tab", "read_document", "get_selection", "search_files", "git_status",
                "git_diff", "git_log",
            ];
            assert_eq!(plan.sensitive, !reading.contains(&tool.name), "{}", tool.name);
            assert_eq!((tool.schema)()["type"], "object");
        }
        assert_eq!(plan(&call("save_document", "{}"), target(&doc), Lang::Ko).unwrap().target_tab, Some(7));
    }

    #[test]
    fn rejects_unknown_tools_and_bad_arguments() {
        for (name, arguments) in [
            ("git.push", "{}"),
            ("file_delete", "{}"),
            ("open_file", "{}"),
            ("open_file", "{not json"),
            ("search_files", r#"{"query":""}"#),
            ("run_command", r#"{"command":"  "}"#),
        ] {
            assert!(plan(&call(name, arguments), target(&document()), Lang::Ko).is_err(), "{name} {arguments}");
        }
        assert!(plan(&call("read_document", ""), Target::default(), Lang::Ko).is_err());
        // 읽는 줄 수는 항상 제한된다
        let read = plan(&call("read_document", r#"{"startLine":10,"endLine":999999999}"#), target(&document()), Lang::Ko);
        let Action::Command { args, .. } = read.unwrap().action else { panic!() };
        assert_eq!(args, json!({ "startLine": 10, "endLine": 2009 }));
    }

    #[test]
    fn terminal_command_shows_folder_and_hidden_characters() {
        let doc = document();
        let run = |arguments: &str, target| plan(&call("run_command", arguments), target, Lang::Ko).unwrap();
        // 작업 폴더가 우선이고, 없으면 활성 문서가 있는 폴더에서 실행한다
        let workspace = Target { document: Some(&doc), workspace: Some("C:/project") };
        let in_workspace = run(r#"{"command":"cargo test","timeoutSeconds":99999}"#, workspace);
        let Action::Shell { command, folder, timeout } = &in_workspace.action else { panic!() };
        assert_eq!((command.as_str(), folder.as_path()), ("cargo test", Path::new("C:/project")));
        assert_eq!(timeout.as_secs(), shell::MAX_TIMEOUT_SECS);
        assert!(in_workspace.detail.contains("cargo test") && in_workspace.detail.contains("C:/project"));
        let Action::Shell { folder, .. } = run(r#"{"command":"ls"}"#, target(&doc)).action else { panic!() };
        assert_eq!(folder, Path::new("C:/w"));

        // 화면에는 드러내고, 실행할 명령은 바꾸지 않는다
        let hidden = run("{\"command\":\"echo a\u{202e}b\\r del\"}", target(&doc));
        assert!(hidden.detail.contains("\\u{202e}") && hidden.detail.contains("\\u{d}"), "{}", hidden.detail);
        let Action::Shell { command, .. } = hidden.action else { panic!() };
        assert_eq!(command, "echo a\u{202e}b\r del");
    }

    #[test]
    fn replacement_must_be_unique_and_keeps_crlf() {
        assert_eq!(locate_replacement("가나다", "나", "X").unwrap(), (3, 6, "X".into()));
        assert_eq!(locate_replacement("a\r\nb\r\nc", "a\nb", "1\n2").unwrap(), (0, 4, "1\r\n2".into()));
        assert_eq!(locate_replacement("", "", "new").unwrap(), (0, 0, "new".into()));
        assert!(locate_replacement("a a", "a", "b").unwrap_err().contains("more than one"));
        assert!(locate_replacement("abc", "x", "b").unwrap_err().contains("not found"));
        assert!(locate_replacement("abc", "", "b").is_err());
    }

    #[test]
    fn long_results_are_marked_as_truncated() {
        let text = result_text(&json!("가".repeat(MAX_RESULT_BYTES)));
        assert!(text.len() < MAX_RESULT_BYTES + 200 && text.contains("[truncated"));
        assert_eq!(result_text(&json!({ "a": 1 })), r#"{"a":1}"#);
    }
}
