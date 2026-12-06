//! # mdx-mcp
//!
//! 로컬 MCP(Model Context Protocol) 서버 및 stdio ↔ 로컬 IPC 중계기 (AGENTS.md 세부 기능 10).
//!
//! 구조 (HISTORY.md D-09 확정 / PLAN.md Phase 9):
//! ```text
//! MCP 클라이언트 ──stdio──▶ mdx-mcp(중계 실행 파일) ──로컬 IPC──▶ 실행 중인 MDX 에디터 (또는 --headless-mcp)
//! ```

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mdx_core::command::{CommandKind, CommandMeta};
use mdx_core::config::{AppConfig, AppPaths};
use mdx_core::ipc::{self, IpcEndpoint, IpcRequest};
use serde::Deserialize;
use serde_json::{Value, json};

/// MCP 프로토콜 지원 버전
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// MCP 도구 이름 최대 길이 (주요 MCP 클라이언트 제약: `^[a-zA-Z0-9_-]{1,64}$`)
pub const MAX_TOOL_NAME_LEN: usize = 64;

/// Windows 에서 콘솔 창 숨김 플래그 (CREATE_NO_WINDOW)
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 커맨드 ID 를 MCP 도구 이름으로 변환한다. 예: "file.saveAs" → "file_saveAs"
/// 허용되지 않는 문자는 '_' 로 바꾸고 64자로 자른다.
pub fn tool_name_for(command_id: &str) -> String {
    command_id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .take(MAX_TOOL_NAME_LEN)
        .collect()
}

/// 커맨드 메타데이터를 MCP `tools/list` 응답의 도구 정의(JSON)로 변환한다.
pub fn tool_definition(meta: &CommandMeta) -> Value {
    let description = if meta.description.is_empty() { meta.title.clone() } else { meta.description.clone() };
    json!({
        "name": tool_name_for(&meta.id),
        "title": meta.title,
        "description": description,
        "inputSchema": meta.args_schema,
        "annotations": {
            "readOnlyHint": meta.kind == CommandKind::ReadOnly,
            "destructiveHint": meta.kind == CommandKind::Destructive,
        }
    })
}

/// MCP 에 노출할 커맨드만 골라 도구 정의 목록을 만든다.
pub fn tool_definitions<'a>(commands: impl IntoIterator<Item = &'a CommandMeta>) -> Vec<Value> {
    commands.into_iter().filter(|m| m.expose_to_mcp).map(tool_definition).collect()
}

/// IPC 에서 전달받는 커맨드 메타 요약 (`CommandMeta` 직렬화 대응)
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDescriptor {
    /// 커맨드 ID
    pub id: String,
    /// 표시 제목
    pub title: String,
    /// 설명
    #[serde(default)]
    pub description: String,
    /// 부작용 종류 (`"readOnly"`, `"mutating"`, `"destructive"`)
    pub kind: String,
    /// JSON Schema 인자 정의
    #[serde(default = "default_object_schema")]
    pub args_schema: Value,
    /// MCP 노출 여부
    #[serde(default = "default_true")]
    pub expose_to_mcp: bool,
}

fn default_object_schema() -> Value {
    json!({ "type": "object", "properties": {} })
}

fn default_true() -> bool {
    true
}

impl CommandDescriptor {
    /// `CommandDescriptor` 를 MCP 도구 JSON 으로 변환한다.
    pub fn to_mcp_tool(&self) -> Value {
        let desc = if self.description.is_empty() {
            self.title.as_str()
        } else {
            self.description.as_str()
        };
        json!({
            "name": tool_name_for(&self.id),
            "title": self.title,
            "description": desc,
            "inputSchema": self.args_schema,
            "annotations": {
                "readOnlyHint": self.kind == "readOnly",
                "destructiveHint": self.kind == "destructive",
            }
        })
    }
}

