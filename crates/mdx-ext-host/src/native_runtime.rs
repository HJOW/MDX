//! 네이티브(DLL/SO) 플러그인 런타임 (PLAN.md 21.2).
//!
//! - 확장 폴더의 라이브러리를 명시적으로 로드하고 C ABI([`mdx_ext_api::native`])로 메시지를 주고받는다.
//! - WASM 확장과 달리 **샌드박스가 없다**. 신뢰 여부 판단(사용자 승인)은 이 모듈을 부르기 전에 끝내야 한다.
//! - 플러그인을 꺼도 인스턴스만 없애고 라이브러리는 프로세스가 끝날 때까지 메모리에 남긴다. 플러그인이 만든
//!   스레드나 스레드 로컬 소멸자가 남아 있을 때 코드를 내리면 프로세스가 죽기 때문이다. 같은 이유로 플러그인에
//!   넘긴 본체 함수 표와 [`HostContext`] 도 해제하지 않는다. (확장당 수백 바이트)

use core::ffi::c_void;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mdx_core::memory::BudgetTracker;
use mdx_ext_api::native::{
    ABI_VERSION_SYMBOL, AbiBuffer, AbiStr, HostApi, INIT_SYMBOL, NATIVE_ABI_VERSION, PluginAbiVersionFn, PluginApi,
    PluginInitFn, STATUS_ERROR, STATUS_OK, library_file_name, plugin_methods,
};
use mdx_ext_api::sdk::{CommandResult, InitContext};
use mdx_ext_api::ui::{RenderContext, UiEvent, View};
use serde_json::{Value, json};

/// 네이티브 플러그인이 본체 기능을 부를 때 쓰는 연결. ([`mdx_ext_api::native::host_methods`])
pub trait NativeHostBridge {
    /// 본체 기능을 이름으로 실행한다.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String>;
}

/// 플러그인의 작업 스레드가 본체 UI 를 깨우는 통로. 본체가 준비되면 콜백을 등록한다.
#[derive(Default)]
pub struct HostWaker {
    callback: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl HostWaker {
    /// 깨우기 콜백을 등록한다. (예: egui `request_repaint`)
    pub fn set_callback(&self, callback: impl Fn() + Send + 'static) {
        *self.callback.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(callback));
    }

    /// 등록된 콜백을 부른다. 아직 없으면 아무 일도 하지 않는다.
    pub fn wake(&self) {
        if let Some(callback) = &*self.callback.lock().unwrap_or_else(|e| e.into_inner()) {
            callback();
        }
    }
}

/// 네이티브 플러그인 로드 조건
#[derive(Default)]
pub struct NativeLoadOptions {
    /// 확장별 데이터 폴더의 상위 폴더 (`<data_root>/<확장 ID>`)
    pub data_root: PathBuf,
    /// 확장 폴더에 라이브러리가 없을 때 추가로 찾을 폴더 (개발 빌드의 `target/debug` 용)
    pub extra_library_dirs: Vec<PathBuf>,
    /// 본체 버전 (플러그인에 전달)
    pub host_version: String,
    /// UI 깨우기 통로
    pub waker: Arc<HostWaker>,
    /// 이미 실행 중이라 다시 만들지 않고 이어서 쓸 플러그인
    pub running: Vec<Arc<LoadedNativePlugin>>,
}

/// 플러그인에 넘긴 함수 표가 가리키는 본체 쪽 값. 해제하지 않는다.
struct HostContext {
    extension_id: String,
    /// `request_update` 가 불렸는지 여부
    update_requested: AtomicBool,
    waker: Arc<HostWaker>,
}

