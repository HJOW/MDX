//! 로컬 IPC 전송 계층 (Windows 명명 파이프 / Linux Unix 도메인 소켓).
//!
//! PLAN.md 1.16(단일 인스턴스) 과 Phase 9(로컬 MCP 중계) 가 동일한 엔드포인트를 공용한다.
//! 각 요청/응답은 JSON 한 줄(NDJSON, 개행 `\n` 구분) 로 주고받는다.

use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// IPC 요청 메시지
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcRequest {
    /// 요청 메서드 (예: `"app.openPaths"`, `"mcp.listTools"`, `"mcp.callTool"`)
    pub method: String,
    /// JSON 인자
    #[serde(default)]
    pub params: Value,
}

/// IPC 응답 메시지
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IpcResponse {
    /// 성공 여부
    pub ok: bool,
    /// 성공 시 결과 JSON
    #[serde(default)]
    pub result: Value,
    /// 실패 시 오류 메시지
    #[serde(default)]
    pub error: Option<String>,
}

impl IpcResponse {
    /// 성공 응답 생성
    pub fn success(result: Value) -> Self {
        IpcResponse { ok: true, result, error: None }
    }

    /// 오류 응답 생성
    pub fn failure(msg: impl Into<String>) -> Self {
        IpcResponse { ok: false, result: Value::Null, error: Some(msg.into()) }
    }
}

/// 플랫폼별 로컬 IPC 엔드포인트 식별자
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpcEndpoint {
    /// Windows 명명 파이프 (`\\.\pipe\...`)
    NamedPipe(String),
    /// Unix 도메인 소켓 경로
    UnixSocket(PathBuf),
}

impl IpcEndpoint {
    /// 현재 사용자 전용 기본 엔드포인트 경로를 반환한다.
    ///
    /// 환경 변수 `MDX_IPC_ENDPOINT` 가 지정되면 해당 이름의 엔드포인트를 사용한다 (테스트/격리 실행용).
    pub fn default_for_user() -> Self {
        if let Ok(custom) = std::env::var("MDX_IPC_ENDPOINT")
            && !custom.trim().is_empty()
        {
            return Self::named_for_test(custom.trim());
        }
        #[cfg(windows)]
        {
            let user = std::env::var("USERNAME").unwrap_or_else(|_| "user".to_string());
            let clean: String = user
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            IpcEndpoint::NamedPipe(format!(r"\\.\pipe\mdx-ipc-{clean}"))
        }
        #[cfg(not(windows))]
        {
            let runtime = std::env::var_os("XDG_RUNTIME_DIR")
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
            let clean: String = user
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            IpcEndpoint::UnixSocket(runtime.join(format!("mdx-ipc-{clean}.sock")))
        }
    }

    /// 지정 이름으로 테스트용 고유 엔드포인트를 만든다.
    pub fn named_for_test(name: &str) -> Self {
        #[cfg(windows)]
        {
            IpcEndpoint::NamedPipe(format!(r"\\.\pipe\{name}"))
        }
        #[cfg(not(windows))]
        {
            IpcEndpoint::UnixSocket(std::env::temp_dir().join(format!("{name}.sock")))
        }
    }
}

/// 클라이언트가 실행 중인 에디터 IPC 서버로 요청 1건을 보낸다.
pub fn send_request(endpoint: &IpcEndpoint, req: &IpcRequest) -> io::Result<IpcResponse> {
    let payload = serde_json::to_string(req).map_err(io::Error::other)?;
    match endpoint {
        IpcEndpoint::NamedPipe(name) => send_named_pipe(name, &payload),
        IpcEndpoint::UnixSocket(path) => send_unix_socket(path, &payload),
    }
}

