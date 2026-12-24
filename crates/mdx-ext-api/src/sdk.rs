//! Rust 네이티브 플러그인 SDK (PLAN.md 21.1).
//!
//! ```no_run
//! use mdx_ext_api::sdk::{Host, InitContext, NativePlugin};
//! use serde_json::{Value, json};
//!
//! struct Hello;
//!
//! impl NativePlugin for Hello {
//!     fn new(_init: InitContext, _host: &Host) -> Result<Self, String> {
//!         Ok(Hello)
//!     }
//!     fn execute_command(&mut self, host: &Host, _id: &str, _args: Value) -> Result<Value, String> {
//!         host.notify("안녕하세요");
//!         Ok(json!({ "ok": true }))
//!     }
//! }
//!
//! mdx_ext_api::export_native_plugin!(Hello);
//! # fn main() {}
//! ```

use core::ffi::c_void;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::native::{
    AbiBuffer, AbiStr, HostApi, NATIVE_ABI_VERSION, PluginApi, STATUS_ERROR, STATUS_OK, host_methods, plugin_methods,
};
use crate::theme::ThemeDefinition;
use crate::ui::{RenderContext, UiEvent, View};

/// 플러그인 초기화 정보
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitContext {
    /// 확장 ID
    pub extension_id: String,
    /// 확장 폴더 (매니페스트가 있는 곳, 읽기 전용으로 취급)
    pub extension_dir: PathBuf,
    /// 설정·데이터를 저장할 폴더. 처음에는 없을 수 있으므로 저장할 때 만든다
    pub data_dir: PathBuf,
    /// MDX 버전
    pub host_version: String,
}

/// 에디터 커맨드 정보
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandInfo {
    /// 커맨드 ID
    pub id: String,
    /// 표시 이름
    pub title: String,
    /// 설명
    #[serde(default)]
    pub description: String,
    /// 부작용 종류 (`"readOnly"` | `"mutating"` | `"destructive"`)
    pub kind: String,
    /// 인자 JSON Schema
    pub args_schema: Value,
}

/// [`Host::request_command`] 의 결과
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    /// 요청할 때 정한 번호
    pub request_id: u64,
    /// 성공 결과 (실패하면 `null`)
    #[serde(default)]
    pub value: Value,
    /// 실패 이유
    #[serde(default)]
    pub error: Option<String>,
}

/// 활성 문서 정보
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveDocument {
    /// 탭 ID (탭을 닫을 때까지 유지)
    pub tab_id: u64,
    /// 탭 제목
    pub title: String,
    /// 파일 경로 (저장하지 않은 새 문서는 없음)
    pub path: Option<String>,
    /// 언어 ID
    pub language: String,
    /// 전체 바이트 수
    pub bytes: u64,
    /// 선택한 글자의 바이트 수. 글자를 요청하지 않았거나 선택 영역이 없으면 0
    #[serde(default)]
    pub selection_bytes: u64,
    /// 선택한 글자. 요청하지 않았거나 선택 영역이 없거나 최대 크기를 넘으면 없음
    #[serde(default)]
    pub selection: Option<String>,
    /// 문서 전체 글자. 요청하지 않았거나 최대 크기를 넘으면 없음
    #[serde(default)]
    pub text: Option<String>,
}

/// 모든 스레드에서 쓸 수 있는 본체 연결. 작업 스레드에서 화면 갱신을 요청할 때 쓴다.
#[derive(Clone, Copy)]
pub struct HostHandle {
    api: &'static HostApi,
}

impl HostHandle {
    /// 화면을 다시 그리고 [`NativePlugin::tick`] 을 호출해 달라고 요청한다.
    pub fn request_update(&self) {
        // SAFETY: 본체의 함수 표는 프로세스가 끝날 때까지 유효하고 스레드 안전하다
        unsafe { (self.api.request_update)(self.api.context) }
    }