thread_local! {
    /// 지금 이 스레드에서 플러그인을 호출하며 빌려준 본체 연결. 호출이 끝나면 비운다.
    static ACTIVE_BRIDGE: RefCell<Option<*mut (dyn NativeHostBridge + 'static)>> = const { RefCell::new(None) };
}

/// 플러그인 호출 동안만 [`ACTIVE_BRIDGE`] 를 채우는 보호 객체 (중첩 호출이면 이전 값을 되돌림)
struct BridgeScope<'a> {
    previous: Option<*mut (dyn NativeHostBridge + 'static)>,
    /// 보호 객체가 살아 있는 동안 본체 연결을 빌린 상태로 둔다
    _borrow: PhantomData<&'a mut ()>,
}

impl<'a> BridgeScope<'a> {
    /// 본체 연결을 등록한다.
    fn enter(bridge: &'a mut (dyn NativeHostBridge + 'a)) -> Self {
        let ptr: *mut (dyn NativeHostBridge + 'a) = bridge;
        // SAFETY: 수명만 지운다. 포인터는 이 보호 객체가 사라질 때(빌림이 끝나기 전) 목록에서 빠진다
        let ptr = unsafe {
            core::mem::transmute::<*mut (dyn NativeHostBridge + 'a), *mut (dyn NativeHostBridge + 'static)>(ptr)
        };
        BridgeScope { previous: ACTIVE_BRIDGE.with(|slot| slot.replace(Some(ptr))), _borrow: PhantomData }
    }
}

impl Drop for BridgeScope<'_> {
    fn drop(&mut self) {
        ACTIVE_BRIDGE.with(|slot| slot.replace(self.previous.take()));
    }
}

/// `HostApi::request_update` 구현 (모든 스레드)
unsafe extern "C" fn host_request_update(context: *const c_void) {
    // SAFETY: context 는 해제하지 않는 HostContext 이다
    let context = unsafe { &*context.cast::<HostContext>() };
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // 이미 요청된 상태면 본체가 아직 처리하지 않은 것이므로 다시 깨울 필요가 없다
        if !context.update_requested.swap(true, Ordering::AcqRel) {
            context.waker.wake();
        }
    }));
}

/// `HostApi::log` 구현 (모든 스레드)
unsafe extern "C" fn host_log(context: *const c_void, message: AbiStr) {
    // SAFETY: context 는 해제하지 않는 HostContext, message 는 호출 동안 유효하다
    let (context, message) = unsafe { (&*context.cast::<HostContext>(), message.as_str()) };
    let _ = catch_unwind(|| eprintln!("[{}] {}", context.extension_id, message.unwrap_or("(UTF-8 이 아닌 로그)")));
}

/// `HostApi::call` 구현 (본체가 플러그인을 호출하는 동안, 같은 스레드)
unsafe extern "C" fn host_call(
    _context: *const c_void,
    method: AbiStr,
    params: AbiStr,
    out: *mut AbiBuffer,
) -> i32 {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<Value, String> {
        // SAFETY: 플러그인이 호출 동안 유효한 문자열을 넘긴다
        let (method, params) = unsafe { (method.as_str(), params.as_str()) };
        let (Some(method), Some(params)) = (method, params) else {
            return Err("메시지가 UTF-8 이 아닙니다".into());
        };
        let params: Value = serde_json::from_str(params).map_err(|e| format!("메시지 형식 오류: {e}"))?;
        // 처리하는 동안 목록에서 빼 두어 같은 연결을 두 번 빌리지 못하게 한다
        let Some(bridge) = ACTIVE_BRIDGE.with(|slot| slot.replace(None)) else {
            return Err("본체 기능은 본체가 플러그인을 호출하는 동안 같은 스레드에서만 쓸 수 있습니다".into());
        };
        let _restore = BridgeScope { previous: Some(bridge), _borrow: PhantomData };
        // SAFETY: 이 스레드의 호출 스택 위쪽에 있는 BridgeScope 가 빌림을 유지하고 있고, 위에서 목록을 비워 유일하다
        unsafe { (*bridge).call(method, params) }
    }));
    let (status, text) = match result {
        Ok(Ok(value)) => (STATUS_OK, value.to_string()),
        Ok(Err(message)) => (STATUS_ERROR, message),
        Err(_) => (STATUS_ERROR, "본체 내부 오류".to_string()),
    };
    if !out.is_null() {
        // SAFETY: 플러그인이 쓸 수 있는 out 을 넘긴다
        unsafe { out.write(AbiBuffer::from_string(text)) };
    }
    status
}

