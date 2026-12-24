//! 네이티브(DLL/SO) 플러그인과 본체 사이의 고정 C ABI (PLAN.md 21.1).
//!
//! - 플러그인은 C 함수 두 개([`INIT_SYMBOL`], [`ABI_VERSION_SYMBOL`])만 내보내고, 그 밖의 모든 기능은
//!   UTF-8 JSON 메시지로 주고받는다. Rust 자체 ABI 나 egui 를 공유하지 않으므로 본체와 플러그인을
//!   서로 다른 컴파일러 버전으로 빌드해도 된다.
//! - 메모리는 **할당한 쪽이 해제한다**. 상대가 준 [`AbiBuffer`] 는 상대의 `free_buffer` 로 돌려준다.
//!   (Windows 에서는 DLL 마다 C 런타임과 할당자가 다를 수 있다)
//! - Rust 로 플러그인을 만들 때는 이 모듈을 직접 쓰지 말고 [`crate::sdk`] 를 쓴다.

use core::ffi::c_void;

/// 네이티브 ABI 버전. 아래 구조체 배치나 함수 시그니처가 바뀌면 올린다.
pub const NATIVE_ABI_VERSION: u32 = 1;

/// 플러그인이 내보내는 초기화 함수 이름 ([`PluginInitFn`])
pub const INIT_SYMBOL: &core::ffi::CStr = c"mdx_plugin_init";

/// 플러그인이 내보내는 ABI 버전 조회 함수 이름 ([`PluginAbiVersionFn`])
pub const ABI_VERSION_SYMBOL: &core::ffi::CStr = c"mdx_plugin_abi_version";

/// 호출 성공 (`out` 에 결과 JSON)
pub const STATUS_OK: i32 = 0;

/// 호출 실패 (`out` 에 오류 설명 문자열)
pub const STATUS_ERROR: i32 = 1;

/// 본체 → 플러그인 메시지 이름
pub mod plugin_methods {
    /// 매니페스트에 선언한 커맨드 실행. `{ "id", "args" }` → 결과 JSON
    pub const COMMAND_EXECUTE: &str = "command.execute";
    /// `command.request` 로 요청한 에디터 커맨드의 결과 ([`crate::sdk::CommandResult`])
    pub const COMMAND_RESULT: &str = "command.result";
    /// 화면 구성 요청. `{ "viewId", "language", "dark" }` → [`crate::ui::View`]
    pub const UI_RENDER: &str = "ui.render";
    /// 화면 입력 이벤트. `{ "viewId", "event": `[`crate::ui::UiEvent`]` }`
    pub const UI_EVENT: &str = "ui.event";
    /// 플러그인이 `request_update` 를 호출한 뒤 본체 UI 스레드에서 한 번 불린다
    pub const TICK: &str = "tick";
    /// 플러그인이 코드로 제공하는 커스텀 테마 목록 조회 (`null` → [`crate::theme::ThemeDefinition`] 배열, Phase 23.1)
    pub const THEMES: &str = "theme.list";
}

/// 플러그인 → 본체 메시지 이름. 본체가 플러그인을 호출하는 동안, 같은 스레드에서만 쓸 수 있다.
pub mod host_methods {
    /// 활성 문서 정보. `{ "includeText": bool, "maxBytes": number }` → [`crate::sdk::ActiveDocument`] 또는 null
    pub const EDITOR_ACTIVE_DOCUMENT: &str = "editor.activeDocument";
    /// 열린 작업 폴더의 경로 (문자열) 또는 null
    pub const EDITOR_WORKSPACE_FOLDER: &str = "editor.workspaceFolder";
    /// 활성 문서의 바이트 범위 교체. `{ "start", "end", "text" }`
    pub const EDITOR_REPLACE_RANGE: &str = "editor.replaceRange";
    /// 상태 표시줄 알림. `{ "message" }`
    pub const EDITOR_NOTIFY: &str = "editor.notify";
    /// 에디터 활성 테마 즉시 전환. `{ "theme": string }` → 적용된 테마 정보 JSON (Phase 23.1)
    pub const EDITOR_SET_THEME: &str = "editor.setTheme";
    /// 등록된 에디터 커맨드 목록 → [`crate::sdk::CommandInfo`] 배열
    pub const COMMAND_LIST: &str = "command.list";
    /// 에디터 커맨드 실행 예약. `{ "requestId", "command", "args" }`. 결과는 `command.result` 로 돌아온다
    pub const COMMAND_REQUEST: &str = "command.request";
    /// 클립보드에 글자 쓰기. `{ "text" }`
    pub const CLIPBOARD_WRITE: &str = "clipboard.writeText";
}