/// 백그라운드에서 로컬 IPC 요청을 수신하는 서버 핸들
pub struct IpcServer {
    endpoint: IpcEndpoint,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl IpcServer {
    /// 지정 엔드포인트에서 IPC 서버 스레드를 시작한다.
    pub fn start<F>(endpoint: IpcEndpoint, handler: F) -> io::Result<Self>
    where
        F: Fn(IpcRequest) -> IpcResponse + Send + Sync + 'static,
    {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let ep_clone = endpoint.clone();
        let handler = Arc::new(handler);

        let handle = match &endpoint {
            IpcEndpoint::NamedPipe(pipe_name) => {
                let pipe_name = pipe_name.clone();
                // 첫 파이프 인스턴스가 생성 가능한지(중복 서버가 아닌지) 미리 검증하려면 스레드 시작
                std::thread::Builder::new()
                    .name("mdx-ipc-server".into())
                    .spawn(move || run_pipe_server(&pipe_name, &stop_flag, handler))?
            }
            IpcEndpoint::UnixSocket(sock_path) => {
                let sock_path = sock_path.clone();
                std::thread::Builder::new()
                    .name("mdx-ipc-server".into())
                    .spawn(move || run_unix_server(&sock_path, &stop_flag, handler))?
            }
        };

        Ok(IpcServer {
            endpoint: ep_clone,
            stop,
            thread: Some(handle),
        })
    }

    /// 서버 종료 신호를 보낸다.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // 대기 중인 accept/ConnectNamedPipe 를 깨우기 위해 더미 연결 시도
        let _ = send_request(
            &self.endpoint,
            &IpcRequest { method: "__ping".into(), params: Value::Null },
        );
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let IpcEndpoint::UnixSocket(path) = &self.endpoint {
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 한 줄 요청을 읽어 처리하고 응답 한 줄을 쓴다.
fn handle_stream<S: io::Read + Write>(mut stream: S, handler: &dyn Fn(IpcRequest) -> IpcResponse) {
    let mut reader = BufReader::new(&mut stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
        return;
    }
    let resp = match serde_json::from_str::<IpcRequest>(&line) {
        Ok(req) if req.method == "__ping" => IpcResponse::success(Value::Null),
        Ok(req) => handler(req),
        Err(err) => IpcResponse::failure(format!("잘못된 IPC 요청: {err}")),
    };
    if let Ok(json) = serde_json::to_string(&resp) {
        let _ = writeln!(stream, "{json}");
        let _ = stream.flush();
    }
}

// ── Windows 명명 파이프 구현 ──────────────────────────────────────────────────

#[cfg(windows)]
fn send_named_pipe(name: &str, payload: &str) -> io::Result<IpcResponse> {
    use std::fs::OpenOptions;
    let mut file = OpenOptions::new().read(true).write(true).open(name)?;
    writeln!(file, "{payload}")?;
    file.flush()?;
    let mut reader = BufReader::new(file);
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line)?;
    serde_json::from_str::<IpcResponse>(&resp_line).map_err(io::Error::other)
}

#[cfg(not(windows))]
fn send_named_pipe(_name: &str, _payload: &str) -> io::Result<IpcResponse> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Windows 전용"))
}

#[cfg(windows)]
fn run_pipe_server(pipe_name: &str, stop: &AtomicBool, handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync>) {
    use core::ffi::c_void;
    use std::os::windows::io::FromRawHandle;

    /// 양방향 파이프 접근
    const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
    /// 바이트 스트림(0) + 대기 모드(0) + 원격 클라이언트 차단(0x8)
    const PIPE_MODE: u32 = 0x0000_0008;
    /// 무제한 인스턴스 수
    const PIPE_UNLIMITED_INSTANCES: u32 = 255;
    /// 파이프 버퍼 크기
    const PIPE_BUF: u32 = 64 * 1024;
    /// 잘못된 핸들
    const INVALID_HANDLE: isize = -1;
    /// ConnectNamedPipe 전에 이미 연결됨
    const ERROR_PIPE_CONNECTED: u32 = 535;

    unsafe extern "system" {
        fn CreateNamedPipeW(
            lp_name: *const u16,
            dw_open_mode: u32,
            dw_pipe_mode: u32,
            n_max_instances: u32,
            n_out_buffer_size: u32,
            n_in_buffer_size: u32,
            n_default_time_out: u32,
            lp_security_attributes: *mut c_void,
        ) -> isize;
        fn ConnectNamedPipe(h_named_pipe: isize, lp_overlapped: *mut c_void) -> i32;
        fn FlushFileBuffers(h_file: isize) -> i32;
        fn DisconnectNamedPipe(h_named_pipe: isize) -> i32;
        fn CloseHandle(h_object: isize) -> i32;
        fn GetLastError() -> u32;
    }

    let wide: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();

    // 종료 신호가 올 때까지 클라이언트 연결을 순서대로 수락
    while !stop.load(Ordering::Acquire) {
        // SAFETY: NULL 종료된 UTF-16 파이프 이름을 전달한다.
        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                PIPE_MODE,
                PIPE_UNLIMITED_INSTANCES,
                PIPE_BUF,
                PIPE_BUF,
                0,
                std::ptr::null_mut(),
            )
        };
        if handle == INVALID_HANDLE {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        // SAFETY: 유효한 파이프 핸들에 대해 클라이언트 연결을 대기한다.
        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) };
        let ok = connected != 0 || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !ok || stop.load(Ordering::Acquire) {
            unsafe {
                let _ = CloseHandle(handle);
            }
            if stop.load(Ordering::Acquire) {
                break;
            }
            continue;
        }

        // SAFETY: 연결된 파이프 핸들을 File 로 감싸고 처리 후 명시적으로 버퍼 비우기/연결 해제를 수행한다.
        let file = unsafe { std::fs::File::from_raw_handle(handle as *mut c_void) };
        handle_stream(&file, handler.as_ref());
        // File 이 drop 되기 전에 파이프를 비우고 연결 해제한다 (RawHandle 은 File 이 닫음)
        use std::os::windows::io::AsRawHandle;
        let raw = file.as_raw_handle() as isize;
        unsafe {
            let _ = FlushFileBuffers(raw);
            let _ = DisconnectNamedPipe(raw);
        }
        drop(file);
    }
}

