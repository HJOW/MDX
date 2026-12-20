//! AI API 공급자 등록 정보와 설정 파일 (PLAN.md 22.1).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use ureq::http::Uri;

use crate::lang::Lang;
use crate::secret::{self, StoredSecret};

/// 설정 파일 이름 (`<데이터 폴더>/settings.json`)
pub const SETTINGS_FILE: &str = "settings.json";

/// 지원하는 공급자 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    /// OpenCode (opencode.ai 게이트웨이)
    OpenCode,
    /// OpenAI API 및 호환 서버
    OpenAi,
    /// Claude Platform (Anthropic API)
    Claude,
    /// Ollama
    Ollama,
    /// LM Studio
    LmStudio,
}

impl ProviderKind {
    /// 선택 상자에 표시하는 순서
    pub const ALL: [ProviderKind; 5] =
        [Self::OpenCode, Self::OpenAi, Self::Claude, Self::Ollama, Self::LmStudio];

    /// 설정 파일과 선택 상자에서 쓰는 ID
    pub fn id(self) -> &'static str {
        match self {
            Self::OpenCode => "open-code",
            Self::OpenAi => "open-ai",
            Self::Claude => "claude",
            Self::Ollama => "ollama",
            Self::LmStudio => "lm-studio",
        }
    }

    /// ID 로 찾는다.
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.id() == id)
    }

    /// 표시 이름
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenCode => "OpenCode",
            Self::OpenAi => "OpenAI API",
            Self::Claude => "Claude Platform",
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
        }
    }

    /// 기본 API 서버 주소
    pub fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenCode => "https://opencode.ai/inference/openai/v1",
            Self::OpenAi => "https://api.openai.com/v1",
            Self::Claude => "https://api.anthropic.com/v1",
            Self::Ollama => "http://localhost:11434/v1",
            Self::LmStudio => "http://localhost:1234/v1",
        }
    }

    /// 기본 요청 방식. 추론 수준과 도구 호출을 함께 쓸 수 있는 방식을 고른다.
    pub fn default_protocol(self) -> Protocol {
        match self {
            Self::Claude => Protocol::Messages,
            Self::OpenAi | Self::LmStudio => Protocol::Responses,
            Self::OpenCode | Self::Ollama => Protocol::ChatCompletions,
        }
    }

    /// 선택할 수 있는 요청 방식
    pub fn protocols(self) -> &'static [Protocol] {
        match self {
            Self::Claude => &[Protocol::Messages],
            _ => &[Protocol::Responses, Protocol::ChatCompletions],
        }
    }

    /// API 키가 꼭 필요한 서비스인지 여부 (로컬 서버는 선택)
    pub fn needs_key(self) -> bool {
        matches!(self, Self::OpenCode | Self::OpenAi | Self::Claude)
    }
}

/// 요청 방식 (HTTP API 형식)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Protocol {
    /// OpenAI Chat Completions (`/chat/completions`)
    ChatCompletions,
    /// OpenAI Responses (`/responses`)
    Responses,
    /// Claude Messages (`/messages`)
    Messages,
}

impl Protocol {
    /// 선택 상자에서 쓰는 ID
    pub fn id(self) -> &'static str {
        match self {
            Self::ChatCompletions => "chat-completions",
            Self::Responses => "responses",
            Self::Messages => "messages",
        }
    }

    /// 표시 이름
    pub fn label(self) -> &'static str {
        match self {
            Self::ChatCompletions => "Chat Completions",
            Self::Responses => "Responses",
            Self::Messages => "Messages",
        }
    }
}

/// 모델 정보 (서버가 알려 준 만큼만 채움)
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelInfo {
    /// 모델 ID
    pub id: String,
    /// 표시 이름
    pub name: Option<String>,
    /// 지원하는 추론 수준. 서버가 알려 주지 않으면 없음
    pub efforts: Option<Vec<String>>,
    /// Claude 의 adaptive thinking 지원 여부
    pub adaptive_thinking: bool,
    /// 최대 출력 토큰 수
    pub max_output: Option<u64>,
}

impl ModelInfo {
    /// ID 만 아는 모델 (직접 입력한 모델)
    pub fn from_id(id: impl Into<String>) -> Self {
        ModelInfo { id: id.into(), ..Default::default() }
    }

