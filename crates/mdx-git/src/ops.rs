//! Git 작업 실행기 (VS Code `commands.ts`, `historyProvider.ts`, `blame.ts`, `cloneManager.ts` 벤치마킹).
//!
//! 모든 작업은 시스템 `git` CLI (`GIT_TERMINAL_PROMPT=0`, 사용자 credential helper 유지, 로그인 UI 없음) 를 통해 수행한다.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::cli::{GitCli, GitError};
use crate::diff::{DiffLineKind, ParsedDiff, parse_unified_diff};

/// 저장소 요약 상태 (상태 표시줄 / 소스 제어 상단용)
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoSummary {
    /// 현재 브랜치 이름 (detached HEAD 면 `HEAD (<해시>)`)
    pub branch: String,
    /// 추적 중인 원격 브랜치 (예: `origin/main`)
    pub upstream: Option<String>,
    /// 원격보다 앞선 커밋 수
    pub ahead: u32,
    /// 원격보다 뒤진 커밋 수
    pub behind: u32,
}

/// 커밋 옵션 (`8.5`)
#[derive(Clone, Debug)]
pub struct CommitOptions {
    /// 커밋 메시지
    pub message: String,
    /// 직전 커밋 수정 (`--amend`)
    pub amend: bool,
    /// 추적 파일 변경 모두 스테이징 후 커밋 (`--all`)
    pub stage_all: bool,
}

/// 브랜치 정보 (`8.9`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BranchInfo {
    /// 브랜치 이름
    pub name: String,
    /// 현재 체크아웃된 브랜치 여부
    pub is_current: bool,
    /// 원격 추적 브랜치 여부
    pub is_remote: bool,
    /// 연결된 upstream 이름
    pub upstream: Option<String>,
}

/// 스태시 항목 (`8.11`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StashEntry {
    /// 스태시 인덱스 (`0`, `1`, ...)
    pub index: usize,
    /// `stash@{N}` 형식 식별자
    pub selector: String,
    /// 스태시 설명 메시지
    pub message: String,
}

/// 커밋 기록 항목 (`8.13`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitEntry {
    /// 전체 커밋 해시
    pub hash: String,
    /// 짧은 해시
    pub short_hash: String,
    /// 부모 커밋 해시 목록
    pub parents: Vec<String>,
    /// 작성자
    pub author: String,
    /// 날짜(ISO 8601)
    pub date: String,
    /// 제목(첫 줄)
    pub subject: String,
    /// 참조 장식 (`HEAD -> main`, `origin/main` 등)
    pub refs: String,
    /// ASCII 그래프 접두사 (`* `, `|\` 등)
    pub graph_prefix: String,
}

/// 특정 커밋에서 변경된 파일 한 건
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitChangedFile {
    /// git 상태 코드 (`M`, `A`, `D`, `R100` 등)
    pub status: String,
    /// 저장소 기준 상대 경로
    pub path: String,
}

/// 줄별 작성자(Blame) 정보 (`8.14`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlameLine {
    /// 결과 파일의 1-based 줄 번호
    pub line: u32,
    /// 커밋 해시
    pub commit: String,
    /// 작성자 이름
    pub author: String,
    /// 커밋 요약
    pub summary: String,
    /// UNIX 타임스탬프(초)
    pub timestamp: i64,
}

/// 병합 충돌 블록 선택 (`8.12`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConflictChoice {
    /// 현재 변경 사항(`<<<<<<<`) 수락
    Current,
    /// 들어오는 변경 사항(`>>>>>>>`) 수락
    Incoming,
    /// 둘 다 순서대로 수락
    Both,
}

/// 파일 내 감지된 병합 충돌 블록
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConflictBlock {
    /// `<<<<<<<` 줄 인덱스 (0-based)
    pub start_line: usize,
    /// `=======` 줄 인덱스 (0-based)
    pub sep_line: usize,
    /// `>>>>>>>` 줄 인덱스 (0-based)
    pub end_line: usize,
    /// 현재 쪽 라벨
    pub ours_label: String,
    /// 들어오는 쪽 라벨
    pub theirs_label: String,
    /// 현재 쪽 본문
    pub ours: String,
    /// 들어오는 쪽 본문
    pub theirs: String,
}

