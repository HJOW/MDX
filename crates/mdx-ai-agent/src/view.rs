//! 우측 사이드바와 설정 탭의 화면 구성 (PLAN.md 22.1, 22.3, 22.5).

use mdx_ext_api::ui::{SelectOption, TextStyle, View, Widget};

use crate::agent::{Agent, Block, ModelFetch, Status, ToolState};
use crate::lang::Lang;
use crate::provider::{Permission, Provider, ProviderKind, is_insecure_remote};

/// 도구 내용·결과를 화면에 보여 주는 최대 글자 수. 모델에는 전체가 전달된다.
const MAX_SHOWN_CHARS: usize = 4000;

/// 위젯 ID
pub mod ids {
    /// 프롬프트 입력창
    pub const PROMPT: &str = "prompt";
    /// 요청 버튼
    pub const SEND: &str = "send";
    /// 중지 버튼
    pub const STOP: &str = "stop";
    /// 새 대화 버튼
    pub const NEW: &str = "new";
    /// 공급자 선택
    pub const PROVIDER: &str = "provider";
    /// 모델 선택
    pub const MODEL: &str = "model";
    /// 추론 수준 선택
    pub const EFFORT: &str = "effort";
    /// 모델 목록 새로 고침 버튼
    pub const REFRESH: &str = "refresh";
    /// 현재 문서 첨부 확인란
    pub const ATTACH: &str = "attach";
    /// 에디터 도구 확인란
    pub const TOOLS: &str = "tools";
    /// 설정 열기 버튼
    pub const OPEN_SETTINGS: &str = "open-settings";
    /// 도구 승인 버튼 접두사 (뒤에 도구 번호)
    pub const APPROVE: &str = "approve:";
    /// 도구 거부 버튼 접두사 (뒤에 도구 번호)
    pub const DENY: &str = "deny:";
    /// 답변 복사 버튼 접두사 (뒤에 대화 조각 번호)
    pub const COPY: &str = "copy:";

    /// 권한 선택
    pub const PERMISSION: &str = "permission";
    /// 공급자 추가 버튼
    pub const ADD: &str = "add";
    /// 공급자 수정 버튼 접두사 (뒤에 공급자 ID)
    pub const EDIT: &str = "edit:";
    /// 공급자 삭제 버튼 접두사
    pub const DELETE: &str = "delete:";
    /// 공급자 삭제 확정 버튼 접두사
    pub const DELETE_CONFIRM: &str = "delete-confirm:";
    /// 공급자 삭제 취소 버튼
    pub const DELETE_CANCEL: &str = "delete-cancel";
    /// 연결 확인 버튼 접두사
    pub const TEST: &str = "test:";
    /// 입력란: 종류
    pub const FORM_KIND: &str = "form-kind";
    /// 입력란: 이름
    pub const FORM_NAME: &str = "form-name";
    /// 입력란: API 서버 주소
    pub const FORM_URL: &str = "form-url";
    /// 입력란: API 키
    pub const FORM_KEY: &str = "form-key";
    /// 저장된 API 키 지우기 확인란
    pub const FORM_CLEAR_KEY: &str = "form-clear-key";
    /// 입력란: 요청 방식
    pub const FORM_PROTOCOL: &str = "form-protocol";
    /// 입력란: 직접 입력한 모델
    pub const FORM_MODELS: &str = "form-models";
    /// 저장 버튼
    pub const FORM_SAVE: &str = "form-save";
    /// 취소 버튼
    pub const FORM_CANCEL: &str = "form-cancel";
}

/// 공급자 추가·수정 입력 상태
#[derive(Clone, Debug)]
pub struct ProviderForm {
    /// 수정 중인 공급자 ID (추가하는 중이면 없음)
    pub editing: Option<String>,
    /// 종류
    pub kind: ProviderKind,
    /// 이름
    pub name: String,
    /// API 서버 주소
    pub base_url: String,
    /// 새로 입력한 API 키 (비우면 저장된 키 유지)
    pub api_key: String,
    /// 저장된 키가 있는지 여부
    pub has_key: bool,
    /// 저장된 키를 지울지 여부
    pub clear_key: bool,
    /// 요청 방식 ID
    pub protocol: String,
    /// 직접 입력한 모델 (쉼표 구분)
    pub models: String,
    /// 저장하지 못한 이유
    pub error: Option<String>,
}