    /// 선택 상자에 표시할 이름
    pub fn label(&self) -> &str {
        self.name.as_deref().filter(|n| !n.is_empty()).unwrap_or(&self.id)
    }
}

/// 등록된 공급자
#[derive(Clone, PartialEq, Eq)]
pub struct Provider {
    /// 내부 ID (이름을 바꿔도 유지)
    pub id: String,
    /// 종류
    pub kind: ProviderKind,
    /// 표시 이름
    pub name: String,
    /// API 서버 주소 (끝의 '/' 제외, 버전 경로 포함)
    pub base_url: String,
    /// 요청 방식
    pub protocol: Protocol,
    /// API 키 (없으면 빈 문자열)
    pub api_key: String,
    /// 저장된 키를 풀지 못했는지 여부 (다른 PC·계정에서 옮겨 온 설정)
    pub key_unreadable: bool,
    /// 서버 목록에 없어 직접 입력한 모델 ID
    pub extra_models: Vec<String>,
    /// 서버에서 마지막으로 받은 모델 목록
    pub models: Vec<ModelInfo>,
}

impl Provider {
    /// 직접 입력한 모델과 서버 목록을 합친다. (직접 입력한 것 먼저, 중복 제외)
    pub fn all_models(&self) -> Vec<ModelInfo> {
        let extra = self.extra_models.iter().map(|id| {
            self.models.iter().find(|m| &m.id == id).cloned().unwrap_or_else(|| ModelInfo::from_id(id))
        });
        extra.chain(self.models.iter().filter(|m| !self.extra_models.contains(&m.id)).cloned()).collect()
    }

    /// 모델 정보를 찾는다.
    pub fn model(&self, id: &str) -> ModelInfo {
        self.models.iter().find(|m| m.id == id).cloned().unwrap_or_else(|| ModelInfo::from_id(id))
    }

    /// 모델이 지원하는 추론 수준. 서버가 알려 주지 않으면 요청 방식에서 쓸 수 있는 값을 모두 보여 준다.
    pub fn efforts(&self, model: &str) -> Vec<String> {
        if let Some(efforts) = self.model(model).efforts {
            return efforts;
        }
        let all: &[&str] = match (self.protocol, self.kind) {
            (Protocol::Messages, _) => &["low", "medium", "high", "xhigh", "max"],
            (_, ProviderKind::Ollama) => &["none", "low", "medium", "high", "max"],
            _ => &["none", "minimal", "low", "medium", "high", "xhigh", "max"],
        };
        all.iter().map(|s| s.to_string()).collect()
    }

    /// 키가 암호화되지 않은 연결로 외부에 나갈 수 있는지 여부
    pub fn sends_key_in_clear(&self) -> bool {
        !self.api_key.is_empty() && is_insecure_remote(&self.base_url)
    }
}

/// `http://` 이면서 이 PC 가 아닌 주소인지 확인한다.
pub fn is_insecure_remote(url: &str) -> bool {
    url.parse::<Uri>().is_ok_and(|uri| uri.scheme_str() == Some("http") && !is_loopback(&uri))
}

/// 두 주소가 같은 서버(프로토콜·호스트·포트)인지 확인한다.
pub fn same_server(a: &str, b: &str) -> bool {
    let server = |url: &str| {
        let uri = url.parse::<Uri>().ok()?;
        let scheme = uri.scheme_str()?.to_string();
        let port = uri.port_u16().unwrap_or(if scheme == "https" { 443 } else { 80 });
        Some((scheme, uri.host()?.to_ascii_lowercase(), port))
    };
    server(a).is_some() && server(a) == server(b)
}

