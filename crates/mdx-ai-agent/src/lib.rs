//! # mdx-ai-agent
//!
//! MDX 에 번들되는 AI Agent 플러그인 (PLAN.md Phase 22).
//!
//! 본체는 이 크레이트를 모르고, `extensions/ai-agent/` 폴더의 매니페스트와 DLL/SO 를 런타임에 로드한다. 폴더를
//! 지우면 우측 사이드바와 설정 탭이 사라질 뿐 다른 기능에는 영향이 없다.
//!
//! - [`provider`]: 공급자 등록 정보와 설정 파일, [`secret`]: API 키 보관
//! - [`http`], [`sse`], [`protocol`]: 서버 통신과 요청 방식별 변환
//! - [`agent`]: 대화 진행과 도구 실행, [`tools`]: 모델이 쓸 수 있는 도구, [`shell`]: 터미널 명령 실행
//! - [`view`]: 화면 구성

pub mod agent;
pub mod http;
pub mod lang;
pub mod protocol;
pub mod provider;
pub mod secret;
pub mod shell;
pub mod sse;
pub mod tools;
pub mod view;

use mdx_ext_api::sdk::{CommandResult, Host, InitContext, NativePlugin};
use mdx_ext_api::ui::{RenderContext, UiEvent, View};
use serde_json::{Value, json};

use crate::agent::{Agent, Block, Overrides};
use crate::lang::Lang;
use crate::provider::{Permission, Provider, ProviderKind, normalize_base_url, same_server};
use crate::view::{ProviderForm, ids};

/// 우측 사이드바 화면 ID (extension.toml 과 같아야 함)
pub const CHAT_VIEW: &str = "mdx.ai-agent.chat";

/// 설정 탭 화면 ID (extension.toml 과 같아야 함)
pub const SETTINGS_VIEW: &str = "mdx.ai-agent.settings";

/// AI Agent 플러그인
pub struct AiAgentPlugin {
    agent: Agent,
    /// 프롬프트 입력창의 글
    prompt: String,
    /// 요청을 보내지 못한 이유
    chat_error: Option<String>,
    /// 공급자 추가·수정 입력란 (열려 있을 때만)
    form: Option<ProviderForm>,
    /// 삭제 확인을 기다리는 공급자 ID
    deleting: Option<String>,
    /// 설정을 저장하지 못한 이유
    settings_error: Option<String>,
}

impl NativePlugin for AiAgentPlugin {
    fn new(init: InitContext, host: &Host) -> Result<Self, String> {
        Ok(AiAgentPlugin {
            agent: Agent::new(init.data_dir, host.handle()),
            prompt: String::new(),
            chat_error: None,
            form: None,
            deleting: None,
            settings_error: None,
        })
    }

    fn execute_command(&mut self, host: &Host, id: &str, args: Value) -> Result<Value, String> {
        match id {
            "mdx.ai-agent.ask" => self.ask(host, &args),
            "mdx.ai-agent.conversation" => Ok(self.agent.conversation_json()),
            "mdx.ai-agent.providers" => Ok(self.agent.providers_json()),
            "mdx.ai-agent.stop" => {
                self.agent.stop();
                Ok(json!({ "status": self.agent.status().id() }))
            }
            "mdx.ai-agent.newConversation" => {
                self.agent.new_conversation();
                Ok(json!({ "ok": true }))
            }
            _ => Err(format!("알 수 없는 커맨드: {id}")),
        }
    }

    fn render(&mut self, _host: &Host, view_id: &str, context: &RenderContext) -> View {
        self.agent.lang = Lang::from_code(&context.language);
        match view_id {
            CHAT_VIEW => view::chat(&self.agent, &self.prompt, self.chat_error.as_deref()),
            SETTINGS_VIEW => view::settings(
                &self.agent,
                self.form.as_ref(),
                self.deleting.as_deref(),
                self.settings_error.as_deref(),
            ),
            _ => View::default(),
        }
    }

    fn handle_event(&mut self, host: &Host, view_id: &str, event: UiEvent) {
        match view_id {
            CHAT_VIEW => self.chat_event(host, event),
            SETTINGS_VIEW => self.settings_event(host, event),
            _ => {}
        }
    }

    fn tick(&mut self, host: &Host) {
        self.agent.tick(host);
    }

    fn command_result(&mut self, host: &Host, result: CommandResult) {
        self.agent.command_result(host, result);
    }
}

