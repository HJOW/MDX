//! 요청 방식별 변환 (PLAN.md 22.2).
//!
//! 대화 기록은 공급자와 무관한 [`Entry`] 로 보관하고, 보낼 때 각 API 형식으로 바꾼다. 모델이 추론 내용을 함께
//! 돌려준 경우에는 원본([`RawTurn`])도 보관했다가 같은 조건으로 이어서 요청할 때 그대로 돌려준다.

mod chat;
mod messages;
mod responses;

use std::io::Read;

use serde_json::{Value, json};

use crate::http::{ApiError, Client, error_message};
use crate::lang::Lang;
use crate::provider::{ModelInfo, Protocol, Provider, ProviderKind};
use crate::sse::SseReader;

/// 응답 하나의 최대 크기 (스트림 이벤트 합)
const MAX_RESPONSE_BYTES: usize = 32 * 1024 * 1024;

/// 모델이 요청한 도구 호출
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ToolCall {
    /// 결과를 돌려줄 때 쓰는 ID
    pub id: String,
    /// 도구 이름
    pub name: String,
    /// 인자 JSON 문자열 (모델이 만든 그대로, 올바르지 않을 수 있음)
    pub arguments: String,
}

/// 도구 실행 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolOutput {
    /// [`ToolCall::id`]
    pub call_id: String,
    /// 모델에 돌려줄 내용
    pub content: String,
    /// 실패 여부
    pub is_error: bool,
}

/// API 가 돌려준 원본 응답 (추론 내용 포함)
#[derive(Clone, Debug, PartialEq)]
pub struct RawTurn {
    /// 원본을 그대로 돌려줄 수 있는 조건 (공급자·모델·도구 사용 여부)
    pub key: String,
    /// 요청에 다시 넣을 값
    pub value: Value,
}

/// 대화 기록 한 항목
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    /// 사용자 입력
    User(String),
    /// 모델 응답
    Assistant {
        /// 답변 글자
        text: String,
        /// 도구 호출
        tool_calls: Vec<ToolCall>,
        /// 원본 응답
        raw: Option<RawTurn>,
    },
    /// 직전 응답이 요청한 도구들의 결과
    ToolOutputs(Vec<ToolOutput>),
}

/// 모델에 알려 줄 도구
#[derive(Clone, Copy, Debug)]
pub struct ToolSpec {
    /// 이름
    pub name: &'static str,
    /// 설명
    pub description: &'static str,
    /// 인자 JSON Schema 생성 함수
    pub schema: fn() -> Value,
}

/// 요청 내용
pub struct Request<'a> {
    /// 모델 정보
    pub model: &'a ModelInfo,
    /// 추론 수준 (빈 문자열은 모델 기본값)
    pub effort: &'a str,
    /// 시스템 프롬프트
    pub system: &'a str,
    /// 대화 기록
    pub history: &'a [Entry],
    /// 도구 목록 (쓰지 않으면 빈 목록)
    pub tools: &'a [ToolSpec],
    /// 지금 조건의 [`RawTurn::key`]
    pub raw_key: &'a str,
}

/// 스트리밍 중 새로 받은 글자
pub enum Delta {
    /// 답변
    Text(String),
    /// 추론 내용
    Reasoning(String),
}

/// 응답이 끝난 이유
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// 정상 종료 또는 도구 호출
    Done,
    /// 길이 제한으로 잘림
    Truncated,
    /// 모델이 거부함 (설명, 없으면 빈 문자열)
    Refused(String),
}

/// 응답 하나의 결과
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    /// 답변 글자
    pub text: String,
    /// 도구 호출
    pub tool_calls: Vec<ToolCall>,
    /// 원본 응답. 다시 보낼 필요가 없으면 없음
    pub raw: Option<Value>,
    /// 끝난 이유
    pub stop: Stop,
}

/// 스트림 이벤트를 모아 응답을 완성하는 해석기
trait StreamParser {
    /// 이벤트 하나를 처리한다.
    fn event(&mut self, data: &str, emit: &mut dyn FnMut(Delta)) -> Result<(), String>;
    /// 응답이 끝까지 왔는지 여부
    fn finished(&self) -> bool;
    /// 모은 응답을 돌려준다.
    fn finish(self: Box<Self>) -> Turn;
}

/// 요청을 보내고 응답이 끝날 때까지 읽는다. 새 글자는 `emit` 으로 바로 알린다.
pub fn run_turn(
    client: &Client,
    provider: &Provider,
    session: &str,
    request: &Request<'_>,
    lang: Lang,
    emit: &mut dyn FnMut(Delta),
) -> Result<Turn, ApiError> {
    let body = request_body(provider, request);
    let stream = client.post_stream(provider, session, &body, lang)?;
    read_stream(client, provider, stream, lang, emit)
}