/// 빌려 온 UTF-8 문자열. 호출이 끝날 때까지만 유효하다.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct AbiStr {
    /// 시작 주소 (`len` 이 0 이면 null 가능)
    pub ptr: *const u8,
    /// 바이트 길이
    pub len: usize,
}

impl AbiStr {
    /// 문자열을 빌려 만든다.
    pub fn new(text: &str) -> Self {
        AbiStr { ptr: text.as_ptr(), len: text.len() }
    }

    /// 빌린 바이트를 문자열로 읽는다. UTF-8 이 아니면 `None`.
    ///
    /// # Safety
    /// `ptr` 이 `'a` 동안 읽을 수 있는 `len` 바이트를 가리켜야 한다.
    pub unsafe fn as_str<'a>(self) -> Option<&'a str> {
        if self.len == 0 {
            return Some("");
        }
        if self.ptr.is_null() {
            return None;
        }
        // SAFETY: 호출자가 유효 범위를 보장한다
        core::str::from_utf8(unsafe { core::slice::from_raw_parts(self.ptr, self.len) }).ok()
    }
}

/// 소유권을 넘기는 바이트 버퍼. 받은 쪽은 내용을 복사한 뒤 할당한 쪽의 `free_buffer` 로 돌려준다.
#[repr(C)]
pub struct AbiBuffer {
    /// 시작 주소 (비어 있으면 null)
    pub ptr: *mut u8,
    /// 사용 중인 바이트 길이
    pub len: usize,
    /// 할당 크기 (해제할 때 할당한 쪽이 사용)
    pub capacity: usize,
}

impl AbiBuffer {
    /// 빈 버퍼 (해제할 것이 없음)
    pub const EMPTY: AbiBuffer = AbiBuffer { ptr: core::ptr::null_mut(), len: 0, capacity: 0 };

    /// 문자열의 소유권을 버퍼로 옮긴다.
    pub fn from_string(text: String) -> Self {
        let mut bytes = core::mem::ManuallyDrop::new(text.into_bytes());
        AbiBuffer { ptr: bytes.as_mut_ptr(), len: bytes.len(), capacity: bytes.capacity() }
    }

    /// 내용을 문자열로 복사한다. (소유권은 그대로)
    ///
    /// # Safety
    /// 버퍼가 아직 해제되지 않았고 `ptr`/`len` 이 유효해야 한다.
    pub unsafe fn copy_to_string(&self) -> String {
        if self.ptr.is_null() || self.len == 0 {
            return String::new();
        }
        // SAFETY: 호출자가 유효 범위를 보장한다
        String::from_utf8_lossy(unsafe { core::slice::from_raw_parts(self.ptr, self.len) }).into_owned()
    }

    /// [`AbiBuffer::from_string`] 으로 만든 버퍼를 해제한다.
    ///
    /// # Safety
    /// 이 라이브러리 안에서 `from_string` 으로 만든 버퍼여야 하며 한 번만 호출해야 한다.
    pub unsafe fn free(self) {
        if !self.ptr.is_null() {
            // SAFETY: from_string 이 남긴 Vec 구성 요소를 그대로 되돌린다
            drop(unsafe { Vec::from_raw_parts(self.ptr, self.len, self.capacity) });
        }
    }
}