/// `HostApi::free_buffer` 구현
unsafe extern "C" fn host_free_buffer(buffer: AbiBuffer) {
    // SAFETY: 플러그인은 host_call 이 준 버퍼를 한 번만 돌려준다
    unsafe { buffer.free() }
}

/// 초기화·제거 중에는 본체 기능을 쓸 수 없음을 알리는 연결
struct InitBridge;

impl NativeHostBridge for InitBridge {
    fn call(&mut self, method: &str, _params: Value) -> Result<Value, String> {
        Err(format!("초기화·제거 중에는 본체 기능을 쓸 수 없습니다: {method}"))
    }
}

/// 실행 중인 네이티브 플러그인
pub struct LoadedNativePlugin {
    /// 확장 ID
    pub extension_id: String,
    /// 매니페스트의 확장 버전 (이어서 쓸지 판단)
    version: String,
    /// 로드한 라이브러리 경로
    library_path: PathBuf,
    api: PluginApi,
    context: &'static HostContext,
    /// 플러그인은 한 번에 한 스레드에서만 호출한다
    call_lock: Mutex<()>,
    /// 확장 예산(`BudgetKind::Extensions`) 예약량. 실제 사용량은 강제할 수 없어 파일 크기로 어림한다
    reserved_bytes: u64,
    budget: Arc<BudgetTracker>,
}

// SAFETY: 플러그인 값은 `NativePlugin: Send` 이고 모든 호출은 call_lock 으로 한 번에 하나만 실행한다
unsafe impl Send for LoadedNativePlugin {}
// SAFETY: 위와 같음. 공유 참조로는 call_lock 을 거친 호출과 원자 값 접근만 할 수 있다
unsafe impl Sync for LoadedNativePlugin {}

impl std::fmt::Debug for LoadedNativePlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedNativePlugin")
            .field("extension_id", &self.extension_id)
            .field("library_path", &self.library_path)
            .finish()
    }
}

impl Drop for LoadedNativePlugin {
    fn drop(&mut self) {
        if let Some(destroy) = self.api.destroy {
            let mut bridge = InitBridge;
            let _scope = BridgeScope::enter(&mut bridge);
            // SAFETY: init 이 준 인스턴스를 마지막으로 한 번만 없앤다
            unsafe { destroy(self.api.instance) };
        }
        self.budget.release(self.reserved_bytes);
    }
}

impl LoadedNativePlugin {
    /// 확장 폴더의 라이브러리를 로드하고 초기화한다.
    pub fn load(
        extension_id: &str,
        version: &str,
        extension_dir: &Path,
        library_name: &str,
        options: &NativeLoadOptions,
        budget: &Arc<BudgetTracker>,
    ) -> Result<Arc<Self>, String> {
        let library_path = find_library(extension_dir, library_name, &options.extra_library_dirs)?;
        // 다른 확장을 켜고 끌 때 실행 중인 플러그인의 상태(대화 내용 등)가 사라지지 않게 이어서 쓴다
        if let Some(running) = options
            .running
            .iter()
            .find(|p| p.extension_id == extension_id && p.version == version && p.library_path == library_path)
        {
            return Ok(Arc::clone(running));
        }

        let reserved_bytes = std::fs::metadata(&library_path).map_err(|e| e.to_string())?.len();
        if !budget.try_reserve(reserved_bytes) {
            return Err("확장 메모리 예산(Extensions)이 부족합니다".into());
        }
        let init = InitContext {
            extension_id: extension_id.to_string(),
            extension_dir: extension_dir.to_path_buf(),
            data_dir: options.data_root.join(extension_id),
            host_version: options.host_version.clone(),
        };
        match initialize(&library_path, &init, &options.waker) {
            Ok((api, context)) => Ok(Arc::new(LoadedNativePlugin {
                extension_id: extension_id.to_string(),
                version: version.to_string(),
                library_path,
                api,
                context,
                call_lock: Mutex::new(()),
                reserved_bytes,
                budget: Arc::clone(budget),
            })),
            Err(message) => {
                budget.release(reserved_bytes);
                Err(message)
            }
        }
    }

