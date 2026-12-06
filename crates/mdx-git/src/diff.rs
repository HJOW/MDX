//! Unified diff 해석, 나란히(side-by-side) 정렬, 편집기 여백 변경 표시, 헝크/선택 영역 패치 생성.
//!
//! VS Code (MIT 라이선스) 참고:
//! - extensions/git/src/staging.ts (선택 영역/헝크 단위 스테이징 패치 생성)
//! - extensions/git/src/quickDiffProvider.ts (편집기 여백 변경 줄 계산)

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 편집기 여백 변경 종류 (PLAN.md 8.7)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum GutterChangeKind {
    /// 새로 추가된 줄
    Added,
    /// 수정된 줄
    Modified,
    /// 바로 뒤/현재 위치에서 줄이 삭제됨
    Deleted,
}

/// Diff 한 줄 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DiffLineKind {
    /// 변경 없는 문맥 줄 (` `)
    Context,
    /// 추가된 줄 (`+`)
    Added,
    /// 삭제된 줄 (`-`)
    Removed,
}

/// Unified diff 의 한 줄
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    /// 이전 버전 기준 1-based 줄 번호 (추가 줄이면 `None`)
    pub old_line: Option<u32>,
    /// 새 버전 기준 1-based 줄 번호 (삭제 줄이면 `None`)
    pub new_line: Option<u32>,
    /// 줄 종류
    pub kind: DiffLineKind,
    /// 접두(`+`/`-`/` `) 를 제외한 본문
    pub text: String,
    /// 줄 끝에 `\ No newline at end of file` 가 붙어 있는지
    pub no_eof_newline: bool,
}

/// Unified diff 의 하나의 헝크(`@@ ... @@`)
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffHunk {
    /// `@@ -a,b +c,d @@ ...` 헤더 줄
    pub header: String,
    /// 이전 버전 시작 줄 (1-based)
    pub old_start: u32,
    /// 이전 버전 줄 수
    pub old_count: u32,
    /// 새 버전 시작 줄 (1-based)
    pub new_start: u32,
    /// 새 버전 줄 수
    pub new_count: u32,
    /// 헝크 안의 줄 목록
    pub lines: Vec<DiffLine>,
}

/// 한 파일에 대한 파싱된 Diff
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedDiff {
    /// `diff --git` 부터 `+++` 직전까지의 헤더 줄 목록
    pub file_header: Vec<String>,
    /// 헝크 목록
    pub hunks: Vec<DiffHunk>,
}

/// 나란히(Side-by-Side) 보기용 정렬된 한 행 (8.6)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideBySideRow {
    /// 왼쪽(이전) 줄 번호
    pub old_line: Option<u32>,
    /// 왼쪽 내용
    pub old_text: Option<String>,
    /// 왼쪽 줄 종류
    pub old_kind: Option<DiffLineKind>,
    /// 오른쪽(새) 줄 번호
    pub new_line: Option<u32>,
    /// 오른쪽 내용
    pub new_text: Option<String>,
    /// 오른쪽 줄 종류
    pub new_kind: Option<DiffLineKind>,
}

/// `@@ -o,ol +n,nl @@` 헤더에서 시작/줄 수를 파싱한다.
fn parse_hunk_header(line: &str) -> Option<(u32, u32, u32, u32)> {
    let rest = line.strip_prefix("@@ -")?;
    let end_marker = rest.find(" @@")?;
    let range_part = &rest[..end_marker];
    let (old_s, new_s) = range_part.split_once(" +")?;
    let parse_pair = |s: &str| -> Option<(u32, u32)> {
        if let Some((a, b)) = s.split_once(',') {
            Some((a.parse().ok()?, b.parse().ok()?))
        } else {
            Some((s.parse().ok()?, 1))
        }
    };
    let (os, oc) = parse_pair(old_s)?;
    let (ns, nc) = parse_pair(new_s)?;
    Some((os, oc, ns, nc))
}

