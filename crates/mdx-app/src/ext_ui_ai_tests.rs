//! 번들 AI Agent 플러그인의 통합 시험 (PLAN.md 22.6).
//!
//! 실제 DLL/SO 를 로드해 실제 커맨드 레지스트리와 연결하고, AI 서버 자리에는 로컬 모의 서버를 둔다.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mdx_ext_api::ui::{UiEvent, Widget};

use super::tests::isolated_state;
use super::*;
use crate::state::build_command_registry;

/// 플러그인 확장 ID
const ID: &str = "mdx.ai-agent";
/// 대화 화면 ID
const CHAT: &str = "mdx.ai-agent.chat";
/// 설정 화면 ID
const SETTINGS: &str = "mdx.ai-agent.settings";

/// 플러그인을 연결한 에디터
struct Editor {
    state: AppState,
    registry: CommandRegistry<AppState>,
}

impl Editor {
    /// 번들 폴더에 플러그인을 설치하고 로드한다.
    fn with_ai_agent(name: &str) -> Self {
        let mut state = isolated_state(name);
        let dir = state.paths.bundled_extensions_dir.join("ai-agent");
        std::fs::create_dir_all(&dir).unwrap();
        let file = mdx_ext_api::native::library_file_name("mdx_ai_agent");
        std::fs::copy(std::env::current_exe().unwrap().with_file_name(&file), dir.join(&file)).unwrap();
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../extensions/ai-agent/extension.toml");
        std::fs::copy(manifest, dir.join("extension.toml")).unwrap();
        let mut registry = build_command_registry();
        reload_extensions(&mut state, Some(&mut registry));
        assert!(state.ext.errors.is_empty(), "{:?}", state.ext.errors);
        Editor { state, registry }
    }

    /// 화면 이벤트를 보내고 이어지는 요청을 처리한다.
    fn send(&mut self, view: &str, event: UiEvent) {
        let plugin = self.state.ext.native_plugin(ID).unwrap();
        let mut bridge = NativeBridge { state: &mut self.state, extension_id: ID };
        plugin.send_event(view, &event, &mut bridge).unwrap();
        pump_native_plugins(&mut self.state, &self.registry);
    }

    /// 버튼을 누른다.
    fn click(&mut self, view: &str, id: &str) {
        self.send(view, UiEvent::Click { id: id.into() });
    }

    /// 입력란을 채운다.
    fn type_into(&mut self, view: &str, id: &str, value: &str) {
        self.send(view, UiEvent::Text { id: id.into(), value: value.into() });
    }

    /// 화면의 모든 위젯을 펼쳐 얻는다.
    fn widgets(&mut self, view: &str) -> Vec<Widget> {
        fn flatten(widgets: Vec<Widget>, out: &mut Vec<Widget>) {
            for widget in widgets {
                out.push(widget.clone());
                if let Widget::Row { children } | Widget::Group { children } | Widget::Collapsible { children, .. } =
                    widget
                {
                    flatten(children, out);
                }
            }
        }
        let plugin = self.state.ext.native_plugin(ID).unwrap();
        let context = RenderContext { language: "ko".into(), dark: false };
        let mut bridge = NativeBridge { state: &mut self.state, extension_id: ID };
        let view = plugin.render(view, &context, &mut bridge).unwrap();
        let mut out = Vec::new();
        for part in [view.header, view.body, view.footer] {
            flatten(part, &mut out);
        }
        out
    }

    /// 접두사로 시작하는 버튼의 ID 를 찾는다.
    fn button(&mut self, view: &str, prefix: &str) -> Option<String> {
        self.widgets(view).into_iter().find_map(|w| match w {
            Widget::Button { id, enabled: true, .. } if id.starts_with(prefix) => Some(id),
            _ => None,
        })
    }

    /// 커맨드를 실행한다.
    fn run(&mut self, id: &str, args: Value) -> Value {
        self.registry.execute(&mut self.state, id, args).unwrap()
    }

