//! OpenAI Chat Completions 형식 (OpenCode, Ollama, 호환 서버).

use serde_json::{Value, json};

use super::{
    Delta, Entry, Request, Stop, StreamParser, ToolCall, Turn, arguments_object, matching_raw, parse_event, str_of,
};

/// 추론 내용이 담기는 항목 이름 (서버마다 다름)
const REASONING_FIELDS: [&str; 2] = ["reasoning_content", "reasoning"];

/// 요청 본문
pub fn body(request: &Request<'_>) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for entry in request.history {
        match entry {
            Entry::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Entry::Assistant { text, tool_calls, raw } => messages.push(match matching_raw(raw, request.raw_key) {
                Some(raw) => raw.clone(),
                None => assistant_message(text, tool_calls),
            }),
            Entry::ToolOutputs(outputs) => messages.extend(outputs.iter().map(|o| {
                let content = if o.is_error { format!("Error: {}", o.content) } else { o.content.clone() };
                json!({ "role": "tool", "tool_call_id": o.call_id, "content": content })
            })),
        }
    }
    let mut body = json!({ "model": request.model.id, "messages": messages, "stream": true });
    if !request.effort.is_empty() {
        body["reasoning_effort"] = json!(request.effort);
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|t| {
                let function = json!({ "name": t.name, "description": t.description, "parameters": (t.schema)() });
                json!({ "type": "function", "function": function })
            })
            .collect();
    }
    body
}

/// 응답을 대화 기록 형식으로 만든다.
fn assistant_message(text: &str, tool_calls: &[ToolCall]) -> Value {
    let mut message = json!({ "role": "assistant", "content": text });
    if !tool_calls.is_empty() {
        message["tool_calls"] = tool_calls
            .iter()
            .map(|c| {
                // 일부 서버는 올바르지 않은 JSON 이 기록에 있으면 요청 전체를 거부한다
                let arguments = arguments_object(&c.arguments).to_string();
                json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": arguments } })
            })
            .collect();
    }
    message
}

/// 스트림 해석기
#[derive(Default)]
pub struct Parser {
    text: String,
    refusal: String,
    /// 추론 내용과 그 항목 이름
    reasoning: Option<(&'static str, String)>,
    tool_calls: Vec<ToolCall>,
    finish_reason: Option<String>,
    done: bool,
}

impl StreamParser for Parser {
    fn event(&mut self, data: &str, emit: &mut dyn FnMut(Delta)) -> Result<(), String> {
        if data.trim() == "[DONE]" {
            self.done = true;
            return Ok(());
        }
        let value = parse_event(data)?;
        let choice = &value["choices"][0];
        let delta = &choice["delta"];
        if let Some(text) = delta["content"].as_str().filter(|s| !s.is_empty()) {
            self.text.push_str(text);
            emit(Delta::Text(text.to_string()));
        }
        self.refusal.push_str(str_of(&delta["refusal"]));
        // 두 항목을 함께 보내는 서버가 있으므로 먼저 찾은 하나만 쓴다
        for field in REASONING_FIELDS {
            let Some(text) = delta[field].as_str().filter(|s| !s.is_empty()) else { continue };
            let (name, all) = self.reasoning.get_or_insert((field, String::new()));
            if *name == field {
                all.push_str(text);
                emit(Delta::Reasoning(text.to_string()));
            }
            break;
        }
        for call in delta["tool_calls"].as_array().into_iter().flatten() {
            self.tool_call_delta(call);
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            self.finish_reason = Some(reason.to_string());
        }
        Ok(())
    }

    fn finished(&self) -> bool {
        // [DONE] 을 보내지 않고 연결만 닫는 서버가 있으므로 finish_reason 도 끝으로 본다
        self.done || self.finish_reason.is_some()
    }

    fn finish(mut self: Box<Self>) -> Turn {
        for (n, call) in self.tool_calls.iter_mut().enumerate() {
            if call.id.is_empty() {
                call.id = format!("call_{n}");
            }
        }
        let stop = match self.finish_reason.as_deref() {
            Some("length") => Stop::Truncated,
            Some("content_filter") => Stop::Refused(self.refusal),
            _ if !self.refusal.is_empty() => Stop::Refused(self.refusal),
            _ => Stop::Done,
        };
        // 추론 내용을 다시 받아야 도구 호출을 이어 가는 모델이 있어 원본에 함께 담아 둔다
        let raw = self.reasoning.map(|(field, reasoning)| {
            let mut message = assistant_message(&self.text, &self.tool_calls);
            message[field] = json!(reasoning);
            message
        });
        Turn { text: self.text, tool_calls: self.tool_calls, raw, stop }
    }
}

impl Parser {
    /// 나뉘어 오는 도구 호출 조각을 합친다.
    fn tool_call_delta(&mut self, call: &Value) {
        let id = str_of(&call["id"]);
        // index 를 생략하는 서버는 호출을 통째로 보내므로, 새 ID 가 오면 새 호출로 본다
        let index = match call["index"].as_u64() {
            Some(index) => index as usize,
            None if !id.is_empty() && self.tool_calls.last().is_none_or(|c| c.id != id) => self.tool_calls.len(),
            None => self.tool_calls.len().saturating_sub(1),
        };
        // 잘못된 번호로 빈 호출을 무한히 만들지 않는다
        if index > self.tool_calls.len() {
            return;
        }
        if index == self.tool_calls.len() {
            self.tool_calls.push(ToolCall::default());
        }
        let target = &mut self.tool_calls[index];
        if !id.is_empty() {
            target.id = id.to_string();
        }
        if let Some(name) = call["function"]["name"].as_str().filter(|s| !s.is_empty()) {
            target.name = name.to_string();
        }
        match &call["function"]["arguments"] {
            // 일부 서버는 문자열 대신 객체를 보낸다
            arguments @ Value::Object(_) => target.arguments = arguments.to_string(),
            arguments => target.arguments.push_str(str_of(arguments)),
        }
    }
}
