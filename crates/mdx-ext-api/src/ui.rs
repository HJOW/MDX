//! 네이티브 플러그인의 선언형 화면 (PLAN.md 21.3).
//!
//! 플러그인은 [`View`] 로 화면 구성을 돌려주고, 본체가 egui 로 그린 뒤 사용자의 조작을 [`UiEvent`] 로 알려 준다.
//! 플러그인이 GUI 프레임워크를 링크하지 않으므로 파일이 작고, 본체의 테마·글꼴·한글 입력이 그대로 적용된다.

use serde::{Deserialize, Serialize};

/// 화면 하나 (우측 사이드바 또는 설정 탭)
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct View {
    /// 위쪽에 고정되는 부분 (사이드바 전용, 설정 탭에서는 본문 앞에 이어 그림)
    pub header: Vec<Widget>,
    /// 스크롤되는 본문
    pub body: Vec<Widget>,
    /// 아래쪽에 고정되는 부분 (사이드바 전용, 설정 탭에서는 본문 뒤에 이어 그림)
    pub footer: Vec<Widget>,
    /// 내용이 늘어나면 본문을 맨 아래로 따라가며 스크롤할지 여부 (사용자가 위로 올리면 멈춤)
    pub stick_to_bottom: bool,
}

/// 글자 모양
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TextStyle {
    /// 본문
    #[default]
    Normal,
    /// 제목
    Heading,
    /// 굵게
    Strong,
    /// 작고 흐리게 (보조 설명)
    Muted,
    /// 고정폭 + 배경 (코드)
    Code,
    /// 주의
    Warning,
    /// 오류
    Error,
    /// 이 버전이 모르는 모양 (본문으로 표시)
    #[serde(other)]
    Unknown,
}

/// 선택 상자 항목
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectOption {
    /// 이벤트로 돌려받을 값
    pub value: String,
    /// 표시 이름
    pub label: String,
}

impl SelectOption {
    /// 값과 표시 이름으로 만든다.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        SelectOption { value: value.into(), label: label.into() }
    }
}

/// 위젯. `id` 는 한 화면 안에서 겹치지 않아야 한다.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Widget {
    /// 글자 (선택·복사 가능, 폭에 맞춰 줄바꿈)
    Label {
        /// 내용
        text: String,
        /// 모양
        #[serde(default)]
        style: TextStyle,
    },
    /// Markdown 본문 (선택·복사 가능). 이미지는 불러오지 않고 주소만 표시한다
    Markdown {
        /// 원문
        text: String,
    },
    /// 버튼 → [`UiEvent::Click`]
    Button {
        /// 위젯 ID
        id: String,
        /// 표시 이름
        text: String,
        /// 사용 가능 여부
        #[serde(default = "enabled")]
        enabled: bool,
        /// 강조 색 여부
        #[serde(default)]
        primary: bool,
    },
    /// 글자 입력 → 바뀔 때마다 [`UiEvent::Text`], 입력 완료 키에 [`UiEvent::Submit`]
    ///
    /// 입력 완료 키는 한 줄이면 `Enter`, 여러 줄이면 `Ctrl+Enter` 이다.
    TextInput {
        /// 위젯 ID
        id: String,
        /// 현재 값
        value: String,
        /// 비어 있을 때 보이는 안내
        #[serde(default)]
        hint: String,
        /// 표시 줄 수 (2 이상이면 여러 줄 입력)
        #[serde(default)]
        rows: u32,
        /// 비밀 값 여부 (화면에 가려서 표시)
        #[serde(default)]
        password: bool,
        /// 사용 가능 여부
        #[serde(default = "enabled")]
        enabled: bool,
    },
    /// 선택 상자 → [`UiEvent::Select`]. 항목이 많으면 본체가 검색 칸을 함께 표시한다
    Select {
        /// 위젯 ID
        id: String,
        /// 앞에 붙는 이름 (비우면 생략)
        #[serde(default)]
        label: String,
        /// 선택된 항목의 값
        value: String,
        /// 항목 목록
        options: Vec<SelectOption>,
        /// 사용 가능 여부
        #[serde(default = "enabled")]
        enabled: bool,
    },
    /// 확인란 → [`UiEvent::Toggle`]
    Checkbox {
        /// 위젯 ID
        id: String,
        /// 표시 이름
        text: String,
        /// 체크 여부
        checked: bool,
        /// 사용 가능 여부
        #[serde(default = "enabled")]
        enabled: bool,
    },
    /// 가로로 배치 (폭이 모자라면 줄바꿈)
    Row {
        /// 하위 위젯
        children: Vec<Widget>,
    },
    /// 테두리로 묶기
    Group {
        /// 하위 위젯
        children: Vec<Widget>,
    },
    /// 접을 수 있는 영역
    Collapsible {
        /// 위젯 ID
        id: String,
        /// 제목
        title: String,
        /// 처음에 펼쳐 둘지 여부
        #[serde(default)]
        default_open: bool,
        /// 하위 위젯
        children: Vec<Widget>,
    },
    /// 구분선
    Separator,
    /// 세로 여백
    Space {
        /// 높이 (pt)
        height: f32,
    },
    /// 이 버전의 본체가 모르는 위젯 (표시하지 않음)
    #[serde(other)]
    Unknown,
}

