//! 수직(세로열) 선택 및 동시 편집 (AGENTS.md 세부 기능 15, PLAN.md 18.1).
//!
//! ## 위치 단위
//! - **바이트**: 버퍼가 저장하는 UTF-8 바이트 오프셋 ([`Position::column`] 과 같은 단위)
//! - **문자**: UTF-8 스칼라 값 하나 (화면 배치 엔진의 커서 단위)
//! - **표시 열**: 화면 칸. 수직 선택 블록은 표시 열로 보관하고, 편집할 때 줄마다 바이트 위치로 바꾼다.
//!
//! ## 표시 열 계산 기준
//! - 일반 문자 1칸, 동아시아 넓은 문자·전각 문자(한글, 한자, 가나, 대부분의 그림 문자) 2칸,
//!   결합 문자·폭 없는 문자 0칸 (`unicode-width` 의 UAX #11 기본 판정, 모호한 폭은 1칸). 그 밖의 제어 문자는 1칸.
//! - 탭은 [`TabExpansion`] 으로 정한다. 편집기는 화면과 같은 기준을 넘겨야 선택 블록과 실제 편집 위치가 어긋나지 않는다.
//! - 블록 경계가 넓은 문자나 탭의 가운데에 걸치면 더 가까운 문자 경계로, 거리가 같으면 왼쪽 경계로 맞춘다.
//!   결합 문자는 앞 글자에 붙여 두어 경계가 글자와 결합 문자 사이로 들어가지 않게 한다.
//!
//! ## 가상 공간 (Notepad++ 의 직사각형 선택 동작)
//! - 줄 끝을 넘는 열은 가상 공간이다. 글자를 넣을 때는 줄 끝부터 블록 왼쪽 열까지 공백을 채운 뒤 넣는다.
//! - 지우기만 할 때(Backspace/Delete/잘라내기)는 지울 글자가 없는 줄을 건드리지 않는다.
//! - 줄바꿈 문자는 블록에 들어가지 않으므로 `\r\n`/`\n`/`\r` 이 섞인 문서도 줄 구성이 바뀌지 않는다.
//!
//! ## 편집과 메모리
//! - 블록의 모든 줄 편집은 실행 취소 묶음([`PieceTable::with_undo_group`]) 하나로 기록되어 한 번에 되돌린다.
//! - 줄 위치는 블록 첫 줄에서 한 번만 찾고 아래로 이어 가며, 줄마다 열 판정에 필요한 앞부분만 읽는다.
//!   블록 줄 수는 [`MAX_COLUMN_LINES`] 로 제한한다.

use std::ops::Range;

use unicode_width::UnicodeWidthChar;

use crate::buffer::{BufferError, PieceTable, Position, TextBuffer};

/// 블록 하나가 담을 수 있는 최대 줄 수 (편집 시간과 실행 취소 메모리의 상한)
pub const MAX_COLUMN_LINES: u64 = 10_000;

/// 가상 공간을 포함해 블록이 가리킬 수 있는 최대 표시 열
pub const MAX_COLUMN: u32 = 1 << 16;

/// 열 판정용으로 줄 앞부분을 읽을 때 목표 열 뒤로 더 확보하는 여유 칸 수 (가장 넓은 탭보다 크게)
const PREFIX_SLACK_COLUMNS: u32 = 64;

/// 줄 앞부분을 처음 읽을 때의 최소 바이트 수
const MIN_PREFIX_BYTES: u64 = 256;

/// 블록이 걸친 범위(첫 편집 위치 ~ 마지막 편집 위치)가 이 크기 이하이면 범위 전체를 한 번에 바꾼다.
/// 실행 취소 항목·버퍼 조각이 줄 수와 무관하게 편집당 하나라 입력과 실행 취소가 빠르다.
/// 이보다 크면(아주 긴 줄이 블록에 걸친 경우) 범위를 통째로 복사하지 않고 줄마다 바꾼다.
const REGION_REPLACE_MAX_BYTES: u64 = 1024 * 1024;

/// 줄마다 바꾼 뒤 버퍼 조각 수가 이보다 많으면 편집한 범위의 조각을 하나로 합친다
/// (줄마다 조각이 생겨 계속 입력할수록 줄 탐색이 느려지는 것을 막음)
const COMPACT_PIECE_THRESHOLD: usize = 4096;

/// 조각 합치기로 추가 버퍼에 복사할 최대 범위 (긴 줄이 많은 블록에서 메모리가 크게 늘지 않게)
const COMPACT_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// 탭 문자의 표시 폭 계산 방식
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabExpansion {
    /// 위치와 무관하게 항상 지정한 칸 수 (egui 0.38 편집기의 탭 그리기 방식)
    Fixed(u32),
    /// 지정한 칸 수의 배수인 다음 탭 정지 위치까지
    Stops(u32),
}

/// 표시 열 기준 위치. 열은 줄 끝을 넘는 가상 공간을 가리킬 수 있다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ColumnPos {
    /// 줄 번호 (0부터)
    pub line: u64,
    /// 표시 열 (0부터)
    pub col: u32,
}

/// 수직 선택 블록. anchor 는 선택을 시작한 모서리, head 는 커서가 있는 모서리다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColumnSelection {
    /// 선택을 시작한 모서리
    pub anchor: ColumnPos,
    /// 커서가 있는 모서리
    pub head: ColumnPos,
}