impl ProviderForm {
    /// 새 공급자 입력란
    pub fn new(kind: ProviderKind) -> Self {
        ProviderForm {
            editing: None,
            kind,
            name: kind.label().to_string(),
            base_url: kind.default_base_url().to_string(),
            api_key: String::new(),
            has_key: false,
            clear_key: false,
            protocol: kind.default_protocol().id().to_string(),
            models: String::new(),
            error: None,
        }
    }

    /// 등록된 공급자 수정 입력란. 저장된 키는 화면에 다시 보여 주지 않는다.
    pub fn edit(provider: &Provider) -> Self {
        ProviderForm {
            editing: Some(provider.id.clone()),
            kind: provider.kind,
            name: provider.name.clone(),
            base_url: provider.base_url.clone(),
            api_key: String::new(),
            has_key: !provider.api_key.is_empty(),
            clear_key: false,
            protocol: provider.protocol.id().to_string(),
            models: provider.extra_models.join(", "),
            error: None,
        }
    }

    /// 종류를 바꾼다. 사용자가 고치지 않은 기본값만 새 종류의 값으로 바꾼다.
    pub fn set_kind(&mut self, kind: ProviderKind) {
        if self.name.trim().is_empty() || self.name == self.kind.label() {
            self.name = kind.label().to_string();
        }
        if self.base_url.trim().is_empty() || self.base_url == self.kind.default_base_url() {
            self.base_url = kind.default_base_url().to_string();
        }
        self.protocol = kind.default_protocol().id().to_string();
        self.kind = kind;
    }
}

/// 길면 앞부분만 보여 주고 줄였다고 알린다.
fn shorten(text: &str, lang: Lang) -> String {
    match text.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((end, _)) => format!("{}\n… {}", &text[..end], lang.t("(이하 생략)", "(shortened)")),
        None => text.to_string(),
    }
}

/// 추론 수준 표시 이름
fn effort_label(effort: &str, lang: Lang) -> String {
    let name = match effort {
        "none" => lang.t("끔", "None"),
        "minimal" => lang.t("최소", "Minimal"),
        "low" => lang.t("낮음", "Low"),
        "medium" => lang.t("보통", "Medium"),
        "high" => lang.t("높음", "High"),
        "xhigh" => lang.t("매우 높음", "Extra high"),
        "max" => lang.t("최대", "Max"),
        other => return other.to_string(),
    };
    if lang == Lang::Ko { format!("{name} ({effort})") } else { name.to_string() }
}

/// 우측 사이드바 대화 화면
pub fn chat(agent: &Agent, prompt: &str, error: Option<&str>) -> View {
    let t = agent.lang;
    let status = agent.status();
    let mut view = View { stick_to_bottom: true, ..Default::default() };

    let mut header = vec![Widget::button(ids::NEW, t.t("새 대화", "New conversation"))];
    header.extend(match status {
        Status::Idle => None,
        Status::Streaming => Some(t.t("응답을 받는 중…", "Receiving a response…")),
        Status::Tools => Some(t.t("도구 실행 중…", "Running a tool…")),
        Status::Approval => Some(t.t("승인이 필요합니다", "Approval needed")),
    }
    .map(|text| Widget::styled(text, TextStyle::Muted)));
    if agent.settings.permission == Permission::AllowAll {
        // 확인 없이 파일이 바뀔 수 있는 상태임을 대화하면서도 알 수 있게 한다
        header.push(Widget::styled(t.t("권한: 모두 허용", "Permission: allow all"), TextStyle::Warning));
    }
    view.header = vec![Widget::row(header)];

    if agent.settings.providers.is_empty() {
        view.body = vec![
            Widget::label(t.t(
                "등록된 AI API 공급자가 없습니다. 설정에서 먼저 등록하세요.",
                "No AI API provider is registered. Add one in settings first.",
            )),
            Widget::button(ids::OPEN_SETTINGS, t.t("설정 열기", "Open settings")),
        ];
    } else if agent.blocks.is_empty() {
        view.body = vec![Widget::styled(
            t.t(
                "아래에 요청을 입력하세요. 「에디터 도구」를 켜면 AI 가 열린 문서를 읽고 수정하거나 터미널 명령을 실행할 수 있습니다. 먼저 확인을 받을지는 설정의 「권한」에서 정합니다.",
                "Enter a request below. With \"Editor tools\" on, the AI can read and edit open documents and run terminal commands. \"Permission\" in settings decides whether it asks first.",
            ),
            TextStyle::Muted,
        )];
    }
    for (index, block) in agent.blocks.iter().enumerate() {
        let streaming = status == Status::Streaming && index + 1 == agent.blocks.len();
        view.body.push(conversation_block(index, block, streaming, t));
    }
    view.footer = chat_footer(agent, prompt, error, status);
    view
}