    /// 조건이 맞을 때까지 프레임마다 하는 일을 반복하고 대화 상태를 돌려준다.
    fn wait(&mut self, what: &str, mut ready: impl FnMut(&mut Self) -> bool) -> Value {
        let started = Instant::now();
        while !ready(self) {
            let conversation = self.run("mdx.ai-agent.conversation", json!({}));
            assert!(started.elapsed() < Duration::from_secs(20), "{what}: {conversation}");
            std::thread::sleep(Duration::from_millis(5));
            pump_native_plugins(&mut self.state, &self.registry);
        }
        self.run("mdx.ai-agent.conversation", json!({}))
    }

    /// 대화 상태가 바뀌기를 기다린다.
    fn wait_status(&mut self, status: &str) -> Value {
        self.wait(status, |e| e.run("mdx.ai-agent.conversation", json!({}))["status"] == status)
    }

    /// 활성 문서의 글자
    fn text(&self) -> String {
        self.state.current_tab().unwrap().buffer.to_full_string().unwrap()
    }
}

/// 모델 목록은 항상 같은 값을, 대화 요청에는 정해진 응답을 차례로 보내는 모의 서버
fn mock_ai(replies: Vec<Value>) -> (String, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut replies = VecDeque::from(replies);
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(&stream);
            let (mut first, mut length) = (String::new(), 0usize);
            reader.read_line(&mut first).unwrap();
            // 빈 줄이 나올 때까지 머리글을 읽는다
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_lowercase().strip_prefix("content-length: ") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let reply = if first.starts_with("GET /v1/models ") {
                json!({ "data": [{ "id": "mock-b" }, { "id": "mock-a" }] }).to_string()
            } else {
                assert!(first.starts_with("POST /v1/chat/completions "), "{first}");
                sender.send(serde_json::from_slice(&body).unwrap()).unwrap();
                let Some(reply) = replies.pop_front() else { return };
                format!("data: {reply}\n\ndata: [DONE]\n\n")
            };
            let head = format!("HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}\r\n\r\n", reply.len());
            stream.write_all((head + &reply).as_bytes()).unwrap();
        }
    });
    (url, receiver)
}

/// 답변 글자만 있는 응답
fn say(text: &str) -> Value {
    json!({ "choices": [{ "delta": { "content": text }, "finish_reason": "stop" }] })
}

/// 도구를 호출하는 응답
fn call_tools(calls: &[(&str, Value)]) -> Value {
    let calls: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(index, (name, args))| {
            let function = json!({ "name": name, "arguments": args.to_string() });
            json!({ "index": index, "id": format!("call_{index}"), "function": function })
        })
        .collect();
    json!({ "choices": [{ "delta": { "tool_calls": calls }, "finish_reason": "tool_calls" }] })
}

/// 설정 탭에서 Ollama 공급자를 등록한다.
fn register_provider(editor: &mut Editor, name: &str, url: &str, key: &str) {
    editor.click(SETTINGS, "add");
    editor.send(SETTINGS, UiEvent::Select { id: "form-kind".into(), value: "ollama".into() });
    editor.type_into(SETTINGS, "form-name", name);
    editor.type_into(SETTINGS, "form-url", url);
    editor.type_into(SETTINGS, "form-key", key);
    editor.click(SETTINGS, "form-save");
}

