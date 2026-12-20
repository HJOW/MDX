//! 요청 방식별 변환과 HTTP 통신 시험. 실제 서버 대신 문서의 예제 응답과 로컬 모의 서버를 쓴다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::*;
use crate::tools::TOOLS;

/// 시험용 공급자
fn provider(kind: ProviderKind, base_url: &str) -> Provider {
    Provider {
        id: "p1".into(),
        kind,
        name: "시험".into(),
        base_url: base_url.into(),
        protocol: kind.default_protocol(),
        api_key: "sk-test".into(),
        key_unreadable: false,
        extra_models: Vec::new(),
        models: Vec::new(),
    }
}

/// 스트림 원문을 해석한다. 답변과 추론 조각을 이어 붙인 글자도 함께 돌려준다.
fn parse(kind: ProviderKind, raw: &str) -> (Result<Turn, ApiError>, String, String) {
    let provider = provider(kind, "http://localhost:1/v1");
    let client = Client::new(&provider);
    let (mut text, mut reasoning) = (String::new(), String::new());
    let turn = read_stream(&client, &provider, raw.as_bytes(), Lang::Ko, &mut |delta| match delta {
        Delta::Text(t) => text.push_str(&t),
        Delta::Reasoning(t) => reasoning.push_str(&t),
    });
    (turn, text, reasoning)
}

/// JSON 이벤트들을 SSE 원문으로 만든다.
fn sse(events: &[Value]) -> String {
    events.iter().map(|e| format!("event: x\ndata: {e}\n\n")).collect()
}

/// 도구 호출이 한 번 오간 대화 기록
fn tool_history(raw: Option<RawTurn>) -> Vec<Entry> {
    let call = |id: &str| ToolCall { id: id.into(), name: "list_tabs".into(), arguments: "{}".into() };
    let output = |id: &str, is_error| ToolOutput { call_id: id.into(), content: "r".into(), is_error };
    vec![
        Entry::User("안녕".into()),
        Entry::Assistant { text: "볼게요".into(), tool_calls: vec![call("c:1"), call("c2")], raw },
        Entry::ToolOutputs(vec![output("c:1", false), output("c2", true)]),
    ]
}

/// 요청 본문을 만든다.
fn body(kind: ProviderKind, model: &ModelInfo, effort: &str, history: &[Entry], tools: &[ToolSpec]) -> Value {
    let request = Request { model, effort, system: "SYS", history, tools, raw_key: "k" };
    request_body(&provider(kind, "http://localhost:1/v1"), &request)
}

#[test]
fn chat_stream_collects_text_reasoning_and_split_tool_calls() {
    let chunk = |delta: Value, finish: Value| json!({ "choices": [{ "delta": delta, "finish_reason": finish }], "error": null });
    let call = |index: u64, id: Value, name: Value, arguments: &str| {
        json!({ "tool_calls": [{ "index": index, "id": id, "function": { "name": name, "arguments": arguments } }] })
    };
    let raw = sse(&[
        chunk(json!({ "role": "assistant", "content": "" }), Value::Null),
        chunk(json!({ "reasoning_content": "생각", "reasoning": "생각" }), Value::Null),
        chunk(json!({ "content": "안녕" }), Value::Null),
        chunk(call(0, json!("c1"), json!("read_document"), "{\"start"), Value::Null),
        chunk(call(0, Value::Null, Value::Null, "Line\":3}"), Value::Null),
        chunk(call(1, json!("c2"), json!("list_tabs"), ""), Value::Null),
        chunk(json!({}), json!("tool_calls")),
    ]);
    let (turn, text, reasoning) = parse(ProviderKind::Ollama, &raw);
    let turn = turn.unwrap();
    assert_eq!((text.as_str(), reasoning.as_str()), ("안녕", "생각"));
    assert_eq!(turn.tool_calls.len(), 2);
    assert_eq!(turn.tool_calls[0].arguments, "{\"startLine\":3}");
    assert_eq!(turn.stop, Stop::Done);
    // 추론 내용은 받은 항목 이름 그대로 다시 보낸다
    assert_eq!(turn.raw.unwrap()["reasoning_content"], "생각");

    let (cut, ..) = parse(ProviderKind::Ollama, &sse(&[chunk(json!({ "content": "a" }), json!("length"))]));
    assert_eq!(cut.unwrap().stop, Stop::Truncated);
    // 200 응답 안에 담겨 온 오류와 중간에 끊긴 응답은 실패로 처리한다
    let (failed, ..) = parse(ProviderKind::Ollama, &sse(&[json!({ "error": { "message": "모델 없음" } })]));
    assert_eq!(failed, Err(ApiError::Failed("모델 없음".into())));
    let (lost, ..) = parse(ProviderKind::Ollama, &sse(&[chunk(json!({ "content": "a" }), Value::Null)]));
    assert!(matches!(lost, Err(ApiError::Failed(_))));
}

