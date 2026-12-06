//! git 실행 파일 탐색 및 호출.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use thiserror::Error;

/// 지원하는 최소 Git 버전 (PLAN.md 8.16)
pub const MIN_GIT_VERSION: (u32, u32, u32) = (2, 25, 0);

/// Windows 에서 콘솔 창을 띄우지 않고 자식 프로세스를 실행하는 플래그 (CREATE_NO_WINDOW)
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 모든 git 호출에 붙이는 공통 설정 (VS Code git.ts 와 같은 목적)
/// - core.quotepath=false : 한글 등 비 ASCII 경로를 8진수 이스케이프하지 않음
/// - i18n.logOutputEncoding=UTF-8 : log/show 출력을 UTF-8 로 고정
const COMMON_CONFIG_ARGS: &[&str] = &["-c", "core.quotepath=false", "-c", "i18n.logOutputEncoding=UTF-8"];

/// 파싱된 Git 버전 정보
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitVersion {
    /// 주 버전
    pub major: u32,
    /// 부 버전
    pub minor: u32,
    /// 패치 버전
    pub patch: u32,
    /// 원본 버전 문자열
    pub raw: String,
}

impl GitVersion {
    /// 최소 요구 버전 이상인지 확인한다.
    pub fn is_supported(&self) -> bool {
        (self.major, self.minor, self.patch) >= MIN_GIT_VERSION
    }
}

