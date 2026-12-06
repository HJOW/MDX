//! # mdx-git
//!
//! git 기능 (AGENTS.md 세부 기능 5 — Visual Studio Code 의 git 기능 벤치마킹).
//!
//! 방식 (HISTORY.md D-08 추천안): VS Code 와 같이 시스템에 설치된 `git` 실행 파일을 호출하고
//! 출력(-z, NUL 구분)을 해석한다. 인증은 사용자의 git credential helper 에 맡기고,
//! GitHub 로그인 페이지를 띄우는 등의 연동은 하지 않는다.
//!
//! 참고한 VS Code 소스 (MIT 라이선스, THIRD_PARTY_NOTICES.md 참고):
//! - extensions/git/src/git.ts        : git 프로세스 실행, `GitStatusParser`
//! - extensions/git/src/repository.ts : 상태 코드 → 리소스 그룹(Index/WorkingTree/Merge/Untracked) 분류
//! - extensions/git/src/api/git.d.ts  : `Status` 열거형

pub mod cli;
pub mod diff;
pub mod ops;
pub mod status;

pub use cli::{GitCli, GitError, GitVersion, MIN_GIT_VERSION};
pub use diff::{DiffHunk, DiffLine, DiffLineKind, GutterChangeKind, ParsedDiff, SideBySideRow};
pub use ops::{BlameLine, BranchInfo, CommitChangedFile, CommitEntry, CommitOptions, ConflictBlock, ConflictChoice, RepoSummary, StashEntry};
pub use status::{FileStatus, ResourceGroup, StatusEntry, parse_status_z};