impl ColumnSelection {
    /// 블록을 만든다. 줄 수가 [`MAX_COLUMN_LINES`] 를 넘지 않게 head 줄을 anchor 쪽으로 당기고,
    /// 열은 [`MAX_COLUMN`] 이하로 맞춘다.
    pub fn new(anchor: ColumnPos, head: ColumnPos) -> Self {
        let reach = MAX_COLUMN_LINES - 1;
        let line = head
            .line
            .clamp(anchor.line.saturating_sub(reach), anchor.line.saturating_add(reach));
        ColumnSelection {
            anchor: ColumnPos { line: anchor.line, col: anchor.col.min(MAX_COLUMN) },
            head: ColumnPos { line, col: head.col.min(MAX_COLUMN) },
        }
    }

    /// 블록의 첫 줄
    pub fn first_line(&self) -> u64 {
        self.anchor.line.min(self.head.line)
    }

    /// 블록의 마지막 줄
    pub fn last_line(&self) -> u64 {
        self.anchor.line.max(self.head.line)
    }

    /// 블록 줄 수
    pub fn line_count(&self) -> u64 {
        self.last_line() - self.first_line() + 1
    }

    /// 블록 왼쪽 경계 열
    pub fn left(&self) -> u32 {
        self.anchor.col.min(self.head.col)
    }

    /// 블록 오른쪽 경계 열
    pub fn right(&self) -> u32 {
        self.anchor.col.max(self.head.col)
    }

    /// 폭이 0 인 블록(줄마다 커서만 있는 상태)인지
    pub fn is_zero_width(&self) -> bool {
        self.anchor.col == self.head.col
    }

    /// 지정한 줄이 블록에 들어가는지
    pub fn contains_line(&self, line: u64) -> bool {
        (self.first_line()..=self.last_line()).contains(&line)
    }

    /// 줄 범위는 그대로 두고 양쪽 경계를 `col` 로 모은 폭 0 블록
    pub fn collapsed_to(&self, col: u32) -> Self {
        let col = col.min(MAX_COLUMN);
        ColumnSelection {
            anchor: ColumnPos { line: self.anchor.line, col },
            head: ColumnPos { line: self.head.line, col },
        }
    }
}

/// `col` 열에서 시작하는 문자 `c` 의 표시 폭
pub fn char_width(c: char, col: u32, tabs: TabExpansion) -> u32 {
    if c == '\t' {
        return match tabs {
            TabExpansion::Fixed(n) => n.max(1),
            TabExpansion::Stops(n) => {
                let n = n.max(1);
                n - col % n
            }
        };
    }
    // 폭을 알 수 없는 제어 문자는 대체 기호 1칸으로 본다
    c.width().map_or(1, |w| w as u32)
}

/// `start_col` 열부터 `text` 를 놓았을 때 끝나는 표시 열
pub fn advance(text: &str, start_col: u32, tabs: TabExpansion) -> u32 {
    let mut col = start_col;
    // 문자마다 현재 열 기준 폭을 더한다 (탭 정지 방식은 위치에 따라 폭이 달라짐)
    for c in text.chars() {
        col = col.saturating_add(char_width(c, col, tabs));
    }
    col
}

/// 줄 안 바이트 위치의 표시 열. 문자 경계가 아니면 앞쪽 경계로 내린다.
pub fn column_of_byte(line: &str, byte: usize, tabs: TabExpansion) -> u32 {
    let mut end = byte.min(line.len());
    while end > 0 && !line.is_char_boundary(end) {
        end -= 1;
    }
    advance(&line[..end], 0, tabs)
}

/// 표시 열을 줄 안 바이트 위치로 바꾼다. 반환값은 (바이트 위치, 줄 끝을 넘는 가상 칸 수).
///
/// 열이 문자 가운데에 걸치면 가까운 경계로, 거리가 같으면 왼쪽 경계로 맞춘다.
pub fn byte_of_column(line: &str, col: u32, tabs: TabExpansion) -> (usize, u32) {
    let mut cur = 0u32;
    // 앞에서부터 문자 폭을 더해 가며 목표 열이 들어가는 문자를 찾는다
    for (b, c) in line.char_indices() {
        let w = char_width(c, cur, tabs);
        // 폭 없는 결합 문자는 앞 글자에 붙어 있도록 경계로 삼지 않는다
        if cur >= col && w > 0 {
            return (b, 0);
        }
        let next = cur.saturating_add(w);
        if next > col {
            let after = b + c.len_utf8();
            return if next - col < col - cur { (after, 0) } else { (b, 0) };
        }
        cur = next;
    }
    (line.len(), col.saturating_sub(cur))
}

/// 줄 안에서 `col` 다음(`forward`) 또는 이전 문자 경계의 열. 넓은 문자는 한 번에 건너뛰고,
/// 줄 끝을 넘는 가상 공간에서는 한 칸씩 움직인다. (Alt+Shift+←/→ 수직 선택 확장용)
pub fn step_column(line: &str, col: u32, forward: bool, tabs: TabExpansion) -> u32 {
    let width = advance(line, 0, tabs);
    if forward {
        if col >= width {
            return col.saturating_add(1).min(MAX_COLUMN);
        }
        let mut cur = 0u32;
        // col 보다 오른쪽에 있는 첫 문자 경계
        for c in line.chars() {
            cur = cur.saturating_add(char_width(c, cur, tabs));
            if cur > col {
                return cur;
            }
        }
        width
    } else {
        if col > width {
            return col - 1;
        }
        let mut best = 0u32;
        let mut cur = 0u32;
        // col 보다 왼쪽에 있는 마지막 문자 경계
        for c in line.chars() {
            if cur >= col {
                break;
            }
            best = cur;
            cur = cur.saturating_add(char_width(c, cur, tabs));
        }
        best
    }
}