    /// `request_update` 요청이 있었는지 확인하고 지운다.
    pub fn take_update_request(&self) -> bool {
        self.context.update_requested.swap(false, Ordering::AcqRel)
    }

    /// 매니페스트에 선언한 커맨드를 실행한다.
    pub fn execute_command(&self, id: &str, args: &Value, bridge: &mut dyn NativeHostBridge) -> Result<Value, String> {
        self.invoke(plugin_methods::COMMAND_EXECUTE, &json!({ "id": id, "args": args }), bridge)
    }

    /// 화면 구성을 얻는다.
    pub fn render(
        &self,
        view_id: &str,
        context: &RenderContext,
        bridge: &mut dyn NativeHostBridge,
    ) -> Result<View, String> {
        let params = json!({ "viewId": view_id, "language": context.language, "dark": context.dark });
        let value = self.invoke(plugin_methods::UI_RENDER, &params, bridge)?;
        serde_json::from_value(value).map_err(|e| format!("화면 형식 오류: {e}"))
    }

    /// 화면 입력을 전달한다.
    pub fn send_event(&self, view_id: &str, event: &UiEvent, bridge: &mut dyn NativeHostBridge) -> Result<(), String> {
        self.invoke(plugin_methods::UI_EVENT, &json!({ "viewId": view_id, "event": event }), bridge).map(|_| ())
    }

    /// 작업 스레드가 요청한 갱신을 UI 스레드에서 처리하게 한다.
    pub fn tick(&self, bridge: &mut dyn NativeHostBridge) -> Result<(), String> {
        self.invoke(plugin_methods::TICK, &Value::Null, bridge).map(|_| ())
    }

    /// 예약했던 에디터 커맨드의 결과를 전달한다.
    pub fn send_command_result(
        &self,
        result: &CommandResult,
        bridge: &mut dyn NativeHostBridge,
    ) -> Result<(), String> {
        let params = serde_json::to_value(result).map_err(|e| e.to_string())?;
        self.invoke(plugin_methods::COMMAND_RESULT, &params, bridge).map(|_| ())
    }

    /// 플러그인이 Rust 코드로 제공하는 커스텀 테마 목록을 조회한다 (Phase 23.1).
    ///
    /// 테마 조회 메시지가 추가되기 전에 빌드된 구버전 플러그인은 빈 목록으로 처리해 하위 호환을 유지한다.
    pub fn themes(&self) -> Result<Vec<mdx_ext_api::theme::ThemeDefinition>, String> {
        let mut bridge = InitBridge;
        match self.invoke(plugin_methods::THEMES, &Value::Null, &mut bridge) {
            Ok(value) => serde_json::from_value(value).map_err(|e| format!("테마 목록 형식 오류: {e}")),
            Err(err) if err.contains("지원하지 않는 메시지:") => Ok(Vec::new()),
            Err(err) => Err(err),
        }
    }

    /// 메시지 하나를 보내고 결과 JSON 을 받는다.
    fn invoke(&self, method: &str, params: &Value, bridge: &mut dyn NativeHostBridge) -> Result<Value, String> {
        let (Some(invoke), Some(free_buffer)) = (self.api.invoke, self.api.free_buffer) else {
            return Err("플러그인 함수 표가 비어 있습니다".into());
        };
        let params = params.to_string();
        let _guard = self.call_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _scope = BridgeScope::enter(bridge);
        let mut out = AbiBuffer::EMPTY;
        // SAFETY: 초기화에 성공한 함수 표와 인스턴스이며, 문자열과 out 은 호출 동안 유효하고 버퍼는 한 번만 돌려준다
        let (status, text) = unsafe {
            let status = invoke(self.api.instance, AbiStr::new(method), AbiStr::new(&params), &mut out);
            let text = out.copy_to_string();
            free_buffer(out);
            (status, text)
        };
        if status != STATUS_OK {
            return Err(text);
        }
        serde_json::from_str(&text).map_err(|e| format!("플러그인 응답 형식 오류: {e}"))
    }
}

