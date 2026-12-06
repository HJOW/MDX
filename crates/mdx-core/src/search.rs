//! 문서 내 검색/바꾸기 및 폴더 전체 검색 도구 (PLAN.md 1.11, 1.18 / AGENTS.md 13).
//!
//! 대소문자 구분/구분 안 함, 단어 단위 일치, 정규식 검색을 지원하며
//! 폴더 검색 시 `.git`, `target`, `node_modules` 와 이진 파일은 건너뛴다.

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use regex::{Regex, RegexBuilder};

/// 폴더 검색 시 이진 파일 판별을 위해 읽는 앞부분 바이트 수
const BINARY_CHECK_BYTES: usize = 8192;

/// 단일 파일 폴더 검색 최대 크기 제한 (대용량 아티팩트로 인한 메모리 급증 방지)
const FOLDER_SEARCH_MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;

/// 폴더 검색 시 기본적으로 건너뛰는 디렉터리 이름
const IGNORED_DIRS: &[&str] = &[".git", "target", "node_modules", ".hg", ".svn"];

/// 검색 옵션
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchOptions {
    /// 검색어 (또는 정규식 패턴)
    pub query: String,
    /// 대소문자 구분 여부
    pub case_sensitive: bool,
    /// 단어 단위 일치 여부
    pub whole_word: bool,
    /// 정규식 사용 여부
    pub use_regex: bool,
}

/// 문서 내 검색 일치 항목 (UTF-8 바이트 범위)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchMatch {
    /// 시작 바이트 오프셋
    pub start: usize,
    /// 끝 바이트 오프셋
    pub end: usize,
    /// 1부터 시작하는 줄 번호
    pub line: usize,
    /// 1부터 시작하는 열 (문자 수 기준)
    pub column: usize,
}

/// 폴더 전체 검색 결과 1건
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderSearchHit {
    /// 작업 폴더 기준(또는 절대) 파일 경로
    pub path: PathBuf,
    /// 1부터 시작하는 줄 번호
    pub line: usize,
    /// 1부터 시작하는 열
    pub column: usize,
    /// 해당 줄 미리보기 텍스트
    pub preview: String,
}

/// 검색 옵션으로 정규식 엔진을 컴파일한다.
pub fn build_regex(opts: &SearchOptions) -> Result<Regex, String> {
    if opts.query.is_empty() {
        return Err("검색어가 비어 있습니다".to_string());
    }
    let mut pattern = if opts.use_regex {
        opts.query.clone()
    } else {
        regex::escape(&opts.query)
    };
    if opts.whole_word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    RegexBuilder::new(&pattern)
        .case_insensitive(!opts.case_sensitive)
        .multi_line(true)
        .build()
        .map_err(|e| format!("정규식 오류: {e}"))
}

/// 문자열 전체에서 일치 위치를 찾는다.
pub fn find_all_in_str(text: &str, opts: &SearchOptions) -> Result<Vec<SearchMatch>, String> {
    let re = build_regex(opts)?;
    let mut line_starts = vec![0usize];
    // 줄 시작 오프셋 테이블을 한 번에 구성해 각 매치의 줄/열을 O(log L) 로 구한다
    for (idx, b) in text.bytes().enumerate() {
        if b == b'\n' {
            line_starts.push(idx + 1);
        }
    }

    let mut matches = Vec::new();
    // 모든 정규식 일치에 대해 줄/열 계산
    for m in re.find_iter(text) {
        let start = m.start();
        let end = m.end();
        if start == end {
            // 0길이 매치(예: `^`, `a*`)로 인한 무한 루프 방지용: 빈 매치는 건너뛰지 않고 1회 기록
        }
        let line_idx = line_starts.partition_point(|&s| s <= start).saturating_sub(1);
        let line_start = line_starts[line_idx];
        let col = text[line_start..start].chars().count() + 1;
        matches.push(SearchMatch { start, end, line: line_idx + 1, column: col });
    }
    Ok(matches)
}

/// 문자열 내 일치 항목을 모두 바꾼다. (정규식 캡처 그룹 `$1` 등은 정규식 모드에서 지원)
pub fn replace_all_in_str(text: &str, replacement: &str, opts: &SearchOptions) -> Result<(String, usize), String> {
    let re = build_regex(opts)?;
    let count = re.find_iter(text).count();
    let replaced = if opts.use_regex {
        re.replace_all(text, replacement).into_owned()
    } else {
        re.replace_all(text, regex::NoExpand(replacement)).into_owned()
    };
    Ok((replaced, count))
}