#[cfg(not(windows))]
fn run_pipe_server(_pipe_name: &str, _stop: &AtomicBool, _handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync>) {}

// ── Linux/Unix 도메인 소켓 구현 ───────────────────────────────────────────────

#[cfg(unix)]
fn send_unix_socket(path: &Path, payload: &str) -> io::Result<IpcResponse> {
    use std::os::unix::net::UnixStream;
    let mut stream = UnixStream::connect(path)?;
    writeln!(stream, "{payload}")?;
    stream.flush()?;
    let mut reader = BufReader::new(stream);
    let mut resp_line = String::new();
    reader.read_line(&mut resp_line)?;
    serde_json::from_str::<IpcResponse>(&resp_line).map_err(io::Error::other)
}

#[cfg(not(unix))]
fn send_unix_socket(_path: &Path, _payload: &str) -> io::Result<IpcResponse> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Unix 전용"))
}

#[cfg(unix)]
fn run_unix_server(path: &Path, stop: &AtomicBool, handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync>) {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::remove_file(path);
    let Ok(listener) = UnixListener::bind(path) else { return };
    // 사용자 전용(0600) 권한 설정
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));

    // 종료 신호가 올 때까지 연결 수락
    for conn in listener.incoming() {
        if stop.load(Ordering::Acquire) {
            break;
        }
        if let Ok(stream) = conn {
            handle_stream(stream, handler.as_ref());
        }
    }
}

#[cfg(not(unix))]
fn run_unix_server(_path: &Path, _stop: &AtomicBool, _handler: Arc<dyn Fn(IpcRequest) -> IpcResponse + Send + Sync>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_server_and_client_roundtrip() {
        let ep = IpcEndpoint::named_for_test(&format!("mdx-test-ipc-{}", std::process::id()));
        let mut server = IpcServer::start(ep.clone(), |req| {
            IpcResponse::success(serde_json::json!({ "echo": req.method, "params": req.params }))
        })
        .unwrap();

        // 서버 스레드가 파이프/소켓을 준비할 시간을 잠깐 둔다
        let mut last_err = None;
        let mut resp = None;
        for _ in 0..20 {
            match send_request(&ep, &IpcRequest { method: "app.ping".into(), params: serde_json::json!({ "n": 42 }) }) {
                Ok(r) => {
                    resp = Some(r);
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    std::thread::sleep(std::time::Duration::from_millis(15));
                }
            }
        }
        let r = resp.unwrap_or_else(|| panic!("IPC 연결 실패: {last_err:?}"));
        assert!(r.ok);
        assert_eq!(r.result["echo"], "app.ping");
        assert_eq!(r.result["params"]["n"], 42);
        server.stop();
    }
}