/// 한 줄에서 블록이 차지하는 범위
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSpan {
    /// 블록 왼쪽 경계의 바이트 위치
    pub start: usize,
    /// 블록 오른쪽 경계의 바이트 위치
    pub end: usize,
    /// 왼쪽 경계가 줄 끝을 넘는 가상 칸 수 (글자를 넣을 때 채울 공백 수)
    pub pad: u32,
    /// 오른쪽 경계가 줄 끝을 넘는 가상 칸 수 (화면 표시용)
    pub end_virtual: u32,
}

/// 줄 텍스트에서 `left..right` 열 블록이 차지하는 바이트 범위를 구한다.
pub fn line_span(line: &str, left: u32, right: u32, tabs: TabExpansion) -> LineSpan {
    let (start, pad) = byte_of_column(line, left, tabs);
    let (end, end_virtual) = byte_of_column(line, right.max(left), tabs);
    LineSpan { start, end: end.max(start), pad, end_virtual }
}

/// 붙여넣을 글자를 줄 단위로 나눈다. (`\r\n`, `\n`, `\r` 구분, 맨 끝 줄바꿈 하나는 빈 줄로 치지 않음)
pub fn paste_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    // 줄바꿈마다 앞 조각을 잘라 낸다
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                lines.push(&text[start..i]);
                i += if bytes.get(i + 1) == Some(&b'\n') { 2 } else { 1 };
                start = i;
            }
            b'\n' => {
                lines.push(&text[start..i]);
                i += 1;
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < text.len() || lines.is_empty() {
        lines.push(&text[start..]);
    }
    lines
}

/// 바이트 위치(일반 커서)를 표시 열 위치로 바꾼다. 줄에서 해당 위치 앞부분만 읽는다.
pub fn column_pos_of(buf: &PieceTable, pos: Position, tabs: TabExpansion) -> Result<ColumnPos, BufferError> {
    let mut prefix = String::new();
    buf.read_line_window(pos.line, 0, pos.column as usize, &mut prefix)?;
    Ok(ColumnPos { line: pos.line, col: advance(&prefix, 0, tabs).min(MAX_COLUMN) })
}

/// 표시 열 위치를 일반 커서 위치로 바꾼다. 가상 공간은 줄 끝으로 맞춘다.
pub fn position_of_column(buf: &PieceTable, pos: ColumnPos, tabs: TabExpansion) -> Result<Position, BufferError> {
    let mut out = Position { line: pos.line, column: 0 };
    let mut prefix = String::new();
    buf.for_each_line_range(pos.line, pos.line, |_, range| {
        read_line_prefix(buf, range, pos.col, tabs, &mut prefix)?;
        out.column = byte_of_column(&prefix, pos.col, tabs).0 as u32;
        Ok(())
    })?;
    Ok(out)
}

/// 블록에 든 글자를 줄마다 모아 `line_ending` 으로 이어 붙인다. 가상 공간은 공백으로 채우지 않는다.
pub fn block_text(
    buf: &PieceTable,
    sel: &ColumnSelection,
    tabs: TabExpansion,
    line_ending: &str,
) -> Result<String, BufferError> {
    let (left, right) = (sel.left(), sel.right());
    let mut out = String::new();
    let mut first = true;
    for_each_block_line(buf, sel, tabs, |_, prefix| {
        if !first {
            out.push_str(line_ending);
        }
        first = false;
        let span = line_span(prefix, left, right, tabs);
        out.push_str(&prefix[span.start..span.end]);
    })?;
    Ok(out)
}

/// 블록 줄마다 넣을 글자
#[derive(Clone, Copy, Debug)]
pub enum ColumnText<'a> {
    /// 모든 줄에 같은 글자
    Same(&'a str),
    /// 줄마다 다른 글자 (위 줄부터 차례로, 열 단위 붙여넣기). 모자라는 줄에는 넣지 않는다.
    PerLine(&'a [&'a str]),
}

impl<'a> ColumnText<'a> {
    /// 블록 안 `idx` 번째 줄에 넣을 글자
    fn line(&self, idx: usize) -> &'a str {
        match *self {
            ColumnText::Same(t) => t,
            ColumnText::PerLine(lines) => lines.get(idx).copied().unwrap_or(""),
        }
    }

    /// 줄바꿈이 들어 있는지
    fn has_line_break(&self) -> bool {
        match *self {
            ColumnText::Same(t) => t.contains(['\n', '\r']),
            ColumnText::PerLine(lines) => lines.iter().any(|t| t.contains(['\n', '\r'])),
        }
    }
}

/// 블록의 모든 줄에서 블록 내용을 `text` 로 바꾸거나(폭이 있을 때) 블록 열에 `text` 를 넣는다(폭 0).
///
/// 줄 끝이 블록 왼쪽 열에 못 미치는 줄은 공백으로 채운 뒤 넣는다. 빈 글자로 바꾸면 블록 내용만 지우고 채우지 않는다.
/// 결과는 넣은 글자 뒤 열로 모은 폭 0 블록이다. `merge_undo` 가 true 면 직전 실행 취소 묶음에 이어 붙인다.
pub fn replace_block(
    buf: &mut PieceTable,
    sel: &ColumnSelection,
    text: ColumnText<'_>,
    tabs: TabExpansion,
    merge_undo: bool,
) -> Result<ColumnSelection, BufferError> {
    if text.has_line_break() {
        return Err(BufferError::InvalidEdit("수직 편집 글자에는 줄바꿈을 넣을 수 없습니다".into()));
    }
    let (left, right) = (sel.left(), sel.right());
    let mut edits = Vec::new();
    for_each_block_line(buf, sel, tabs, |line_start, prefix| {
        let span = line_span(prefix, left, right, tabs);
        edits.push(LineEdit {
            start: line_start + span.start as u64,
            end: line_start + span.end as u64,
            pad: span.pad,
        });
    })?;
    apply_line_edits(buf, &edits, merge_undo, |idx| text.line(idx))?;
    let new_col = match text {
        ColumnText::Same(t) => advance(t, left, tabs),
        ColumnText::PerLine(lines) => lines.iter().map(|t| advance(t, left, tabs)).max().unwrap_or(left),
    };
    Ok(sel.collapsed_to(new_col))
}

