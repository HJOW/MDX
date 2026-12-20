//! 터미널 명령 실행 (PLAN.md 22.4).
//!
//! 명령은 MDX 와 같은 권한으로 실행된다. 실행해도 되는지(권한 설정과 사용자 승인)는 부르기 전에 정해야 한다.
//!
//! - Windows: Windows PowerShell, Linux: `sh`. 입력 없이 실행하므로 사용자에게 되묻는 명령은 바로 끝난다.
//! - 출력은 앞부분과 뒷부분만 보관해 메모리를 제한한다. (오류와 시험 결과는 보통 끝에 나온다)
//! - 중지하거나 제한 시간을 넘기면 명령이 띄운 하위 프로세스까지 끝낸다.

use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 모델에 알려 주는 셸 이름
pub const SHELL_NAME: &str = if cfg!(windows) { "Windows PowerShell 5.1" } else { "sh" };

/// 제한 시간을 지정하지 않았을 때의 값 (초)
pub const DEFAULT_TIMEOUT_SECS: u64 = 120;

/// 지정할 수 있는 최대 제한 시간 (초)
pub const MAX_TIMEOUT_SECS: u64 = 600;

/// 보관하는 출력의 앞부분과 뒷부분 크기
const KEEP_BYTES: usize = 30 * 1024;

/// 종료·중지 여부를 확인하는 간격
const POLL_INTERVAL: Duration = Duration::from_millis(40);

/// 명령이 끝난 뒤 남은 출력을 기다리는 시간. 뒤에 남은 프로그램이 출력 통로를 쥐고 있어도 무한히 기다리지 않는다.
const DRAIN_TIMEOUT: Duration = Duration::from_millis(500);

/// 명령 실행 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// 종료 코드 (강제로 끝낸 경우 등 알 수 없으면 없음)
    pub exit_code: Option<i32>,
    /// 표준 출력과 오류 출력을 나온 순서대로 합친 글자
    pub output: String,
    /// 제한 시간을 넘겨 끝냈는지 여부
    pub timed_out: bool,
}

/// 실행 중인 명령을 다른 스레드에서 끝내는 손잡이
#[derive(Default)]
pub struct Killer {
    cancelled: AtomicBool,
    tree: Mutex<Option<platform::ProcessTree>>,
}

impl Killer {
    /// 명령과 하위 프로세스를 바로 끝낸다. 아직 시작하지 않았으면 시작하자마자 끝낸다.
    pub fn kill(&self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(tree) = &*self.tree.lock().unwrap_or_else(|e| e.into_inner()) {
            tree.kill();
        }
    }

    /// 끝내라는 요청이 있었는지 확인한다.
    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// 앞부분과 뒷부분만 보관하는 출력 저장소
#[derive(Default)]
struct Captured {
    head: Vec<u8>,
    tail: VecDeque<u8>,
    total: usize,
}

impl Captured {
    /// 새 출력을 더한다.
    fn push(&mut self, mut bytes: &[u8]) {
        self.total += bytes.len();
        let room = KEEP_BYTES - self.head.len();
        let (first, rest) = bytes.split_at(room.min(bytes.len()));
        self.head.extend_from_slice(first);
        bytes = rest;
        self.tail.extend(bytes);
        let excess = self.tail.len().saturating_sub(KEEP_BYTES);
        self.tail.drain(..excess);
    }

    /// 보관한 출력을 글자로 만든다. 가운데를 버렸으면 얼마나 버렸는지 표시한다.
    fn text(&self) -> String {
        let tail: Vec<u8> = self.tail.iter().copied().collect();
        let omitted = self.total - self.head.len() - tail.len();
        if omitted == 0 {
            return decode(&[self.head.as_slice(), &tail].concat());
        }
        // 잘린 자리에서 글자가 반쪽이 되지 않게 앞뒤를 다듬는다
        let start = tail.iter().take(3).take_while(|b| (0x80..0xC0).contains(*b)).count();
        format!("{}\n[... {omitted} bytes omitted ...]\n{}", decode(&self.head), decode(&tail[start..]))
    }
}

/// 명령을 실행하고 끝날 때까지 기다린다. 작업 스레드에서 부른다.
pub fn run(command: &str, folder: &Path, timeout: Duration, killer: &Arc<Killer>) -> Result<Outcome, String> {
    let (mut reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let mut shell = platform::shell(command);
    shell
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(writer.try_clone().map_err(|e| e.to_string())?)
        .stderr(writer);
    let mut child = shell.spawn().map_err(|e| format!("{SHELL_NAME}: {e}"))?;
    // 이쪽에 남은 출력 통로를 닫아야 명령이 끝났을 때 읽기도 끝난다
    drop(shell);
    *killer.tree.lock().unwrap_or_else(|e| e.into_inner()) = Some(platform::ProcessTree::attach(&child)?);

    let captured = Arc::new(Mutex::new(Captured::default()));
    let reading = {
        let captured = Arc::clone(&captured);
        std::thread::spawn(move || {
            let mut buffer = [0u8; 8192];
            // 명령이 출력 통로를 닫을 때까지 읽는다
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                captured.lock().unwrap_or_else(|e| e.into_inner()).push(&buffer[..count]);
            }
        })
    };

    let started = Instant::now();
    let mut timed_out = false;
    // 끝났는지, 중지했는지, 제한 시간을 넘겼는지 차례로 확인한다
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        timed_out = timed_out || started.elapsed() >= timeout;
        if timed_out || killer.is_cancelled() {
            killer.kill();
            let _ = child.kill();
            break child.wait().map_err(|e| e.to_string())?;
        }
        std::thread::sleep(POLL_INTERVAL);
    };
    *killer.tree.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let drained = Instant::now();
    while !reading.is_finished() && drained.elapsed() < DRAIN_TIMEOUT {
        std::thread::sleep(Duration::from_millis(5));
    }
    let output = captured.lock().unwrap_or_else(|e| e.into_inner()).text();
    Ok(Outcome { exit_code: status.code().filter(|_| !timed_out), output, timed_out })
}