/// 대화 한 조각
fn conversation_block(index: usize, block: &Block, streaming: bool, t: Lang) -> Widget {
    match block {
        Block::User { text, attachment } => {
            let mut children = vec![Widget::styled(t.t("나", "You"), TextStyle::Strong), Widget::label(text)];
            if let Some(name) = attachment {
                children.push(Widget::styled(format!("{}: {name}", t.t("첨부", "Attached")), TextStyle::Muted));
            }
            Widget::group(children)
        }
        Block::Assistant(text) => {
            let mut children = vec![Widget::styled("AI", TextStyle::Strong), Widget::markdown(text)];
            if !streaming {
                children.push(Widget::button(format!("{}{index}", ids::COPY), t.t("복사", "Copy")));
            }
            Widget::group(children)
        }
        Block::Reasoning(text) => Widget::Collapsible {
            id: format!("reasoning:{index}"),
            title: t.t("추론 내용", "Reasoning").to_string(),
            default_open: false,
            children: vec![Widget::styled(text, TextStyle::Muted)],
        },
        Block::Tool { id, title, detail, state, result } => tool_block(*id, title, detail, *state, result, t),
        Block::Notice { text, error } => {
            Widget::styled(text, if *error { TextStyle::Error } else { TextStyle::Muted })
        }
    }
}

/// 도구 실행 상태와 승인 버튼
fn tool_block(id: u64, title: &str, detail: &str, state: ToolState, result: &str, t: Lang) -> Widget {
    let status = match state {
        ToolState::Waiting => t.t("승인 대기", "Waiting for approval"),
        ToolState::Running => t.t("실행 중", "Running"),
        ToolState::Done => t.t("완료", "Done"),
        ToolState::Failed => t.t("실패", "Failed"),
        ToolState::Denied => t.t("거부함", "Declined"),
    };
    let heading = format!("⚙ {title} — {status}");
    if state == ToolState::Waiting {
        let mut children = vec![Widget::styled(heading, TextStyle::Strong)];
        if !detail.is_empty() {
            // 승인할 내용이 잘리면 확인할 수 없으므로 전체를 보여 준다
            children.push(Widget::styled(detail, TextStyle::Code));
        }
        children.push(Widget::row(vec![
            Widget::primary_button(format!("{}{id}", ids::APPROVE), t.t("승인", "Approve"), true),
            Widget::button(format!("{}{id}", ids::DENY), t.t("거부", "Decline")),
        ]));
        return Widget::group(children);
    }
    let mut children = Vec::new();
    for text in [detail, result] {
        if !text.is_empty() {
            children.push(Widget::styled(shorten(text, t), TextStyle::Code));
        }
    }
    if children.is_empty() {
        return Widget::styled(heading, TextStyle::Muted);
    }
    Widget::Collapsible { id: format!("tool:{id}"), title: heading, default_open: false, children }
}

