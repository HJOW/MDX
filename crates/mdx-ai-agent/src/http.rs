//! AI API 서버와의 HTTP 통신 (PLAN.md 22.2).
//!
//! 공급자 5종이 요청 형식만 다르고 모두 HTTPS + JSON + SSE 이므로 공급자별 SDK 대신 작은 동기식 클라이언트를
//! 함께 쓴다. 비동기 런타임이 없어 메모리와 파일 크기가 작다.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::http::Uri;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

use crate::lang::Lang;
use crate::provider::{Protocol, Provider, ProviderKind, is_loopback};

/// 서버 연결 제한 시간
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// 데이터가 전혀 오지 않을 때 기다리는 시간. 로컬 모델 로딩과 긴 추론은 첫 응답까지 몇 분이 걸릴 수 있다.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// 모델 목록 조회 전체 제한 시간
const MODELS_TIMEOUT: Duration = Duration::from_secs(20);

/// 모델 목록 응답 최대 크기
const MAX_MODELS_BYTES: u64 = 16 * 1024 * 1024;

/// 오류 응답에서 읽는 최대 크기
const MAX_ERROR_BYTES: u64 = 64 * 1024;

/// 일시적인 오류의 재시도 횟수
const MAX_RETRIES: u32 = 2;

/// 서버가 요구해도 이보다 오래 기다리지 않고 사용자에게 알린다
const MAX_RETRY_WAIT: Duration = Duration::from_secs(30);

/// Claude API 버전
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// 통신 오류
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// 사용자가 중지함
    Cancelled,
    /// 사용자에게 보여 줄 오류
    Failed(String),
}

/// 요청 하나(도구 호출이 이어지는 전체 과정)의 연결과 중지 신호
pub struct Client {
    agent: ureq::Agent,
    cancelled: AtomicBool,
    /// 재시도 대기 중에도 중지 신호를 바로 받기 위한 알림
    wait: (Mutex<()>, Condvar),
}

impl Client {
    /// 공급자에 맞는 연결을 준비한다. 실제 접속은 요청할 때 한다.
    pub fn new(provider: &Provider) -> Self {
        let mut config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            // API 키 헤더가 다른 서버로 넘어가지 않도록 리디렉션을 따라가지 않는다
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_resolve(Some(CONNECT_TIMEOUT))
            .timeout_per_read(Some(IDLE_TIMEOUT))
            .timeout_per_write(Some(Duration::from_secs(60)))
            .user_agent("mdx-ai-agent")
            .tls_config(tls_config());
        // 이 PC 의 서버(Ollama 등)에는 환경 변수의 프록시를 쓰지 않는다
        if provider.base_url.parse::<Uri>().is_ok_and(|uri| is_loopback(&uri)) {
            config = config.proxy(None);
        }
        Client {
            agent: config.build().new_agent(),
            cancelled: AtomicBool::new(false),
            wait: (Mutex::new(()), Condvar::new()),
        }
    }