#[test]
fn registers_providers_chats_and_edits_only_after_approval() {
    let (url, requests) = mock_ai(vec![
        call_tools(&[
            ("read_document", json!({})),
            ("replace_text", json!({ "oldText": "나쁜", "newText": "좋은" })),
        ]),
        say("고쳤습니다"),
        call_tools(&[("replace_text", json!({ "oldText": "좋은", "newText": "X" }))]),
        say("그만두겠습니다"),
    ]);
    let mut editor = Editor::with_ai_agent("ai-chat");
    assert_eq!(editor.state.ext.sidebar_views.len(), 1);
    assert_eq!(editor.state.ext.settings_tabs[0].view_id, SETTINGS);
    let ask = editor.registry.get("mdx.ai-agent.ask").unwrap();
    assert_eq!((ask.kind, &ask.args_schema["properties"]["prompt"]["type"]), (CommandKind::Destructive, &json!("string")));

    // 1) 등록하면 주소를 정리하고 모델 목록을 가져온다. 키는 화면·커맨드·설정 파일 어디에도 드러나지 않는다
    register_provider(&mut editor, "로컬", &url, "sk-visible");
    editor.wait("모델 목록", |e| e.run("mdx.ai-agent.providers", json!({}))["selectedModel"] == "mock-a");
    let providers = editor.run("mdx.ai-agent.providers", json!({}));
    assert_eq!(providers["providers"][0]["baseUrl"], format!("{url}/v1"));
    assert_eq!(providers["providers"][0]["hasApiKey"], true);
    let file = editor.state.paths.config_dir.join("extension-data").join(ID).join("settings.json");
    let edit = editor.button(SETTINGS, "edit:").unwrap();
    editor.click(SETTINGS, &edit);
    let shown = format!("{providers}{:?}{:?}", editor.widgets(SETTINGS), editor.widgets(CHAT));
    assert!(!shown.contains("sk-visible"));
    if cfg!(windows) {
        assert!(!std::fs::read_to_string(&file).unwrap().contains("sk-visible"));
    }
    editor.click(SETTINGS, "form-cancel");

    // 2) 읽기 도구는 바로, 수정 도구는 승인한 뒤에 실행한다
    editor.state.current_tab_mut().unwrap().buffer.insert(0, "나쁜 글").unwrap();
    editor.send(CHAT, UiEvent::Select { id: "effort".into(), value: "high".into() });
    editor.type_into(CHAT, "prompt", "고쳐 줘");
    editor.send(CHAT, UiEvent::Submit { id: "prompt".into() });
    let waiting = editor.wait_status("approval");
    // 기본 권한은 수동이다. 닫혀 있던 사이드바를 열어 확인을 받고, 응답할 때까지 계속 기다린다
    assert!(editor.state.config.right_sidebar_open);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        pump_native_plugins(&mut editor.state, &editor.registry);
    }
    assert_eq!(editor.run("mdx.ai-agent.conversation", json!({}))["status"], "approval");
    assert_eq!(editor.text(), "나쁜 글", "승인 전에는 바뀌지 않아야 한다");
    let tools: Vec<_> = waiting["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    assert_eq!((&tools[0]["state"], &tools[1]["state"]), (&json!("done"), &json!("waiting")));
    let approve = editor.button(CHAT, "approve:").unwrap();
    editor.click(CHAT, &approve);
    let done = editor.wait_status("idle");
    assert_eq!(editor.text(), "좋은 글");
    assert_eq!(done["messages"].as_array().unwrap().last().unwrap()["text"], "고쳤습니다");

    // 3) 두 번째 요청에는 도구 결과가 함께 간다
    let first = requests.recv().unwrap();
    assert_eq!((&first["model"], &first["reasoning_effort"]), (&json!("mock-a"), &json!("high")));
    let second = requests.recv().unwrap();
    let results: Vec<_> = second["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").collect();
    assert!(results[0]["content"].as_str().unwrap().contains("나쁜 글"));
    assert!(results[1]["content"].as_str().unwrap().contains("edited"));

    // 4) 거부하면 바꾸지 않고 모델에 거부했다고 알린다
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "다시" }));
    editor.wait_status("approval");
    let deny = editor.button(CHAT, "deny:").unwrap();
    editor.click(CHAT, &deny);
    editor.wait_status("idle");
    assert_eq!(editor.text(), "좋은 글");
    requests.recv().unwrap();
    let last = requests.recv().unwrap();
    assert!(last["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().contains("declined"));

    // 5) 다시 시작해도 공급자와 키가 남는다
    let mut registry = build_command_registry();
    editor.state.ext.native_plugins.clear();
    reload_extensions(&mut editor.state, Some(&mut registry));
    editor.registry = registry;
    let providers = editor.run("mdx.ai-agent.providers", json!({}));
    assert_eq!((&providers["effort"], &providers["providers"][0]["hasApiKey"]), (&json!("high"), &json!(true)));
}

#[test]
fn allow_all_permission_runs_sensitive_actions_without_asking() {
    let edit = |old: &str, new: &str| call_tools(&[("replace_text", json!({ "oldText": old, "newText": new }))]);
    let (url, _requests) =
        mock_ai(vec![edit("하나", "둘"), say("끝"), edit("둘", "셋"), edit("셋", "넷"), say("끝"), edit("넷", "다섯")]);
    let mut editor = Editor::with_ai_agent("ai-permission");
    register_provider(&mut editor, "로컬", &url, "");
    editor.wait("모델 목록", |e| !e.run("mdx.ai-agent.providers", json!({}))["selectedModel"].is_null());
    editor.state.current_tab_mut().unwrap().buffer.insert(0, "하나").unwrap();
    let set = |e: &mut Editor, value: &str| {
        e.send(SETTINGS, UiEvent::Select { id: "permission".into(), value: value.into() });
    };

    // 1) 확인을 기다리는 동안 모두 허용으로 바꾸면 기다리던 작업부터 이어서 실행한다
    assert_eq!(editor.run("mdx.ai-agent.providers", json!({}))["permission"], "manual");
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "수정" }));
    editor.wait_status("approval");
    set(&mut editor, "allow-all");
    editor.wait_status("idle");
    assert_eq!(editor.text(), "둘");

    // 2) 모두 허용이면 여러 작업을 확인 없이 끝까지 실행한다
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "더 수정" }));
    let done = editor.wait_status("idle");
    assert_eq!(editor.text(), "넷");
    let states = done["messages"].as_array().unwrap().iter().filter(|m| m["role"] == "tool").map(|m| &m["state"]);
    assert_eq!(states.collect::<Vec<_>>(), [&json!("done"); 3]);

    // 3) 수동으로 되돌리면 다시 확인을 받는다
    set(&mut editor, "manual");
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "또 수정" }));
    editor.wait_status("approval");
    assert_eq!(editor.text(), "넷");
}