#[test]
fn chat_body_maps_history_tools_and_effort() {
    let model = ModelInfo::from_id("m");
    let sent = body(ProviderKind::OpenCode, &model, "high", &tool_history(None), TOOLS);
    assert_eq!(sent["messages"][0], json!({ "role": "system", "content": "SYS" }));
    assert_eq!(sent["messages"][2]["tool_calls"][1]["id"], "c2");
    assert_eq!(sent["messages"][3], json!({ "role": "tool", "tool_call_id": "c:1", "content": "r" }));
    assert_eq!(sent["messages"][4]["content"], "Error: r");
    assert_eq!(sent["reasoning_effort"], "high");
    assert_eq!(sent["tools"].as_array().unwrap().len(), TOOLS.len());

    // 기본값이면 서버가 모를 수 있는 항목을 보내지 않는다
    let plain = body(ProviderKind::OpenCode, &model, "", &[Entry::User("a".into())], &[]);
    assert!(plain.get("reasoning_effort").is_none() && plain.get("tools").is_none());
}

#[test]
fn responses_stream_keeps_reasoning_items_for_replay() {
    let reasoning = json!({ "type": "reasoning", "id": "rs_1", "summary": [], "encrypted_content": "enc" });
    let call = json!({ "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "git_status", "arguments": "{}" });
    let events = [
        json!({ "type": "response.created", "response": { "id": "r", "error": null } }),
        json!({ "type": "response.output_item.done", "item": reasoning }),
        json!({ "type": "response.output_text.delta", "delta": "확인" }),
        json!({ "type": "response.output_item.done", "item": call }),
        json!({ "type": "response.completed", "response": { "output": [] } }),
    ];
    let (turn, text, _) = parse(ProviderKind::OpenAi, &sse(&events));
    let turn = turn.unwrap();
    assert_eq!((text.as_str(), turn.tool_calls[0].id.as_str()), ("확인", "call_1"));
    let value = turn.raw.unwrap();
    assert_eq!(value, json!([reasoning, call]));

    // 같은 조건이면 받은 항목을 그대로, 조건이 바뀌면 추론 없이 다시 만들어 보낸다
    let model = ModelInfo::from_id("gpt");
    let same = tool_history(Some(RawTurn { key: "k".into(), value: value.clone() }));
    let sent = body(ProviderKind::OpenAi, &model, "low", &same, &[]);
    assert_eq!(sent["input"][1], reasoning);
    assert_eq!(sent["store"], false);
    assert_eq!(sent["reasoning"], json!({ "effort": "low" }));
    let other = tool_history(Some(RawTurn { key: "other".into(), value }));
    let sent = body(ProviderKind::OpenAi, &model, "", &other, &[]);
    assert_eq!(sent["input"][1], json!({ "role": "assistant", "content": "볼게요" }));
    assert_eq!(sent["input"][2]["type"], "function_call");
    assert_eq!(sent["input"][4], json!({ "type": "function_call_output", "call_id": "c:1", "output": "r" }));
    assert!(sent.get("reasoning").is_none());

    // 로컬 서버에는 추론 항목을 다시 보내지 않는다
    assert_eq!(parse(ProviderKind::LmStudio, &sse(&events)).0.unwrap().raw, None);
}

#[test]
fn responses_stream_reports_failures() {
    let failed = json!({ "type": "response.failed", "response": { "error": { "code": "x", "message": "서버 오류" } } });
    assert_eq!(parse(ProviderKind::OpenAi, &sse(&[failed])).0, Err(ApiError::Failed("서버 오류".into())));
    let error = json!({ "type": "error", "code": "x", "message": "한도 초과" });
    assert_eq!(parse(ProviderKind::OpenAi, &sse(&[error])).0, Err(ApiError::Failed("한도 초과".into())));
    let cut = json!({ "type": "response.incomplete", "response": { "incomplete_details": { "reason": "max_output_tokens" } } });
    assert_eq!(parse(ProviderKind::OpenAi, &sse(&[cut])).0.unwrap().stop, Stop::Truncated);
    let refusal = [
        json!({ "type": "response.refusal.delta", "delta": "할 수 없습니다" }),
        json!({ "type": "response.completed", "response": { "output": [] } }),
    ];
    assert_eq!(parse(ProviderKind::OpenAi, &sse(&refusal)).0.unwrap().stop, Stop::Refused("할 수 없습니다".into()));
}

#[test]
fn messages_stream_keeps_signed_thinking_blocks() {
    let delta = |index: u64, delta: Value| json!({ "type": "content_block_delta", "index": index, "delta": delta });
    let start = |index: u64, block: Value| json!({ "type": "content_block_start", "index": index, "content_block": block });
    let stop = |index: u64| json!({ "type": "content_block_stop", "index": index });
    let events = [
        json!({ "type": "message_start", "message": { "id": "msg", "content": [] } }),
        start(0, json!({ "type": "thinking", "thinking": "", "signature": "" })),
        json!({ "type": "ping" }),
        delta(0, json!({ "type": "thinking_delta", "thinking": "요약" })),
        delta(0, json!({ "type": "signature_delta", "signature": "SIG" })),
        stop(0),
        start(1, json!({ "type": "text", "text": "" })),
        delta(1, json!({ "type": "text_delta", "text": "읽겠습니다" })),
        stop(1),
        start(2, json!({ "type": "tool_use", "id": "toolu_1", "name": "read_document", "input": {} })),
        delta(2, json!({ "type": "input_json_delta", "partial_json": "" })),
        delta(2, json!({ "type": "input_json_delta", "partial_json": "{\"startLine\": 2" })),
        delta(2, json!({ "type": "input_json_delta", "partial_json": "}" })),
        stop(2),
        json!({ "type": "message_delta", "delta": { "stop_reason": "tool_use" }, "usage": { "output_tokens": 9 } }),
        json!({ "type": "message_stop" }),
    ];
    let (turn, text, reasoning) = parse(ProviderKind::Claude, &sse(&events));
    let turn = turn.unwrap();
    assert_eq!((text.as_str(), reasoning.as_str()), ("읽겠습니다", "요약"));
    assert_eq!(turn.tool_calls[0].arguments, "{\"startLine\":2}");
    assert_eq!(
        turn.raw.unwrap(),
        json!([
            { "type": "thinking", "thinking": "요약", "signature": "SIG" },
            { "type": "text", "text": "읽겠습니다" },
            { "type": "tool_use", "id": "toolu_1", "name": "read_document", "input": { "startLine": 2 } },
        ])
    );

    let refused = [
        json!({ "type": "message_delta", "delta": { "stop_reason": "refusal", "stop_details": { "explanation": "정책" } } }),
        json!({ "type": "message_stop" }),
    ];
    assert_eq!(parse(ProviderKind::Claude, &sse(&refused)).0.unwrap().stop, Stop::Refused("정책".into()));
    let overloaded = json!({ "type": "error", "error": { "type": "overloaded_error", "message": "Overloaded" } });
    assert_eq!(parse(ProviderKind::Claude, &sse(&[overloaded])).0, Err(ApiError::Failed("Overloaded".into())));
}

#[test]
fn messages_body_follows_model_capabilities() {
    let model = ModelInfo { adaptive_thinking: true, max_output: Some(32_000), ..ModelInfo::from_id("claude") };
    let sent = body(ProviderKind::Claude, &model, "xhigh", &tool_history(None), TOOLS);
    assert_eq!(sent["max_tokens"], 32_000);
    assert_eq!(sent["thinking"], json!({ "type": "adaptive", "display": "summarized" }));
    assert_eq!(sent["output_config"], json!({ "effort": "xhigh" }));
    assert_eq!(sent["tools"][0]["input_schema"]["type"], "object");
    // 다른 공급자에서 받은 호출 ID 는 양쪽을 같게 바꾸고, 동시에 호출한 도구의 결과는 한 메시지에 모은다
    assert_eq!(sent["messages"][1]["content"][1]["id"], "c_1");
    let results = sent["messages"][2]["content"].as_array().unwrap();
    assert_eq!((results.len(), &results[0]["tool_use_id"], &results[1]["is_error"]), (2, &json!("c_1"), &json!(true)));
    // 이 API 버전은 temperature 등을 거부한다
    for removed in ["temperature", "top_p", "top_k"] {
        assert!(sent.get(removed).is_none());
    }

    // 기능을 모르는 모델에는 거부될 수 있는 항목을 보내지 않는다
    let plain = body(ProviderKind::Claude, &ModelInfo::from_id("claude"), "", &[Entry::User("a".into())], &[]);
    assert!(plain.get("thinking").is_none() && plain.get("output_config").is_none());
    assert_eq!(plain["max_tokens"], 64_000);
}

#[test]
fn model_lists_are_filtered_and_describe_efforts() {
    // OpenCode: type 과 reasoning.effort 를 알려 준다
    let list = json!({ "data": [
        { "id": "z-chat", "name": "Zed", "type": "chat", "capabilities": { "reasoning": { "supported": true, "effort": ["low", "max"] } } },
        { "id": "a-image-chat", "name": "Alpha", "type": "chat", "capabilities": { "reasoning": { "supported": false } } },
        { "id": "embed", "type": "embedding" },
    ] });
    let models = parse_models(&provider(ProviderKind::OpenCode, "http://x/v1"), &list).unwrap();
    assert_eq!(models.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), ["a-image-chat", "z-chat"]);
    assert_eq!(models[0].efforts, Some(vec![]));
    assert_eq!(models[1].efforts, Some(vec!["low".into(), "max".into()]));

    // Claude: 최신순을 유지하고 지원하는 수준만 남긴다
    let yes = json!({ "supported": true });
    let effort = json!({ "supported": true, "low": yes, "medium": yes, "high": yes, "xhigh": null, "max": { "supported": false } });
    let list = json!({ "data": [
        { "id": "claude-z", "type": "model", "display_name": "Claude Z", "max_tokens": 128000,
          "capabilities": { "effort": effort, "thinking": { "types": { "adaptive": yes } } } },
        { "id": "claude-a", "type": "model", "display_name": "Claude A", "capabilities": null },
    ] });
    let models = parse_models(&provider(ProviderKind::Claude, "http://x/v1"), &list).unwrap();
    assert_eq!(models[0].id, "claude-z");
    assert_eq!(models[0].efforts, Some(vec!["low".into(), "medium".into(), "high".into()]));
    assert!(models[0].adaptive_thinking && !models[1].adaptive_thinking);
    assert_eq!(models[0].max_output, Some(128_000));
    assert_eq!(models[1].efforts, None);

    // OpenAI: 종류를 알려 주지 않으므로 이름으로 거른다
    let list = json!({ "data": [{ "id": "gpt-x" }, { "id": "text-embedding-3-large" }, { "id": "gpt-x-realtime" }] });
    let models = parse_models(&provider(ProviderKind::OpenAi, "http://x/v1"), &list).unwrap();
    assert_eq!(models, [ModelInfo::from_id("gpt-x")]);
    assert!(parse_models(&provider(ProviderKind::OpenAi, "http://x/v1"), &json!({})).is_err());
}

/// 요청을 하나 읽고 머리글(소문자)과 본문을 돌려준다.
fn read_request(stream: &TcpStream) -> (String, String) {
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    // 빈 줄이 나올 때까지 머리글을 읽는다
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
            break;
        }
        head.push_str(&line.to_lowercase());
    }
    let length = head.lines().find_map(|l| l.strip_prefix("content-length: ")).and_then(|v| v.trim().parse().ok());
    let mut body = vec![0; length.unwrap_or(0)];
    reader.read_exact(&mut body).unwrap();
    (head, String::from_utf8(body).unwrap())
}

