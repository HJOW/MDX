//! MDX 네이티브 플러그인 예제 (PLAN.md 21.5).
//!
//! 커맨드 실행, 우측 사이드바 화면, 작업 스레드에서 화면 갱신, 에디터 커맨드 호출을 보여 준다.

use std::sync::{Arc, Mutex};

use mdx_ext_api::sdk::{CommandResult, Host, InitContext, NativePlugin};
use mdx_ext_api::ui::{RenderContext, TextStyle, UiEvent, View, Widget};
use serde_json::{Value, json};

/// 글자 수를 셀 문서의 최대 크기
const MAX_DOCUMENT_BYTES: u64 = 4 * 1024 * 1024;

/// 예제 플러그인 상태
struct ExamplePlugin {
    /// 인사말 입력 값
    name: String,
    /// 작업 스레드가 센 글자 수
    counted: Arc<Mutex<Option<usize>>>,
    /// 에디터 커맨드로 조회한 탭 수
    tabs: Option<String>,
}

impl ExamplePlugin {
    /// 활성 문서의 전체 글자를 얻는다.
    fn document_text(host: &Host) -> Result<String, String> {
        host.active_document(Some(MAX_DOCUMENT_BYTES))?
            .ok_or("열린 문서가 없습니다")?
            .text
            .ok_or_else(|| "문서가 너무 큽니다".to_string())
    }
}

impl NativePlugin for ExamplePlugin {
    fn new(_init: InitContext, _host: &Host) -> Result<Self, String> {
        Ok(ExamplePlugin { name: String::new(), counted: Arc::default(), tabs: None })
    }

    fn execute_command(&mut self, host: &Host, id: &str, _args: Value) -> Result<Value, String> {
        match id {
            "mdx.example-native.count" => {
                let count = Self::document_text(host)?.chars().count();
                host.notify(&format!("글자 수: {count}"));
                Ok(json!({ "characters": count }))
            }
            _ => Err(format!("알 수 없는 커맨드: {id}")),
        }
    }

    fn render(&mut self, _host: &Host, _view_id: &str, _context: &RenderContext) -> View {
        let counted = *self.counted.lock().unwrap();
        let mut body = vec![
            Widget::styled("네이티브 플러그인 예제", TextStyle::Heading),
            Widget::text_input("name", &self.name, "이름"),
            Widget::row(vec![
                Widget::button("greet", "인사"),
                Widget::button("count", "글자 수 세기"),
                Widget::button("tabs", "열린 탭 조회"),
            ]),
        ];
        if let Some(count) = counted {
            body.push(Widget::label(format!("글자 수: {count}")));
        }
        if let Some(tabs) = &self.tabs {
            body.push(Widget::styled(tabs, TextStyle::Code));
        }
        View { body, ..Default::default() }
    }

    fn handle_event(&mut self, host: &Host, _view_id: &str, event: UiEvent) {
        match event {
            UiEvent::Text { value, .. } => self.name = value,
            UiEvent::Click { id } if id == "greet" => host.notify(&format!("안녕하세요, {}!", self.name)),
            UiEvent::Click { id } if id == "count" => match Self::document_text(host) {
                Ok(text) => {
                    // 오래 걸릴 수 있는 일은 스레드로 옮기고, 끝나면 화면 갱신만 요청한다
                    let (counted, handle) = (Arc::clone(&self.counted), host.handle());
                    std::thread::spawn(move || {
                        *counted.lock().unwrap() = Some(text.chars().count());
                        handle.request_update();
                    });
                }
                Err(message) => host.notify(&message),
            },
            UiEvent::Click { id } if id == "tabs" => {
                // 결과는 command_result 로 돌아온다
                let _ = host.request_command(1, "workbench.listTabs", json!({}));
            }
            _ => {}
        }
    }

    fn command_result(&mut self, _host: &Host, result: CommandResult) {
        self.tabs = Some(result.error.unwrap_or_else(|| result.value.to_string()));
    }
}

mdx_ext_api::export_native_plugin!(ExamplePlugin);