/// MCP 백엔드 추상화 (IPC 중계 또는 테스트 모의 구현)
pub trait McpBackend {
    /// 등록된 커맨드 목록을 조회한다.
    fn list_commands(&mut self) -> Result<Vec<CommandDescriptor>, String>;
    /// 지정한 커맨드를 실행한다.
    fn call_command(&mut self, id: &str, args: Value) -> Result<Value, String>;
    /// 노출 가능한 리소스 목록을 조회한다.
    fn list_resources(&mut self) -> Result<Vec<Value>, String>;
    /// 리소스 URI 본문을 읽는다.
    fn read_resource(&mut self, uri: &str) -> Result<Vec<Value>, String>;
}

/// 실행 중인 MDX 에디터(또는 헤드리스 자식 프로세스)와 통신하는 로컬 IPC 백엔드 (`9.2`, `9.6`)
pub struct IpcBackend {
    endpoint: IpcEndpoint,
    prefer_headless: bool,
    auto_launch: bool,
    spawned_headless: Option<Child>,
}

impl IpcBackend {
    /// 기본 사용자 엔드포인트와 설정을 사용해 IPC 백엔드를 만든다.
    pub fn from_user_config(prefer_headless: bool) -> Self {
        let paths = AppPaths::resolve();
        let cfg = AppConfig::load_or_default(&paths.config_file).unwrap_or_default();
        IpcBackend {
            endpoint: IpcEndpoint::default_for_user(),
            prefer_headless,
            auto_launch: cfg.mcp_auto_launch,
            spawned_headless: None,
        }
    }

    /// 명시적 엔드포인트로 IPC 백엔드를 만든다 (자동 실행 비활성).
    pub fn with_endpoint(endpoint: IpcEndpoint) -> Self {
        IpcBackend {
            endpoint,
            prefer_headless: true,
            auto_launch: false,
            spawned_headless: None,
        }
    }

    /// 에디터 IPC 가 응답하지 않을 때 설정에 따라 GUI 또는 `--headless-mcp` 를 시작한다. (9.6)
    fn send_with_launch(&mut self, req: &IpcRequest) -> Result<Value, String> {
        if let Ok(resp) = ipc::send_request(&self.endpoint, req) {
            return unwrap_ipc_response(resp);
        }

        if self.auto_launch || self.prefer_headless {
            self.ensure_editor_running()?;
            if let Ok(resp) = ipc::send_request(&self.endpoint, req) {
                return unwrap_ipc_response(resp);
            }
        }
        Err("실행 중인 MDX 에디터 IPC 서버에 연결할 수 없습니다.".into())
    }

    /// 형제 `mdx` 실행 파일을 찾아 실행하고 IPC 준비를 기다린다.
    fn ensure_editor_running(&mut self) -> Result<(), String> {
        let Some(mdx_bin) = find_mdx_binary() else {
            return Err("mdx 실행 파일을 찾을 수 없습니다.".into());
        };
        let use_headless = self.prefer_headless || !self.auto_launch;
        let mut cmd = Command::new(&mdx_bin);
        if use_headless {
            cmd.arg("--headless-mcp");
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let child = cmd.spawn().map_err(|e| format!("mdx 실행 실패: {e}"))?;
        if use_headless {
            self.spawned_headless = Some(child);
        }

        let probe = IpcRequest {
            method: "mcp.listCommands".into(),
            params: Value::Null,
        };
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if let Ok(resp) = ipc::send_request(&self.endpoint, &probe)
                && resp.ok
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        // GUI 자동 실행이 시간 내 연결되지 않았으면 헤드리스 모드로 1회 폴백 시도
        if !use_headless {
            let mut hcmd = Command::new(&mdx_bin);
            hcmd.arg("--headless-mcp")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                hcmd.creation_flags(CREATE_NO_WINDOW);
            }
            if let Ok(child) = hcmd.spawn() {
                self.spawned_headless = Some(child);
                let deadline2 = Instant::now() + Duration::from_secs(3);
                while Instant::now() < deadline2 {
                    if let Ok(resp) = ipc::send_request(&self.endpoint, &probe)
                        && resp.ok
                    {
                        return Ok(());
                    }
                    std::thread::sleep(Duration::from_millis(80));
                }
            }
        }
        Err("MDX IPC 서버 시작 대기 시간 초과".into())
    }
}