/// 폴더 전체를 재귀 검색한다. 현재 열린 문서와 무관하게 폴더 내 모든 텍스트 파일을 탐색한다.
pub fn search_folder(
    root: &Path,
    opts: &SearchOptions,
    max_hits: usize,
    cancel: &AtomicBool,
) -> Result<Vec<FolderSearchHit>, String> {
    let re = build_regex(opts)?;
    let mut hits = Vec::new();
    let mut stack = vec![root.to_path_buf()];

    // 깊이 우선 순회하며 텍스트 파일만 검사
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) || hits.len() >= max_hits {
            break;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();

        for path in children {
            if cancel.load(Ordering::Relaxed) || hits.len() >= max_hits {
                break;
            }
            if path.is_dir() {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
                if !IGNORED_DIRS.contains(&name) {
                    stack.push(path);
                }
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let Ok(meta) = path.metadata() else { continue };
            if meta.len() > FOLDER_SEARCH_MAX_FILE_BYTES {
                continue;
            }
            if let Ok(Some(text)) = read_searchable_text(&path) {
                let rel = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
                search_file_lines(&rel, &text, &re, max_hits, &mut hits);
            }
        }
    }
    Ok(hits)
}

/// 파일을 읽어 이진 파일이 아니면 UTF-8 문자열로 반환한다.
fn read_searchable_text(path: &Path) -> std::io::Result<Option<String>> {
    let mut f = File::open(path)?;
    let mut head = [0u8; BINARY_CHECK_BYTES];
    let n = f.read(&mut head)?;
    // NUL 바이트가 포함되면 이진 파일(또는 UTF-16: 추후 필요 시 확장)로 간주해 건너뜀
    if head[..n].contains(&0) {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&head[..n]);
    f.read_to_end(&mut bytes)?;
    let text = match String::from_utf8(bytes) {
        Ok(s) => s,
        Err(err) => String::from_utf8_lossy(err.as_bytes()).into_owned(),
    };
    Ok(Some(text))
}

/// 한 파일의 텍스트를 줄 단위로 검색해 `hits` 에 추가한다.
fn search_file_lines(path: &Path, text: &str, re: &Regex, max_hits: usize, hits: &mut Vec<FolderSearchHit>) {
    // 줄마다 정규식 첫 일치 이상을 찾아 미리보기 생성
    for (idx, raw_line) in text.lines().enumerate() {
        if hits.len() >= max_hits {
            break;
        }
        if let Some(m) = re.find(raw_line) {
            let col = raw_line[..m.start()].chars().count() + 1;
            let preview: String = raw_line.trim().chars().take(200).collect();
            hits.push(FolderSearchHit {
                path: path.to_path_buf(),
                line: idx + 1,
                column: col,
                preview,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_and_replace_case_word_regex() {
        let text = "Hello hello_world HELLO\n한글 테스트 123";
        let m_ci = find_all_in_str(
            text,
            &SearchOptions { query: "hello".into(), case_sensitive: false, whole_word: true, use_regex: false },
        )
        .unwrap();
        assert_eq!(m_ci.len(), 2);
        assert_eq!(m_ci[0].line, 1);

        let m_re = find_all_in_str(
            text,
            &SearchOptions { query: r"\d+".into(), case_sensitive: true, whole_word: false, use_regex: true },
        )
        .unwrap();
        assert_eq!(m_re.len(), 1);
        assert_eq!(m_re[0].line, 2);

        let (out, count) = replace_all_in_str(
            "foo 12 bar 34",
            "[$0]",
            &SearchOptions { query: r"\d+".into(), case_sensitive: true, whole_word: false, use_regex: true },
        )
        .unwrap();
        assert_eq!(count, 2);
        assert_eq!(out, "foo [12] bar [34]");
    }

    #[test]
    fn searches_folder_skipping_binary_and_git() {
        let root = std::env::temp_dir().join(format!("mdx_search_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("a.txt"), "Alpha\nNeedle here\n").unwrap();
        std::fs::write(root.join("sub/b.rs"), "fn needle() {}\n").unwrap();
        std::fs::write(root.join(".git/ignored.txt"), "needle in git\n").unwrap();
        std::fs::write(root.join("bin.dat"), b"needle\0binary").unwrap();

        let hits = search_folder(
            &root,
            &SearchOptions { query: "needle".into(), case_sensitive: false, whole_word: false, use_regex: false },
            100,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(hits.len(), 2);

        let _ = std::fs::remove_dir_all(&root);
    }
}