/// 확장 폴더(없으면 추가 폴더)에서 플랫폼에 맞는 라이브러리 파일을 찾는다.
fn find_library(extension_dir: &Path, library_name: &str, extra_dirs: &[PathBuf]) -> Result<PathBuf, String> {
    let file_name = library_file_name(library_name);
    std::iter::once(extension_dir)
        .chain(extra_dirs.iter().map(PathBuf::as_path))
        .map(|dir| dir.join(&file_name))
        .find(|path| path.is_file())
        // 로더는 절대 경로를 받아야 작업 폴더의 다른 파일을 잘못 로드하지 않는다
        .and_then(|path| std::path::absolute(path).ok())
        .ok_or_else(|| format!("라이브러리 파일이 없습니다: {file_name}"))
}

/// 라이브러리를 로드하고 ABI 버전을 확인한 뒤 인스턴스를 만든다.
fn initialize(
    library_path: &Path,
    init: &InitContext,
    waker: &Arc<HostWaker>,
) -> Result<(PluginApi, &'static HostContext), String> {
    let library = platform::Library::open(library_path)?;
    let missing = "MDX 네이티브 플러그인이 아닙니다 (진입점 없음)";
    // SAFETY: 두 심볼의 시그니처는 ABI 계약으로 정해져 있다
    let (abi_version, plugin_init) = unsafe {
        let version = library.symbol(ABI_VERSION_SYMBOL).ok_or(missing)?;
        let init = library.symbol(INIT_SYMBOL).ok_or(missing)?;
        (
            core::mem::transmute::<*mut c_void, PluginAbiVersionFn>(version),
            core::mem::transmute::<*mut c_void, PluginInitFn>(init),
        )
    };
    // SAFETY: 인자 없이 버전만 돌려주는 함수다
    let plugin_version = unsafe { abi_version() };
    if plugin_version != NATIVE_ABI_VERSION {
        return Err(format!(
            "플러그인 ABI 버전 {plugin_version} 은 지원하지 않습니다 (이 에디터: {NATIVE_ABI_VERSION}). 플러그인을 다시 빌드해야 합니다"
        ));
    }

    // 플러그인이 언제까지든 쓸 수 있도록 일부러 해제하지 않는다 (모듈 설명 참고)
    let context: &'static HostContext = Box::leak(Box::new(HostContext {
        extension_id: init.extension_id.clone(),
        update_requested: AtomicBool::new(false),
        waker: Arc::clone(waker),
    }));
    let host: &'static HostApi = Box::leak(Box::new(HostApi {
        abi_version: NATIVE_ABI_VERSION,
        struct_size: size_of::<HostApi>() as u32,
        context: (&raw const *context).cast(),
        request_update: host_request_update,
        log: host_log,
        call: host_call,
        free_buffer: host_free_buffer,
    }));

    let config = serde_json::to_string(init).map_err(|e| e.to_string())?;
    let mut api = PluginApi::EMPTY;
    let mut error = AbiBuffer::EMPTY;
    let status = {
        let mut bridge = InitBridge;
        let _scope = BridgeScope::enter(&mut bridge);
        // SAFETY: 모든 인자가 호출 동안(host 는 계속) 유효하다
        unsafe { plugin_init(host, AbiStr::new(&config), &mut api, &mut error) }
    };
    if status == STATUS_OK && api.invoke.is_some() && api.free_buffer.is_some() && api.destroy.is_some() {
        return Ok((api, context));
    }
    // SAFETY: 실패한 경우 error 는 비었거나 플러그인이 채운 버퍼다
    let message = unsafe {
        let text = error.copy_to_string();
        if let Some(free_buffer) = api.free_buffer {
            free_buffer(error);
        }
        text
    };
    Err(if message.is_empty() { "플러그인 초기화 실패".into() } else { format!("플러그인 초기화 실패: {message}") })
}