/// 블록 내용을 지운다. 결과는 왼쪽 경계로 모은 폭 0 블록이다.
pub fn delete_block(buf: &mut PieceTable, sel: &ColumnSelection, tabs: TabExpansion) -> Result<ColumnSelection, BufferError> {
    replace_block(buf, sel, ColumnText::Same(""), tabs, false)
}

/// Backspace: 폭 0 블록이면 줄마다 블록 열 바로 앞 문자 하나를 지우고, 폭이 있으면 블록 내용을 지운다.
///
/// 블록 열이 줄 끝을 넘는(가상 공간) 줄과 줄 맨 앞인 줄은 그대로 두며, 줄바꿈은 지우지 않는다.
/// 지운 줄이 없으면 블록만 한 칸 왼쪽으로 옮긴다.
pub fn backspace_block(
    buf: &mut PieceTable,
    sel: &ColumnSelection,
    tabs: TabExpansion,
) -> Result<ColumnSelection, BufferError> {
    if !sel.is_zero_width() {
        return delete_block(buf, sel, tabs);
    }
    let col = sel.left();
    if col == 0 {
        return Ok(*sel);
    }
    let mut edits = Vec::new();
    let mut new_col: Option<u32> = None;
    for_each_block_line(buf, sel, tabs, |line_start, prefix| {
        let (byte, virtual_cols) = byte_of_column(prefix, col, tabs);
        if virtual_cols > 0 || byte == 0 {
            return;
        }
        let prev = prefix[..byte].char_indices().next_back().map_or(0, |(b, _)| b);
        let prev_col = column_of_byte(prefix, prev, tabs);
        new_col = Some(new_col.map_or(prev_col, |c| c.min(prev_col)));
        edits.push(LineEdit { start: line_start + prev as u64, end: line_start + byte as u64, pad: 0 });
    })?;
    apply_line_edits(buf, &edits, false, |_| "")?;
    Ok(sel.collapsed_to(new_col.unwrap_or(col - 1)))
}

/// Delete: 폭 0 블록이면 줄마다 블록 열 바로 뒤 문자 하나를 지우고, 폭이 있으면 블록 내용을 지운다.
///
/// 블록 열이 줄 끝이거나 가상 공간인 줄은 그대로 둔다. (다음 줄과 합치지 않음)
pub fn delete_forward_block(
    buf: &mut PieceTable,
    sel: &ColumnSelection,
    tabs: TabExpansion,
) -> Result<ColumnSelection, BufferError> {
    if !sel.is_zero_width() {
        return delete_block(buf, sel, tabs);
    }
    let col = sel.left();
    let mut edits = Vec::new();
    for_each_block_line(buf, sel, tabs, |line_start, prefix| {
        let (byte, _) = byte_of_column(prefix, col, tabs);
        // 블록 열 뒤에 글자가 없으면(줄 끝·가상 공간) 건드리지 않는다
        let Some(c) = prefix[byte..].chars().next() else { return };
        let next = byte + c.len_utf8();
        edits.push(LineEdit { start: line_start + byte as u64, end: line_start + next as u64, pad: 0 });
    })?;
    apply_line_edits(buf, &edits, false, |_| "")?;
    Ok(*sel)
}

/// 블록 한 줄의 편집 범위 (문서 전체 바이트 오프셋)
struct LineEdit {
    /// 바꿀 범위 시작
    start: u64,
    /// 바꿀 범위 끝
    end: u64,
    /// 글자를 넣을 때 앞에 채울 공백 수
    pad: u32,
}

/// 블록의 각 줄에 대해 `f(줄 시작 오프셋, 열 판정용 줄 앞부분)` 를 위 줄부터 호출한다.
///
/// 줄 앞부분은 블록 오른쪽 열 판정에 충분한 만큼만 읽으므로, 블록이 그 안에서 끝나면 줄 끝까지 읽지 않는다.
fn for_each_block_line(
    buf: &PieceTable,
    sel: &ColumnSelection,
    tabs: TabExpansion,
    mut f: impl FnMut(u64, &str),
) -> Result<(), BufferError> {
    let right = sel.right();
    let mut prefix = String::new();
    buf.for_each_line_range(sel.first_line(), sel.last_line(), |_, range| {
        let start = range.start;
        read_line_prefix(buf, range, right, tabs, &mut prefix)?;
        f(start, &prefix);
        Ok(())
    })
}