#[test]
fn terminal_commands_wait_for_approval_and_return_output() {
    let write = |name: &str| {
        let command = if cfg!(windows) {
            format!("Set-Content {name} made; Write-Output 결과-{name}")
        } else {
            format!("echo made > {name}; echo 결과-{name}")
        };
        call_tools(&[("run_command", json!({ "command": command }))])
    };
    let wait_long = if cfg!(windows) { "Start-Sleep 60" } else { "sleep 60" };
    let (url, requests) = mock_ai(vec![
        write("a.txt"),
        say("끝"),
        write("b.txt"),
        say("끝"),
        write("c.txt"),
        say("끝"),
        call_tools(&[("run_command", json!({ "command": wait_long }))]),
    ]);
    let mut editor = Editor::with_ai_agent("ai-shell");
    register_provider(&mut editor, "로컬", &url, "");
    editor.wait("모델 목록", |e| !e.run("mdx.ai-agent.providers", json!({}))["selectedModel"].is_null());
    let dir = editor.state.paths.config_dir.join("shell-workspace");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    editor.state.open_folder(dir.clone());
    let last_result = |requests: &Receiver<Value>| {
        requests.recv().unwrap();
        let sent = requests.recv().unwrap();
        sent["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string()
    };

    // 1) 수동: 명령 전체를 보여 주고 기다렸다가, 승인하면 작업 폴더에서 실행하고 출력을 모델에 돌려준다
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "실행" }));
    let waiting = editor.wait_status("approval");
    let detail = waiting["messages"].as_array().unwrap().last().unwrap()["detail"].as_str().unwrap().to_string();
    assert!(detail.contains("a.txt") && detail.contains("shell-workspace"), "{detail}");
    assert!(!dir.join("a.txt").exists());
    let approve = editor.button(CHAT, "approve:").unwrap();
    editor.click(CHAT, &approve);
    editor.wait_status("idle");
    assert!(dir.join("a.txt").exists());
    let result = last_result(&requests);
    assert!(result.contains("Exit code: 0") && result.contains("결과-a.txt"), "{result}");

    // 2) 수동에서 거부하면 실행하지 않는다
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "실행" }));
    editor.wait_status("approval");
    let deny = editor.button(CHAT, "deny:").unwrap();
    editor.click(CHAT, &deny);
    editor.wait_status("idle");
    assert!(!dir.join("b.txt").exists() && last_result(&requests).contains("declined"));

    // 3) 모두 허용: 확인 없이 실행하고, 오래 걸리는 명령은 중지하면 바로 끝난다
    editor.send(SETTINGS, UiEvent::Select { id: "permission".into(), value: "allow-all".into() });
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "실행" }));
    editor.wait_status("idle");
    assert!(dir.join("c.txt").exists());
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "오래" }));
    editor.wait_status("tools");
    assert_eq!(editor.run("mdx.ai-agent.stop", json!({}))["status"], "idle");
    editor.state.workspace_root = None;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn approval_does_not_apply_to_a_different_document() {
    let (url, requests) = mock_ai(vec![
        call_tools(&[("replace_text", json!({ "oldText": "a", "newText": "b" }))]),
        say("확인"),
    ]);
    let mut editor = Editor::with_ai_agent("ai-target");
    register_provider(&mut editor, "로컬", &url, "");
    editor.wait("모델 목록", |e| !e.run("mdx.ai-agent.providers", json!({}))["selectedModel"].is_null());
    editor.state.current_tab_mut().unwrap().buffer.insert(0, "a").unwrap();
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "고쳐" }));
    editor.wait_status("approval");

    // 승인을 기다리는 동안 같은 글자가 있는 다른 문서로 옮겼다
    editor.run("file.new", json!({}));
    editor.state.current_tab_mut().unwrap().buffer.insert(0, "a").unwrap();
    let approve = editor.button(CHAT, "approve:").unwrap();
    editor.click(CHAT, &approve);
    editor.wait_status("idle");
    for tab in &editor.state.tabs {
        assert_eq!(tab.buffer.to_full_string().unwrap(), "a");
    }
    requests.recv().unwrap();
    let last = requests.recv().unwrap();
    assert!(last["messages"].to_string().contains("active document changed"));
}