/// Windows 동적 라이브러리 로더
#[cfg(windows)]
mod platform {
    use core::ffi::{CStr, c_char, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    /// 의존 DLL 을 플러그인 폴더와 시스템 폴더에서만 찾는다 (작업 폴더·PATH 제외)
    const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;
    /// 실행 파일 폴더, System32, 명시적으로 추가한 폴더
    const LOAD_LIBRARY_SEARCH_DEFAULT_DIRS: u32 = 0x0000_1000;
    /// 손상된 DLL 을 만나도 Windows 오류 대화상자를 띄우지 않고 실패를 돌려받는다
    const SEM_FAILCRITICALERRORS: u32 = 0x0000_0001;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(file_name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
        fn SetThreadErrorMode(new_mode: u32, old_mode: *mut u32) -> i32;
    }

    /// 로드한 라이브러리. 일부러 해제하지 않는다 (모듈 설명 참고).
    pub struct Library(*mut c_void);

    impl Library {
        /// 절대 경로의 DLL 을 로드한다.
        pub fn open(path: &Path) -> Result<Self, String> {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
            let mut old_mode = 0u32;
            // SAFETY: NULL 로 끝나는 경로를 넘기고, 이 스레드의 오류 모드를 바로 되돌린다
            let (module, error) = unsafe {
                SetThreadErrorMode(SEM_FAILCRITICALERRORS, &mut old_mode);
                let module = LoadLibraryExW(
                    wide.as_ptr(),
                    core::ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
                );
                let error = std::io::Error::last_os_error();
                SetThreadErrorMode(old_mode, core::ptr::null_mut());
                (module, error)
            };
            if module.is_null() { Err(format!("라이브러리 로드 실패: {error}")) } else { Ok(Library(module)) }
        }

        /// 내보낸 함수 주소를 찾는다.
        pub fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
            // SAFETY: 해제하지 않는 모듈과 NULL 로 끝나는 이름이다
            let address = unsafe { GetProcAddress(self.0, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        }
    }
}

/// Linux 동적 라이브러리 로더
#[cfg(unix)]
mod platform {
    use core::ffi::{CStr, c_char, c_int, c_void};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    /// 모든 심볼을 로드할 때 바로 연결한다 (누락된 심볼을 실행 중이 아니라 지금 알 수 있음)
    const RTLD_NOW: c_int = 2;

    unsafe extern "C" {
        fn dlopen(file_name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
    }

    /// 로드한 라이브러리. 일부러 해제하지 않는다 (모듈 설명 참고).
    pub struct Library(*mut c_void);

    impl Library {
        /// 절대 경로의 SO 를 로드한다.
        pub fn open(path: &Path) -> Result<Self, String> {
            let path = CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
            // SAFETY: NULL 로 끝나는 경로를 넘기고, 실패하면 같은 스레드에서 바로 이유를 읽는다
            unsafe {
                let handle = dlopen(path.as_ptr(), RTLD_NOW);
                if !handle.is_null() {
                    return Ok(Library(handle));
                }
                let reason = dlerror();
                let reason = if reason.is_null() { "알 수 없는 이유".into() } else { CStr::from_ptr(reason).to_string_lossy() };
                Err(format!("라이브러리 로드 실패: {reason}"))
            }
        }

        /// 내보낸 함수 주소를 찾는다.
        pub fn symbol(&self, name: &CStr) -> Option<*mut c_void> {
            // SAFETY: 해제하지 않는 핸들과 NULL 로 끝나는 이름이다
            let address = unsafe { dlsym(self.0, name.as_ptr()) };
            (!address.is_null()).then_some(address)
        }
    }
}