/// 줄 내용 범위에서 `col` 열 판정에 필요한 앞부분만 읽는다. 줄 전체를 읽었으면 true.
///
/// 수 MB 짜리 줄이 블록에 들어와도 목표 열 근처까지만 메모리에 올린다.
fn read_line_prefix(
    buf: &PieceTable,
    range: Range<u64>,
    col: u32,
    tabs: TabExpansion,
    out: &mut String,
) -> Result<bool, BufferError> {
    let len = range.end - range.start;
    let target = col.saturating_add(PREFIX_SLACK_COLUMNS);
    // 문자 하나는 4바이트 이하이고 대부분 1칸 이상이므로 (목표 열 × 4) 바이트부터 읽어 본다
    let mut window = (u64::from(target) * 4).max(MIN_PREFIX_BYTES);
    // 폭 없는 문자가 많아 목표 열에 못 미치면 창을 넓혀 다시 읽는다
    loop {
        out.clear();
        if window >= len {
            buf.read_range(range, out)?;
            return Ok(true);
        }
        let end = buf.floor_char_boundary(range.start + window)?;
        buf.read_range(range.start..end, out)?;
        if advance(out, 0, tabs) > target {
            return Ok(false);
        }
        window = window.saturating_mul(4);
    }
}

/// 줄별 편집을 적용하고 모두 실행 취소 묶음 하나로 기록한다. `text_for(i)` 는 i 번째 편집에 넣을 글자다.
/// 바뀐 줄이 있으면 true.
///
/// 편집 범위가 [`REGION_REPLACE_MAX_BYTES`] 이하이면 범위를 한 번에 바꾸고, 크면 줄마다 바꾼다.
fn apply_line_edits<'t>(
    buf: &mut PieceTable,
    edits: &[LineEdit],
    merge_undo: bool,
    text_for: impl Fn(usize) -> &'t str,
) -> Result<bool, BufferError> {
    let (Some(first), Some(last)) = (edits.first(), edits.last()) else { return Ok(false) };
    if last.end - first.start <= REGION_REPLACE_MAX_BYTES {
        replace_region(buf, first.start..last.end, edits, merge_undo, text_for)
    } else {
        replace_each_line(buf, edits, merge_undo, text_for)
    }
}

/// 블록이 걸친 범위를 읽어 줄별 편집을 메모리에서 적용한 뒤 범위를 한 번에 바꾼다. 바뀐 줄이 있으면 true.
fn replace_region<'t>(
    buf: &mut PieceTable,
    region: Range<u64>,
    edits: &[LineEdit],
    merge_undo: bool,
    text_for: impl Fn(usize) -> &'t str,
) -> Result<bool, BufferError> {
    let mut old = String::new();
    buf.read_range(region.clone(), &mut old)?;
    let mut new = String::with_capacity(old.len() + edits.len() * 4);
    // 범위 시작 기준 상대 위치
    let rel = |off: u64| (off - region.start) as usize;
    let mut cursor = region.start;
    let mut changed = false;
    // 편집 사이의 원래 글자를 옮겨 담고 편집 자리에는 (채울 공백 + 넣을 글자) 를 넣는다
    for (idx, edit) in edits.iter().enumerate() {
        let insert = text_for(idx);
        if insert.is_empty() && edit.start == edit.end {
            continue;
        }
        new.push_str(&old[rel(cursor)..rel(edit.start)]);
        if !insert.is_empty() {
            new.extend(std::iter::repeat_n(' ', edit.pad as usize));
            new.push_str(insert);
        }
        cursor = edit.end;
        changed = true;
    }
    if !changed {
        return Ok(false);
    }
    new.push_str(&old[rel(cursor)..]);
    buf.with_undo_group(merge_undo, |buf| buf.replace(region, &new))?;
    Ok(true)
}