/// `git diff` 출력을 [`ParsedDiff`] 목록으로 파싱한다.
pub fn parse_unified_diff(text: &str) -> Vec<ParsedDiff> {
    let mut files: Vec<ParsedDiff> = Vec::new();
    let mut cur_file: Option<ParsedDiff> = None;
    let mut cur_hunk: Option<DiffHunk> = None;
    let mut old_ln = 0u32;
    let mut new_ln = 0u32;

    let flush_hunk = |cur_file: &mut Option<ParsedDiff>, cur_hunk: &mut Option<DiffHunk>| {
        if let Some(h) = cur_hunk.take() {
            if let Some(f) = cur_file.as_mut() {
                f.hunks.push(h);
            } else {
                *cur_file = Some(ParsedDiff {
                    file_header: Vec::new(),
                    hunks: vec![h],
                });
            }
        }
    };

    for raw_line in text.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.starts_with("diff --git ") {
            flush_hunk(&mut cur_file, &mut cur_hunk);
            if let Some(f) = cur_file.take() {
                files.push(f);
            }
            cur_file = Some(ParsedDiff {
                file_header: vec![line.to_string()],
                hunks: Vec::new(),
            });
            continue;
        }
        if line.starts_with("@@ -")
            && let Some((os, oc, ns, nc)) = parse_hunk_header(line)
        {
            flush_hunk(&mut cur_file, &mut cur_hunk);
            old_ln = os;
            new_ln = ns;
            cur_hunk = Some(DiffHunk {
                header: line.to_string(),
                old_start: os,
                old_count: oc,
                new_start: ns,
                new_count: nc,
                lines: Vec::new(),
            });
            continue;
        }
        if let Some(h) = cur_hunk.as_mut() {
            if let Some(rest) = line.strip_prefix('+') {
                h.lines.push(DiffLine {
                    old_line: None,
                    new_line: Some(new_ln),
                    kind: DiffLineKind::Added,
                    text: rest.to_string(),
                    no_eof_newline: false,
                });
                new_ln += 1;
            } else if let Some(rest) = line.strip_prefix('-') {
                h.lines.push(DiffLine {
                    old_line: Some(old_ln),
                    new_line: None,
                    kind: DiffLineKind::Removed,
                    text: rest.to_string(),
                    no_eof_newline: false,
                });
                old_ln += 1;
            } else if let Some(rest) = line.strip_prefix(' ') {
                h.lines.push(DiffLine {
                    old_line: Some(old_ln),
                    new_line: Some(new_ln),
                    kind: DiffLineKind::Context,
                    text: rest.to_string(),
                    no_eof_newline: false,
                });
                old_ln += 1;
                new_ln += 1;
            } else if line.starts_with(r"\ No newline at end of file")
                && let Some(last) = h.lines.last_mut()
            {
                last.no_eof_newline = true;
            }
            continue;
        }
        // 파일 헤더 수집 (index, ---, +++ 등)
        if cur_file.is_none() && (line.starts_with("--- ") || line.starts_with("+++ ") || line.starts_with("index ")) {
            cur_file = Some(ParsedDiff {
                file_header: Vec::new(),
                hunks: Vec::new(),
            });
        }
        if let Some(f) = cur_file.as_mut() {
            f.file_header.push(line.to_string());
        }
    }

    flush_hunk(&mut cur_file, &mut cur_hunk);
    if let Some(f) = cur_file {
        files.push(f);
    }
    files
}

/// 헝크를 나란히(Side-by-Side) 행 목록으로 변환한다. (8.6)
///
/// 연속된 삭제(`-`) 묶음과 추가(`+`) 묶음을 같은 행에 짝지어 정렬한다.
pub fn to_side_by_side(hunk: &DiffHunk) -> Vec<SideBySideRow> {
    let mut rows = Vec::new();
    let lines = &hunk.lines;
    let mut i = 0;

    while i < lines.len() {
        if lines[i].kind == DiffLineKind::Context {
            rows.push(SideBySideRow {
                old_line: lines[i].old_line,
                old_text: Some(lines[i].text.clone()),
                old_kind: Some(DiffLineKind::Context),
                new_line: lines[i].new_line,
                new_text: Some(lines[i].text.clone()),
                new_kind: Some(DiffLineKind::Context),
            });
            i += 1;
            continue;
        }
        // 연속된 Removed / Added 수집
        let rem_start = i;
        while i < lines.len() && lines[i].kind == DiffLineKind::Removed {
            i += 1;
        }
        let rem_end = i;
        let add_start = i;
        while i < lines.len() && lines[i].kind == DiffLineKind::Added {
            i += 1;
        }
        let add_end = i;
        let pair_len = (rem_end - rem_start).max(add_end - add_start);
        for k in 0..pair_len {
            let rem = lines.get(rem_start + k).filter(|_| rem_start + k < rem_end);
            let add = lines.get(add_start + k).filter(|_| add_start + k < add_end);
            rows.push(SideBySideRow {
                old_line: rem.and_then(|l| l.old_line),
                old_text: rem.map(|l| l.text.clone()),
                old_kind: rem.map(|l| l.kind),
                new_line: add.and_then(|l| l.new_line),
                new_text: add.map(|l| l.text.clone()),
                new_kind: add.map(|l| l.kind),
            });
        }
    }
    rows
}