/// 이 PC 를 가리키는 주소인지 확인한다.
pub fn is_loopback(uri: &Uri) -> bool {
    let host = uri.host().unwrap_or_default().trim_matches(['[', ']']);
    host.eq_ignore_ascii_case("localhost")
        || host.to_ascii_lowercase().ends_with(".localhost")
        || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// 사용자가 입력한 서버 주소를 확인하고 정리한다.
///
/// 경로가 없으면 종류별 기본 경로(`/v1` 등)를 붙이고, 요청 경로까지 붙여 넣은 경우에는 떼어 낸다.
pub fn normalize_base_url(kind: ProviderKind, input: &str, lang: Lang) -> Result<String, String> {
    let invalid = || {
        lang.t(
            "API 서버 주소는 http:// 또는 https:// 로 시작하는 주소여야 합니다.",
            "The API server address must start with http:// or https://.",
        )
        .to_string()
    };
    let trimmed = input.trim();
    let uri: Uri = trimmed.parse().map_err(|_| invalid())?;
    let (Some("http" | "https"), Some(authority)) = (uri.scheme_str(), uri.authority()) else {
        return Err(invalid());
    };
    // 주소에 넣은 아이디·비밀번호와 쿼리는 목록 화면과 오류 메시지에 그대로 노출되므로 받지 않는다
    if authority.as_str().contains('@') || uri.query().is_some() || trimmed.contains('#') {
        return Err(lang
            .t(
                "API 서버 주소에 계정 정보나 ? 뒤의 값을 넣을 수 없습니다. 키는 API 키 칸에 입력하세요.",
                "The address cannot contain credentials or a query. Enter the key in the API key field.",
            )
            .to_string());
    }
    let mut path = uri.path().trim_end_matches('/');
    // 문서의 예제 주소를 그대로 붙여 넣는 경우가 많다
    for endpoint in ["/chat/completions", "/responses", "/messages", "/models"] {
        path = path.strip_suffix(endpoint).unwrap_or(path);
    }
    let default_uri: Uri = kind.default_base_url().parse().map_err(|_| invalid())?;
    let path = if path.is_empty() { default_uri.path() } else { path };
    Ok(format!("{}://{authority}{path}", uri.scheme_str().unwrap_or("https")))
}

/// 모델이 요청한 민감한 작업(파일 열기·수정·저장 등)의 허용 방식
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    /// 사용자 확인 없이 모두 허용
    AllowAll,
    /// 작업마다 사용자에게 확인을 받고 응답할 때까지 기다린다. 알 수 없는 값도 이쪽으로 읽는다
    #[default]
    #[serde(other)]
    Manual,
}

impl Permission {
    /// 설정 파일과 선택 상자에서 쓰는 ID
    pub fn id(self) -> &'static str {
        match self {
            Self::AllowAll => "allow-all",
            Self::Manual => "manual",
        }
    }

    /// ID 로 찾는다. 알 수 없으면 안전한 쪽인 수동으로 본다.
    pub fn from_id(id: &str) -> Self {
        if id == Self::AllowAll.id() { Self::AllowAll } else { Self::Manual }
    }
}

/// 플러그인 설정
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// 등록된 공급자 (등록 순서)
    pub providers: Vec<Provider>,
    /// 사이드바에서 고른 공급자 ID
    pub selected_provider: String,
    /// 공급자별로 마지막에 고른 모델
    pub selected_models: BTreeMap<String, String>,
    /// 추론 수준 (빈 문자열은 모델 기본값)
    pub effort: String,
    /// 에디터 도구 사용 여부
    pub tools_enabled: bool,
    /// 현재 문서 첨부 여부
    pub attach_document: bool,
    /// 민감한 작업의 허용 방식
    pub permission: Permission,
}

/// 설정 파일 형식
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSettings {
    version: u32,
    providers: Vec<StoredProvider>,
    #[serde(default)]
    selected_provider: String,
    #[serde(default)]
    selected_models: BTreeMap<String, String>,
    #[serde(default)]
    effort: String,
    #[serde(default = "enabled")]
    tools_enabled: bool,
    #[serde(default)]
    attach_document: bool,
    #[serde(default)]
    permission: Permission,
}

/// 설정 파일의 공급자 형식
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredProvider {
    id: String,
    kind: ProviderKind,
    name: String,
    base_url: String,
    protocol: Protocol,
    #[serde(default)]
    api_key: Option<StoredSecret>,
    #[serde(default)]
    extra_models: Vec<String>,
    #[serde(default)]
    models: Vec<ModelInfo>,
}

/// serde 기본값: 사용
fn enabled() -> bool {
    true
}

impl Settings {
    /// 처음 실행할 때의 설정
    pub fn initial() -> Self {
        Settings { tools_enabled: true, ..Default::default() }
    }

