//! Claude Messages 형식 (Claude Platform).

use serde_json::{Value, json};

use super::{
    Delta, Entry, Request, Stop, StreamParser, ToolCall, Turn, arguments_object, matching_raw, parse_event,
    safe_call_id, str_of,
};

/// 최대 출력 토큰 수. 추론과 답변이 함께 쓰므로 넉넉히 두고, 모델의 한도가 더 작으면 그 값을 쓴다.
const MAX_TOKENS: u64 = 64_000;

/// 요청 본문
pub fn body(request: &Request<'_>) -> Value {
    let mut messages = Vec::new();
    for entry in request.history {
        match entry {
            Entry::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Entry::Assistant { text, tool_calls, raw } => {
                let content = match matching_raw(raw, request.raw_key) {
                    // thinking 블록은 서명이 있어 받은 그대로 돌려줘야 한다
                    Some(raw) => raw.clone(),
                    None => assistant_content(text, tool_calls),
                };
                messages.push(json!({ "role": "assistant", "content": content }));
            }
            Entry::ToolOutputs(outputs) => {
                // 동시에 호출한 도구의 결과는 한 메시지에 모아야 한다
                let content: Vec<Value> = outputs
                    .iter()
                    .map(|o| {
                        json!({
                            "type": "tool_result",
                            "tool_use_id": safe_call_id(&o.call_id),
                            "content": o.content,
                            "is_error": o.is_error,
                        })
                    })
                    .collect();
                messages.push(json!({ "role": "user", "content": content }));
            }
        }
    }
    let mut body = json!({
        "model": request.model.id,
        "max_tokens": request.model.max_output.unwrap_or(MAX_TOKENS).min(MAX_TOKENS),
        "system": request.system,
        "messages": messages,
        "stream": true,
        // 이어지는 요청에서 앞부분(도구·시스템·이전 대화)을 캐시로 읽어 비용과 시간을 줄인다
        "cache_control": { "type": "ephemeral" },
    });
    if request.model.adaptive_thinking {
        body["thinking"] = json!({ "type": "adaptive", "display": "summarized" });
    }
    if !request.effort.is_empty() {
        body["output_config"] = json!({ "effort": request.effort });
    }
    if !request.tools.is_empty() {
        body["tools"] = request
            .tools
            .iter()
            .map(|t| json!({ "name": t.name, "description": t.description, "input_schema": (t.schema)() }))
            .collect();
    }
    body
}

/// 다른 조건에서 받은 응답을 블록으로 만든다.
fn assistant_content(text: &str, tool_calls: &[ToolCall]) -> Value {
    let mut content = Vec::new();
    // 빈 글자 블록은 API 가 거부한다
    if !text.trim().is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }
    content.extend(tool_calls.iter().map(|c| {
        let input = arguments_object(&c.arguments);
        json!({ "type": "tool_use", "id": safe_call_id(&c.id), "name": c.name, "input": input })
    }));
    Value::Array(content)
}

/// 스트림 해석기
#[derive(Default)]
pub struct Parser {
    /// 받은 콘텐츠 블록 (API 순서 그대로)
    blocks: Vec<Value>,
    /// 블록별 도구 인자 조각
    partial_json: Vec<String>,
    stop_reason: String,
    refusal: String,
    done: bool,
}

impl Parser {
    /// 블록의 문자열 항목 뒤에 글자를 붙인다.
    fn append(&mut self, index: usize, field: &str, text: &str) {
        if let Some(Value::String(target)) = self.blocks.get_mut(index).and_then(|b| b.get_mut(field)) {
            target.push_str(text);
        }
    }

    /// 블록 조각 하나를 합친다.
    fn block_delta(&mut self, index: usize, delta: &Value, emit: &mut dyn FnMut(Delta)) {
        match str_of(&delta["type"]) {
            "text_delta" => {
                let text = str_of(&delta["text"]);
                self.append(index, "text", text);
                emit(Delta::Text(text.to_string()));
            }
            "thinking_delta" => {
                let text = str_of(&delta["thinking"]);
                self.append(index, "thinking", text);
                if !text.is_empty() {
                    emit(Delta::Reasoning(text.to_string()));
                }
            }
            "signature_delta" => {
                if let Some(block) = self.blocks.get_mut(index) {
                    block["signature"] = delta["signature"].clone();
                }
            }
            "input_json_delta" => {
                if let Some(partial) = self.partial_json.get_mut(index) {
                    partial.push_str(str_of(&delta["partial_json"]));
                }
            }
            // 새로 추가된 조각 종류는 건너뛴다
            _ => {}
        }
    }
}

impl StreamParser for Parser {
    fn event(&mut self, data: &str, emit: &mut dyn FnMut(Delta)) -> Result<(), String> {
        let value = parse_event(data)?;
        let index = value["index"].as_u64().unwrap_or_default() as usize;
        match str_of(&value["type"]) {
            "content_block_start" => {
                // index 는 0부터 차례로 온다
                if index != self.blocks.len() {
                    return Err(format!("content block index {index}"));
                }
                self.blocks.push(value["content_block"].clone());
                self.partial_json.push(String::new());
            }
            "content_block_delta" => self.block_delta(index, &value["delta"], emit),
            "content_block_stop" => {
                if let (Some(block), Some(partial)) = (self.blocks.get_mut(index), self.partial_json.get(index))
                    && block["type"] == "tool_use"
                    && !partial.is_empty()
                {
                    block["input"] = arguments_object(partial);
                }
            }
            "message_delta" => {
                let delta = &value["delta"];
                if let Some(reason) = delta["stop_reason"].as_str() {
                    self.stop_reason = reason.to_string();
                }
                self.refusal.push_str(str_of(&delta["stop_details"]["explanation"]));
            }
            "message_stop" => self.done = true,
            // ping 과 새로 추가된 이벤트는 건너뛴다
            _ => {}
        }
        Ok(())
    }

    fn finished(&self) -> bool {
        self.done
    }

    fn finish(self: Box<Self>) -> Turn {
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        for block in &self.blocks {
            match str_of(&block["type"]) {
                "text" => text.push_str(str_of(&block["text"])),
                "tool_use" => tool_calls.push(ToolCall {
                    id: str_of(&block["id"]).to_string(),
                    name: str_of(&block["name"]).to_string(),
                    arguments: block["input"].to_string(),
                }),
                _ => {}
            }
        }
        let stop = match self.stop_reason.as_str() {
            "max_tokens" | "model_context_window_exceeded" => Stop::Truncated,
            "refusal" => Stop::Refused(self.refusal),
            _ => Stop::Done,
        };
        // 빈 글자 블록은 다시 보낼 수 없다
        let blocks: Vec<Value> = self
            .blocks
            .into_iter()
            .filter(|b| b["type"] != "text" || !str_of(&b["text"]).trim().is_empty())
            .collect();
        let raw = (!blocks.is_empty()).then_some(Value::Array(blocks));
        Turn { text, tool_calls, raw, stop }
    }
}