    /// 로그를 남긴다. 비밀 값은 넣지 않는다.
    pub fn log(&self, message: &str) {
        // SAFETY: 위와 같음. 문자열은 호출이 끝날 때까지 유효하다
        unsafe { (self.api.log)(self.api.context, AbiStr::new(message)) }
    }
}

/// 본체가 플러그인을 호출하는 동안에만 쓸 수 있는 본체 기능. 다른 스레드로 옮길 수 없다.
pub struct Host {
    handle: HostHandle,
    /// `Send`/`Sync` 를 막는 표지 (호출 중인 스레드에서만 사용)
    _same_thread: PhantomData<*mut ()>,
}

impl Host {
    /// 작업 스레드로 넘길 수 있는 연결을 얻는다.
    pub fn handle(&self) -> HostHandle {
        self.handle
    }

    /// 본체 기능을 이름으로 호출한다 ([`host_methods`]).
    pub fn call(&self, method: &str, params: &Value) -> Result<Value, String> {
        let params = params.to_string();
        let api = self.handle.api;
        let mut out = AbiBuffer::EMPTY;
        // SAFETY: 빌린 문자열과 out 은 호출 동안 유효하고, 받은 버퍼는 복사한 뒤 본체에 한 번만 돌려준다
        let (status, text) = unsafe {
            let status = (api.call)(api.context, AbiStr::new(method), AbiStr::new(&params), &mut out);
            let text = out.copy_to_string();
            (api.free_buffer)(out);
            (status, text)
        };
        if status != STATUS_OK {
            return Err(text);
        }
        serde_json::from_str(&text).map_err(|e| format!("본체 응답 형식 오류: {e}"))
    }

    /// 본체 기능을 호출하고 결과를 지정한 형식으로 읽는다.
    fn call_as<T: DeserializeOwned>(&self, method: &str, params: &Value) -> Result<T, String> {
        serde_json::from_value(self.call(method, params)?).map_err(|e| format!("본체 응답 형식 오류: {e}"))
    }

    /// 상태 표시줄에 알림을 띄운다.
    pub fn notify(&self, message: &str) {
        let _ = self.call(host_methods::EDITOR_NOTIFY, &json!({ "message": message }));
    }

    /// 활성 문서 정보를 얻는다. `max_text_bytes` 를 주면 그 크기 이하인 문서 전체와 선택 영역의 글자도 함께 얻는다.
    pub fn active_document(&self, max_text_bytes: Option<u64>) -> Result<Option<ActiveDocument>, String> {
        let params = json!({ "includeText": max_text_bytes.is_some(), "maxBytes": max_text_bytes.unwrap_or(0) });
        self.call_as(host_methods::EDITOR_ACTIVE_DOCUMENT, &params)
    }

    /// 열린 작업 폴더의 경로를 얻는다.
    pub fn workspace_folder(&self) -> Result<Option<String>, String> {
        self.call_as(host_methods::EDITOR_WORKSPACE_FOLDER, &Value::Null)
    }

    /// 활성 문서의 바이트 범위를 바꾼다. (실행 취소 한 번으로 되돌릴 수 있음)
    pub fn replace_range(&self, start: u64, end: u64, text: &str) -> Result<(), String> {
        self.call(host_methods::EDITOR_REPLACE_RANGE, &json!({ "start": start, "end": end, "text": text })).map(|_| ())
    }

    /// 등록된 에디터 커맨드 목록을 얻는다.
    pub fn commands(&self) -> Result<Vec<CommandInfo>, String> {
        self.call_as(host_methods::COMMAND_LIST, &Value::Null)
    }

    /// 에디터 커맨드를 예약한다. 지금 호출이 끝난 뒤 실행되고 결과는 [`NativePlugin::command_result`] 로 온다.
    ///
    /// 본체는 추가 확인 없이 실행하므로, 문서나 파일을 바꾸는 커맨드는 플러그인이 먼저 사용자의 동의를 받아야 한다.
    pub fn request_command(&self, request_id: u64, command: &str, args: Value) -> Result<(), String> {
        self.call(host_methods::COMMAND_REQUEST, &json!({ "requestId": request_id, "command": command, "args": args }))
            .map(|_| ())
    }

