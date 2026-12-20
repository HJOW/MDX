//! OpenAI Responses 형식 (OpenAI, LM Studio, 호환 서버).
//!
//! 서버에 대화를 저장하지 않고(`store: false`) 매번 전체 기록을 보낸다.

use serde_json::{Value, json};

use super::{
    Delta, Entry, Request, Stop, StreamParser, ToolCall, Turn, arguments_object, matching_raw, parse_event, str_of,
};
use crate::http::error_message;

/// 요청 본문
pub fn body(request: &Request<'_>) -> Value {
    let mut input = Vec::new();
    for entry in request.history {
        match entry {
            Entry::User(text) => input.push(json!({ "role": "user", "content": text })),
            Entry::Assistant { text, tool_calls, raw } => match matching_raw(raw, request.raw_key) {
                // 추론 항목까지 받은 순서 그대로 돌려줘야 도구 호출 사이의 추론이 이어진다
                Some(Value::Array(items)) => input.extend(items.iter().cloned()),
                _ => {
                    if !text.is_empty() {
                        input.push(json!({ "role": "assistant", "content": text }));
                    }
                    input.extend(tool_calls.iter().map(|c| {
                        let arguments = arguments_object(&c.arguments).to_string();
                        json!({ "type": "function_call", "call_id": c.id, "name": c.name, "arguments": arguments })
                    }));
                }
            },
            Entry::ToolOutputs(outputs) => input.extend(outputs.iter().map(|o| {
                let output = if o.is_error { format!("Error: {}", o.content) } else { o.content.clone() };
                json!({ "type": "function_call_output", "call_id": o.call_id, "output": output })
            })),
        }
    }
    let mut body = json!({
        "model": request.model.id,
        "instructions": request.system,
        "input": input,
        "stream": true,
        "store": false,
    });
    if !request.effort.is_empty() {
        body["reasoning"] = json!({ "effort": request.effort });
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "name": t.name,
                    "description": t.description,
                    "parameters": (t.schema)(),
                    "strict": false,
                })
            })
            .collect();
    }
    body
}

/// 스트림 해석기
pub struct Parser {
    /// 원본 항목을 보관할지 여부
    keep_raw: bool,
    text: String,
    refusal: String,
    items: Vec<Value>,
    stop: Option<Stop>,
}

impl Parser {
    /// 새 해석기
    pub fn new(keep_raw: bool) -> Self {
        Parser { keep_raw, text: String::new(), refusal: String::new(), items: Vec::new(), stop: None }
    }
}

impl StreamParser for Parser {
    fn event(&mut self, data: &str, emit: &mut dyn FnMut(Delta)) -> Result<(), String> {
        if data.trim() == "[DONE]" {
            self.stop.get_or_insert(Stop::Done);
            return Ok(());
        }
        let value = parse_event(data)?;
        let delta = str_of(&value["delta"]);
        match str_of(&value["type"]) {
            "response.output_text.delta" => {
                self.text.push_str(delta);
                emit(Delta::Text(delta.to_string()));
            }
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                emit(Delta::Reasoning(delta.to_string()));
            }
            "response.refusal.delta" => self.refusal.push_str(delta),
            "response.output_item.done" => self.items.push(value["item"].clone()),
            "response.completed" => {
                // 항목별 완료 이벤트를 보내지 않는 서버는 마지막 응답에서 읽는다
                if self.items.is_empty()
                    && let Some(output) = value["response"]["output"].as_array()
                {
                    self.items = output.clone();
                }
                self.stop = Some(Stop::Done);
            }
            "response.incomplete" => {
                let reason = str_of(&value["response"]["incomplete_details"]["reason"]);
                self.stop = Some(match reason {
                    "content_filter" => Stop::Refused(String::new()),
                    _ => Stop::Truncated,
                });
            }
            "response.failed" => {
                return Err(error_message(&value["response"]).unwrap_or_else(|| "response.failed".to_string()));
            }
            "error" => return Err(error_message(&value).unwrap_or_else(|| value.to_string())),
            // 새로 추가된 이벤트는 건너뛴다
            _ => {}
        }
        Ok(())
    }

    fn finished(&self) -> bool {
        self.stop.is_some()
    }

    fn finish(self: Box<Self>) -> Turn {
        let mut text = self.text;
        let mut tool_calls = Vec::new();
        let mut from_items = String::new();
        for item in &self.items {
            match str_of(&item["type"]) {
                "function_call" => tool_calls.push(ToolCall {
                    id: str_of(&item["call_id"]).to_string(),
                    name: str_of(&item["name"]).to_string(),
                    arguments: str_of(&item["arguments"]).to_string(),
                }),
                "message" => {
                    for part in item["content"].as_array().into_iter().flatten() {
                        from_items.push_str(str_of(&part["text"]));
                    }
                }
                _ => {}
            }
        }
        // 글자 이벤트 없이 항목만 보낸 서버
        if text.is_empty() {
            text = from_items;
        }
        let stop = match self.stop.unwrap_or(Stop::Done) {
            Stop::Done if !self.refusal.is_empty() => Stop::Refused(self.refusal),
            Stop::Refused(_) => Stop::Refused(self.refusal),
            stop => stop,
        };
        let raw = (self.keep_raw && !self.items.is_empty()).then_some(Value::Array(self.items));
        Turn { text, tool_calls, raw, stop }
    }
}