/// 연결마다 정해진 응답을 하나씩 보내는 모의 서버. 주소와 받은 요청 채널을 돌려준다.
fn mock_server(responses: Vec<String>) -> (String, mpsc::Receiver<(String, String)>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        for response in responses {
            let (mut stream, _) = listener.accept().unwrap();
            sender.send(read_request(&stream)).unwrap();
            stream.write_all(response.as_bytes()).unwrap();
        }
    });
    (url, receiver)
}

/// HTTP 응답 원문을 만든다.
fn http(status: &str, extra: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{extra}connection: close\r\ncontent-length: {}\r\n\r\n{body}", body.len())
}

/// 한 문장을 보내고 결과를 받는다.
fn ask(provider: &Provider, client: &Client) -> Result<Turn, ApiError> {
    let (model, history) = (ModelInfo::from_id("m"), [Entry::User("안녕".into())]);
    let request = Request { model: &model, effort: "", system: "SYS", history: &history, tools: &[], raw_key: "k" };
    run_turn(client, provider, "session-1", &request, Lang::Ko, &mut |_| {})
}

#[test]
fn http_sends_auth_and_retries_overload() {
    let ok = sse(&[json!({ "choices": [{ "delta": { "content": "네" }, "finish_reason": "stop" }] })]);
    let (url, requests) = mock_server(vec![
        http("429 Too Many Requests", "retry-after: 0\r\n", "{}"),
        http("200 OK", "content-type: text/event-stream\r\n", &ok),
    ]);
    let target = provider(ProviderKind::OpenCode, &url);
    assert_eq!(ask(&target, &Client::new(&target)).unwrap().text, "네");
    let (head, _) = requests.recv().unwrap();
    assert!(head.starts_with("post /v1/chat/completions "), "{head}");
    assert!(head.contains("authorization: bearer sk-test") && head.contains("x-opencode-session: session-1"));
    assert!(requests.recv().unwrap().1.contains("안녕"));

    // Claude 는 다른 인증 머리글을 쓴다
    let ok = sse(&[json!({ "type": "message_stop" })]);
    let (url, requests) = mock_server(vec![http("200 OK", "", &ok)]);
    let target = provider(ProviderKind::Claude, &url);
    ask(&target, &Client::new(&target)).unwrap();
    let (head, _) = requests.recv().unwrap();
    assert!(head.starts_with("post /v1/messages ") && head.contains("anthropic-version: 2026-10-21"));
    assert!(head.contains("x-api-key: sk-test") && !head.contains("authorization"));
}