/// Diff 에서 편집기 줄 번호(0-based) -> 변경 표시 맵을 계산한다. (8.7)
pub fn gutter_marks_from_diff(diffs: &[ParsedDiff]) -> BTreeMap<u64, GutterChangeKind> {
    let mut marks = BTreeMap::new();
    for diff in diffs {
        for hunk in &diff.hunks {
            let lines = &hunk.lines;
            let mut i = 0;
            while i < lines.len() {
                if lines[i].kind == DiffLineKind::Context {
                    i += 1;
                    continue;
                }
                let mut rem_count = 0usize;
                while i < lines.len() && lines[i].kind == DiffLineKind::Removed {
                    rem_count += 1;
                    i += 1;
                }
                let add_start = i;
                while i < lines.len() && lines[i].kind == DiffLineKind::Added {
                    i += 1;
                }
                let add_count = i - add_start;
                if add_count > 0 && rem_count > 0 {
                    // 삭제와 추가가 쌍을 이루면 수정됨으로 표시
                    for line in &lines[add_start..i] {
                        if let Some(nl) = line.new_line
                            && nl > 0
                        {
                            marks.insert((nl - 1) as u64, GutterChangeKind::Modified);
                        }
                    }
                } else if add_count > 0 {
                    for line in &lines[add_start..i] {
                        if let Some(nl) = line.new_line
                            && nl > 0
                        {
                            marks.insert((nl - 1) as u64, GutterChangeKind::Added);
                        }
                    }
                } else if rem_count > 0 {
                    // 순수 삭제는 현재 파일의 직전/직후 줄에 삭제 표식
                    let anchor_1 = if add_start > 0 {
                        lines[..add_start]
                            .iter()
                            .rev()
                            .find_map(|l| l.new_line)
                            .unwrap_or(hunk.new_start.max(1))
                    } else {
                        hunk.new_start.max(1)
                    };
                    marks.entry((anchor_1 - 1) as u64).or_insert(GutterChangeKind::Deleted);
                }
            }
        }
    }
    marks
}

/// 단일 헝크 전체를 `git apply` 가능한 patch 문자열로 조합한다. (8.8)
pub fn build_hunk_patch(file_header: &[String], hunk: &DiffHunk) -> String {
    let mut out = String::new();
    for h in file_header {
        out.push_str(h);
        out.push('\n');
    }
    out.push_str(&hunk.header);
    out.push('\n');
    for line in &hunk.lines {
        let prefix = match line.kind {
            DiffLineKind::Context => ' ',
            DiffLineKind::Added => '+',
            DiffLineKind::Removed => '-',
        };
        out.push(prefix);
        out.push_str(&line.text);
        out.push('\n');
        if line.no_eof_newline {
            out.push_str("\\ No newline at end of file\n");
        }
    }
    out
}