/// 줄별 편집을 위 줄부터 차례로 적용한다. 앞 줄에서 늘거나 준 길이를 누적해 아래 줄 위치를 보정한다.
/// 바뀐 줄이 있으면 true.
fn replace_each_line<'t>(
    buf: &mut PieceTable,
    edits: &[LineEdit],
    merge_undo: bool,
    text_for: impl Fn(usize) -> &'t str,
) -> Result<bool, BufferError> {
    buf.with_undo_group(merge_undo, |buf| {
        let mut delta: i64 = 0;
        let mut changed = false;
        let mut piece = String::new();
        // 줄마다 (채울 공백 + 넣을 글자) 로 범위를 바꾼다
        for (idx, edit) in edits.iter().enumerate() {
            let insert = text_for(idx);
            piece.clear();
            if !insert.is_empty() {
                piece.extend(std::iter::repeat_n(' ', edit.pad as usize));
                piece.push_str(insert);
            }
            if piece.is_empty() && edit.start == edit.end {
                continue;
            }
            let shift = |off: u64| {
                off.checked_add_signed(delta)
                    .ok_or_else(|| BufferError::OutOfRange(format!("수직 편집 위치 {off}")))
            };
            let range = shift(edit.start)?..shift(edit.end)?;
            buf.replace(range, &piece)?;
            delta += piece.len() as i64 - (edit.end - edit.start) as i64;
            changed = true;
        }
        // 조각이 많이 늘었으면 편집한 범위(첫 편집 줄 ~ 마지막 편집 줄)의 조각을 하나로 합친다
        if changed
            && buf.piece_count() > COMPACT_PIECE_THRESHOLD
            && let (Some(first), Some(last)) = (edits.first(), edits.last())
            && let Some(end) = last.end.checked_add_signed(delta)
        {
            buf.compact_range(first.start..end, COMPACT_MAX_BYTES)?;
        }
        Ok(changed)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 편집기 기본값과 같은 고정 4칸 탭
    const TABS: TabExpansion = TabExpansion::Fixed(4);

    fn sel(l1: u64, c1: u32, l2: u64, c2: u32) -> ColumnSelection {
        ColumnSelection::new(ColumnPos { line: l1, col: c1 }, ColumnPos { line: l2, col: c2 })
    }

    fn text(buf: &PieceTable) -> String {
        buf.to_full_string().unwrap()
    }

    #[test]
    fn display_columns_follow_width_rules() {
        assert_eq!(advance("abc", 0, TABS), 3);
        assert_eq!(advance("한글", 0, TABS), 4);
        assert_eq!(advance("漢字かな", 0, TABS), 8);
        // 결합 문자(é = e + U+0301)와 폭 없는 공백은 0칸
        assert_eq!(advance("e\u{301}x", 0, TABS), 2);
        assert_eq!(advance("a\u{200B}b", 0, TABS), 2);
        // 고정 탭은 위치와 무관, 탭 정지는 다음 배수까지
        assert_eq!(advance("a\tb", 0, TABS), 6);
        assert_eq!(advance("a\tb", 0, TabExpansion::Stops(4)), 5);
        assert_eq!(advance("\t", 6, TabExpansion::Stops(4)), 8);
        assert_eq!(char_width('\t', 0, TabExpansion::Fixed(0)), 1);

        assert_eq!(column_of_byte("a한b", 4, TABS), 3);
        // 문자 경계가 아닌 바이트는 앞쪽 경계로 내린다
        assert_eq!(column_of_byte("a한b", 2, TABS), 1);
    }

    #[test]
    fn columns_snap_to_nearest_char_boundary() {
        // "가나" : 가 = 0..2열, 나 = 2..4열
        assert_eq!(byte_of_column("가나", 0, TABS), (0, 0));
        assert_eq!(byte_of_column("가나", 1, TABS), (0, 0), "같은 거리면 왼쪽");
        assert_eq!(byte_of_column("가나", 2, TABS), (3, 0));
        assert_eq!(byte_of_column("가나", 4, TABS), (6, 0));
        // 줄 끝을 넘는 열은 가상 칸 수를 함께 돌려준다
        assert_eq!(byte_of_column("가나", 7, TABS), (6, 3));
        // 탭(0..4열) 가운데: 3열은 오른쪽 경계가 더 가깝다
        assert_eq!(byte_of_column("\tx", 3, TABS), (1, 0));
        assert_eq!(byte_of_column("\tx", 1, TABS), (0, 0));
        // 결합 문자는 앞 글자에 붙어 있다
        assert_eq!(byte_of_column("e\u{301}x", 1, TABS), (3, 0));
        assert_eq!(byte_of_column("", 2, TABS), (0, 2));
    }

    #[test]
    fn step_column_moves_by_character_boundaries() {
        // "가나" 경계: 0, 2, 4열
        assert_eq!(step_column("가나", 0, true, TABS), 2);
        assert_eq!(step_column("가나", 1, true, TABS), 2);
        assert_eq!(step_column("가나", 2, true, TABS), 4);
        assert_eq!(step_column("가나", 4, true, TABS), 5, "줄 끝 뒤는 한 칸씩");
        assert_eq!(step_column("가나", 4, false, TABS), 2);
        assert_eq!(step_column("가나", 3, false, TABS), 2);
        assert_eq!(step_column("가나", 2, false, TABS), 0);
        assert_eq!(step_column("가나", 0, false, TABS), 0);
        assert_eq!(step_column("가나", 7, false, TABS), 6);
        assert_eq!(step_column("\tx", 0, true, TABS), 4);
        assert_eq!(step_column("", MAX_COLUMN, true, TABS), MAX_COLUMN);
    }

    #[test]
    fn line_span_reports_virtual_space() {
        assert_eq!(line_span("abcdef", 2, 4, TABS), LineSpan { start: 2, end: 4, pad: 0, end_virtual: 0 });
        assert_eq!(line_span("abc", 2, 5, TABS), LineSpan { start: 2, end: 3, pad: 0, end_virtual: 2 });
        assert_eq!(line_span("a", 3, 5, TABS), LineSpan { start: 1, end: 1, pad: 2, end_virtual: 4 });
        assert_eq!(line_span("한글", 1, 3, TABS), LineSpan { start: 0, end: 3, pad: 0, end_virtual: 0 });
    }

    #[test]
    fn selection_geometry_and_limits() {
        let s = sel(5, 7, 2, 3);
        assert_eq!((s.first_line(), s.last_line(), s.line_count()), (2, 5, 4));
        assert_eq!((s.left(), s.right()), (3, 7));
        assert!(!s.is_zero_width());
        assert!(s.contains_line(2) && s.contains_line(5) && !s.contains_line(6));
        let z = s.collapsed_to(4);
        assert!(z.is_zero_width());
        assert_eq!((z.anchor.line, z.head.line), (5, 2));

        // 최대 줄 수와 최대 열을 넘지 않는다
        let big = sel(0, 0, 1_000_000, MAX_COLUMN + 50);
        assert_eq!(big.line_count(), MAX_COLUMN_LINES);
        assert_eq!(big.right(), MAX_COLUMN);
        let up = sel(20_000, 0, 0, 0);
        assert_eq!(up.first_line(), 20_000 - (MAX_COLUMN_LINES - 1));
    }

    #[test]
    fn typing_into_zero_width_block_pads_short_and_empty_lines() {
        let mut buf = PieceTable::from_str_copy("abcdef\nab\n\nabcdef\nuntouched");
        let block = sel(0, 4, 3, 4);
        let after = replace_block(&mut buf, &block, ColumnText::Same("X"), TABS, false).unwrap();
        assert_eq!(text(&buf), "abcdXef\nab  X\n    X\nabcdXef\nuntouched");
        assert_eq!(after, sel(0, 5, 3, 5));

        // 한 번의 실행 취소로 모든 줄이 돌아온다
        buf.undo().unwrap();
        assert_eq!(text(&buf), "abcdef\nab\n\nabcdef\nuntouched");
        assert!(!buf.is_dirty());
        buf.redo().unwrap();
        assert_eq!(text(&buf), "abcdXef\nab  X\n    X\nabcdXef\nuntouched");
    }

    #[test]
    fn replacing_block_content_keeps_mixed_line_endings() {
        let mut buf = PieceTable::from_str_copy("12345\r\n12\n123456\r12345");
        let block = sel(0, 1, 3, 3);
        let after = replace_block(&mut buf, &block, ColumnText::Same("한"), TABS, false).unwrap();
        // 짧은 줄(12)은 블록에 걸친 부분만 바뀌고 줄바꿈 종류는 그대로다
        assert_eq!(text(&buf), "1한45\r\n1한\n1한456\r1한45");
        assert_eq!(after.left(), 3);
        assert_eq!(buf.len_lines(), Some(4));
    }

    #[test]
    fn block_text_and_delete_use_display_columns() {
        let mut buf = PieceTable::from_str_copy("a한글b\n\tcd\nxyz\nq");
        // 1..5열: "한글" / 탭(0..4열)은 4칸 중 3칸이 블록 안이라 탭부터 "c" 까지 / "yz" / 가상 공간뿐인 줄은 빈 문자열
        let block = sel(0, 1, 3, 5);
        assert_eq!(block_text(&buf, &block, TABS, "\n").unwrap(), "한글\n\tc\nyz\n");
        assert_eq!(block_text(&buf, &block, TABS, "\r\n").unwrap(), "한글\r\n\tc\r\nyz\r\n");

        let after = delete_block(&mut buf, &block, TABS).unwrap();
        assert_eq!(text(&buf), "ab\nd\nx\nq");
        assert_eq!(after, block.collapsed_to(1));
        buf.undo().unwrap();
        assert_eq!(text(&buf), "a한글b\n\tcd\nxyz\nq");
    }

    #[test]
    fn backspace_and_delete_skip_lines_without_content_at_column() {
        let mut buf = PieceTable::from_str_copy("abcd\nab\nabcd\n");
        let block = sel(0, 3, 3, 3);
        let after = backspace_block(&mut buf, &block, TABS).unwrap();
        // 3열에 글자가 없는 2번째 줄(가상 공간)과 빈 마지막 줄은 그대로다
        assert_eq!(text(&buf), "abd\nab\nabd\n");
        assert_eq!(after, block.collapsed_to(2));

        let after = delete_forward_block(&mut buf, &after, TABS).unwrap();
        // 2열이 줄 끝인 2번째 줄은 다음 줄과 합치지 않는다
        assert_eq!(text(&buf), "ab\nab\nab\n");
        assert_eq!(after.left(), 2);
        buf.undo().unwrap();
        buf.undo().unwrap();
        assert_eq!(text(&buf), "abcd\nab\nabcd\n");

        // 모든 줄이 가상 공간이면 글자는 그대로 두고 블록만 왼쪽으로 옮긴다
        let far = sel(0, 9, 1, 9);
        let before = buf.generation();
        assert_eq!(backspace_block(&mut buf, &far, TABS).unwrap(), far.collapsed_to(8));
        assert_eq!(buf.generation(), before);
        // 줄 맨 앞에서는 아무것도 하지 않는다
        assert_eq!(backspace_block(&mut buf, &sel(0, 0, 2, 0), TABS).unwrap(), sel(0, 0, 2, 0));
        assert_eq!(text(&buf), "abcd\nab\nabcd\n");
    }

    #[test]
    fn backspace_removes_wide_characters_whole() {
        let mut buf = PieceTable::from_str_copy("가나다\nabcdef");
        let after = backspace_block(&mut buf, &sel(0, 4, 1, 4), TABS).unwrap();
        assert_eq!(text(&buf), "가다\nabcef");
        // 줄마다 지운 문자 폭이 다르면 더 왼쪽 열로 모은다
        assert_eq!(after.left(), 2);
    }

    #[test]
    fn per_line_paste_distributes_lines() {
        let mut buf = PieceTable::from_str_copy("a1\nb2\nc3");
        let pieces = paste_lines("X\nYY\r\nZ\n");
        assert_eq!(pieces, vec!["X", "YY", "Z"]);
        let after = replace_block(&mut buf, &sel(0, 1, 2, 1), ColumnText::PerLine(&pieces), TABS, false).unwrap();
        assert_eq!(text(&buf), "aX1\nbYY2\ncZ3");
        assert_eq!(after.left(), 3);
        assert!(replace_block(&mut buf, &sel(0, 0, 1, 0), ColumnText::Same("a\nb"), TABS, false).is_err());
        assert_eq!(paste_lines(""), vec![""]);
        assert_eq!(paste_lines("one"), vec!["one"]);
        assert_eq!(paste_lines("a\r\rb"), vec!["a", "", "b"]);
    }

    #[test]
    fn consecutive_typing_merges_into_one_undo_step() {
        let mut buf = PieceTable::from_str_copy("ab\nab");
        let mut block = sel(0, 1, 1, 1);
        // 이어 붙이기를 요청한 연속 입력은 한 번에 되돌린다
        for (i, ch) in ["x", "y", "z"].iter().enumerate() {
            block = replace_block(&mut buf, &block, ColumnText::Same(ch), TABS, i > 0).unwrap();
        }
        assert_eq!(text(&buf), "axyzb\naxyzb");
        buf.undo().unwrap();
        assert_eq!(text(&buf), "ab\nab");
    }

    #[test]
    fn positions_convert_between_bytes_and_columns() {
        let buf = PieceTable::from_str_copy("한a\n\tb");
        let p = Position { line: 0, column: 3 };
        assert_eq!(column_pos_of(&buf, p, TABS).unwrap(), ColumnPos { line: 0, col: 2 });
        assert_eq!(position_of_column(&buf, ColumnPos { line: 0, col: 2 }, TABS).unwrap(), p);
        // 가상 공간은 줄 끝으로 맞춘다
        assert_eq!(
            position_of_column(&buf, ColumnPos { line: 1, col: 30 }, TABS).unwrap(),
            Position { line: 1, column: 2 }
        );
        assert_eq!(column_pos_of(&buf, Position { line: 1, column: 1 }, TABS).unwrap().col, 4);
    }

    #[test]
    fn long_lines_are_read_only_up_to_needed_column() {
        // 앞부분만 읽어도 결과가 같아야 한다
        let long = "x".repeat(200_000);
        let mut buf = PieceTable::from_string(format!("{long}\nshort"));
        let block = sel(0, 3, 1, 3);
        let mut prefix = String::new();
        let mut complete = true;
        buf.for_each_line_range(0, 0, |_, range| {
            complete = read_line_prefix(&buf, range, 3, TABS, &mut prefix)?;
            Ok(())
        })
        .unwrap();
        assert!(!complete && prefix.len() < 4096, "긴 줄 전체를 읽으면 안 된다: {}", prefix.len());
        replace_block(&mut buf, &block, ColumnText::Same("|"), TABS, false).unwrap();
        let mut line = String::new();
        buf.read_line(0, &mut line).unwrap();
        assert_eq!(&line[..5], "xxx|x");
        assert_eq!(line.len(), 200_001);
        line.clear();
        buf.read_line(1, &mut line).unwrap();
        assert_eq!(line, "sho|rt");
    }

    #[test]
    fn tall_block_typing_uses_one_region_replacement_per_keystroke() {
        let lines: Vec<String> = (0..3000).map(|i| format!("{i:05}|tail")).collect();
        let original = lines.join("\n");
        let mut buf = PieceTable::from_string(original.clone());
        let mut block = sel(0, 5, 2999, 5);
        // 범위가 작으면 줄 수와 무관하게 입력 한 번에 조각이 몇 개만 늘어난다
        for (i, ch) in "abcdefghij".chars().enumerate() {
            let s = ch.to_string();
            block = replace_block(&mut buf, &block, ColumnText::Same(&s), TABS, i > 0).unwrap();
            assert!(buf.piece_count() <= 3 * (i + 1) + 1, "조각 수 {}", buf.piece_count());
        }
        let mut line = String::new();
        buf.read_line(2999, &mut line).unwrap();
        assert_eq!(line, "02999abcdefghij|tail");
        // 이어진 입력 전체가 실행 취소 한 번에 돌아간다
        buf.undo().unwrap();
        assert_eq!(text(&buf), original);
        assert!(!buf.is_dirty());
        buf.redo().unwrap();
        line.clear();
        buf.read_line(0, &mut line).unwrap();
        assert_eq!(line, "00000abcdefghij|tail");
    }

    #[test]
    fn block_over_huge_lines_is_edited_line_by_line_with_compaction() {
        // 블록 범위가 REGION_REPLACE_MAX_BYTES 를 넘으면 범위를 통째로 복사하지 않고 줄마다 바꾼다
        let line = "x".repeat(2000);
        let original = vec![line.as_str(); 600].join("\n");
        let mut buf = PieceTable::from_string(original.clone());
        let mut block = sel(0, 3, 599, 3);
        let mut peak = 0usize;
        for (i, ch) in "abcdefgh".chars().enumerate() {
            let s = ch.to_string();
            block = replace_block(&mut buf, &block, ColumnText::Same(&s), TABS, i > 0).unwrap();
            peak = peak.max(buf.piece_count());
        }
        // 조각이 일정 수를 넘으면 편집 범위를 합쳐 계속 늘지 않는다
        assert!(peak <= COMPACT_PIECE_THRESHOLD + 3 * 600, "조각 수 최대 {peak}");
        let mut first = String::new();
        buf.read_line(599, &mut first).unwrap();
        assert_eq!(&first[..12], "xxxabcdefghx");
        assert_eq!(first.len(), 2008);
        buf.undo().unwrap();
        assert_eq!(text(&buf), original);
    }

    #[test]
    fn edits_in_large_document_only_touch_block_lines() {
        let mut s = String::with_capacity(100_000 * 8);
        for i in 0..100_000 {
            s.push_str(&format!("{i:06}\n"));
        }
        let original = s.clone();
        let mut buf = PieceTable::from_string(s);
        let block = sel(50_000, 6, 50_999, 6);
        replace_block(&mut buf, &block, ColumnText::Same(";"), TABS, false).unwrap();
        let mut line = String::new();
        // 블록 줄은 바뀌고 블록 밖 줄은 그대로다
        for (l, expect) in [(49_999u64, "049999"), (50_000, "050000;"), (50_999, "050999;"), (51_000, "051000")] {
            line.clear();
            buf.read_line(l, &mut line).unwrap();
            assert_eq!(line, expect);
        }
        assert_eq!(buf.len_lines(), Some(100_001));
        buf.undo().unwrap();
        assert_eq!(text(&buf), original);
    }
}