impl AiAgentPlugin {
    /// `mdx.ai-agent.ask` 커맨드
    fn ask(&mut self, host: &Host, args: &Value) -> Result<Value, String> {
        let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::to_string);
        let Some(prompt) = text("prompt") else {
            // 커맨드 팔레트에서 인자 없이 실행한 경우
            host.request_command(0, "view.toggleRightSidebar", json!({ "open": true }))?;
            return Ok(json!({ "opened": true }));
        };
        let overrides = Overrides {
            provider: text("provider"),
            model: text("model"),
            effort: text("effort"),
            attach_document: args.get("attachDocument").and_then(Value::as_bool),
        };
        self.agent.start(host, &prompt, overrides)?;
        Ok(json!({ "started": true, "status": self.agent.status().id() }))
    }

    /// 입력창의 프롬프트를 보낸다. 실패하면 입력한 글을 남겨 둔다.
    fn send(&mut self, host: &Host) {
        let prompt = self.prompt.clone();
        match self.agent.start(host, &prompt, Overrides::default()) {
            Ok(()) => {
                self.prompt.clear();
                self.chat_error = None;
            }
            Err(message) => self.chat_error = Some(message),
        }
    }

    /// 대화 화면 입력을 처리한다.
    fn chat_event(&mut self, host: &Host, event: UiEvent) {
        match event {
            UiEvent::Text { id, value } if id == ids::PROMPT => self.prompt = value,
            UiEvent::Submit { id } if id == ids::PROMPT => self.send(host),
            UiEvent::Select { id, value } => self.select(&id, value),
            UiEvent::Toggle { id, checked } => {
                match id.as_str() {
                    ids::ATTACH => self.agent.settings.attach_document = checked,
                    ids::TOOLS => self.agent.settings.tools_enabled = checked,
                    _ => return,
                }
                self.agent.save_settings_or_notice();
            }
            UiEvent::Click { id } => self.chat_click(host, &id),
            _ => {}
        }
    }

    /// 공급자·모델·추론 수준을 고른다.
    fn select(&mut self, id: &str, value: String) {
        let settings = &mut self.agent.settings;
        match id {
            ids::PROVIDER => {
                settings.selected_provider = value.clone();
                let empty = settings.current_provider().is_some_and(|p| p.models.is_empty());
                if empty && !self.agent.fetches.contains_key(&value) {
                    self.agent.fetch_models(&value);
                }
            }
            ids::MODEL => {
                if let Some(provider) = settings.current_provider().map(|p| p.id.clone()) {
                    settings.selected_models.insert(provider, value);
                }
            }
            ids::EFFORT => settings.effort = value,
            _ => return,
        }
        self.chat_error = None;
        self.agent.save_settings_or_notice();
    }

    /// 대화 화면 버튼을 처리한다.
    fn chat_click(&mut self, host: &Host, id: &str) {
        match id {
            ids::SEND => self.send(host),
            ids::STOP => self.agent.stop(),
            ids::NEW => {
                self.agent.new_conversation();
                self.chat_error = None;
            }
            ids::REFRESH => {
                if let Some(provider) = self.agent.settings.current_provider().map(|p| p.id.clone()) {
                    self.agent.fetch_models(&provider);
                }
            }
            ids::OPEN_SETTINGS => {
                let _ = host.request_command(0, "view.settings", json!({ "tab": SETTINGS_VIEW }));
            }
            _ => {
                // 뒤에 번호가 붙는 버튼
                let numbered = |prefix: &str| id.strip_prefix(prefix).and_then(|n| n.parse::<u64>().ok());
                if let Some(tool) = numbered(ids::APPROVE) {
                    self.agent.decide(host, tool, true);
                } else if let Some(tool) = numbered(ids::DENY) {
                    self.agent.decide(host, tool, false);
                } else if let Some(index) = numbered(ids::COPY)
                    && let Some(Block::Assistant(text)) = self.agent.blocks.get(index as usize)
                {
                    let _ = host.write_clipboard(text);
                }
            }
        }
    }

    /// 설정 탭 입력을 처리한다.
    fn settings_event(&mut self, host: &Host, event: UiEvent) {
        match event {
            UiEvent::Click { id } => self.settings_click(&id),
            UiEvent::Submit { .. } => self.save_form(),
            UiEvent::Text { id, value } => {
                let Some(form) = &mut self.form else { return };
                match id.as_str() {
                    ids::FORM_NAME => form.name = value,
                    ids::FORM_URL => form.base_url = value,
                    ids::FORM_KEY => form.api_key = value,
                    ids::FORM_MODELS => form.models = value,
                    _ => {}
                }
            }
            UiEvent::Select { id, value } if id == ids::PERMISSION => {
                self.settings_error = self.agent.set_permission(host, Permission::from_id(&value)).err();
            }
            UiEvent::Select { id, value } => {
                let Some(form) = &mut self.form else { return };
                match id.as_str() {
                    ids::FORM_KIND => {
                        if let Some(kind) = ProviderKind::from_id(&value) {
                            form.set_kind(kind);
                        }
                    }
                    ids::FORM_PROTOCOL => form.protocol = value,
                    _ => {}
                }
            }
            UiEvent::Toggle { id, checked } if id == ids::FORM_CLEAR_KEY => {
                if let Some(form) = &mut self.form {
                    form.clear_key = checked;
                    form.api_key.clear();
                }
            }
            UiEvent::Toggle { .. } => {}
        }
    }

    /// 설정 탭 버튼을 처리한다.
    fn settings_click(&mut self, id: &str) {
        match id {
            ids::ADD => self.form = Some(ProviderForm::new(ProviderKind::OpenCode)),
            ids::FORM_SAVE => self.save_form(),
            ids::FORM_CANCEL => self.form = None,
            ids::DELETE_CANCEL => self.deleting = None,
            _ => {
                if let Some(provider) = id.strip_prefix(ids::EDIT) {
                    let found = self.agent.settings.providers.iter().find(|p| p.id == provider);
                    self.form = found.map(ProviderForm::edit);
                    self.deleting = None;
                } else if let Some(provider) = id.strip_prefix(ids::DELETE_CONFIRM) {
                    self.delete_provider(provider);
                } else if let Some(provider) = id.strip_prefix(ids::DELETE) {
                    self.deleting = Some(provider.to_string());
                } else if let Some(provider) = id.strip_prefix(ids::TEST) {
                    self.agent.fetch_models(provider);
                }
            }
        }
    }

    /// 공급자를 삭제한다.
    fn delete_provider(&mut self, id: &str) {
        self.deleting = None;
        self.agent.settings.providers.retain(|p| p.id != id);
        self.agent.settings.selected_models.remove(id);
        self.agent.fetches.remove(id);
        self.settings_error = self.agent.save_settings().err();
    }

    /// 입력란의 내용을 확인하고 공급자를 추가하거나 수정한다.
    fn save_form(&mut self) {
        let Some(form) = &self.form else { return };
        match self.provider_from_form(form) {
            Ok(provider) => {
                let id = provider.id.clone();
                let settings = &mut self.agent.settings;
                match settings.provider_mut(&id) {
                    Some(existing) => *existing = provider,
                    None => {
                        // 새로 등록한 공급자를 바로 쓸 수 있게 고른다
                        settings.selected_provider = id.clone();
                        settings.providers.push(provider);
                    }
                }
                self.form = None;
                self.settings_error = self.agent.save_settings().err();
                self.agent.fetches.remove(&id);
                self.agent.fetch_models(&id);
            }
            Err(message) => {
                if let Some(form) = &mut self.form {
                    form.error = Some(message);
                }
            }
        }
    }

    /// 입력란의 내용을 공급자 정보로 바꾼다.
    fn provider_from_form(&self, form: &ProviderForm) -> Result<Provider, String> {
        let t = self.agent.lang;
        let existing =
            form.editing.as_ref().and_then(|id| self.agent.settings.providers.iter().find(|p| &p.id == id));
        let base_url = normalize_base_url(form.kind, &form.base_url, t)?;
        let name = match form.name.trim() {
            "" => form.kind.label().to_string(),
            name => name.to_string(),
        };
        // 이름으로도 공급자를 고르므로(커맨드) 겹치지 않게 한다
        if self.agent.settings.providers.iter().any(|p| p.name == name && Some(&p.id) != form.editing.as_ref()) {
            return Err(t.t("같은 이름의 공급자가 이미 있습니다.", "A provider with this name already exists.").into());
        }
        let new_key = form.api_key.trim();
        // 복사할 때 섞인 공백·줄바꿈·한글은 HTTP 헤더로 보낼 수 없다
        if !new_key.chars().all(|c| c.is_ascii_graphic()) {
            return Err(t
                .t("API 키에 사용할 수 없는 문자가 있습니다.", "The API key contains invalid characters.")
                .into());
        }
        let kept_key = existing.filter(|_| new_key.is_empty() && !form.clear_key);
        // 이전 서버의 키를 다른 서버로 보내지 않는다
        if kept_key.is_some_and(|p| !p.api_key.is_empty() && !same_server(&p.base_url, &base_url)) {
            return Err(t
                .t(
                    "서버가 바뀌었습니다. 이 서버의 API 키를 입력하거나 「저장된 API 키 지우기」를 선택하세요.",
                    "The server changed. Enter the API key for this server, or choose to remove the saved key.",
                )
                .into());
        }
        let protocols = form.kind.protocols();
        let protocol = protocols.iter().copied().find(|p| p.id() == form.protocol).unwrap_or(form.kind.default_protocol());
        let mut extra_models: Vec<String> = Vec::new();
        for model in form.models.split(',').map(str::trim).filter(|m| !m.is_empty()) {
            if !extra_models.iter().any(|m| m == model) {
                extra_models.push(model.to_string());
            }
        }
        Ok(Provider {
            id: existing.map_or_else(|| self.agent.settings.next_provider_id(), |p| p.id.clone()),
            kind: form.kind,
            name,
            protocol,
            api_key: kept_key.map_or_else(|| new_key.to_string(), |p| p.api_key.clone()),
            key_unreadable: kept_key.is_some_and(|p| p.key_unreadable),
            extra_models,
            // 서버가 바뀌었으면 이전 서버의 모델 목록은 쓸 수 없다
            models: existing.filter(|p| p.base_url == base_url).map(|p| p.models.clone()).unwrap_or_default(),
            base_url,
        })
    }
}

mdx_ext_api::export_native_plugin!(AiAgentPlugin);