/// serde 기본값: 사용 가능
fn enabled() -> bool {
    true
}

impl Widget {
    /// 본문 글자
    pub fn label(text: impl Into<String>) -> Self {
        Self::styled(text, TextStyle::Normal)
    }

    /// 모양을 지정한 글자
    pub fn styled(text: impl Into<String>, style: TextStyle) -> Self {
        Widget::Label { text: text.into(), style }
    }

    /// Markdown 본문
    pub fn markdown(text: impl Into<String>) -> Self {
        Widget::Markdown { text: text.into() }
    }

    /// 버튼
    pub fn button(id: impl Into<String>, text: impl Into<String>) -> Self {
        Widget::Button { id: id.into(), text: text.into(), enabled: true, primary: false }
    }

    /// 강조 버튼
    pub fn primary_button(id: impl Into<String>, text: impl Into<String>, enabled: bool) -> Self {
        Widget::Button { id: id.into(), text: text.into(), enabled, primary: true }
    }

    /// 한 줄 입력
    pub fn text_input(id: impl Into<String>, value: impl Into<String>, hint: impl Into<String>) -> Self {
        Widget::TextInput {
            id: id.into(),
            value: value.into(),
            hint: hint.into(),
            rows: 1,
            password: false,
            enabled: true,
        }
    }

    /// 선택 상자
    pub fn select(
        id: impl Into<String>,
        label: impl Into<String>,
        value: impl Into<String>,
        options: Vec<SelectOption>,
    ) -> Self {
        Widget::Select { id: id.into(), label: label.into(), value: value.into(), options, enabled: true }
    }

    /// 확인란
    pub fn checkbox(id: impl Into<String>, text: impl Into<String>, checked: bool) -> Self {
        Widget::Checkbox { id: id.into(), text: text.into(), checked, enabled: true }
    }

    /// 가로 배치
    pub fn row(children: Vec<Widget>) -> Self {
        Widget::Row { children }
    }

    /// 테두리 묶음
    pub fn group(children: Vec<Widget>) -> Self {
        Widget::Group { children }
    }
}

/// 사용자가 화면을 조작했을 때 본체가 보내는 이벤트
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum UiEvent {
    /// 버튼을 눌렀다
    Click {
        /// 위젯 ID
        id: String,
    },
    /// 입력 값이 바뀌었다
    Text {
        /// 위젯 ID
        id: String,
        /// 새 값
        value: String,
    },
    /// 입력 완료 키를 눌렀다
    Submit {
        /// 위젯 ID
        id: String,
    },
    /// 항목을 골랐다
    Select {
        /// 위젯 ID
        id: String,
        /// 고른 값
        value: String,
    },
    /// 확인란을 바꿨다
    Toggle {
        /// 위젯 ID
        id: String,
        /// 새 체크 여부
        checked: bool,
    },
}

/// 화면을 그릴 때 본체가 알려 주는 환경
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RenderContext {
    /// UI 언어 (`"ko"` | `"en"`)
    pub language: String,
    /// 어두운 테마 여부
    pub dark: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_roundtrips_and_ignores_unknown_widgets() {
        let view = View {
            body: vec![
                Widget::styled("제목", TextStyle::Heading),
                Widget::row(vec![Widget::button("ok", "확인"), Widget::Separator]),
            ],
            stick_to_bottom: true,
            ..Default::default()
        };
        let text = serde_json::to_string(&view).unwrap();
        assert_eq!(serde_json::from_str::<View>(&text).unwrap(), view);

        // 더 새로운 SDK 로 만든 플러그인이 모르는 위젯·모양을 보내도 나머지는 표시해야 한다
        let newer = r#"{"body":[{"type":"hologram","depth":3},{"type":"label","text":"a","style":"sparkle"}]}"#;
        let parsed: View = serde_json::from_str(newer).unwrap();
        assert_eq!(parsed.body[0], Widget::Unknown);
        assert_eq!(parsed.body[1], Widget::styled("a", TextStyle::Unknown));
    }
}