    /// 클립보드에 글자를 쓴다.
    pub fn write_clipboard(&self, text: &str) -> Result<(), String> {
        self.call(host_methods::CLIPBOARD_WRITE, &json!({ "text": text })).map(|_| ())
    }

    /// 에디터의 현재 테마를 지정한 이름·ID(`"system"`, `"light"`, `"dark"` 또는 확장 테마 ID/이름)로 즉시 전환한다.
    pub fn set_theme(&self, theme: &str) -> Result<Value, String> {
        self.call(host_methods::EDITOR_SET_THEME, &json!({ "theme": theme }))
    }
}

/// 네이티브 플러그인이 구현하는 트레이트. 모든 함수는 본체의 UI 스레드에서 불리므로 오래 걸리는 일은 스레드로 옮긴다.
///
/// 플러그인을 끄면 값이 drop 된다. 라이브러리 자체는 프로세스가 끝날 때까지 메모리에 남으므로, 작업 스레드는
/// drop 에서 중지 신호만 보내고 기다리지 않아도 된다.
pub trait NativePlugin: Send + Sized + 'static {
    /// 플러그인을 만든다. 실패하면 설정 창의 확장 목록에 이유가 표시된다.
    ///
    /// 아직 초기화 중이므로 `host` 에서는 [`Host::handle`] 만 쓸 수 있다.
    fn new(init: InitContext, host: &Host) -> Result<Self, String>;

    /// 플러그인이 Rust 코드로 제공하는 커스텀 테마 목록을 돌려준다 (Phase 23.1).
    ///
    /// 플러그인이 로드될 때 호출되며, 반환된 테마들은 설정 창·보기 메뉴·`view.setTheme` 커맨드에서 선택할 수 있다.
    fn themes(&mut self) -> Vec<ThemeDefinition> {
        Vec::new()
    }

    /// 매니페스트에 선언한 커맨드를 실행한다. (메뉴·팔레트·단축키·MCP 공용)
    fn execute_command(&mut self, _host: &Host, id: &str, _args: Value) -> Result<Value, String> {
        Err(format!("구현되지 않은 커맨드: {id}"))
    }

    /// 화면을 구성한다. 이벤트를 처리했거나 [`HostHandle::request_update`] 를 호출한 뒤에만 다시 불린다.
    fn render(&mut self, _host: &Host, _view_id: &str, _context: &RenderContext) -> View {
        View::default()
    }

    /// 화면 입력을 처리한다.
    fn handle_event(&mut self, _host: &Host, _view_id: &str, _event: UiEvent) {}

    /// [`HostHandle::request_update`] 요청에 대한 응답으로 UI 스레드에서 불린다. 화면이 닫혀 있어도 불린다.
    fn tick(&mut self, _host: &Host) {}

    /// [`Host::request_command`] 의 결과를 받는다.
    fn command_result(&mut self, _host: &Host, _result: CommandResult) {}
}

/// 본체에 돌려주는 인스턴스 (플러그인 값 + 본체 연결)
struct Instance<P> {
    plugin: P,
    host: Host,
}

/// `command.execute` 인자
#[derive(Deserialize)]
struct ExecuteParams {
    id: String,
    #[serde(default)]
    args: Value,
}

/// `ui.render` 인자
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenderParams {
    view_id: String,
    #[serde(flatten)]
    context: RenderContext,
}

/// `ui.event` 인자
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EventParams {
    view_id: String,
    event: UiEvent,
}