impl GitCli {
    /// 현재 브랜치·upstream·ahead/behind 요약 정보를 조회한다. (8.9, 8.10)
    pub fn repo_summary(&self, repo_root: &Path) -> Result<RepoSummary, GitError> {
        let out = self.run(Some(repo_root), ["status", "--porcelain=v2", "--branch"])?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut summary = RepoSummary::default();
        let mut oid = String::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("# branch.oid ") {
                oid = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("# branch.head ") {
                let head = rest.trim();
                summary.branch = if head == "(detached)" {
                    let short = oid.chars().take(7).collect::<String>();
                    if short.is_empty() { "HEAD (detached)".into() } else { format!("HEAD ({short})") }
                } else {
                    head.to_string()
                };
            } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
                summary.upstream = Some(rest.trim().to_string());
            } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
                for tok in rest.split_whitespace() {
                    if let Some(a) = tok.strip_prefix('+') {
                        summary.ahead = a.parse().unwrap_or(0);
                    } else if let Some(b) = tok.strip_prefix('-') {
                        summary.behind = b.parse().unwrap_or(0);
                    }
                }
            }
        }
        if summary.branch.is_empty() {
            summary.branch = "(initial)".into();
        }
        Ok(summary)
    }

    /// 지정한 경로들을 스테이징한다 (`git add -- ...`). (8.4)
    pub fn stage_files(&self, repo_root: &Path, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut args: Vec<&str> = vec!["add", "--"];
        args.extend(paths.iter().map(String::as_str));
        self.run(Some(repo_root), args)?;
        Ok(())
    }

    /// 작업 트리의 모든 변경을 스테이징한다 (`git add -A`). (8.4)
    pub fn stage_all(&self, repo_root: &Path) -> Result<(), GitError> {
        self.run(Some(repo_root), ["add", "-A"])?;
        Ok(())
    }

    /// 지정한 경로들의 스테이징을 취소한다 (`git reset -q HEAD -- ...`). (8.4)
    pub fn unstage_files(&self, repo_root: &Path, paths: &[String]) -> Result<(), GitError> {
        if paths.is_empty() {
            return Ok(());
        }
        // 초기 커밋 전(unborn HEAD) 이면 `git rm --cached -r --` 폴백
        let has_head = self.run(Some(repo_root), ["rev-parse", "--verify", "HEAD"]).is_ok();
        if has_head {
            let mut args: Vec<&str> = vec!["reset", "-q", "HEAD", "--"];
            args.extend(paths.iter().map(String::as_str));
            self.run(Some(repo_root), args)?;
        } else {
            let mut args: Vec<&str> = vec!["rm", "--cached", "-f", "--"];
            args.extend(paths.iter().map(String::as_str));
            self.run(Some(repo_root), args)?;
        }
        Ok(())
    }

    /// 모든 스테이징을 취소한다. (8.4)
    pub fn unstage_all(&self, repo_root: &Path) -> Result<(), GitError> {
        let has_head = self.run(Some(repo_root), ["rev-parse", "--verify", "HEAD"]).is_ok();
        if has_head {
            self.run(Some(repo_root), ["reset", "-q", "HEAD"])?;
        } else {
            self.run(Some(repo_root), ["rm", "--cached", "-rf", "."])?;
        }
        Ok(())
    }

    /// 추적/미추적 변경을 버린다. (8.4)
    pub fn discard_files(&self, repo_root: &Path, tracked: &[String], untracked: &[String]) -> Result<(), GitError> {
        if !tracked.is_empty() {
            let mut args: Vec<&str> = vec!["checkout", "--"];
            args.extend(tracked.iter().map(String::as_str));
            self.run(Some(repo_root), args)?;
        }
        if !untracked.is_empty() {
            let mut args: Vec<&str> = vec!["clean", "-fd", "--"];
            args.extend(untracked.iter().map(String::as_str));
            self.run(Some(repo_root), args)?;
        }
        Ok(())
    }

    /// 직전 커밋 메시지를 조회한다 (amend 시 입력란 자동 채움용). (8.5)
    pub fn last_commit_message(&self, repo_root: &Path) -> Result<String, GitError> {
        let out = self.run(Some(repo_root), ["log", "-1", "--pretty=%B"])?;
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    }

    /// 커밋을 생성한다. (8.5)
    pub fn commit(&self, repo_root: &Path, opts: &CommitOptions) -> Result<String, GitError> {
        let mut args: Vec<&str> = vec!["commit"];
        if opts.stage_all {
            args.push("--all");
        }
        if opts.amend {
            args.push("--amend");
        }
        args.push("-m");
        args.push(&opts.message);
        let out = self.run(Some(repo_root), args)?;
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    }

    /// 작업 트리 또는 스테이징 영역의 unified diff 를 문자열로 얻는다. (8.6, 8.7)
    pub fn diff_text(&self, repo_root: &Path, rel_path: Option<&str>, staged: bool) -> Result<String, GitError> {
        let mut args: Vec<&str> = vec!["diff", "--no-ext-diff", "-U3"];
        if staged {
            args.push("--cached");
        }
        if let Some(p) = rel_path {
            args.push("--");
            args.push(p);
        }
        let out = self.run(Some(repo_root), args)?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// 추적되지 않는 파일의 전체 내용을 추가(`+`) diff 형태로 만든다. (8.6)
    pub fn diff_untracked(&self, repo_root: &Path, rel_path: &str) -> Result<String, GitError> {
        let full = repo_root.join(rel_path);
        let content = std::fs::read_to_string(&full).map_err(GitError::Spawn)?;
        let line_count = content.lines().count().max(1);
        let mut out = format!(
            "diff --git a/{rel_path} b/{rel_path}\nnew file mode 100644\n--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,{line_count} @@\n"
        );
        for line in content.lines() {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
        Ok(out)
    }

    /// 파싱된 Diff 를 얻는다. (추적 안 됨 파일 포함 처리)
    pub fn parsed_diff(&self, repo_root: &Path, rel_path: Option<&str>, staged: bool) -> Result<Vec<ParsedDiff>, GitError> {
        let mut raw = self.diff_text(repo_root, rel_path, staged)?;
        if raw.trim().is_empty()
            && !staged
            && let Some(p) = rel_path
            && repo_root.join(p).is_file()
        {
            // 추적 안 됨 파일이면 untracked diff 생성
            let is_tracked = self
                .run(Some(repo_root), ["ls-files", "--error-unmatch", "--", p])
                .is_ok();
            if !is_tracked {
                raw = self.diff_untracked(repo_root, p)?;
            }
        }
        Ok(parse_unified_diff(&raw))
    }

    /// 패치 문자열로 헝크/선택 영역을 스테이징한다 (`git apply --cached`). (8.8)
    pub fn stage_patch(&self, repo_root: &Path, patch: &str) -> Result<(), GitError> {
        self.run_with_stdin(
            Some(repo_root),
            ["apply", "--cached", "--whitespace=nowarn", "-"],
            patch.as_bytes(),
        )?;
        Ok(())
    }

    /// 패치 문자열로 스테이징된 헝크/선택 영역을 스테이징 취소한다. (8.8)
    pub fn unstage_patch(&self, repo_root: &Path, patch: &str) -> Result<(), GitError> {
        self.run_with_stdin(
            Some(repo_root),
            ["apply", "--cached", "-R", "--whitespace=nowarn", "-"],
            patch.as_bytes(),
        )?;
        Ok(())
    }

    /// 패치 문자열로 작업 트리의 헝크/선택 영역을 되돌린다 (`git apply -R`). (8.8)
    pub fn revert_patch(&self, repo_root: &Path, patch: &str) -> Result<(), GitError> {
        self.run_with_stdin(Some(repo_root), ["apply", "-R", "--whitespace=nowarn", "-"], patch.as_bytes())?;
        Ok(())
    }

    /// 로컬 및 원격 브랜치 목록을 조회한다. (8.9)
    pub fn list_branches(&self, repo_root: &Path) -> Result<Vec<BranchInfo>, GitError> {
        let out = self.run(
            Some(repo_root),
            [
                "for-each-ref",
                "--format=%(HEAD)\t%(refname:short)\t%(refname)\t%(upstream:short)",
                "refs/heads",
                "refs/remotes",
            ],
        )?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut branches = Vec::new();
        for line in text.lines() {
            let mut cols = line.split('\t');
            let head = cols.next().unwrap_or("");
            let short = cols.next().unwrap_or("");
            let full = cols.next().unwrap_or("");
            let upstream = cols.next().unwrap_or("").trim();
            if short.is_empty() || short.ends_with("/HEAD") {
                continue;
            }
            branches.push(BranchInfo {
                name: short.to_string(),
                is_current: head.trim() == "*",
                is_remote: full.starts_with("refs/remotes/"),
                upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
            });
        }
        Ok(branches)
    }

    /// 브랜치를 체크아웃한다. (8.9)
    pub fn checkout(&self, repo_root: &Path, branch: &str) -> Result<(), GitError> {
        self.run(Some(repo_root), ["checkout", branch])?;
        Ok(())
    }

    /// 새 브랜치를 만든다 (checkout == true 면 즉시 전환). (8.9)
    pub fn create_branch(&self, repo_root: &Path, name: &str, checkout: bool) -> Result<(), GitError> {
        if checkout {
            self.run(Some(repo_root), ["checkout", "-b", name])?;
        } else {
            self.run(Some(repo_root), ["branch", name])?;
        }
        Ok(())
    }

    /// 브랜치 이름을 변경한다. (8.9)
    pub fn rename_branch(&self, repo_root: &Path, old_name: &str, new_name: &str) -> Result<(), GitError> {
        self.run(Some(repo_root), ["branch", "-m", old_name, new_name])?;
        Ok(())
    }

    /// 브랜치를 삭제한다. (8.9)
    pub fn delete_branch(&self, repo_root: &Path, name: &str, force: bool) -> Result<(), GitError> {
        let flag = if force { "-D" } else { "-d" };
        self.run(Some(repo_root), ["branch", flag, name])?;
        Ok(())
    }

    /// 원격 저장소에서 fetch 한다. (8.10)
    pub fn fetch(&self, repo_root: &Path) -> Result<String, GitError> {
        let out = self.run(Some(repo_root), ["fetch", "--prune"])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 원격에서 pull 한다. (8.10)
    pub fn pull(&self, repo_root: &Path) -> Result<String, GitError> {
        let out = self.run(Some(repo_root), ["pull"])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 원격으로 push 한다. (8.10)
    pub fn push(&self, repo_root: &Path) -> Result<String, GitError> {
        let out = self.run(Some(repo_root), ["push"])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 원격과 동기화한다 (pull 후 push). (8.10)
    pub fn sync(&self, repo_root: &Path) -> Result<String, GitError> {
        let pulled = self.pull(repo_root)?;
        let pushed = self.push(repo_root)?;
        Ok(format!("{pulled}\n{pushed}").trim().to_string())
    }

    /// 스태시 목록을 조회한다. (8.11)
    pub fn list_stashes(&self, repo_root: &Path) -> Result<Vec<StashEntry>, GitError> {
        let out = self.run(Some(repo_root), ["stash", "list", "--format=%gd\t%s"])?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut items = Vec::new();
        for (idx, line) in text.lines().enumerate() {
            let (selector, message) = line.split_once('\t').unwrap_or((line, ""));
            items.push(StashEntry {
                index: idx,
                selector: selector.to_string(),
                message: message.to_string(),
            });
        }
        Ok(items)
    }

    /// 현재 변경을 스태시에 저장한다. (8.11)
    pub fn stash_push(&self, repo_root: &Path, message: Option<&str>, include_untracked: bool) -> Result<String, GitError> {
        let mut args: Vec<&str> = vec!["stash", "push"];
        if include_untracked {
            args.push("-u");
        }
        if let Some(m) = message.filter(|m| !m.trim().is_empty()) {
            args.push("-m");
            args.push(m);
        }
        let out = self.run(Some(repo_root), args)?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 스태시를 적용한다 (목록에서 지우지 않음). (8.11)
    pub fn stash_apply(&self, repo_root: &Path, index: usize) -> Result<String, GitError> {
        let sel = format!("stash@{{{index}}}");
        let out = self.run(Some(repo_root), ["stash", "apply", &sel])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 스태시를 꺼내어 적용한다 (목록에서 제거). (8.11)
    pub fn stash_pop(&self, repo_root: &Path, index: usize) -> Result<String, GitError> {
        let sel = format!("stash@{{{index}}}");
        let out = self.run(Some(repo_root), ["stash", "pop", &sel])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 스태시를 삭제한다. (8.11)
    pub fn stash_drop(&self, repo_root: &Path, index: usize) -> Result<String, GitError> {
        let sel = format!("stash@{{{index}}}");
        let out = self.run(Some(repo_root), ["stash", "drop", &sel])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 커밋 기록 또는 특정 파일의 변경 기록을 조회한다 (그래프 포함 옵션). (8.13)
    pub fn commit_log(
        &self,
        repo_root: &Path,
        limit: usize,
        file_path: Option<&str>,
        with_graph: bool,
    ) -> Result<Vec<CommitEntry>, GitError> {
        // ASCII 제어 문자(\x1f) 를 필드 구분자로 사용해 커밋 메시지 내 특수 문자 충돌 방지
        const SEP: char = '\x1f';
        let limit_s = limit.max(1).to_string();
        let format_arg = "--format=\x1f%H\x1f%h\x1f%P\x1f%an\x1f%ad\x1f%s\x1f%D";
        let mut args: Vec<&str> = vec!["log", "-n", &limit_s, "--date=short", format_arg];
        if with_graph {
            args.push("--graph");
        }
        if let Some(p) = file_path {
            args.push("--follow");
            args.push("--");
            args.push(p);
        }
        let out = self.run(Some(repo_root), args)?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut entries = Vec::new();
        for line in text.lines() {
            let Some((graph, rest)) = line.split_once(SEP) else {
                // 순수 그래프 연결선(`| \`) 등은 건너뛴다
                continue;
            };
            let cols: Vec<&str> = rest.split(SEP).collect();
            if cols.len() < 7 {
                continue;
            }
            entries.push(CommitEntry {
                hash: cols[0].to_string(),
                short_hash: cols[1].to_string(),
                parents: cols[2].split_whitespace().map(str::to_string).collect(),
                author: cols[3].to_string(),
                date: cols[4].to_string(),
                subject: cols[5].to_string(),
                refs: cols[6].to_string(),
                graph_prefix: graph.trim_end().to_string(),
            });
        }
        Ok(entries)
    }

    /// 특정 커밋에서 변경된 파일 목록을 조회한다. (8.13)
    pub fn commit_changed_files(&self, repo_root: &Path, rev: &str) -> Result<Vec<CommitChangedFile>, GitError> {
        let out = self.run(Some(repo_root), ["show", "--name-status", "--format=", rev])?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut files = Vec::new();
        for line in text.lines() {
            let mut parts = line.splitn(2, '\t');
            let status = parts.next().unwrap_or("").trim();
            let path = parts.next().unwrap_or("").trim();
            if !status.is_empty() && !path.is_empty() {
                files.push(CommitChangedFile {
                    status: status.to_string(),
                    path: path.to_string(),
                });
            }
        }
        Ok(files)
    }

    /// 선택한 커밋 버전과 현재 작업 트리 버전을 비교(Diff) 한다. (8.13, AGENTS.md 세부 기능 5)
    pub fn diff_commit_against_working(
        &self,
        repo_root: &Path,
        rev: &str,
        file_path: Option<&str>,
    ) -> Result<Vec<ParsedDiff>, GitError> {
        let mut args: Vec<&str> = vec!["diff", "--no-ext-diff", "-U3", rev];
        if let Some(p) = file_path {
            args.push("--");
            args.push(p);
        }
        let out = self.run(Some(repo_root), args)?;
        Ok(parse_unified_diff(&String::from_utf8_lossy(&out.stdout)))
    }

    /// 선택한 커밋과 그 부모 커밋의 변경 Diff 를 조회한다. (8.13)
    pub fn diff_commit_against_parent(
        &self,
        repo_root: &Path,
        rev: &str,
        file_path: Option<&str>,
    ) -> Result<Vec<ParsedDiff>, GitError> {
        let mut args: Vec<&str> = vec!["show", "--no-ext-diff", "-U3", "--format=", rev];
        if let Some(p) = file_path {
            args.push("--");
            args.push(p);
        }
        let out = self.run(Some(repo_root), args)?;
        Ok(parse_unified_diff(&String::from_utf8_lossy(&out.stdout)))
    }

    /// 두 커밋(예: `old_rev` vs `new_rev`) 사이의 Diff 를 조회한다. (8.13)
    pub fn diff_between_commits(
        &self,
        repo_root: &Path,
        old_rev: &str,
        new_rev: &str,
        file_path: Option<&str>,
    ) -> Result<Vec<ParsedDiff>, GitError> {
        let mut args: Vec<&str> = vec!["diff", "--no-ext-diff", "-U3", old_rev, new_rev];
        if let Some(p) = file_path {
            args.push("--");
            args.push(p);
        }
        let out = self.run(Some(repo_root), args)?;
        Ok(parse_unified_diff(&String::from_utf8_lossy(&out.stdout)))
    }

    /// 특정 커밋 시점의 파일 원문을 읽는다 (`git show <rev>:<rel_path>`). (8.13)
    pub fn show_file_at_commit(&self, repo_root: &Path, rev: &str, rel_path: &str) -> Result<String, GitError> {
        let spec = format!("{rev}:{rel_path}");
        let out = self.run(Some(repo_root), ["show", &spec])?;
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }

    /// 줄별 작성자 정보(`git blame --line-porcelain`) 를 조회한다. (8.14)
    pub fn blame_file(&self, repo_root: &Path, rel_path: &str) -> Result<Vec<BlameLine>, GitError> {
        let out = self.run(Some(repo_root), ["blame", "--line-porcelain", "--", rel_path])?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut result = Vec::new();
        let mut cur_commit = String::new();
        let mut cur_line = 0u32;
        let mut cur_author = String::new();
        let mut cur_summary = String::new();
        let mut cur_time = 0i64;

        for line in text.lines() {
            if line.starts_with('\t') {
                result.push(BlameLine {
                    line: cur_line,
                    commit: cur_commit.clone(),
                    author: cur_author.clone(),
                    summary: cur_summary.clone(),
                    timestamp: cur_time,
                });
                continue;
            }
            if let Some(rest) = line.strip_prefix("author ") {
                cur_author = rest.to_string();
            } else if let Some(rest) = line.strip_prefix("author-time ") {
                cur_time = rest.trim().parse().unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("summary ") {
                cur_summary = rest.to_string();
            } else {
                let mut parts = line.split_whitespace();
                if let (Some(hash), Some(_orig), Some(final_ln)) = (parts.next(), parts.next(), parts.next())
                    && hash.len() >= 40
                    && hash.chars().all(|c| c.is_ascii_hexdigit())
                    && let Ok(ln) = final_ln.parse::<u32>()
                {
                    cur_commit = hash.chars().take(8).collect();
                    cur_line = ln;
                }
            }
        }
        Ok(result)
    }

    /// 새 Git 저장소를 초기화한다 (`git init`). (8.15)
    pub fn init_repo(&self, dir: &Path) -> Result<String, GitError> {
        let out = self.run(Some(dir), ["init"])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }

    /// 원격 저장소를 로컬 폴더로 복제한다 (`git clone <url> <target>`). (8.15)
    pub fn clone_repo(&self, url: &str, target_dir: &Path) -> Result<String, GitError> {
        let target_s = target_dir.to_string_lossy().into_owned();
        let out = self.run(None, ["clone", url, &target_s])?;
        Ok(combine_output(&out.stdout, &out.stderr))
    }
}

/// 표준 출력과 표준 오류를 한 문자열로 합친다.
fn combine_output(stdout: &[u8], stderr: &[u8]) -> String {
    let a = String::from_utf8_lossy(stdout).trim().to_string();
    let b = String::from_utf8_lossy(stderr).trim().to_string();
    match (a.is_empty(), b.is_empty()) {
        (true, true) => String::new(),
        (false, true) => a,
        (true, false) => b,
        (false, false) => format!("{a}\n{b}"),
    }
}

/// 텍스트에서 Git 병합 충돌 블록(`<<<<<<<` ... `=======` ... `>>>>>>>`) 을 찾는다. (8.12)
pub fn find_conflict_blocks(text: &str) -> Vec<ConflictBlock> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;

    while i < lines.len() {
        if let Some(ours_label) = lines[i].strip_prefix("<<<<<<<") {
            let start = i;
            let mut sep = None;
            let mut end = None;
            let mut j = i + 1;
            while j < lines.len() {
                if sep.is_none() && lines[j].starts_with("=======") {
                    sep = Some(j);
                } else if sep.is_some() && lines[j].starts_with(">>>>>>>") {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            if let (Some(sep_line), Some(end_line)) = (sep, end) {
                let theirs_label = lines[end_line].strip_prefix(">>>>>>>").unwrap_or("").trim().to_string();
                let ours = lines[start + 1..sep_line].join("\n");
                let theirs = lines[sep_line + 1..end_line].join("\n");
                blocks.push(ConflictBlock {
                    start_line: start,
                    sep_line,
                    end_line,
                    ours_label: ours_label.trim().to_string(),
                    theirs_label,
                    ours,
                    theirs,
                });
                i = end_line + 1;
                continue;
            }
        }
        i += 1;
    }
    blocks
}

/// 지정한 인덱스의 병합 충돌 블록을 해결한 전체 텍스트를 반환한다. (8.12)
pub fn resolve_conflict_in_text(text: &str, block_idx: usize, choice: ConflictChoice) -> Option<String> {
    let blocks = find_conflict_blocks(text);
    let block = blocks.get(block_idx)?;
    let line_ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let trailing_newline = text.ends_with('\n');

    let raw_lines: Vec<&str> = text.lines().collect();
    let mut out_lines: Vec<String> = Vec::with_capacity(raw_lines.len());
    for (idx, line) in raw_lines.iter().enumerate() {
        if idx < block.start_line || idx > block.end_line {
            out_lines.push((*line).to_string());
        } else if idx == block.start_line {
            match choice {
                ConflictChoice::Current => {
                    if !block.ours.is_empty() {
                        out_lines.extend(block.ours.lines().map(str::to_string));
                    }
                }
                ConflictChoice::Incoming => {
                    if !block.theirs.is_empty() {
                        out_lines.extend(block.theirs.lines().map(str::to_string));
                    }
                }
                ConflictChoice::Both => {
                    if !block.ours.is_empty() {
                        out_lines.extend(block.ours.lines().map(str::to_string));
                    }
                    if !block.theirs.is_empty() {
                        out_lines.extend(block.theirs.lines().map(str::to_string));
                    }
                }
            }
        }
    }
    let mut joined = out_lines.join(line_ending);
    if trailing_newline && !joined.is_empty() {
        joined.push_str(line_ending);
    }
    Some(joined)
}

/// Diff 에서 단순 텍스트 요약(예: MCP/CLI 응답)을 생성한다.
pub fn format_parsed_diff_summary(diffs: &[ParsedDiff]) -> String {
    let mut out = String::new();
    for d in diffs {
        for h in &d.file_header {
            out.push_str(h);
            out.push('\n');
        }
        for hunk in &d.hunks {
            out.push_str(&hunk.header);
            out.push('\n');
            for l in &hunk.lines {
                let p = match l.kind {
                    DiffLineKind::Context => ' ',
                    DiffLineKind::Added => '+',
                    DiffLineKind::Removed => '-',
                };
                out.push(p);
                out.push_str(&l.text);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::{build_hunk_patch, build_selection_patch, gutter_marks_from_diff};

    #[test]
    fn conflict_detection_and_resolution_works() {
        let conflicted = "head\n<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> feature\ntail\n";
        let blocks = find_conflict_blocks(conflicted);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].ours, "ours");
        assert_eq!(blocks[0].theirs, "theirs");

        assert_eq!(
            resolve_conflict_in_text(conflicted, 0, ConflictChoice::Current).as_deref(),
            Some("head\nours\ntail\n")
        );
        assert_eq!(
            resolve_conflict_in_text(conflicted, 0, ConflictChoice::Incoming).as_deref(),
            Some("head\ntheirs\ntail\n")
        );
        assert_eq!(
            resolve_conflict_in_text(conflicted, 0, ConflictChoice::Both).as_deref(),
            Some("head\nours\ntheirs\ntail\n")
        );
    }

    #[test]
    fn end_to_end_temp_repo_operations() {
        let Ok(cli) = GitCli::discover() else {
            return;
        };
        let ver = cli.check_supported_version().expect("git 버전 지원 확인");
        assert!(ver.is_supported());

        let base = std::env::temp_dir().join(format!("mdx_git_ops_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();

        cli.init_repo(&base).expect("git init");
        cli.run(Some(&base), ["config", "user.name", "MDX Test"]).unwrap();
        cli.run(Some(&base), ["config", "user.email", "mdx@example.com"]).unwrap();

        let file_a = base.join("a.txt");
        std::fs::write(&file_a, "line1\nline2\nline3\nline4\n").unwrap();
        cli.stage_files(&base, &["a.txt".into()]).unwrap();
        cli.commit(
            &base,
            &CommitOptions {
                message: "initial".into(),
                amend: false,
                stage_all: false,
            },
        )
        .unwrap();

        // 수정 후 diff, 여백 마크, 부분 선택 스테이징 테스트
        std::fs::write(&file_a, "line1\nline2_mod\nline3\nline4_mod\nline5_new\n").unwrap();
        let diffs = cli.parsed_diff(&base, Some("a.txt"), false).unwrap();
        assert_eq!(diffs.len(), 1);
        let marks = gutter_marks_from_diff(&diffs);
        assert!(!marks.is_empty());

        let sel_patch = build_selection_patch(&diffs[0].file_header, &diffs[0].hunks, 4, 5, false)
            .expect("선택 패치");
        cli.stage_patch(&base, &sel_patch).expect("부분 선택 스테이징");
        let staged = cli.parsed_diff(&base, Some("a.txt"), true).unwrap();
        assert!(!staged.is_empty());

        // 남은 헝크 스테이징 후 커밋 & 기록/비교/blame 확인
        let wt = cli.parsed_diff(&base, Some("a.txt"), false).unwrap();
        let hp = build_hunk_patch(&wt[0].file_header, &wt[0].hunks[0]);
        cli.stage_patch(&base, &hp).unwrap();
        cli.commit(
            &base,
            &CommitOptions {
                message: "second".into(),
                amend: false,
                stage_all: false,
            },
        )
        .unwrap();

        // 브랜치 생성/목록/체크아웃/이름변경/삭제
        cli.create_branch(&base, "feat", true).unwrap();
        cli.rename_branch(&base, "feat", "feat2").unwrap();
        let branches = cli.list_branches(&base).unwrap();
        assert!(branches.iter().any(|b| b.name == "feat2" && b.is_current));
        let default_branch = branches.iter().find(|b| !b.is_current && !b.is_remote).unwrap().name.clone();
        cli.checkout(&base, &default_branch).unwrap();
        cli.delete_branch(&base, "feat2", true).unwrap();

        // 스태시 저장/목록/꺼내기
        std::fs::write(&file_a, "line1\nstashed\n").unwrap();
        cli.stash_push(&base, Some("wip"), false).unwrap();
        assert_eq!(cli.list_stashes(&base).unwrap().len(), 1);
        cli.stash_pop(&base, 0).unwrap();

        // 커밋 기록, 특정 커밋과 현재 버전 비교(AGENTS.md 5 / 8.13), Blame
        let logs = cli.commit_log(&base, 10, Some("a.txt"), true).unwrap();
        assert_eq!(logs.len(), 2);
        let first_hash = &logs[1].hash;
        let cmp = cli.diff_commit_against_working(&base, first_hash, Some("a.txt")).unwrap();
        assert!(!cmp.is_empty());
        let old_text = cli.show_file_at_commit(&base, first_hash, "a.txt").unwrap();
        assert!(old_text.contains("line2\n"));
        let blame = cli.blame_file(&base, "a.txt").unwrap();
        assert!(!blame.is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }
}