/// 출력 바이트를 글자로 바꾼다. UTF-8 이 아니면 시스템의 콘솔 문자 집합으로 읽는다.
fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        // 끝에서 글자가 잘린 것뿐이면 그 앞까지 쓴다
        Err(e) if e.error_len().is_none() => String::from_utf8_lossy(&bytes[..e.valid_up_to()]).into_owned(),
        Err(_) => platform::decode_console(bytes),
    }
}

/// Windows 구현
#[cfg(windows)]
mod platform {
    use core::ffi::c_void;
    use std::os::windows::io::AsRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command};

    /// 콘솔 창을 띄우지 않는다
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// 콘솔 기본(OEM) 문자 집합
    const CP_OEMCP: u32 = 1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attributes: *const c_void, name: *const u16) -> *mut c_void;
        fn AssignProcessToJobObject(job: *mut c_void, process: *mut c_void) -> i32;
        fn TerminateJobObject(job: *mut c_void, exit_code: u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn MultiByteToWideChar(
            code_page: u32,
            flags: u32,
            bytes: *const u8,
            byte_count: i32,
            wide: *mut u16,
            wide_count: i32,
        ) -> i32;
    }

    /// PowerShell 로 명령을 실행하는 프로세스. 출력은 UTF-8 로, 종료 코드는 마지막 프로그램의 것으로 맞춘다.
    pub fn shell(command: &str) -> Command {
        let script = format!(
            "[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false\n\
             $ProgressPreference = 'SilentlyContinue'\n\
             {command}\n\
             $mdxOk = $?\n\
             if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {{ exit $LASTEXITCODE }}\n\
             if (-not $mdxOk) {{ exit 1 }}"
        );
        let mut shell = Command::new("powershell.exe");
        shell.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"]).arg(script);
        shell.creation_flags(CREATE_NO_WINDOW);
        shell
    }

    /// 명령과 그 하위 프로세스를 묶는 작업 개체
    pub struct ProcessTree(*mut c_void);

    // SAFETY: 작업 개체 핸들은 어느 스레드에서나 쓸 수 있다
    unsafe impl Send for ProcessTree {}

    impl ProcessTree {
        /// 방금 시작한 프로세스를 묶는다. 이후에 띄우는 하위 프로세스도 함께 묶인다.
        pub fn attach(child: &Child) -> Result<Self, String> {
            // SAFETY: 이름·보안 속성 없이 새 개체를 만들고, 살아 있는 자식 프로세스 핸들을 넘긴다
            unsafe {
                let job = CreateJobObjectW(core::ptr::null(), core::ptr::null());
                if job.is_null() {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                let tree = ProcessTree(job);
                // 이미 끝난 프로세스는 묶을 수 없지만, 끝낼 것도 없으므로 오류가 아니다
                AssignProcessToJobObject(job, child.as_raw_handle().cast());
                Ok(tree)
            }
        }

        /// 묶인 프로세스를 모두 끝낸다.
        pub fn kill(&self) {
            // SAFETY: attach 에서 만든 유효한 핸들이다
            unsafe { TerminateJobObject(self.0, 1) };
        }
    }

    impl Drop for ProcessTree {
        fn drop(&mut self) {
            // SAFETY: attach 에서 만든 핸들을 한 번만 닫는다. 닫아도 묶인 프로세스는 계속 실행된다
            unsafe { CloseHandle(self.0) };
        }
    }

    /// 콘솔 문자 집합(한국어 Windows 는 CP949)으로 읽는다.
    pub fn decode_console(bytes: &[u8]) -> String {
        let Ok(length) = i32::try_from(bytes.len()) else { return String::new() };
        // 한 바이트가 UTF-16 값 하나보다 많아지지 않는다
        let mut wide = vec![0u16; bytes.len()];
        // SAFETY: 두 버퍼의 길이를 정확히 넘긴다
        let count = unsafe { MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), length, wide.as_mut_ptr(), length) };
        String::from_utf16_lossy(&wide[..usize::try_from(count).unwrap_or(0)])
    }
}

/// Linux 구현
#[cfg(not(windows))]
mod platform {
    use std::os::unix::process::CommandExt;
    use std::process::{Child, Command};