/// 메시지 하나를 트레이트 함수로 연결한다.
fn dispatch<P: NativePlugin>(instance: &mut Instance<P>, method: &str, params: &str) -> Result<String, String> {
    fn parse<T: DeserializeOwned>(params: &str) -> Result<T, String> {
        serde_json::from_str(params).map_err(|e| format!("메시지 형식 오류: {e}"))
    }
    let Instance { plugin, host } = instance;
    match method {
        plugin_methods::COMMAND_EXECUTE => {
            let p: ExecuteParams = parse(params)?;
            plugin.execute_command(host, &p.id, p.args).map(|v| v.to_string())
        }
        plugin_methods::UI_RENDER => {
            let p: RenderParams = parse(params)?;
            serde_json::to_string(&plugin.render(host, &p.view_id, &p.context)).map_err(|e| e.to_string())
        }
        plugin_methods::UI_EVENT => {
            let p: EventParams = parse(params)?;
            plugin.handle_event(host, &p.view_id, p.event);
            Ok("null".into())
        }
        plugin_methods::TICK => {
            plugin.tick(host);
            Ok("null".into())
        }
        plugin_methods::COMMAND_RESULT => {
            plugin.command_result(host, parse(params)?);
            Ok("null".into())
        }
        plugin_methods::THEMES => serde_json::to_string(&plugin.themes()).map_err(|e| e.to_string()),
        // 더 새로운 본체가 보낸 모르는 메시지는 오류로 알리고 무시한다
        _ => Err(format!("지원하지 않는 메시지: {method}")),
    }
}

/// 결과를 `out` 에 쓰고 상태 코드를 돌려준다.
///
/// # Safety
/// `out` 은 null 이거나 쓸 수 있는 주소여야 한다.
unsafe fn write_result(out: *mut AbiBuffer, result: Result<String, String>) -> i32 {
    let (status, text) = match result {
        Ok(text) => (STATUS_OK, text),
        Err(text) => (STATUS_ERROR, text),
    };
    if !out.is_null() {
        // SAFETY: 호출자가 보장. 이전 값은 비어 있으므로 덮어써도 새는 메모리가 없다
        unsafe { out.write(AbiBuffer::from_string(text)) };
    }
    status
}

/// 패닉 내용을 오류 문자열로 바꾼다.
fn panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    let detail = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("알 수 없는 패닉");
    format!("플러그인 내부 오류: {detail}")
}

/// 메시지 처리 함수 ([`PluginApi::invoke`])
unsafe extern "C" fn invoke<P: NativePlugin>(
    instance: *mut c_void,
    method: AbiStr,
    params: AbiStr,
    out: *mut AbiBuffer,
) -> i32 {
    // 패닉이 C 경계를 넘으면 프로세스가 중단되므로 여기서 오류로 바꾼다
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: 본체는 init 이 준 instance 를 destroy 전까지, 한 번에 한 스레드에서만 넘긴다
        let instance = unsafe { &mut *instance.cast::<Instance<P>>() };
        // SAFETY: 본체가 호출 동안 유효한 문자열을 넘긴다
        let (method, params) = unsafe { (method.as_str(), params.as_str()) };
        match (method, params) {
            (Some(method), Some(params)) => dispatch(instance, method, params),
            _ => Err("메시지가 UTF-8 이 아닙니다".into()),
        }
    }));
    // SAFETY: 본체가 쓸 수 있는 out 을 넘긴다
    unsafe { write_result(out, result.unwrap_or_else(|payload| Err(panic_message(payload)))) }
}

/// 플러그인이 준 버퍼 해제 함수 ([`PluginApi::free_buffer`])
unsafe extern "C" fn free_buffer(buffer: AbiBuffer) {
    // SAFETY: 본체는 이 플러그인이 만든 버퍼를 한 번만 돌려준다
    unsafe { buffer.free() }
}