/// 선택된 1-based 새 파일 줄 범위 `[start_line, end_line]` 만 포함하는 패치를 생성한다. (8.8)
///
/// - `reverse_staged == false`: 작업 트리의 선택 줄을 스테이징하거나(`git apply --cached`) 되돌릴 때(`git apply -R`) 사용.
/// - `reverse_staged == true`: 스테이징된 diff 에서 선택 줄을 unstage(`git apply --cached -R`) 할 때 사용.
///
/// 선택되지 않은 추가(`+`) 줄은 제외하고, 선택되지 않은 삭제(`-`) 줄은 문맥(` `) 으로 변환해 줄 수를 다시 계산한다.
pub fn build_selection_patch(
    file_header: &[String],
    hunks: &[DiffHunk],
    start_line: u32,
    end_line: u32,
    reverse_staged: bool,
) -> Option<String> {
    let (sel_start, sel_end) = if start_line <= end_line {
        (start_line, end_line)
    } else {
        (end_line, start_line)
    };

    let mut selected_hunks = Vec::new();
    for hunk in hunks {
        let mut new_lines: Vec<DiffLine> = Vec::new();
        let mut any_change_selected = false;

        for (idx, line) in hunk.lines.iter().enumerate() {
            let in_sel = match line.kind {
                DiffLineKind::Added => line.new_line.is_some_and(|n| n >= sel_start && n <= sel_end),
                DiffLineKind::Removed => {
                    // 삭제 줄은 인접한 새 줄 번호를 기준으로 선택 범위 내인지 판단
                    let approx_new = line.new_line.unwrap_or_else(|| {
                        hunk.lines[..=idx]
                            .iter()
                            .rev()
                            .find_map(|l| l.new_line)
                            .map(|n| n + 1)
                            .unwrap_or(hunk.new_start.max(1))
                    });
                    approx_new >= sel_start && approx_new <= sel_end
                }
                DiffLineKind::Context => false,
            };

            match line.kind {
                DiffLineKind::Context => new_lines.push(line.clone()),
                DiffLineKind::Added => {
                    if in_sel {
                        any_change_selected = true;
                        new_lines.push(line.clone());
                    } else if reverse_staged {
                        // unstage 방향에서는 선택되지 않은 + 도 이미 index 에 있으므로 문맥으로 유지
                        new_lines.push(DiffLine {
                            old_line: line.new_line,
                            new_line: line.new_line,
                            kind: DiffLineKind::Context,
                            text: line.text.clone(),
                            no_eof_newline: line.no_eof_newline,
                        });
                    }
                    // stage/discard 방향에서는 선택되지 않은 + 줄을 패치에서 제외
                }
                DiffLineKind::Removed => {
                    if in_sel {
                        any_change_selected = true;
                        new_lines.push(line.clone());
                    } else if !reverse_staged {
                        // stage/discard 방향에서 선택되지 않은 - 줄은 아직 index/HEAD 에 있으므로 문맥으로 변환
                        new_lines.push(DiffLine {
                            old_line: line.old_line,
                            new_line: line.old_line,
                            kind: DiffLineKind::Context,
                            text: line.text.clone(),
                            no_eof_newline: line.no_eof_newline,
                        });
                    }
                    // reverse_staged 에서 선택되지 않은 - 줄은 패치에서 제외
                }
            }
        }

        if any_change_selected {
            let old_count = new_lines
                .iter()
                .filter(|l| matches!(l.kind, DiffLineKind::Context | DiffLineKind::Removed))
                .count() as u32;
            let new_count = new_lines
                .iter()
                .filter(|l| matches!(l.kind, DiffLineKind::Context | DiffLineKind::Added))
                .count() as u32;
            let old_start = if old_count == 0 { 0 } else { hunk.old_start };
            let new_start = if new_count == 0 { 0 } else { hunk.new_start };
            let header = format!("@@ -{old_start},{old_count} +{new_start},{new_count} @@");
            selected_hunks.push(DiffHunk {
                header,
                old_start,
                old_count,
                new_start,
                new_count,
                lines: new_lines,
            });
        }
    }

    if selected_hunks.is_empty() {
        return None;
    }

    let mut out = String::new();
    for h in file_header {
        out.push_str(h);
        out.push('\n');
    }
    for hunk in &selected_hunks {
        out.push_str(&hunk.header);
        out.push('\n');
        for line in &hunk.lines {
            let prefix = match line.kind {
                DiffLineKind::Context => ' ',
                DiffLineKind::Added => '+',
                DiffLineKind::Removed => '-',
            };
            out.push(prefix);
            out.push_str(&line.text);
            out.push('\n');
            if line.no_eof_newline {
                out.push_str("\\ No newline at end of file\n");
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DIFF: &str = "\
diff --git a/hello.txt b/hello.txt
index 1111111..2222222 100644
--- a/hello.txt
+++ b/hello.txt
@@ -1,5 +1,6 @@
 line1
-line2
+line2_mod
+line2_added
 line3
 line4
 line5";

    #[test]
    fn parses_diff_side_by_side_and_gutter() {
        let parsed = parse_unified_diff(SAMPLE_DIFF);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].hunks.len(), 1);
        let rows = to_side_by_side(&parsed[0].hunks[0]);
        assert_eq!(rows[1].old_kind, Some(DiffLineKind::Removed));
        assert_eq!(rows[1].new_kind, Some(DiffLineKind::Added));
        assert_eq!(rows[2].old_text, None);
        assert_eq!(rows[2].new_text.as_deref(), Some("line2_added"));

        let marks = gutter_marks_from_diff(&parsed);
        assert_eq!(marks.get(&1), Some(&GutterChangeKind::Modified));
        assert_eq!(marks.get(&2), Some(&GutterChangeKind::Modified));
    }

    #[test]
    fn builds_selection_patch_for_subset_of_lines() {
        let parsed = parse_unified_diff(SAMPLE_DIFF);
        let patch = build_selection_patch(&parsed[0].file_header, &parsed[0].hunks, 3, 3, false)
            .expect("선택 패치 생성");
        assert!(patch.contains("+line2_added"));
        assert!(!patch.contains("+line2_mod"));
        assert!(patch.contains(" line2\n"));
        assert!(patch.contains("@@ -1,5 +1,6 @@"));
    }
}
