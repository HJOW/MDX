//! `mdx-mcp` — MCP 클라이언트가 실행하는 stdio JSON-RPC 2.0 중계 프로그램.
//!
//! 1. 실행 중인 MDX 에디터의 로컬 IPC 엔드포인트에 연결한다.
//! 2. 미실행 시 설정(`mcp_auto_launch`) 또는 `--headless` 인자에 따라 에디터나 헤드리스 모드를 시작한다.
//! 3. stdin 으로 받은 JSON-RPC 메시지를 처리해 stdout 으로 출력한다 (로그는 stderr 만 사용).

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use mdx_mcp::{IpcBackend, McpSession};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        eprintln!(
            "사용법: mdx-mcp [--headless]\n  --headless  에디터가 미실행일 때 GUI 창 없이 백그라운드 헤드리스 모드로 시작"
        );
        return ExitCode::SUCCESS;
    }

    let prefer_headless = args.iter().any(|a| a == "--headless");
    let backend = IpcBackend::from_user_config(prefer_headless);
    let mut session = McpSession::new(backend);

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out_lock = stdout.lock();

    for line_res in stdin.lock().lines() {
        let Ok(line) = line_res else { break };
        if let Some(resp_json) = session.handle_line(&line)
            && (writeln!(out_lock, "{resp_json}").is_err() || out_lock.flush().is_err())
        {
            break;
        }
    }
    ExitCode::SUCCESS
}