/// 입력창과 선택 상자
fn chat_footer(agent: &Agent, prompt: &str, error: Option<&str>, status: Status) -> Vec<Widget> {
    let t = agent.lang;
    let settings = &agent.settings;
    let idle = status == Status::Idle;
    let provider = settings.current_provider();
    let model = settings.current_model().unwrap_or_default();

    let providers =
        settings.providers.iter().map(|p| SelectOption::new(&p.id, &p.name)).collect::<Vec<_>>();
    let models = provider
        .map(|p| p.all_models().iter().map(|m| SelectOption::new(&m.id, m.label())).collect::<Vec<_>>())
        .unwrap_or_default();
    // 모델이 지원하지 않는 수준이 저장되어 있으면 기본값으로 보이고 기본값으로 보낸다
    let efforts = provider.map(|p| p.efforts(&model)).unwrap_or_default();
    let effort = if efforts.contains(&settings.effort) { settings.effort.as_str() } else { "" };
    let mut effort_options = vec![SelectOption::new("", t.t("모델 기본값", "Model default"))];
    effort_options.extend(efforts.iter().map(|e| SelectOption::new(e, effort_label(e, t))));

    let select = |id: &str, label: &str, value: &str, options: Vec<SelectOption>| Widget::Select {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        enabled: idle && !options.is_empty(),
        options,
    };
    let fetch = provider.and_then(|p| agent.fetches.get(&p.id));
    let mut footer = Vec::new();
    if let Some(error) = error {
        footer.push(Widget::styled(error, TextStyle::Error));
    }
    footer.push(Widget::TextInput {
        id: ids::PROMPT.into(),
        value: prompt.into(),
        hint: t.t("요청을 입력하세요 (Ctrl+Enter 로 보내기)", "Enter a request (Ctrl+Enter to send)").into(),
        rows: 4,
        password: false,
        enabled: true,
    });
    footer.push(select(
        ids::PROVIDER,
        t.t("공급자", "Provider"),
        provider.map(|p| p.id.as_str()).unwrap_or_default(),
        providers,
    ));
    footer.push(select(ids::MODEL, t.t("모델", "Model"), &model, models));
    footer.push(select(ids::EFFORT, t.t("추론 수준", "Reasoning effort"), effort, effort_options));
    match fetch {
        Some(ModelFetch::Loading) => {
            footer.push(Widget::styled(t.t("모델 목록 조회 중…", "Loading models…"), TextStyle::Muted));
        }
        Some(ModelFetch::Failed(message)) => footer.push(Widget::styled(message, TextStyle::Error)),
        _ => {}
    }
    footer.push(Widget::row(vec![
        Widget::Checkbox {
            id: ids::ATTACH.into(),
            text: t.t("현재 문서 첨부", "Attach document").into(),
            checked: settings.attach_document,
            enabled: idle,
        },
        Widget::Checkbox {
            id: ids::TOOLS.into(),
            text: t.t("에디터 도구", "Editor tools").into(),
            checked: settings.tools_enabled,
            enabled: idle,
        },
    ]));
    footer.push(Widget::row(vec![
        if idle {
            Widget::primary_button(ids::SEND, t.t("요청", "Send"), !prompt.trim().is_empty() && provider.is_some())
        } else {
            Widget::button(ids::STOP, t.t("중지", "Stop"))
        },
        Widget::Button {
            id: ids::REFRESH.into(),
            text: t.t("모델 새로 고침", "Refresh models").into(),
            enabled: provider.is_some() && fetch != Some(&ModelFetch::Loading),
            primary: false,
        },
    ]));
    footer
}

/// 설정 탭: 공급자 목록과 추가·수정 입력란
pub fn settings(agent: &Agent, form: Option<&ProviderForm>, deleting: Option<&str>, error: Option<&str>) -> View {
    let t = agent.lang;
    let mut body = vec![
        Widget::styled(t.t("AI API 공급자", "AI API providers"), TextStyle::Heading),
        Widget::styled(
            t.t(
                "요청을 보내면 프롬프트, 첨부한 문서, 도구 실행 결과가 선택한 공급자의 서버로 전송됩니다.",
                "When you send a request, the prompt, attached documents and tool results go to the selected provider's server.",
            ),
            TextStyle::Muted,
        ),
    ];
    if let Some(error) = error {
        body.push(Widget::styled(error, TextStyle::Error));
    }
    if agent.settings.providers.is_empty() && form.is_none() {
        body.push(Widget::label(t.t("등록된 공급자가 없습니다.", "No providers are registered.")));
    }
    for provider in &agent.settings.providers {
        // 수정 중인 항목은 목록 자리에서 바로 고친다
        body.push(match form {
            Some(form) if form.editing.as_deref() == Some(&provider.id) => provider_form(form, t),
            _ => provider_card(agent, provider, deleting == Some(&provider.id), form.is_none()),
        });
    }
    match form {
        Some(form) if form.editing.is_none() => body.push(provider_form(form, t)),
        Some(_) => {}
        None => body.push(Widget::button(ids::ADD, t.t("공급자 추가", "Add provider"))),
    }
    body.push(Widget::Space { height: 10.0 });
    body.extend(permission_settings(agent.settings.permission, t));
    View { body, ..Default::default() }
}