#[test]
fn searches_files_attaches_selection_and_recovers_after_stop() {
    use mdx_core::buffer::{Position, Selection};

    let (url, requests) = mock_ai(vec![call_tools(&[("search_files", json!({ "query": "찾을말" }))]), say("a.txt 2줄")]);
    let mut editor = Editor::with_ai_agent("ai-search");
    register_provider(&mut editor, "로컬", &url, "");
    editor.wait("모델 목록", |e| !e.run("mdx.ai-agent.providers", json!({}))["selectedModel"].is_null());
    let dir = editor.state.paths.config_dir.join("workspace");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "하나\n여기 찾을말 있음\n").unwrap();
    editor.state.open_folder(dir);
    editor.state.sidebar_open = false;
    let tab = editor.state.current_tab_mut().unwrap();
    tab.buffer.insert(0, "비밀 공개").unwrap();
    tab.selection = Selection { anchor: Position { line: 0, column: 7 }, head: Position { line: 0, column: 13 } };

    editor.run("mdx.ai-agent.ask", json!({ "prompt": "찾아", "attachDocument": true }));
    editor.wait_status("idle");
    assert!(!editor.state.sidebar_open, "검색 사이드바를 열지 않는다");
    // 선택 영역이 있으면 그 부분만 보낸다
    let prompt = requests.recv().unwrap()["messages"][1]["content"].as_str().unwrap().to_string();
    assert!(prompt.contains("공개") && !prompt.contains("비밀"), "{prompt}");
    let second = requests.recv().unwrap();
    let result = second["messages"].as_array().unwrap().last().unwrap()["content"].as_str().unwrap().to_string();
    assert!(result.contains("여기 찾을말 있음") && result.contains("\"line\":2"), "{result}");

    // 응답하지 않는 요청을 중지하면 바로 끝나고, 새 대화를 시작할 수 있다
    editor.run("mdx.ai-agent.ask", json!({ "prompt": "응답 없음" }));
    assert_eq!(editor.run("mdx.ai-agent.stop", json!({}))["status"], "idle");
    editor.run("mdx.ai-agent.newConversation", json!({}));
    assert_eq!(editor.run("mdx.ai-agent.conversation", json!({}))["messages"], json!([]));
}