/// 스트리밍 응답을 읽어 완성한다.
fn read_stream(
    client: &Client,
    provider: &Provider,
    stream: impl Read,
    lang: Lang,
    emit: &mut dyn FnMut(Delta),
) -> Result<Turn, ApiError> {
    let mut parser: Box<dyn StreamParser> = match provider.protocol {
        Protocol::ChatCompletions => Box::new(chat::Parser::default()),
        // 로컬 서버는 추론 항목을 다시 보내는 형식을 보장하지 않으므로 원본을 보관하지 않는다
        Protocol::Responses => {
            Box::new(responses::Parser::new(!matches!(provider.kind, ProviderKind::Ollama | ProviderKind::LmStudio)))
        }
        Protocol::Messages => Box::new(messages::Parser::default()),
    };
    let mut sse = SseReader::new(stream);
    let mut received = 0usize;
    // 완료 이벤트를 받을 때까지 이벤트를 차례로 해석한다
    while !parser.finished() {
        let data = sse.next_data().map_err(|e| client.read_error(&e, lang))?;
        if client.is_cancelled() {
            return Err(ApiError::Cancelled);
        }
        let Some(data) = data else {
            let message = lang.t("응답이 끝나기 전에 연결이 끊겼습니다.", "The response ended unexpectedly.");
            return Err(ApiError::Failed(message.to_string()));
        };
        received += data.len();
        if received > MAX_RESPONSE_BYTES {
            return Err(ApiError::Failed(lang.t("응답이 너무 깁니다.", "The response is too long.").to_string()));
        }
        parser.event(&data, emit).map_err(ApiError::Failed)?;
    }
    Ok(parser.finish())
}

/// 요청 본문을 만든다.
fn request_body(provider: &Provider, request: &Request<'_>) -> Value {
    match provider.protocol {
        Protocol::ChatCompletions => chat::body(request),
        Protocol::Responses => responses::body(request),
        Protocol::Messages => messages::body(request),
    }
}

/// 이벤트 JSON 을 읽는다. 오류 이벤트(`{"error": ...}`)는 설명과 함께 실패로 바꾼다.
fn parse_event(data: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(data).map_err(|e| format!("스트림 형식 오류 (stream format error): {e}"))?;
    if value.get("error").is_some_and(|e| !e.is_null()) {
        return Err(error_message(&value).unwrap_or_else(|| value["error"].to_string()));
    }
    Ok(value)
}

/// JSON 값에서 문자열을 꺼낸다. 없으면 빈 문자열.
fn str_of(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

/// 다른 공급자가 만든 호출 ID 를 모든 API 가 받는 문자만 남겨 바꾼다. (Claude: `^[a-zA-Z0-9_-]+$`)
fn safe_call_id(id: &str) -> String {
    id.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// 인자 문자열을 JSON 객체로 읽는다. 올바르지 않으면 빈 객체.
fn arguments_object(arguments: &str) -> Value {
    serde_json::from_str::<Value>(arguments).ok().filter(Value::is_object).unwrap_or_else(|| json!({}))
}

/// 지금 조건에서 그대로 돌려줄 수 있는 원본을 고른다.
fn matching_raw<'a>(raw: &'a Option<RawTurn>, key: &str) -> Option<&'a Value> {
    raw.as_ref().filter(|r| r.key == key).map(|r| &r.value)
}

/// 대화용이 아닌 모델의 ID 에 들어 있는 낱말 (OpenAI 목록에는 종류 표시가 없음)
const NON_CHAT_WORDS: &[&str] = &[
    "embedding", "embed-", "whisper", "tts", "transcribe", "dall-e", "image", "audio", "realtime", "moderation",
    "sora", "davinci", "babbage",
];

/// 모델 목록 응답을 해석한다. 대화용이 아닌 모델은 뺀다.
pub fn parse_models(provider: &Provider, value: &Value) -> Result<Vec<ModelInfo>, String> {
    let list = value.get("data").and_then(Value::as_array).ok_or("data 없음 (missing data)")?;
    let mut models = Vec::new();
    for item in list {
        let Some(id) = item.get("id").and_then(Value::as_str) else { continue };
        // OpenCode 는 종류(chat, embedding …)를, Claude 는 항상 "model" 을 알려 준다
        let chat_type = item.get("type").and_then(Value::as_str).is_none_or(|t| t == "chat" || t == "model");
        let non_chat = provider.kind != ProviderKind::OpenCode && NON_CHAT_WORDS.iter().any(|w| id.contains(w));
        if !chat_type || non_chat {
            continue;
        }
        let capabilities = &item["capabilities"];
        let name = item.get("display_name").or_else(|| item.get("name")).and_then(Value::as_str);
        models.push(ModelInfo {
            id: id.to_string(),
            name: name.map(str::to_string),
            efforts: parse_efforts(capabilities),
            adaptive_thinking: capabilities["thinking"]["types"]["adaptive"]["supported"] == true,
            max_output: item.get("max_tokens").and_then(Value::as_u64).filter(|n| *n > 0),
        });
    }
    // Claude 는 최신순으로 오므로 유지하고, 순서가 정해져 있지 않은 목록은 찾기 쉽게 이름순으로 둔다
    if provider.protocol != Protocol::Messages {
        models.sort_by_cached_key(|m| m.label().to_lowercase());
    }
    Ok(models)
}

/// 모델이 지원하는 추론 수준을 읽는다. 알려 주지 않으면 `None`, 지원하지 않으면 빈 목록.
fn parse_efforts(capabilities: &Value) -> Option<Vec<String>> {
    // Claude: { "effort": { "supported": true, "low": { "supported": true }, … } }
    if let Some(effort) = capabilities.get("effort").filter(|e| e.is_object()) {
        let levels = ["low", "medium", "high", "xhigh", "max"];
        let supported = |level: &&&str| effort["supported"] == true && effort[**level]["supported"] == true;
        return Some(levels.iter().filter(supported).map(|l| l.to_string()).collect());
    }
    // OpenCode: { "reasoning": { "supported": true, "effort": ["low", …] } }
    let reasoning = capabilities.get("reasoning").filter(|r| r.is_object())?;
    let levels = reasoning.get("effort").and_then(Value::as_array);
    Some(levels.map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default())
}

#[cfg(test)]
mod tests;