impl Drop for IpcBackend {
    fn drop(&mut self) {
        if let Some(mut child) = self.spawned_headless.take() {
            let _ = ipc::send_request(
                &self.endpoint,
                &IpcRequest {
                    method: "app.shutdown".into(),
                    params: Value::Null,
                },
            );
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl McpBackend for IpcBackend {
    fn list_commands(&mut self) -> Result<Vec<CommandDescriptor>, String> {
        let val = self.send_with_launch(&IpcRequest {
            method: "mcp.listCommands".into(),
            params: Value::Null,
        })?;
        let arr = val.get("commands").cloned().unwrap_or(Value::Array(Vec::new()));
        serde_json::from_value(arr).map_err(|e| format!("커맨드 목록 역직렬화 실패: {e}"))
    }

    fn call_command(&mut self, id: &str, args: Value) -> Result<Value, String> {
        self.send_with_launch(&IpcRequest {
            method: "mcp.callCommand".into(),
            params: json!({ "id": id, "args": args, "fromMcp": true }),
        })
    }

    fn list_resources(&mut self) -> Result<Vec<Value>, String> {
        let val = self.send_with_launch(&IpcRequest {
            method: "mcp.listResources".into(),
            params: Value::Null,
        })?;
        Ok(val
            .get("resources")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }

    fn read_resource(&mut self, uri: &str) -> Result<Vec<Value>, String> {
        let val = self.send_with_launch(&IpcRequest {
            method: "mcp.readResource".into(),
            params: json!({ "uri": uri }),
        })?;
        Ok(val
            .get("contents")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default())
    }
}

fn unwrap_ipc_response(resp: ipc::IpcResponse) -> Result<Value, String> {
    if resp.ok {
        Ok(resp.result)
    } else {
        Err(resp.error.unwrap_or_else(|| "알 수 없는 IPC 오류".into()))
    }
}

/// 현재 `mdx-mcp` 실행 파일 옆에서 `mdx` 바이너리를 찾는다.
fn find_mdx_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    let bin_name = if cfg!(windows) { "mdx.exe" } else { "mdx" };
    let candidate = dir.join(bin_name);
    if candidate.is_file() {
        return Some(candidate);
    }
    // `cargo test` 처럼 `deps/` 안에 있는 경우 상위 폴더도 확인
    let parent_cand = dir.parent().map(|p| p.join(bin_name))?;
    if parent_cand.is_file() {
        return Some(parent_cand);
    }
    if Path::new(bin_name).is_file() {
        return Some(PathBuf::from(bin_name));
    }
    None
}

/// JSON-RPC 2.0 MCP 세션 상태 (`tools/list`, `tools/call`, `resources/list`, `resources/read`) (`9.3`, `9.5`)
pub struct McpSession<B: McpBackend> {
    backend: B,
    /// `tool_name` -> `command_id` 역매핑 테이블
    tool_to_command: HashMap<String, String>,
}

impl<B: McpBackend> McpSession<B> {
    /// 새 MCP 세션을 연다.
    pub fn new(backend: B) -> Self {
        McpSession {
            backend,
            tool_to_command: HashMap::new(),
        }
    }

    /// JSON-RPC 요청 한 줄을 처리한다. 알림(notification, `id` 없음) 은 `None` 을 반환한다.
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return None;
        }
        let msg: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err = jsonrpc_error(Value::Null, -32700, format!("JSON 파싱 실패: {e}"));
                return Some(serde_json::to_string(&err).unwrap_or_default());
            }
        };

        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        // `id` 가 없는 알림(예: `notifications/initialized`) 은 응답하지 않음 (JSON-RPC 2.0)
        let req_id = id?;