/// 민감한 작업의 허용 방식 선택
fn permission_settings(permission: Permission, t: Lang) -> Vec<Widget> {
    let options = vec![
        SelectOption::new(Permission::Manual.id(), t.t("수동", "Manual")),
        SelectOption::new(Permission::AllowAll.id(), t.t("모두 허용", "Allow all")),
    ];
    let explanation = match permission {
        Permission::Manual => Widget::styled(
            t.t(
                "파일 열기·수정·저장, 터미널 명령 실행 같은 민감한 작업마다 우측 사이드바에서 확인을 받고, 응답할 때까지 기다립니다.",
                "Asks in the right sidebar before each sensitive action, such as opening, editing or saving files or running terminal commands, and waits for your answer.",
            ),
            TextStyle::Muted,
        ),
        Permission::AllowAll => Widget::styled(
            t.t(
                "AI 가 확인 없이 파일을 바꾸고 터미널 명령을 실행합니다. 명령은 이 PC 에서 사용자와 같은 권한으로 실행되며, 문서 안에 숨은 지시를 따를 수도 있습니다. 신뢰하는 작업에만 사용하세요.",
                "The AI changes files and runs terminal commands without asking. Commands run on this PC with your permissions, and the AI may follow instructions hidden in documents. Use this only for work you trust.",
            ),
            TextStyle::Warning,
        ),
    };
    vec![
        Widget::styled(t.t("권한", "Permission"), TextStyle::Heading),
        Widget::select(ids::PERMISSION, "", permission.id(), options),
        explanation,
    ]
}

/// 등록된 공급자 한 개
fn provider_card(agent: &Agent, provider: &Provider, deleting: bool, enabled: bool) -> Widget {
    let t = agent.lang;
    let key = if provider.key_unreadable {
        t.t("읽을 수 없음 — 다시 입력하세요", "unreadable — enter it again")
    } else if provider.api_key.is_empty() {
        t.t("없음", "none")
    } else {
        t.t("저장됨", "saved")
    };
    let title = match provider.kind.label() {
        kind if kind == provider.name => kind.to_string(),
        kind => format!("{} ({kind})", provider.name),
    };
    let mut children = vec![
        Widget::styled(title, TextStyle::Strong),
        Widget::styled(
            format!(
                "{}\n{}: {key} · {}: {} · {}: {}",
                provider.base_url,
                t.t("API 키", "API key"),
                t.t("요청 방식", "API format"),
                provider.protocol.label(),
                t.t("모델", "Models"),
                provider.all_models().len(),
            ),
            TextStyle::Muted,
        ),
    ];
    if provider.sends_key_in_clear() {
        children.push(clear_text_warning(t));
    }
    let loading = match agent.fetches.get(&provider.id) {
        Some(ModelFetch::Loading) => {
            children.push(Widget::styled(t.t("연결 확인 중…", "Checking the connection…"), TextStyle::Muted));
            true
        }
        Some(ModelFetch::Loaded(count)) => {
            let text = match t {
                Lang::Ko => format!("연결되었습니다. 모델 {count}개를 찾았습니다."),
                Lang::En => format!("Connected. Found {count} models."),
            };
            children.push(Widget::label(text));
            false
        }
        Some(ModelFetch::Failed(message)) => {
            children.push(Widget::styled(message, TextStyle::Error));
            false
        }
        None => false,
    };
    let button = |prefix: &str, text: &str, enabled: bool| Widget::Button {
        id: format!("{prefix}{}", provider.id),
        text: text.into(),
        enabled,
        primary: false,
    };
    if deleting {
        children.push(Widget::styled(
            t.t("이 공급자와 저장된 API 키를 삭제할까요?", "Delete this provider and its saved API key?"),
            TextStyle::Warning,
        ));
        children.push(Widget::row(vec![
            button(ids::DELETE_CONFIRM, t.t("삭제", "Delete"), true),
            Widget::button(ids::DELETE_CANCEL, t.t("취소", "Cancel")),
        ]));
    } else {
        children.push(Widget::row(vec![
            button(ids::EDIT, t.t("수정", "Edit"), enabled),
            button(ids::DELETE, t.t("삭제", "Delete"), enabled),
            button(ids::TEST, t.t("연결 확인", "Test connection"), enabled && !loading),
        ]));
    }
    Widget::group(children)
}