    /// 강제 종료 신호
    const SIGKILL: i32 = 9;

    unsafe extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }

    /// `sh` 로 명령을 실행하는 프로세스. 하위 프로세스까지 끝낼 수 있게 새 프로세스 그룹에 둔다.
    pub fn shell(command: &str) -> Command {
        let mut shell = Command::new("/bin/sh");
        shell.arg("-c").arg(command).process_group(0);
        shell
    }

    /// 명령의 프로세스 그룹
    pub struct ProcessTree(i32);

    impl ProcessTree {
        /// 방금 시작한 프로세스의 그룹을 기억한다.
        pub fn attach(child: &Child) -> Result<Self, String> {
            i32::try_from(child.id()).map(ProcessTree).map_err(|e| e.to_string())
        }

        /// 그룹의 프로세스를 모두 끝낸다.
        pub fn kill(&self) {
            // SAFETY: shell 에서 만든 전용 그룹에만 신호를 보낸다
            unsafe { kill(-self.0, SIGKILL) };
        }
    }

    /// Linux 콘솔은 UTF-8 이므로 잘못된 바이트만 바꿔 읽는다.
    pub fn decode_console(bytes: &[u8]) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 짧은 제한 시간으로 명령을 실행한다.
    fn run_in_temp(command: &str, seconds: u64) -> Outcome {
        run(command, &std::env::temp_dir(), Duration::from_secs(seconds), &Arc::default()).unwrap()
    }

    #[test]
    fn returns_output_exit_code_and_folder() {
        let ok = run_in_temp("echo '한글 \"따옴표\" $HOME'", 30);
        assert_eq!((ok.exit_code, ok.output.trim(), ok.timed_out), (Some(0), "한글 \"따옴표\" $HOME", false));

        // 오류 출력도 함께 모으고, 마지막 프로그램의 종료 코드를 돌려준다
        let failing = if cfg!(windows) { "cmd /c 'echo out& echo err 1>&2& exit 7'" } else { "echo out; echo err >&2; exit 7" };
        let failed = run_in_temp(failing, 30);
        assert_eq!(failed.exit_code, Some(7));
        assert!(failed.output.contains("out") && failed.output.contains("err"), "{}", failed.output);
        assert_ne!(run_in_temp("no-such-command-mdx", 30).exit_code, Some(0));

        let folder = run_in_temp(if cfg!(windows) { "(Get-Location).Path" } else { "pwd -P" }, 30);
        let expected = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert_eq!(std::fs::canonicalize(folder.output.trim()).unwrap(), expected);
    }

    #[test]
    fn stops_whole_process_tree_on_timeout_and_cancel() {
        // 하위 프로세스가 파일을 계속 쓰는 명령. 셸만 끝내면 하위 프로세스가 남는다
        let file = std::env::temp_dir().join(format!("mdx_shell_{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let path = file.display();
        let command = if cfg!(windows) {
            format!("cmd /c 'for /l %i in (1,1,600) do @(echo x>>\"{path}\"& ping -n 1 -w 100 127.255.255.254 >nul)'")
        } else {
            format!("sh -c 'for i in $(seq 600); do echo x >> \"{path}\"; sleep 0.1; done'; true")
        };
        let started = Instant::now();
        let outcome = run_in_temp(&command, 3);
        assert!(outcome.timed_out && outcome.exit_code.is_none());
        assert!(started.elapsed() < Duration::from_secs(15));
        let size = || std::fs::metadata(&file).map_or(0, |m| m.len());
        std::thread::sleep(Duration::from_millis(300));
        let after = size();
        assert!(after > 0, "명령이 시작되어야 한다");
        std::thread::sleep(Duration::from_millis(700));
        assert_eq!(size(), after, "하위 프로세스도 끝나야 한다");
        let _ = std::fs::remove_file(&file);

        // 다른 스레드에서 중지
        let killer = Arc::new(Killer::default());
        let worker = {
            let killer = Arc::clone(&killer);
            let sleep = if cfg!(windows) { "Start-Sleep 60" } else { "sleep 60" };
            std::thread::spawn(move || run(sleep, &std::env::temp_dir(), Duration::from_secs(60), &killer))
        };
        std::thread::sleep(Duration::from_millis(400));
        let started = Instant::now();
        killer.kill();
        assert!(!worker.join().unwrap().unwrap().timed_out);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn long_output_keeps_head_and_tail() {
        let mut captured = Captured::default();
        captured.push(&"가".repeat(KEEP_BYTES).into_bytes());
        captured.push("끝".as_bytes());
        let text = captured.text();
        assert!(text.starts_with('가') && text.ends_with('끝') && text.contains("bytes omitted"));
        assert!(!text.contains('\u{FFFD}') && text.len() < 3 * KEEP_BYTES);

        let mut short = Captured::default();
        short.push(b"abc");
        assert_eq!(short.text(), "abc");
        if cfg!(windows) {
            // UTF-8 이 아닌 출력도 읽을 수 있는 글자로 바꾼다 (코드 페이지에 따라 글자는 다름)
            assert!(!decode(&[0xC7, 0xD1, 0xB1, 0xDB]).is_empty());
        }
    }
}