    /// 요청을 중지한다. 서버에는 연결 종료가 바로 전달되어 생성을 멈출 수 있다.
    ///
    /// Windows 에서는 이미 응답을 기다리고 있던 읽기가 서버가 연결을 닫을 때까지(길면 약 2분) 깨어나지 않을 수
    /// 있다. 그래서 호출자는 작업 스레드가 끝나기를 기다리지 않고 바로 중지된 것으로 처리한다.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        self.agent.clone().shutdown();
        let _guard = self.wait.0.lock().unwrap_or_else(|e| e.into_inner());
        self.wait.1.notify_all();
    }

    /// 중지 신호가 있었는지 확인한다.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    /// 모델 목록을 조회한다.
    pub fn get_models(&self, provider: &Provider, lang: Lang) -> Result<Value, ApiError> {
        let mut url = format!("{}/models", provider.base_url);
        if provider.protocol == Protocol::Messages {
            url.push_str("?limit=1000"); // 기본값은 20개
        }
        let mut request = self.agent.get(&url).config().timeout_global(Some(MODELS_TIMEOUT)).build();
        for (name, value) in auth_headers(provider) {
            request = request.header(name, value);
        }
        let response = request.call().map_err(|e| self.transport_error(&e, provider, lang))?;
        let status = response.status().as_u16();
        let mut reader = response.into_body().into_reader();
        if !(200..300).contains(&status) {
            return Err(ApiError::Failed(status_error(status, &read_limited(&mut reader), provider, lang)));
        }
        serde_json::from_reader(reader.take(MAX_MODELS_BYTES)).map_err(|e| {
            let message = lang.t("모델 목록 형식이 올바르지 않습니다", "Unexpected model list format");
            ApiError::Failed(format!("{message} ({e})"))
        })
    }

    /// 대화 요청을 보내고 스트리밍 응답을 읽을 수 있게 돌려준다. 응답이 시작되기 전의 일시적 오류만 재시도한다.
    pub fn post_stream(
        &self,
        provider: &Provider,
        session: &str,
        body: &Value,
        lang: Lang,
    ) -> Result<Box<dyn Read + Send>, ApiError> {
        let endpoint = match provider.protocol {
            Protocol::ChatCompletions => "chat/completions",
            Protocol::Responses => "responses",
            Protocol::Messages => "messages",
        };
        let url = format!("{}/{endpoint}", provider.base_url);
        let body = serde_json::to_vec(body).map_err(|e| ApiError::Failed(e.to_string()))?;

        let mut attempt = 0;
        // 과부하·일시 장애면 잠시 기다렸다가 다시 보낸다
        loop {
            let mut request = self
                .agent
                .post(&url)
                .header("content-type", "application/json")
                .header("accept", "text/event-stream");
            for (name, value) in auth_headers(provider) {
                request = request.header(name, value);
            }
            if provider.kind == ProviderKind::OpenCode {
                // 같은 대화를 같은 서버로 보내 프롬프트 캐시를 재사용하게 한다
                request = request.header("x-opencode-session", session);
            }
            let response = request.send(&body[..]).map_err(|e| self.transport_error(&e, provider, lang))?;
            let status = response.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(Box::new(response.into_body().into_reader()));
            }
            let retry_after = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs);
            let text = read_limited(&mut response.into_body().into_reader());
            let wait = retry_after.unwrap_or(Duration::from_secs(1 << attempt));
            let retryable = matches!(status, 408 | 429 | 500 | 502 | 503 | 504 | 529);
            if !retryable || attempt >= MAX_RETRIES || wait > MAX_RETRY_WAIT {
                return Err(ApiError::Failed(status_error(status, &text, provider, lang)));
            }
            self.sleep(wait)?;
            attempt += 1;
        }
    }

    /// 중지 신호를 받으면 바로 깨어나는 대기
    fn sleep(&self, duration: Duration) -> Result<(), ApiError> {
        let deadline = Instant::now() + duration;
        let mut guard = self.wait.0.lock().unwrap_or_else(|e| e.into_inner());
        while !self.is_cancelled() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else { return Ok(()) };
            guard = self.wait.1.wait_timeout(guard, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        Err(ApiError::Cancelled)
    }

    /// 연결 오류를 사용자에게 보여 줄 문장으로 바꾼다. 중지 때문에 끊긴 것이면 중지로 처리한다.
    fn transport_error(&self, error: &ureq::Error, provider: &Provider, lang: Lang) -> ApiError {
        if self.is_cancelled() {
            return ApiError::Cancelled;
        }
        let hint = match provider.kind {
            ProviderKind::Ollama | ProviderKind::LmStudio => lang.t(
                "서버가 실행 중인지, API 서버 주소가 맞는지 확인하세요.",
                "Check that the server is running and the API server address is correct.",
            ),
            _ => lang.t(
                "인터넷 연결과 API 서버 주소를 확인하세요.",
                "Check your internet connection and the API server address.",
            ),
        };
        ApiError::Failed(format!("{}: {error}\n{hint}", lang.t("서버에 연결하지 못했습니다", "Could not reach the server")))
    }

    /// 응답을 읽는 중에 난 오류를 바꾼다.
    pub fn read_error(&self, error: &std::io::Error, lang: Lang) -> ApiError {
        if self.is_cancelled() {
            return ApiError::Cancelled;
        }
        ApiError::Failed(format!("{}: {error}", lang.t("응답을 받는 중 연결이 끊겼습니다", "The connection was lost")))
    }
}

/// OS 인증서 저장소를 쓰는 TLS 설정 (회사 내부 인증서도 동작)
#[cfg(windows)]
fn tls_config() -> TlsConfig {
    TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build()
}

/// OS 인증서 저장소를 쓰는 TLS 설정 (회사 내부 인증서도 동작)
#[cfg(not(windows))]
fn tls_config() -> TlsConfig {
    TlsConfig::builder().provider(TlsProvider::Rustls).root_certs(RootCerts::PlatformVerifier).build()
}

/// 공급자별 인증 헤더
fn auth_headers(provider: &Provider) -> Vec<(&'static str, String)> {
    let mut headers = Vec::new();
    if provider.protocol == Protocol::Messages {
        headers.push(("anthropic-version", ANTHROPIC_VERSION.to_string()));
    }
    if !provider.api_key.is_empty() {
        headers.push(match provider.protocol {
            Protocol::Messages => ("x-api-key", provider.api_key.clone()),
            _ => ("authorization", format!("Bearer {}", provider.api_key)),
        });
    }
    headers
}

/// 오류 응답의 앞부분만 읽는다.
fn read_limited(reader: &mut impl Read) -> String {
    let mut bytes = Vec::new();
    let _ = reader.take(MAX_ERROR_BYTES).read_to_end(&mut bytes);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// 오류 JSON 에서 설명을 찾는다. (`{"error":{"message"}}`, `{"error":"..."}`, `{"message":"..."}`)
pub fn error_message(value: &Value) -> Option<String> {
    let error = value.get("error").filter(|e| !e.is_null()).unwrap_or(value);
    error.get("message").unwrap_or(error).as_str().filter(|s| !s.is_empty()).map(str::to_string)
}

/// HTTP 오류 상태를 설명과 조치 방법으로 바꾼다.
fn status_error(status: u16, body: &str, provider: &Provider, lang: Lang) -> String {
    let detail = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| error_message(&v))
        .unwrap_or_else(|| body.trim().chars().take(300).collect());
    let hint = match status {
        300..=399 => lang.t(
            "서버가 다른 주소로 보내려고 합니다. API 서버 주소를 확인하세요.",
            "The server redirected the request. Check the API server address.",
        ),
        401 | 403 => lang.t("API 키와 권한을 확인하세요.", "Check your API key and its permissions."),
        404 => lang.t("API 서버 주소와 모델 이름을 확인하세요.", "Check the API server address and the model name."),
        429 => lang.t("사용량 한도를 넘었습니다. 잠시 뒤 다시 시도하세요.", "Rate limited. Try again later."),
        400 if detail.contains("tool") => lang.t(
            "모델이 도구를 지원하지 않으면 「에디터 도구」를 끄고 다시 시도하세요.",
            "If the model does not support tools, turn off \"Editor tools\" and try again.",
        ),
        _ => "",
    };
    [format!("{} HTTP {status}", provider.name), detail, hint.to_string()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}