    /// 설정 파일을 읽는다. 없으면 초기값을 돌려준다.
    ///
    /// 파일이 손상되었으면 덮어써서 잃지 않도록 이름을 바꿔 두고, 초기값과 함께 이유를 돌려준다.
    pub fn load(dir: &Path) -> (Self, Option<String>) {
        let path = dir.join(SETTINGS_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Self::initial(), None),
            Err(e) => return (Self::initial(), Some(format!("{}: {e}", path.display()))),
        };
        match serde_json::from_str::<StoredSettings>(&text) {
            Ok(stored) => (Self::from_stored(stored), None),
            Err(e) => {
                let backup = path.with_extension("json.broken");
                let _ = std::fs::rename(&path, &backup);
                (Self::initial(), Some(format!("{e} → {}", backup.display())))
            }
        }
    }

    /// 파일 형식에서 변환한다. 풀지 못한 키는 비워 두고 표시한다.
    fn from_stored(stored: StoredSettings) -> Self {
        let providers = stored
            .providers
            .into_iter()
            .map(|p| {
                let key = p.api_key.as_ref().map(secret::open);
                Provider {
                    id: p.id,
                    kind: p.kind,
                    name: p.name,
                    base_url: p.base_url,
                    protocol: p.protocol,
                    key_unreadable: matches!(key, Some(Err(_))),
                    api_key: key.and_then(Result::ok).unwrap_or_default(),
                    extra_models: p.extra_models,
                    models: p.models,
                }
            })
            .collect();
        Settings {
            providers,
            selected_provider: stored.selected_provider,
            selected_models: stored.selected_models,
            effort: stored.effort,
            tools_enabled: stored.tools_enabled,
            attach_document: stored.attach_document,
            permission: stored.permission,
        }
    }

    /// 설정 파일을 원자적으로 저장한다.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let mut providers = Vec::with_capacity(self.providers.len());
        for p in &self.providers {
            providers.push(StoredProvider {
                id: p.id.clone(),
                kind: p.kind,
                name: p.name.clone(),
                base_url: p.base_url.clone(),
                protocol: p.protocol,
                api_key: secret::seal(&p.api_key)?,
                extra_models: p.extra_models.clone(),
                models: p.models.clone(),
            });
        }
        let stored = StoredSettings {
            version: 1,
            providers,
            selected_provider: self.selected_provider.clone(),
            selected_models: self.selected_models.clone(),
            effort: self.effort.clone(),
            tools_enabled: self.tools_enabled,
            attach_document: self.attach_document,
            permission: self.permission,
        };
        let text = serde_json::to_string_pretty(&stored).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        write_private(&dir.join(SETTINGS_FILE), &text).map_err(|e| format!("{}: {e}", dir.display()))
    }

    /// 선택된 공급자
    pub fn current_provider(&self) -> Option<&Provider> {
        self.providers.iter().find(|p| p.id == self.selected_provider).or_else(|| self.providers.first())
    }

    /// ID 로 공급자를 찾는다.
    pub fn provider_mut(&mut self, id: &str) -> Option<&mut Provider> {
        self.providers.iter_mut().find(|p| p.id == id)
    }

    /// 공급자에서 마지막으로 고른 모델. 고른 적이 없거나 사라졌으면 첫 모델.
    pub fn model_for(&self, provider: &Provider) -> Option<String> {
        let models = provider.all_models();
        self.selected_models
            .get(&provider.id)
            .filter(|id| models.iter().any(|m| &m.id == *id))
            .cloned()
            .or_else(|| models.first().map(|m| m.id.clone()))
    }

    /// 선택된 공급자에서 고른 모델
    pub fn current_model(&self) -> Option<String> {
        self.model_for(self.current_provider()?)
    }

    /// 겹치지 않는 새 공급자 ID
    pub fn next_provider_id(&self) -> String {
        (1..).map(|n| format!("p{n}")).find(|id| self.providers.iter().all(|p| &p.id != id)).unwrap_or_default()
    }
}