        let resp = match method {
            "initialize" => jsonrpc_ok(
                req_id,
                json!({
                    "protocolVersion": MCP_PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "mdx-mcp",
                        "version": mdx_core::APP_VERSION
                    }
                }),
            ),
            "ping" => jsonrpc_ok(req_id, json!({})),
            "tools/list" => match self.refresh_tools() {
                Ok(tools) => jsonrpc_ok(req_id, json!({ "tools": tools })),
                Err(e) => jsonrpc_error(req_id, -32000, e),
            },
            "tools/call" => self.handle_tool_call(req_id, &params),
            "resources/list" => match self.backend.list_resources() {
                Ok(resources) => jsonrpc_ok(req_id, json!({ "resources": resources })),
                Err(e) => jsonrpc_error(req_id, -32000, e),
            },
            "resources/read" => {
                let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
                if uri.is_empty() {
                    jsonrpc_error(req_id, -32602, "uri 인자가 필요합니다".into())
                } else {
                    match self.backend.read_resource(uri) {
                        Ok(contents) => jsonrpc_ok(req_id, json!({ "contents": contents })),
                        Err(e) => jsonrpc_error(req_id, -32000, e),
                    }
                }
            }
            _ => jsonrpc_error(req_id, -32601, format!("지원하지 않는 메서드: {method}")),
        };
        Some(serde_json::to_string(&resp).unwrap_or_default())
    }

    fn refresh_tools(&mut self) -> Result<Vec<Value>, String> {
        let cmds = self.backend.list_commands()?;
        self.tool_to_command.clear();
        let mut tools = Vec::new();
        for c in cmds {
            if !c.expose_to_mcp {
                continue;
            }
            let tool_name = tool_name_for(&c.id);
            self.tool_to_command.insert(tool_name, c.id.clone());
            tools.push(c.to_mcp_tool());
        }
        Ok(tools)
    }

    fn handle_tool_call(&mut self, req_id: Value, params: &Value) -> Value {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return jsonrpc_error(req_id, -32602, "도구 이름(name)이 필요합니다".into());
        };
        if self.tool_to_command.is_empty() {
            let _ = self.refresh_tools();
        }
        let cmd_id = self
            .tool_to_command
            .get(name)
            .cloned()
            .unwrap_or_else(|| name.replacen('_', ".", 1));
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

        match self.backend.call_command(&cmd_id, args) {
            Ok(val) => {
                let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
                jsonrpc_ok(
                    req_id,
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    }),
                )
            }
            Err(err) => jsonrpc_ok(
                req_id,
                json!({
                    "content": [{ "type": "text", "text": err }],
                    "isError": true
                }),
            ),
        }
    }
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i32, message: String) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_core::ipc::{IpcResponse, IpcServer};

    struct MockBackend;

    impl McpBackend for MockBackend {
        fn list_commands(&mut self) -> Result<Vec<CommandDescriptor>, String> {
            Ok(vec![
                CommandDescriptor {
                    id: "file.info".into(),
                    title: "파일 정보".into(),
                    description: "파일 정보를 반환".into(),
                    kind: "readOnly".into(),
                    args_schema: default_object_schema(),
                    expose_to_mcp: true,
                },
                CommandDescriptor {
                    id: "workbench.commandPalette".into(),
                    title: "팔레트".into(),
                    description: "".into(),
                    kind: "readOnly".into(),
                    args_schema: default_object_schema(),
                    expose_to_mcp: false,
                },
            ])
        }

        fn call_command(&mut self, id: &str, args: Value) -> Result<Value, String> {
            Ok(json!({ "called": id, "args": args }))
        }

        fn list_resources(&mut self) -> Result<Vec<Value>, String> {
            Ok(vec![json!({ "uri": "mdx://tab/1", "name": "test.md" })])
        }

        fn read_resource(&mut self, uri: &str) -> Result<Vec<Value>, String> {
            Ok(vec![json!({ "uri": uri, "mimeType": "text/markdown", "text": "# hello" })])
        }
    }

    #[test]
    fn tool_names_are_sanitized() {
        assert_eq!(tool_name_for("file.saveAs"), "file_saveAs");
        assert_eq!(tool_name_for("ext.한글"), "ext___");
        assert_eq!(tool_name_for(&"a".repeat(100)).len(), MAX_TOOL_NAME_LEN);
    }

    #[test]
    fn definitions_follow_command_metadata() {
        let save = CommandMeta::new("file.save", "저장").kind(CommandKind::Destructive);
        let hidden = CommandMeta::new("workbench.commandPalette", "팔레트").hide_from_mcp();
        let defs = tool_definitions([&save, &hidden]);
        assert_eq!(defs.len(), 1);
        assert_eq!(defs[0]["name"], "file_save");
        assert_eq!(defs[0]["annotations"]["destructiveHint"], true);
        assert_eq!(defs[0]["annotations"]["readOnlyHint"], false);
    }

    #[test]
    fn mcp_session_handles_initialize_tools_and_resources() {
        let mut session = McpSession::new(MockBackend);
        let init_line = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
        let init_resp: Value = serde_json::from_str(&session.handle_line(init_line).unwrap()).unwrap();
        assert_eq!(init_resp["result"]["protocolVersion"], MCP_PROTOCOL_VERSION);

        // notification 은 응답이 없어야 함
        assert!(session.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

        let tools_resp: Value = serde_json::from_str(
            &session
                .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(tools_resp["result"]["tools"].as_array().unwrap().len(), 1);

        let call_resp: Value = serde_json::from_str(
            &session
                .handle_line(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"file_info","arguments":{}}}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(call_resp["result"]["isError"], false);
        assert!(call_resp["result"]["content"][0]["text"].as_str().unwrap().contains("file.info"));

        let res_read: Value = serde_json::from_str(
            &session
                .handle_line(r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"mdx://tab/1"}}"#)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(res_read["result"]["contents"][0]["text"], "# hello");
    }

    #[test]
    fn ipc_backend_roundtrips_through_local_ipc() {
        let ep = IpcEndpoint::named_for_test(&format!("mdx-mcp-test-{}", std::process::id()));
        let mut srv = IpcServer::start(ep.clone(), |req| match req.method.as_str() {
            "mcp.listCommands" => IpcResponse::success(json!({
                "commands": [{
                    "id": "edit.getText",
                    "title": "텍스트 읽기",
                    "description": "범위 읽기",
                    "kind": "readOnly",
                    "argsSchema": { "type": "object", "properties": {} },
                    "exposeToMcp": true
                }]
            })),
            "mcp.callCommand" => IpcResponse::success(json!({ "id": req.params["id"], "text": "ok" })),
            "mcp.listResources" => IpcResponse::success(json!({ "resources": [{ "uri": "mdx://tab/1" }] })),
            "mcp.readResource" => IpcResponse::success(json!({ "contents": [{ "uri": req.params["uri"], "text": "abc" }] })),
            _ => IpcResponse::failure("unknown"),
        })
        .unwrap();

        // 파이프 준비 대기 후 세션 테스트
        let mut session = McpSession::new(IpcBackend::with_endpoint(ep));
        let mut ok_resp = None;
        for _ in 0..20 {
            let line = r#"{"jsonrpc":"2.0","id":10,"method":"tools/list"}"#;
            let raw = session.handle_line(line).unwrap();
            let v: Value = serde_json::from_str(&raw).unwrap();
            if v.get("result").is_some() {
                ok_resp = Some(v);
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let v = ok_resp.expect("IPC tools/list 성공");
        assert_eq!(v["result"]["tools"][0]["name"], "edit_getText");

        let call_v: Value = serde_json::from_str(
            &session
                .handle_line(r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"edit_getText","arguments":{}}}"#)
                .unwrap(),
        )
        .unwrap();
        assert!(call_v["result"]["content"][0]["text"].as_str().unwrap().contains("edit.getText"));

        srv.stop();
    }
}