/// 본체가 플러그인에 주는 함수 표. 프로세스가 끝날 때까지 유효하다.
#[repr(C)]
pub struct HostApi {
    /// 본체의 [`NATIVE_ABI_VERSION`]
    pub abi_version: u32,
    /// 이 구조체의 크기 (뒤에 항목이 추가되었는지 확인용)
    pub struct_size: u32,
    /// 본체 내부 값. 아래 함수의 첫 인자로 그대로 넘긴다
    pub context: *const c_void,
    /// 화면 갱신과 `tick` 호출을 요청한다. **모든 스레드**에서 호출할 수 있다
    pub request_update: unsafe extern "C" fn(context: *const c_void),
    /// 로그를 남긴다. **모든 스레드**에서 호출할 수 있다
    pub log: unsafe extern "C" fn(context: *const c_void, message: AbiStr),
    /// 본체 기능을 호출한다 ([`host_methods`]). 본체가 플러그인을 호출하는 동안 같은 스레드에서만 쓴다
    pub call: unsafe extern "C" fn(context: *const c_void, method: AbiStr, params: AbiStr, out: *mut AbiBuffer) -> i32,
    /// `call` 이 채운 버퍼를 해제한다
    pub free_buffer: unsafe extern "C" fn(buffer: AbiBuffer),
}

// SAFETY: 표의 값은 만든 뒤 바뀌지 않으며, context 는 본체가 스레드 안전하게 관리한다
unsafe impl Send for HostApi {}
// SAFETY: 위와 같음
unsafe impl Sync for HostApi {}

/// 플러그인이 본체에 주는 함수 표
#[repr(C)]
pub struct PluginApi {
    /// 플러그인의 [`NATIVE_ABI_VERSION`]
    pub abi_version: u32,
    /// 이 구조체의 크기
    pub struct_size: u32,
    /// 플러그인 인스턴스. 아래 함수의 첫 인자로 그대로 넘긴다
    pub instance: *mut c_void,
    /// 메시지를 처리한다 ([`plugin_methods`]). 본체는 한 번에 한 스레드에서만 호출한다
    pub invoke: Option<
        unsafe extern "C" fn(instance: *mut c_void, method: AbiStr, params: AbiStr, out: *mut AbiBuffer) -> i32,
    >,
    /// 플러그인이 채운 버퍼를 해제한다. 초기화에 실패해도 반드시 채워야 한다
    pub free_buffer: Option<unsafe extern "C" fn(buffer: AbiBuffer)>,
    /// 인스턴스를 없앤다
    pub destroy: Option<unsafe extern "C" fn(instance: *mut c_void)>,
}

impl PluginApi {
    /// 초기화 함수에 넘길 빈 표
    pub const EMPTY: PluginApi = PluginApi {
        abi_version: 0,
        struct_size: 0,
        instance: core::ptr::null_mut(),
        invoke: None,
        free_buffer: None,
        destroy: None,
    };
}

/// `mdx_plugin_abi_version` 시그니처. 본체는 초기화 전에 이 값을 먼저 확인한다.
pub type PluginAbiVersionFn = unsafe extern "C" fn() -> u32;

/// `mdx_plugin_init` 시그니처.
///
/// `config` 는 [`crate::sdk::InitContext`] JSON 이다. 성공하면 `out` 을 채우고 [`STATUS_OK`],
/// 실패하면 `error` 에 이유를 채우고 [`STATUS_ERROR`] 를 돌려준다.
pub type PluginInitFn = unsafe extern "C" fn(
    host: *const HostApi,
    config: AbiStr,
    out: *mut PluginApi,
    error: *mut AbiBuffer,
) -> i32;

/// 매니페스트의 `native` 이름으로 현재 플랫폼의 라이브러리 파일 이름을 만든다.
///
/// 예: `my_plugin` → Windows `my_plugin.dll`, Linux `libmy_plugin.so`
pub fn library_file_name(name: &str) -> String {
    format!("{}{name}{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_roundtrip_keeps_text_and_frees() {
        let buffer = AbiBuffer::from_string("한글 ABC".to_string());
        // SAFETY: 방금 만든 버퍼를 읽고 한 번만 해제한다
        unsafe {
            assert_eq!(buffer.copy_to_string(), "한글 ABC");
            buffer.free();
            assert_eq!(AbiBuffer::EMPTY.copy_to_string(), "");
            AbiBuffer::EMPTY.free();
        }
    }

    #[test]
    fn library_name_follows_platform() {
        let name = library_file_name("demo");
        if cfg!(windows) {
            assert_eq!(name, "demo.dll");
        } else if cfg!(target_os = "linux") {
            assert_eq!(name, "libdemo.so");
        }
    }
}