/// `"git version 2.47.1.windows.2"` 같은 문자열에서 주/부/패치 버전을 파싱한다.
pub fn parse_git_version(raw: &str) -> Option<GitVersion> {
    let token = raw.split_whitespace().find(|s| s.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let mut parts = token.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    let patch_str: String = parts
        .next()
        .unwrap_or("0")
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    let patch = if patch_str.is_empty() { 0 } else { patch_str.parse::<u32>().ok()? };
    Some(GitVersion {
        major,
        minor,
        patch,
        raw: raw.trim().to_string(),
    })
}

/// git 호출 오류
#[derive(Debug, Error)]
pub enum GitError {
    /// git 실행 파일을 찾지 못함 → UI 에서 git 기능 비활성화 및 설치 안내
    #[error("git 실행 파일을 찾을 수 없습니다. git 을 설치하거나 설정에서 경로를 지정하세요")]
    NotFound,
    /// 지원하지 않는 구버전 git
    #[error("지원하지 않는 구버전 git 입니다 ({found}). Git {min_major}.{min_minor}.{min_patch} 이상이 필요합니다")]
    UnsupportedVersion {
        /// 감지된 버전 문자열
        found: String,
        /// 최소 주 버전
        min_major: u32,
        /// 최소 부 버전
        min_minor: u32,
        /// 최소 패치 버전
        min_patch: u32,
    },
    /// 프로세스 실행 실패
    #[error("git 실행 실패: {0}")]
    Spawn(#[from] std::io::Error),
    /// git 이 0 이 아닌 종료 코드를 반환
    #[error("git {command} 실패 (종료 코드 {code:?}): {stderr}")]
    Exit {
        /// 실행한 하위 명령 (예: "status")
        command: String,
        /// 종료 코드
        code: Option<i32>,
        /// 표준 오류 출력
        stderr: String,
    },
}

/// git 실행기
#[derive(Clone, Debug)]
pub struct GitCli {
    /// git 실행 파일 경로
    exe: PathBuf,
}

impl GitCli {
    /// 실행 파일 경로를 직접 지정한다. (설정의 git.path)
    pub fn with_path(exe: impl Into<PathBuf>) -> Self {
        GitCli { exe: exe.into() }
    }

    /// PATH 환경 변수에서 git 을 찾는다.
    pub fn discover() -> Result<Self, GitError> {
        find_in_path("git").map(GitCli::with_path).ok_or(GitError::NotFound)
    }

    /// git 실행 파일 경로
    pub fn exe(&self) -> &Path {
        &self.exe
    }

    /// git 버전 문자열 (예: "git version 2.47.0")
    pub fn version(&self) -> Result<String, GitError> {
        let out = self.run(None, ["--version"])?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// git 버전을 확인하고 최소 지원 버전(2.25.0) 이상인지 검증한다. (8.16)
    pub fn check_supported_version(&self) -> Result<GitVersion, GitError> {
        let raw = self.version()?;
        let parsed = parse_git_version(&raw).ok_or_else(|| GitError::UnsupportedVersion {
            found: raw.clone(),
            min_major: MIN_GIT_VERSION.0,
            min_minor: MIN_GIT_VERSION.1,
            min_patch: MIN_GIT_VERSION.2,
        })?;
        if !parsed.is_supported() {
            return Err(GitError::UnsupportedVersion {
                found: raw,
                min_major: MIN_GIT_VERSION.0,
                min_minor: MIN_GIT_VERSION.1,
                min_patch: MIN_GIT_VERSION.2,
            });
        }
        Ok(parsed)
    }

    /// git 을 실행하고 출력을 모은다. 종료 코드가 0 이 아니면 [`GitError::Exit`].
    ///
    /// - 대화형 프롬프트로 멈추지 않도록 GIT_TERMINAL_PROMPT=0
    /// - 백그라운드 상태 갱신이 사용자의 git 작업과 잠금 충돌하지 않도록 GIT_OPTIONAL_LOCKS=0
    pub fn run<I, S>(&self, cwd: Option<&Path>, args: I) -> Result<Output, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_inner(cwd, args, None)
    }

    /// 표준 입력 데이터를 파이프로 전달해 git 을 실행한다. (`git apply` 등)
    pub fn run_with_stdin<I, S>(&self, cwd: Option<&Path>, args: I, stdin_bytes: &[u8]) -> Result<Output, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.run_inner(cwd, args, Some(stdin_bytes))
    }

    /// 공통 git 실행 구현
    fn run_inner<I, S>(&self, cwd: Option<&Path>, args: I, stdin_bytes: Option<&[u8]>) -> Result<Output, GitError>
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let args: Vec<_> = args.into_iter().map(|a| a.as_ref().to_os_string()).collect();
        let mut cmd = Command::new(&self.exe);
        cmd.args(COMMON_CONFIG_ARGS)
            .args(&args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0")
            .stdin(if stdin_bytes.is_some() { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = cwd {
            cmd.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = if let Some(bytes) = stdin_bytes {
            let mut child = cmd.spawn()?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(bytes)?;
            }
            child.wait_with_output()?
        } else {
            cmd.output()?
        };
        if output.status.success() {
            Ok(output)
        } else {
            Err(GitError::Exit {
                command: args.first().map(|a| a.to_string_lossy().into_owned()).unwrap_or_default(),
                code: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).trim().to_string(),
            })
        }
    }

    /// 경로(파일 또는 폴더)가 속한 저장소의 최상위 폴더 (`git rev-parse --show-toplevel`)
    pub fn repository_root(&self, path: &Path) -> Result<PathBuf, GitError> {
        let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
        let out = self.run(Some(dir), ["rev-parse", "--show-toplevel"])?;
        Ok(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
    }

    /// 저장소의 실제 `.git` 디렉터리 경로 (`git rev-parse --absolute-git-dir`)
    pub fn git_dir(&self, repo_root: &Path) -> Result<PathBuf, GitError> {
        let out = self.run(Some(repo_root), ["rev-parse", "--absolute-git-dir"])?;
        Ok(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
    }

    /// 작업 트리 상태 (`git status -z -uall`) — VS Code 와 같은 인자
    pub fn status(&self, repo_root: &Path) -> Result<Vec<crate::status::StatusEntry>, GitError> {
        let out = self.run(Some(repo_root), ["status", "-z", "-uall"])?;
        Ok(crate::status::parse_status_z(&out.stdout))
    }
}

/// PATH 에서 실행 파일을 찾는다. Windows 에서는 PATHEXT 확장자(.exe, .cmd 등)를 붙여 본다.
fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_string())
            .split(';')
            .filter(|e| !e.is_empty())
            .map(|e| e.to_ascii_lowercase())
            .collect()
    } else {
        vec![String::new()]
    };
    // PATH 의 각 폴더 × 확장자 조합을 순서대로 확인
    for dir in std::env::split_paths(&path_var) {
        for ext in &extensions {
            let candidate = dir.join(format!("{name}{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}