/// 인스턴스 제거 함수 ([`PluginApi::destroy`])
unsafe extern "C" fn destroy<P: NativePlugin>(instance: *mut c_void) {
    if !instance.is_null() {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            // SAFETY: init 에서 Box::into_raw 로 만든 값을 한 번만 되돌린다
            drop(unsafe { Box::from_raw(instance.cast::<Instance<P>>()) });
        }));
    }
}

/// [`export_native_plugin!`](crate::export_native_plugin) 이 부르는 초기화 구현. 직접 부르지 않는다.
///
/// # Safety
/// `host` 는 프로세스가 끝날 때까지 유효한 표, `out` 과 `error` 는 쓸 수 있는 주소여야 한다.
#[doc(hidden)]
pub unsafe fn init_plugin<P: NativePlugin>(
    host: *const HostApi,
    config: AbiStr,
    out: *mut PluginApi,
    error: *mut AbiBuffer,
) -> i32 {
    if host.is_null() || out.is_null() {
        return STATUS_ERROR;
    }
    // SAFETY: 위에서 null 을 확인했고 호출자가 유효성을 보장한다. 실패해도 본체가 오류 버퍼를 해제할 수 있게 먼저 채운다
    let api: &'static HostApi = unsafe {
        out.write(PluginApi { free_buffer: Some(free_buffer), ..PluginApi::EMPTY });
        &*host
    };
    let created = catch_unwind(AssertUnwindSafe(|| {
        if api.abi_version != NATIVE_ABI_VERSION {
            return Err(format!("ABI 버전이 다릅니다 (본체 {}, 플러그인 {NATIVE_ABI_VERSION})", api.abi_version));
        }
        // SAFETY: 본체가 호출 동안 유효한 문자열을 넘긴다
        let config = unsafe { config.as_str() }.ok_or("초기화 정보가 UTF-8 이 아닙니다")?;
        let init: InitContext = serde_json::from_str(config).map_err(|e| format!("초기화 정보 형식 오류: {e}"))?;
        let host = Host { handle: HostHandle { api }, _same_thread: PhantomData };
        let plugin = P::new(init, &host)?;
        Ok(Box::new(Instance { plugin, host }))
    }));
    match created.unwrap_or_else(|payload| Err(panic_message(payload))) {
        Ok(instance) => {
            // SAFETY: out 은 위에서 확인한 쓸 수 있는 주소다
            unsafe {
                out.write(PluginApi {
                    abi_version: NATIVE_ABI_VERSION,
                    struct_size: size_of::<PluginApi>() as u32,
                    instance: Box::into_raw(instance).cast(),
                    invoke: Some(invoke::<P>),
                    free_buffer: Some(free_buffer),
                    destroy: Some(destroy::<P>),
                });
            }
            STATUS_OK
        }
        // SAFETY: error 는 쓸 수 있는 주소이거나 null 이다
        Err(message) => unsafe { write_result(error, Err(message)) },
    }
}

/// [`NativePlugin`] 구현을 DLL/SO 진입점으로 내보낸다. 라이브러리마다 한 번만 쓴다.
#[macro_export]
macro_rules! export_native_plugin {
    ($plugin:ty) => {
        /// 플러그인이 사용하는 네이티브 ABI 버전
        #[unsafe(no_mangle)]
        pub extern "C" fn mdx_plugin_abi_version() -> u32 {
            $crate::native::NATIVE_ABI_VERSION
        }

        /// 플러그인 초기화 진입점 (본체가 호출)
        ///
        /// # Safety
        /// [`mdx_ext_api::native::PluginInitFn`] 계약을 따르는 인자여야 한다.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn mdx_plugin_init(
            host: *const $crate::native::HostApi,
            config: $crate::native::AbiStr,
            out: *mut $crate::native::PluginApi,
            error: *mut $crate::native::AbiBuffer,
        ) -> i32 {
            // SAFETY: 본체가 계약에 맞는 인자를 넘긴다
            unsafe { $crate::sdk::init_plugin::<$plugin>(host, config, out, error) }
        }
    };
}