#[test]
fn http_errors_are_explained_without_the_key() {
    let (url, _requests) = mock_server(vec![
        http("401 Unauthorized", "", r#"{"error":{"message":"bad key"}}"#),
        http("302 Found", "location: http://127.0.0.1:9/steal\r\n", ""),
    ]);
    let target = provider(ProviderKind::OpenAi, &url);
    let Err(ApiError::Failed(message)) = ask(&target, &Client::new(&target)) else { panic!() };
    assert!(message.contains("401") && message.contains("bad key") && message.contains("API 키"));
    assert!(!message.contains("sk-test"));
    // 리디렉션을 따라가면 키가 다른 서버로 넘어간다
    let Err(ApiError::Failed(message)) = ask(&target, &Client::new(&target)) else { panic!() };
    assert!(message.contains("302"), "{message}");

    // 서버가 꺼져 있을 때
    let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let target = provider(ProviderKind::Ollama, &format!("http://{closed}/v1"));
    let Err(ApiError::Failed(message)) = ask(&target, &Client::new(&target)) else { panic!() };
    assert!(message.contains("실행 중인지"), "{message}");
}

#[test]
fn cancel_disconnects_from_a_silent_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let target = provider(ProviderKind::Ollama, &format!("http://{}/v1", listener.local_addr().unwrap()));
    let client = std::sync::Arc::new(Client::new(&target));
    let worker = {
        let (client, target) = (std::sync::Arc::clone(&client), target.clone());
        std::thread::spawn(move || ask(&target, &client))
    };
    // 요청을 받고 아무 응답도 하지 않는다 (첫 글자까지 오래 걸리는 로컬 모델)
    let (mut stream, _) = listener.accept().unwrap();
    read_request(&stream);
    let started = Instant::now();
    client.cancel();
    // 서버가 연결 종료를 바로 알아야 생성을 멈춘다. 서버가 연결을 닫으면 작업 스레드도 중지로 끝난다
    stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    assert_eq!(stream.read(&mut [0; 8]).unwrap(), 0);
    drop(stream);
    assert_eq!(worker.join().unwrap(), Err(ApiError::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(5));
}