#[test]
fn providers_can_be_edited_and_deleted_and_keys_stay_with_their_server() {
    let (url, _requests) = mock_ai(vec![]);
    let mut editor = Editor::with_ai_agent("ai-providers");
    register_provider(&mut editor, "첫째", &url, "sk-one");
    register_provider(&mut editor, "둘째", &url, "");
    let names = |e: &mut Editor| -> Vec<String> {
        let list = e.run("mdx.ai-agent.providers", json!({}));
        list["providers"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(names(&mut editor), ["첫째", "둘째"]);

    // 이름이 겹치거나 주소가 잘못되면 저장하지 않는다
    register_provider(&mut editor, "첫째", &url, "");
    assert_eq!(names(&mut editor).len(), 2);
    editor.click(SETTINGS, "form-cancel");
    register_provider(&mut editor, "셋째", "localhost:11434", "");
    assert_eq!(names(&mut editor).len(), 2);
    editor.click(SETTINGS, "form-cancel");

    // 서버를 바꾸면서 이전 키를 그대로 두면 저장하지 않고, 키를 지우면 저장한다
    editor.click(SETTINGS, "edit:p1");
    editor.type_into(SETTINGS, "form-name", "바꿈");
    editor.type_into(SETTINGS, "form-url", "http://127.0.0.1:9/v1");
    editor.click(SETTINGS, "form-save");
    assert_eq!(names(&mut editor), ["첫째", "둘째"]);
    editor.send(SETTINGS, UiEvent::Toggle { id: "form-clear-key".into(), checked: true });
    editor.click(SETTINGS, "form-save");
    assert_eq!(names(&mut editor), ["바꿈", "둘째"]);
    assert_eq!(editor.run("mdx.ai-agent.providers", json!({}))["providers"][0]["hasApiKey"], false);

    // 삭제는 한 번 더 확인한다
    editor.click(SETTINGS, "delete:p1");
    assert_eq!(names(&mut editor).len(), 2);
    editor.click(SETTINGS, "delete-confirm:p1");
    assert_eq!(names(&mut editor), ["둘째"]);
}

#[test]
fn editor_works_without_the_ai_agent_folder() {
    let mut editor = Editor::with_ai_agent("ai-removed");
    editor.state.config.right_sidebar_open = true;

    // 폴더를 지운 상태 (로드된 DLL 은 Windows 에서 지울 수 없으므로 빈 폴더로 바꾼다)
    let empty = editor.state.paths.config_dir.join("empty-bundled");
    std::fs::create_dir_all(&empty).unwrap();
    editor.state.paths.bundled_extensions_dir = empty;
    reload_extensions(&mut editor.state, Some(&mut editor.registry));
    assert!(editor.state.ext.errors.is_empty() && editor.state.ext.native_plugins.is_empty());
    assert!(editor.state.ext.sidebar_views.is_empty() && editor.state.ext.settings_tabs.is_empty());
    assert!(editor.state.current_sidebar_view().is_none());
    assert!(!editor.registry.list().any(|m| m.id.starts_with(ID)));
    editor.run("file.new", json!({}));
    editor.run("edit.replaceRange", json!({ "text": "정상" }));
    assert_eq!(editor.text(), "정상");
    assert!(!pump_native_plugins(&mut editor.state, &editor.registry));
}