/// 암호화되지 않은 연결 경고
fn clear_text_warning(t: Lang) -> Widget {
    Widget::styled(
        t.t(
            "암호화되지 않은 http 주소입니다. API 키와 대화 내용을 같은 네트워크의 다른 사람이 볼 수 있습니다.",
            "This http address is not encrypted. Others on the network can read the API key and the conversation.",
        ),
        TextStyle::Warning,
    )
}

/// 공급자 추가·수정 입력란
fn provider_form(form: &ProviderForm, t: Lang) -> Widget {
    let title = match form.editing {
        Some(_) => t.t("공급자 수정", "Edit provider"),
        None => t.t("공급자 추가", "Add provider"),
    };
    let kinds = ProviderKind::ALL.iter().map(|k| SelectOption::new(k.id(), k.label())).collect();
    let field = |text: &str| Widget::styled(text, TextStyle::Muted);
    let key_hint = if form.has_key {
        t.t("저장됨 (바꾸려면 새 키 입력)", "Saved (enter a new key to replace it)")
    } else if form.kind.needs_key() {
        t.t("API 키", "API key")
    } else {
        t.t("선택 사항 (서버에서 인증을 켠 경우)", "Optional (if the server requires it)")
    };
    let mut children = vec![
        Widget::styled(title, TextStyle::Strong),
        Widget::select(ids::FORM_KIND, t.t("종류", "Type"), form.kind.id(), kinds),
        field(t.t("이름", "Name")),
        Widget::text_input(ids::FORM_NAME, &form.name, form.kind.label()),
        field(t.t("API 서버 주소", "API server address")),
        Widget::text_input(ids::FORM_URL, &form.base_url, form.kind.default_base_url()),
        field(t.t("API 키", "API key")),
        Widget::TextInput {
            id: ids::FORM_KEY.into(),
            value: form.api_key.clone(),
            hint: key_hint.into(),
            rows: 1,
            password: true,
            enabled: !form.clear_key,
        },
    ];
    if form.has_key {
        children.push(Widget::checkbox(
            ids::FORM_CLEAR_KEY,
            t.t("저장된 API 키 지우기", "Remove the saved API key"),
            form.clear_key,
        ));
    }
    if (form.has_key || !form.api_key.is_empty()) && is_insecure_remote(form.base_url.trim()) {
        children.push(clear_text_warning(t));
    }
    if form.kind.protocols().len() > 1 {
        let options = form.kind.protocols().iter().map(|p| SelectOption::new(p.id(), p.label())).collect();
        children.push(Widget::select(ids::FORM_PROTOCOL, t.t("요청 방식", "API format"), &form.protocol, options));
    }
    children.push(field(t.t(
        "모델 ID 직접 추가 (쉼표로 구분, 서버 목록에 없을 때만)",
        "Extra model IDs (comma separated, only if missing from the server's list)",
    )));
    children.push(Widget::text_input(ids::FORM_MODELS, &form.models, ""));
    if let Some(error) = &form.error {
        children.push(Widget::styled(error, TextStyle::Error));
    }
    children.push(Widget::row(vec![
        Widget::primary_button(ids::FORM_SAVE, t.t("저장", "Save"), true),
        Widget::button(ids::FORM_CANCEL, t.t("취소", "Cancel")),
    ]));
    Widget::group(children)
}