/// 소유자만 읽을 수 있는 임시 파일에 쓴 뒤 교체한다.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;

    let tmp: PathBuf = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&tmp)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 시험용 공급자
    fn provider(id: &str) -> Provider {
        Provider {
            id: id.into(),
            kind: ProviderKind::OpenAi,
            name: format!("시험 {id}"),
            base_url: "https://example.com/v1".into(),
            protocol: Protocol::Responses,
            api_key: "sk-secret-value".into(),
            key_unreadable: false,
            extra_models: vec!["custom".into()],
            models: vec![ModelInfo::from_id("a"), ModelInfo::from_id("custom")],
        }
    }

    #[test]
    fn settings_roundtrip_and_keep_broken_file() {
        let dir = std::env::temp_dir().join(format!("mdx_ai_settings_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(Settings::load(&dir).0 == Settings::initial());

        assert_eq!(Settings::initial().permission, Permission::Manual);
        let mut settings =
            Settings { effort: "high".into(), permission: Permission::AllowAll, ..Settings::initial() };
        settings.providers = vec![provider("p1"), provider("p2")];
        settings.selected_provider = "p2".into();
        settings.selected_models.insert("p2".into(), "a".into());
        settings.save(&dir).unwrap();
        settings.save(&dir).unwrap(); // 기존 파일 교체
        let (loaded, warning) = Settings::load(&dir);
        assert!(loaded == settings && warning.is_none());
        assert_eq!(loaded.current_model().as_deref(), Some("a"));
        assert_eq!(loaded.next_provider_id(), "p3");
        if cfg!(windows) {
            assert!(!std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap().contains("sk-secret"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(dir.join(SETTINGS_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }

        // 권한 값이 없거나 모르는 값이면 수동으로 읽는다
        let text = std::fs::read_to_string(dir.join(SETTINGS_FILE)).unwrap();
        for changed in [text.replace("\"allow-all\"", "\"future-mode\""), text.replace("\"permission\"", "\"old\"")] {
            assert_ne!(changed, text);
            std::fs::write(dir.join(SETTINGS_FILE), changed).unwrap();
            let (loaded, warning) = Settings::load(&dir);
            assert_eq!((loaded.permission, loaded.providers.len(), warning), (Permission::Manual, 2, None));
        }

        // 손상된 파일은 지우지 않고 옮겨 둔다
        std::fs::write(dir.join(SETTINGS_FILE), "{ broken").unwrap();
        let (loaded, warning) = Settings::load(&dir);
        assert!(loaded.providers.is_empty() && warning.is_some());
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.broken")).unwrap(), "{ broken");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base_url_is_normalized_and_rejects_credentials() {
        let norm = |kind, url| normalize_base_url(kind, url, Lang::Ko);
        assert_eq!(norm(ProviderKind::Ollama, " http://localhost:11434/ ").unwrap(), "http://localhost:11434/v1");
        assert_eq!(norm(ProviderKind::OpenAi, "https://api.openai.com/v1/").unwrap(), "https://api.openai.com/v1");
        assert_eq!(
            norm(ProviderKind::OpenCode, "https://opencode.ai").unwrap(),
            "https://opencode.ai/inference/openai/v1"
        );
        assert_eq!(
            norm(ProviderKind::OpenAi, "https://proxy.example/api/v2/chat/completions").unwrap(),
            "https://proxy.example/api/v2"
        );
        for bad in ["", "localhost:11434", "ftp://a/v1", "https://u:p@a/v1", "https://a/v1?key=x", "https://a/v1#x"] {
            assert!(norm(ProviderKind::OpenAi, bad).is_err(), "{bad}");
        }
        assert!(is_insecure_remote("http://192.168.0.9:11434/v1"));
        assert!(!is_insecure_remote("http://[::1]:1234/v1"));
        assert!(!is_insecure_remote("http://127.0.0.1:1234/v1"));
        assert!(!is_insecure_remote("https://api.openai.com/v1"));
        assert!(same_server("https://API.openai.com/v1", "https://api.openai.com:443/v2"));
        assert!(!same_server("https://api.openai.com/v1", "https://api.anthropic.com/v1"));
        assert!(!same_server("https://localhost/v1", "http://localhost/v1"));
    }

    #[test]
    fn manual_models_come_first_without_duplicates() {
        let ids: Vec<_> = provider("p1").all_models().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["custom", "a"]);
    }
}
