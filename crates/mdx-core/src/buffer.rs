//! 텍스트 버퍼 추상화 및 피스 테이블(piece table) 구현.
//!
//! 구현 계획 (HISTORY.md 결정 사항 D-05, PLAN.md Phase 1/3):
//! - 하나의 피스 테이블(`PieceTable`) 구현이 두 종류의 원본 저장소([`TextSource`])를 사용한다.
//!   - [`InMemorySource`] : 임계값([`crate::memory::LARGE_FILE_THRESHOLD_BYTES`]) 이하 파일 — 원본 전체를 메모리에 보관
//!   - `BlockCachedSource` : 대용량 파일 (Phase 3) — 위치 지정 읽기 + LRU 블록 캐시로 접근
//! - 편집 내용은 추가 버퍼(`add`)에 쌓이고 피스 목록만 바뀐다.
//! - 실행 취소/다시 실행은 역방향 편집 기록과 `BudgetKind::Undo` 예산 추적으로 관리한다.
//! - 줄 탐색은 희소 줄 인덱스([`SparseLineIndex`])를 사용해 줄 수에 비례한 메모리 사용을 피한다.

use std::collections::VecDeque;
use std::io::Write;
use std::ops::Range;
use std::sync::Arc;

use memchr::memchr2;

use crate::memory::BudgetTracker;

/// 희소 줄 인덱스 체크포인트 간격 (줄 수)
pub const SPARSE_LINE_INTERVAL: u64 = 256;

/// 대용량 블록 읽기 시 사용하는 임시 버퍼 크기
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// 문서 내 위치 (0부터 시작하는 줄 번호, 줄 안의 UTF-8 바이트 오프셋)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    /// 줄 번호 (0부터)
    pub line: u64,
    /// 줄 시작 기준 UTF-8 바이트 오프셋
    pub column: u32,
}

/// 선택 영역 (anchor 는 선택 시작점, head 는 커서 위치)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// 선택을 시작한 위치
    pub anchor: Position,
    /// 현재 커서 위치
    pub head: Position,
}

impl Selection {
    /// 빈 선택 (커서만 있음)
    pub fn caret(pos: Position) -> Self {
        Selection { anchor: pos, head: pos }
    }

    /// 선택 영역이 비어 있는지
    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// 앞쪽/뒤쪽 위치 순으로 정렬된 범위
    pub fn ordered(&self) -> (Position, Position) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }
}

/// 버퍼 오류
#[derive(Debug, thiserror::Error)]
pub enum BufferError {
    /// 범위를 벗어난 위치
    #[error("범위를 벗어난 위치: {0}")]
    OutOfRange(String),
    /// UTF-8 문자 경계가 아닌 위치
    #[error("문자 경계가 아닌 위치: {0}")]
    NotCharBoundary(u64),
    /// 원본 파일 읽기 실패 (대용량 모드)
    #[error("원본 파일 읽기 실패: {0}")]
    Io(#[from] std::io::Error),
    /// 원본 파일이 외부에서 변경됨 (대용량 모드에서 크기/수정 시각 불일치)
    #[error("원본 파일이 외부에서 변경되었습니다")]
    SourceChanged,
    /// 허용되지 않는 편집 (예: 수직 편집 글자에 줄바꿈 포함)
    #[error("허용되지 않는 편집: {0}")]
    InvalidEdit(String),
}

/// 텍스트 버퍼 인터페이스. 모든 오프셋은 UTF-8 바이트 기준이다.
pub trait TextBuffer {
    /// 전체 길이 (UTF-8 바이트)
    fn len_bytes(&self) -> u64;

    /// 줄 수. 대용량 파일에서 백그라운드 인덱싱이 끝나지 않았으면 None.
    fn len_lines(&self) -> Option<u64>;

    /// 지정한 줄의 내용(줄바꿈 제외)을 `out` 에 덧붙인다.
    /// 화면에 보이는 줄만 요청하도록 하여 대용량 파일에서도 메모리를 아낀다.
    fn read_line(&self, line: u64, out: &mut String) -> Result<(), BufferError>;

    /// 바이트 범위의 텍스트를 `out` 에 덧붙인다.
    fn read_range(&self, range: Range<u64>, out: &mut String) -> Result<(), BufferError>;

    /// 위치 → 바이트 오프셋
    fn offset_of(&self, pos: Position) -> Result<u64, BufferError>;

    /// 바이트 오프셋 → 위치
    fn position_of(&self, offset: u64) -> Result<Position, BufferError>;

    /// 텍스트 삽입
    fn insert(&mut self, offset: u64, text: &str) -> Result<(), BufferError>;

    /// 범위 삭제
    fn delete(&mut self, range: Range<u64>) -> Result<(), BufferError>;

    /// 마지막 저장 이후 변경 여부
    fn is_dirty(&self) -> bool;
}

/// 희소 줄 인덱스. `SPARSE_LINE_INTERVAL` 줄마다 시작 바이트 오프셋을 기록한다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SparseLineIndex {
    /// 각 체크포인트(0, N, 2N, ... 번째 줄)의 시작 바이트 오프셋
    pub checkpoints: Vec<u64>,
    /// 전체 줄바꿈 개수
    pub total_breaks: u64,
    /// 전체 바이트 길이
    pub total_bytes: u64,
}

impl SparseLineIndex {
    /// 바이트 슬라이스 전체를 한 번 훑어 희소 줄 인덱스를 만든다.
    pub fn from_bytes(bytes: &[u8]) -> Self {
        let mut builder = SparseLineBuilder::new();
        builder.feed(bytes);
        builder.finish()
    }

    /// 지정한 줄 번호 이하의 가장 가까운 체크포인트 (줄 번호, 바이트 오프셋) 를 돌려준다.
    pub fn floor_for_line(&self, line: u64) -> (u64, u64) {
        if self.checkpoints.is_empty() {
            return (0, 0);
        }
        let idx = (line / SPARSE_LINE_INTERVAL) as usize;
        let clamped = idx.min(self.checkpoints.len() - 1);
        (clamped as u64 * SPARSE_LINE_INTERVAL, self.checkpoints[clamped])
    }

    /// 지정한 바이트 오프셋 이하의 가장 가까운 체크포인트 (줄 번호, 바이트 오프셋) 를 돌려준다.
    pub fn floor_for_offset(&self, offset: u64) -> (u64, u64) {
        if self.checkpoints.is_empty() {
            return (0, 0);
        }
        let next_idx = self.checkpoints.partition_point(|&cp| cp <= offset);
        let idx = next_idx.saturating_sub(1);
        (idx as u64 * SPARSE_LINE_INTERVAL, self.checkpoints[idx])
    }
}

/// 스트리밍 방식으로 희소 줄 인덱스를 만드는 빌더 (대용량 백그라운드 인덱싱 공용)
#[derive(Debug)]
pub struct SparseLineBuilder {
    checkpoints: Vec<u64>,
    offset: u64,
    breaks: u64,
    pending_cr: bool,
}

impl Default for SparseLineBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SparseLineBuilder {
    /// 새 빌더 (0번 줄은 항상 오프셋 0)
    pub fn new() -> Self {
        SparseLineBuilder { checkpoints: vec![0], offset: 0, breaks: 0, pending_cr: false }
    }

    /// 바이트 청크를 입력한다. 청크 경계에 걸친 `\r\n` 도 정확히 처리한다.
    pub fn feed(&mut self, chunk: &[u8]) {
        if chunk.is_empty() {
            return;
        }
        let mut i = 0usize;
        // 직전 청크가 `\r` 로 끝났고 이번 청크 첫 바이트가 `\n` 이면 같은 줄바꿈의 일부로 합친다
        if self.pending_cr {
            self.pending_cr = false;
            if chunk[0] == b'\n' {
                i = 1;
                if self.breaks.is_multiple_of(SPARSE_LINE_INTERVAL) {
                    // pending_cr 시점에 이미 체크포인트가 기록되었을 수 있으므로 직전 체크포인트 위치를 `\n` 뒤로 보정
                    if let Some(last) = self.checkpoints.last_mut()
                        && *last == self.offset
                    {
                        *last = self.offset + 1;
                    }
                }
            }
        }

        // memchr2 로 `\n` 과 `\r` 만 빠르게 건너뛰며 줄바꿈을 센다
        while i < chunk.len() {
            let Some(rel) = memchr2(b'\n', b'\r', &chunk[i..]) else { break };
            let pos = i + rel;
            let b = chunk[pos];
            if b == b'\r' {
                if pos + 1 < chunk.len() {
                    let advance = if chunk[pos + 1] == b'\n' { 2 } else { 1 };
                    self.record_break(self.offset + pos as u64 + advance as u64);
                    i = pos + advance;
                } else {
                    self.record_break(self.offset + pos as u64 + 1);
                    self.pending_cr = true;
                    i = pos + 1;
                }
            } else {
                self.record_break(self.offset + pos as u64 + 1);
                i = pos + 1;
            }
        }
        self.offset += chunk.len() as u64;
    }

    /// 줄바꿈 1개를 기록하고 간격마다 체크포인트를 추가한다.
    fn record_break(&mut self, next_line_start: u64) {
        self.breaks += 1;
        if self.breaks.is_multiple_of(SPARSE_LINE_INTERVAL) {
            self.checkpoints.push(next_line_start);
        }
    }

    /// 완성된 희소 줄 인덱스를 반환한다.
    pub fn finish(self) -> SparseLineIndex {
        SparseLineIndex {
            checkpoints: self.checkpoints,
            total_breaks: self.breaks,
            total_bytes: self.offset,
        }
    }
}

/// 피스 테이블의 원본 저장소 인터페이스 (메모리 또는 대용량 블록 캐시)
pub trait TextSource: Send + Sync {
    /// 원본 전체 바이트 길이
    fn len_bytes(&self) -> u64;

    /// 지정 바이트 범위를 읽어 `out` 에 덧붙인다.
    fn read_bytes(&self, range: Range<u64>, out: &mut Vec<u8>) -> Result<(), BufferError>;

    /// 희소 줄 인덱스가 준비되어 있으면 반환한다. (대용량 백그라운드 인덱싱 중이면 None 가능)
    fn sparse_index(&self) -> Option<Arc<SparseLineIndex>>;

    /// 원본 파일이 외부에서 변경되지 않았는지 확인한다.
    fn validate_unchanged(&self) -> Result<(), BufferError> {
        Ok(())
    }
}

/// 메모리 기반 원본 저장소 (32MB 이하 파일용)
#[derive(Debug)]
pub struct InMemorySource {
    bytes: Vec<u8>,
    index: Arc<SparseLineIndex>,
    budget: Option<Arc<BudgetTracker>>,
    reserved: u64,
}

impl InMemorySource {
    /// UTF-8 문자열로 원본 저장소를 만든다.
    pub fn from_string(text: String) -> Self {
        let bytes = text.into_bytes();
        let index = Arc::new(SparseLineIndex::from_bytes(&bytes));
        InMemorySource { bytes, index, budget: None, reserved: 0 }
    }

    /// 문서 메모리 예산 추적기를 연결한다.
    pub fn with_budget(mut self, budget: Arc<BudgetTracker>) -> Self {
        let len = self.bytes.len() as u64;
        if budget.try_reserve(len) {
            self.reserved = len;
        }
        self.budget = Some(budget);
        self
    }
}

impl Drop for InMemorySource {
    fn drop(&mut self) {
        if let Some(budget) = &self.budget
            && self.reserved > 0
        {
            budget.release(self.reserved);
        }
    }
}

impl TextSource for InMemorySource {
    fn len_bytes(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_bytes(&self, range: Range<u64>, out: &mut Vec<u8>) -> Result<(), BufferError> {
        let start = range.start as usize;
        let end = range.end as usize;
        if end < start || end > self.bytes.len() {
            return Err(BufferError::OutOfRange(format!("{start}..{end} (len={})", self.bytes.len())));
        }
        out.extend_from_slice(&self.bytes[start..end]);
        Ok(())
    }

    fn sparse_index(&self) -> Option<Arc<SparseLineIndex>> {
        Some(Arc::clone(&self.index))
    }
}

/// 피스 출처
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SourceKind {
    /// 읽기 전용 원본
    Original,
    /// 편집 추가 버퍼
    Add,
}

/// 피스 테이블의 단일 조각
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    source: SourceKind,
    /// 해당 저장소 내 시작 바이트 오프셋
    start: u64,
    /// 바이트 길이
    len: u64,
    /// 이 조각 내부에 포함된 줄바꿈 개수 (`\r\n`, `\n`, `\r`)
    breaks: u64,
    /// 첫 바이트가 `\n` 인지 (직전 조각이 `\r` 로 끝날 때 경계 합치기용)
    starts_with_lf: bool,
    /// 마지막 바이트가 `\r` 인지
    ends_with_cr: bool,
}

/// 실행 취소 / 다시 실행 항목
#[derive(Clone, Debug)]
struct UndoEntry {
    /// 편집 시작 바이트 오프셋
    offset: u64,
    /// 삭제된 텍스트 (삽입이었다면 빈 문자열)
    removed: String,
    /// 새로 삽입된 텍스트 (삭제였다면 빈 문자열)
    inserted: String,
    /// 그룹화 가능 여부 (연속 타자 합치기용)
    coalesce: bool,
    /// 실행 취소 묶음 ID (0 이면 단독 항목). 같은 ID 의 연속 항목은 한 번에 되돌린다. (18.1 수직 편집)
    group: u64,
}

/// 진행 중인 실행 취소 묶음 상태 ([`PieceTable::with_undo_group`])
#[derive(Clone, Copy, Debug)]
struct UndoGroup {
    /// 이번 묶음에 기록하는 항목의 묶음 ID
    id: u64,
    /// 예산 초과 등으로 묶음 일부가 기록에서 사라졌는지. 이후 항목도 기록하지 않아 일부만 되돌리는 일을 막는다.
    broken: bool,
}

impl UndoEntry {
    /// 이 항목이 점유하는 대략적인 힙 메모리 크기 (바이트)
    fn estimated_bytes(&self) -> u64 {
        (std::mem::size_of::<Self>() + self.removed.capacity() + self.inserted.capacity()) as u64
    }
}

/// 피스 테이블 기반 텍스트 버퍼.
///
/// 일반 파일([`InMemorySource`])과 대용량 파일([`TextSource`])을 동일한 코드로 처리한다.
pub struct PieceTable {
    original: Box<dyn TextSource>,
    add: String,
    pieces: Vec<Piece>,
    total_bytes: u64,
    /// 저장/열기 이후 편집 세대 번호 (실행 취소로 저장 지점에 돌아오면 dirty 가 false 가 됨)
    generation: u64,
    clean_generation: u64,
    /// 실행 취소 / 다시 실행 스택
    undo_stack: VecDeque<UndoEntry>,
    redo_stack: Vec<UndoEntry>,
    undo_budget: Option<Arc<BudgetTracker>>,
    undo_reserved: u64,
    /// 진행 중인 실행 취소 묶음 (없으면 각 편집이 단독 항목)
    undo_group: Option<UndoGroup>,
    /// 마지막으로 발급한 실행 취소 묶음 ID
    last_undo_group_id: u64,
    /// 문서 텍스트 예산 추적기 (추가 버퍼 증가분)
    doc_budget: Option<Arc<BudgetTracker>>,
    add_reserved: u64,
    /// 원본 희소 줄 인덱스가 준비되어 조각별 줄바꿈 수가 동기화되었는지 여부
    original_breaks_ready: bool,
}

impl Drop for PieceTable {
    fn drop(&mut self) {
        if let Some(b) = &self.undo_budget
            && self.undo_reserved > 0
        {
            b.release(self.undo_reserved);
        }
        if let Some(b) = &self.doc_budget
            && self.add_reserved > 0
        {
            b.release(self.add_reserved);
        }
    }
}

impl PieceTable {
    /// 빈 버퍼를 만든다.
    pub fn empty() -> Self {
        Self::from_string(String::new())
    }

    /// 문자열 복사본으로 버퍼를 만든다.
    pub fn from_str_copy(text: &str) -> Self {
        Self::from_string(text.to_string())
    }

    /// 소유한 문자열로 버퍼를 만든다.
    pub fn from_string(text: String) -> Self {
        Self::from_source(Box::new(InMemorySource::from_string(text)))
    }

    /// 임의의 [`TextSource`] 로 버퍼를 만든다.
    /// 희소 줄 인덱스가 아직 준비되지 않은 대용량 파일은 전체 스캔 없이 즉시 연다.
    pub fn from_source(original: Box<dyn TextSource>) -> Self {
        let len = original.len_bytes();
        let idx_opt = original.sparse_index();
        let original_breaks_ready = len == 0 || idx_opt.is_some();
        let mut pieces = Vec::new();
        if len > 0 {
            let (breaks, starts_with_lf, ends_with_cr) = if let Some(idx) = idx_opt {
                let mut first = Vec::with_capacity(1);
                let _ = original.read_bytes(0..1, &mut first);
                let mut last = Vec::with_capacity(1);
                let _ = original.read_bytes(len - 1..len, &mut last);
                (idx.total_breaks, first.first() == Some(&b'\n'), last.first() == Some(&b'\r'))
            } else {
                let mut first = Vec::with_capacity(1);
                let _ = original.read_bytes(0..1, &mut first);
                let mut last = Vec::with_capacity(1);
                let _ = original.read_bytes(len - 1..len, &mut last);
                (0, first.first() == Some(&b'\n'), last.first() == Some(&b'\r'))
            };
            pieces.push(Piece {
                source: SourceKind::Original,
                start: 0,
                len,
                breaks,
                starts_with_lf,
                ends_with_cr,
            });
        }
        PieceTable {
            original,
            add: String::new(),
            pieces,
            total_bytes: len,
            generation: 0,
            clean_generation: 0,
            undo_stack: VecDeque::new(),
            redo_stack: Vec::new(),
            undo_budget: None,
            undo_reserved: 0,
            undo_group: None,
            last_undo_group_id: 0,
            doc_budget: None,
            add_reserved: 0,
            original_breaks_ready,
        }
    }

    /// 백그라운드 희소 줄 인덱싱이 끝났다면 원본 조각들의 줄바꿈 수를 동기화한다.
    pub fn sync_background_index(&mut self) -> bool {
        if self.original_breaks_ready {
            return true;
        }
        let Some(idx) = self.original.sparse_index() else {
            return false;
        };
        for piece in &mut self.pieces {
            if piece.source == SourceKind::Original {
                if piece.start == 0 && piece.len == self.original.len_bytes() {
                    piece.breaks = idx.total_breaks;
                } else if let Ok((b, slf, ecr)) =
                    measure_source_range(self.original.as_ref(), piece.start..piece.start + piece.len)
                {
                    piece.breaks = b;
                    piece.starts_with_lf = slf;
                    piece.ends_with_cr = ecr;
                }
            }
        }
        self.original_breaks_ready = true;
        true
    }

    /// `offset` 이하에서 가장 가까운 UTF-8 문자 경계 오프셋을 반환한다.
    pub fn floor_char_boundary(&self, offset: u64) -> Result<u64, BufferError> {
        let mut pos = offset.min(self.total_bytes);
        if pos == 0 || pos == self.total_bytes {
            return Ok(pos);
        }
        for _ in 0..4 {
            let b = self.byte_at(pos)?;
            if (b & 0b1100_0000) != 0b1000_0000 {
                return Ok(pos);
            }
            if pos == 0 {
                return Ok(0);
            }
            pos -= 1;
        }
        Ok(pos)
    }

    /// 지정 줄의 일부 구간(`byte_offset..`)만 최대 `max_bytes` 만큼 읽고, 줄 전체 바이트 길이를 반환한다.
    /// 수 MB 한 줄 파일에서도 화면에 보이는 창만 읽기 위해 사용한다. (Phase 3.6)
    pub fn read_line_window(
        &self,
        line: u64,
        byte_offset: u64,
        max_bytes: usize,
        out: &mut String,
    ) -> Result<u64, BufferError> {
        let (start, end) = self.line_byte_bounds(line)?;
        let line_len = end - start;
        if byte_offset >= line_len {
            return Ok(line_len);
        }
        let raw_s = start + byte_offset;
        let raw_e = (raw_s + max_bytes as u64).min(end);
        let win_s = self.floor_char_boundary(raw_s)?;
        let win_e = self.floor_char_boundary(raw_e)?.max(win_s);
        self.read_range(win_s..win_e, out)?;
        Ok(line_len)
    }

    /// 실행 취소 예산 추적기를 설정한다. (`BudgetKind::Undo`)
    pub fn set_undo_budget(&mut self, budget: Arc<BudgetTracker>) {
        self.undo_budget = Some(budget);
    }

    /// 문서 추가 버퍼 예산 추적기를 설정한다. (`BudgetKind::Documents`)
    pub fn set_doc_budget(&mut self, budget: Arc<BudgetTracker>) {
        self.doc_budget = Some(budget);
    }

    /// 현재 상태를 저장 완료 지점으로 표시한다.
    pub fn mark_clean(&mut self) {
        self.clean_generation = self.generation;
    }

    /// 누적 편집 세대 번호 (변경 감지에 사용)
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 원본 저장소에서 파일 변경 여부를 검사한다.
    pub fn validate_source(&self) -> Result<(), BufferError> {
        self.original.validate_unchanged()
    }

    /// 실행 취소 가능 여부
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// 다시 실행 가능 여부
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// 실행 취소. 성공하면 복원할 커서 오프셋을 반환한다.
    ///
    /// 묶음([`Self::with_undo_group`])으로 기록된 편집은 묶음 전체를 기록의 역순으로 되돌리고,
    /// 마지막으로 되돌린 항목(묶음에서 가장 먼저 적용한 편집)의 커서를 반환한다.
    pub fn undo(&mut self) -> Result<Option<u64>, BufferError> {
        let Some(first) = self.undo_stack.pop_back() else { return Ok(None) };
        let group = first.group;
        let mut cursor = self.revert_entry(&first)?;
        self.redo_stack.push(first);
        self.generation = self.generation.wrapping_sub(1);
        // 같은 묶음에 속한 나머지 항목을 이어서 되돌린다
        while group != 0 && self.undo_stack.back().is_some_and(|e| e.group == group) {
            let Some(entry) = self.undo_stack.pop_back() else { break };
            cursor = self.revert_entry(&entry)?;
            self.redo_stack.push(entry);
            self.generation = self.generation.wrapping_sub(1);
        }
        // undo/redo 합산 예산이 유지되므로 반납은 하지 않는다 (redo 스택을 비울 때 반납)
        Ok(Some(cursor))
    }

    /// 다시 실행. 성공하면 이동할 커서 오프셋을 반환한다.
    ///
    /// 묶음은 원래 적용 순서대로 모두 다시 실행하고, 처음 다시 실행한 항목의 커서를 반환한다.
    pub fn redo(&mut self) -> Result<Option<u64>, BufferError> {
        let Some(first) = self.redo_stack.pop() else { return Ok(None) };
        let group = first.group;
        let cursor = self.reapply_entry(&first)?;
        self.undo_stack.push_back(first);
        self.generation = self.generation.wrapping_add(1);
        // 같은 묶음에 속한 나머지 항목을 원래 순서대로 다시 실행한다
        while group != 0 && self.redo_stack.last().is_some_and(|e| e.group == group) {
            let Some(entry) = self.redo_stack.pop() else { break };
            self.reapply_entry(&entry)?;
            self.undo_stack.push_back(entry);
            self.generation = self.generation.wrapping_add(1);
        }
        Ok(Some(cursor))
    }

    /// 실행 취소 항목 하나를 되돌리고 커서 오프셋을 반환한다.
    fn revert_entry(&mut self, entry: &UndoEntry) -> Result<u64, BufferError> {
        if !entry.inserted.is_empty() {
            let end = entry.offset + entry.inserted.len() as u64;
            self.apply_delete(entry.offset..end)?;
        }
        if !entry.removed.is_empty() {
            self.apply_insert(entry.offset, &entry.removed)?;
        }
        Ok(entry.offset + entry.removed.len() as u64)
    }

    /// 실행 취소 항목 하나를 다시 적용하고 커서 오프셋을 반환한다.
    fn reapply_entry(&mut self, entry: &UndoEntry) -> Result<u64, BufferError> {
        if !entry.removed.is_empty() {
            let end = entry.offset + entry.removed.len() as u64;
            self.apply_delete(entry.offset..end)?;
        }
        if !entry.inserted.is_empty() {
            self.apply_insert(entry.offset, &entry.inserted)?;
        }
        Ok(entry.offset + entry.inserted.len() as u64)
    }

    /// `f` 안에서 일어난 모든 편집을 실행 취소 묶음 하나로 기록한다. (18.1 수직 편집)
    ///
    /// - 묶음은 실행 취소/다시 실행 한 번에 통째로 처리되고, 예산 초과로 밀려날 때도 통째로 버려진다.
    /// - `merge_with_previous` 가 true 이고 바로 앞 기록이 묶음이면 그 묶음에 이어 붙인다
    ///   (연속 입력을 하나로 되돌리기 위함. 이어 붙여도 되는지는 호출하는 쪽이 판단한다).
    /// - 이미 묶음 안에서 호출하면 바깥 묶음에 그대로 포함된다.
    pub fn with_undo_group<R>(&mut self, merge_with_previous: bool, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.undo_group.is_some() {
            return f(self);
        }
        let id = match self.undo_stack.back() {
            Some(back) if merge_with_previous && back.group != 0 => back.group,
            _ => {
                self.last_undo_group_id += 1;
                self.last_undo_group_id
            }
        };
        self.undo_group = Some(UndoGroup { id, broken: false });
        let result = f(self);
        self.undo_group = None;
        result
    }

    /// 범위를 `text` 로 바꾼다. 삭제와 삽입을 실행 취소 항목 하나로 기록한다.
    pub fn replace(&mut self, range: Range<u64>, text: &str) -> Result<(), BufferError> {
        if range.start == range.end {
            return self.insert(range.start, text);
        }
        if text.is_empty() {
            return self.delete(range);
        }
        if range.start > range.end || range.end > self.total_bytes {
            return Err(BufferError::OutOfRange(format!("{}..{}", range.start, range.end)));
        }
        self.ensure_char_boundary(range.start)?;
        self.ensure_char_boundary(range.end)?;
        // undo 예산보다 큰 삭제는 삭제 문자열을 메모리에 올리지 않고 undo 를 비운다 (`delete` 와 동일 기준)
        let del_len = range.end - range.start;
        let record_undo = match &self.undo_budget {
            Some(b) => del_len <= b.limit(),
            None => del_len <= crate::memory::DEFAULT_BUDGETS[5].1,
        };
        let mut removed = String::new();
        if record_undo {
            self.read_range(range.clone(), &mut removed)?;
        }
        self.apply_delete(range.clone())?;
        self.apply_insert(range.start, text)?;
        if record_undo {
            self.push_undo(UndoEntry {
                offset: range.start,
                removed,
                inserted: text.to_string(),
                coalesce: false,
                group: 0,
            });
        } else {
            self.clear_undo_stack();
        }
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    /// 현재 조각 수. 줄·위치 탐색 비용이 조각 수에 비례하므로 조각이 많이 늘어나는 편집 뒤 정리 판단에 쓴다.
    pub fn piece_count(&self) -> usize {
        self.pieces.len()
    }

    /// 범위를 덮는 여러 조각을 하나로 합친다. 문서 내용·편집 세대·실행 취소 기록은 바뀌지 않는다.
    ///
    /// 여러 줄 수직 편집은 줄마다 조각을 남기므로, 계속 입력하면 조각 수가 늘어 모든 줄 탐색이 느려진다.
    /// 범위 글자를 추가 버퍼에 한 번 복사하므로 `max_bytes` 보다 큰 범위는 합치지 않는다. 합쳤으면 true.
    pub fn compact_range(&mut self, range: Range<u64>, max_bytes: u64) -> Result<bool, BufferError> {
        if range.start >= range.end || range.end > self.total_bytes || range.end - range.start > max_bytes {
            return Ok(false);
        }
        self.ensure_char_boundary(range.start)?;
        self.ensure_char_boundary(range.end)?;
        let (first, _) = self.locate_piece(range.start);
        let (last, _) = self.locate_piece(range.end - 1);
        // 조각이 셋 이상일 때만 합칠 이득이 있다 (가장자리는 잘린 조각으로 남음)
        if last < first + 2 {
            return Ok(false);
        }
        let mut text = String::new();
        self.read_range(range.clone(), &mut text)?;
        self.apply_delete(range.clone())?;
        self.apply_insert(range.start, &text)?;
        Ok(true)
    }

    /// `first..=last` 줄의 내용 범위(줄바꿈 제외)를 위에서부터 차례로 `f` 에 넘긴다.
    ///
    /// 첫 줄 위치만 찾고 다음 줄은 앞 줄 끝에서 이어 찾으므로 줄마다 문서 처음부터 다시 세지 않는다.
    /// 문서 끝을 넘는 줄은 건너뛴다.
    pub fn for_each_line_range(
        &self,
        first: u64,
        last: u64,
        mut f: impl FnMut(u64, Range<u64>) -> Result<(), BufferError>,
    ) -> Result<(), BufferError> {
        if first > last {
            return Ok(());
        }
        let (mut start, mut end) = self.line_byte_bounds(first)?;
        let mut line = first;
        // 줄 끝의 줄바꿈(`\r\n` 은 2바이트, `\n`/`\r` 은 1바이트)을 건너뛰어 다음 줄로 이동한다
        loop {
            f(line, start..end)?;
            if line >= last || end >= self.total_bytes {
                return Ok(());
            }
            let crlf = self.byte_at(end)? == b'\r' && end + 1 < self.total_bytes && self.byte_at(end + 1)? == b'\n';
            start = end + if crlf { 2 } else { 1 };
            end = self.find_line_end_from(start)?;
            line += 1;
        }
    }

    /// 전체 내용을 문자열로 모은다. (소용량 파일/테스트용. 대용량 파일에는 [`Self::write_to`] 사용)
    pub fn to_full_string(&self) -> Result<String, BufferError> {
        let mut out = String::with_capacity(self.total_bytes.min(32 * 1024 * 1024) as usize);
        self.read_range(0..self.total_bytes, &mut out)?;
        Ok(out)
    }

    /// 버퍼 전체를 스트리밍으로 `writer` 에 쓴다. 대용량 파일도 고정 메모리로 출력한다.
    pub fn write_to<W: Write>(&self, writer: &mut W) -> Result<(), BufferError> {
        let mut scratch = Vec::with_capacity(STREAM_CHUNK_BYTES);
        // 모든 피스를 순서대로 스트리밍 복사
        for piece in &self.pieces {
            match piece.source {
                SourceKind::Add => {
                    let s = &self.add.as_bytes()[piece.start as usize..(piece.start + piece.len) as usize];
                    writer.write_all(s)?;
                }
                SourceKind::Original => {
                    let mut pos = piece.start;
                    let end = piece.start + piece.len;
                    while pos < end {
                        let next = (pos + STREAM_CHUNK_BYTES as u64).min(end);
                        scratch.clear();
                        self.original.read_bytes(pos..next, &mut scratch)?;
                        writer.write_all(&scratch)?;
                        pos = next;
                    }
                }
            }
        }
        Ok(())
    }

    /// 조각 내부와 인접 조각 경계를 합산해 전체 줄바꿈 개수를 계산한다.
    fn total_breaks(&self) -> u64 {
        let mut breaks = 0u64;
        let mut prev_cr = false;
        // 각 조각의 줄바꿈을 더하고 `\r` | `\n` 경계가 겹친 경우 1을 뺀다
        for piece in &self.pieces {
            breaks += self.piece_breaks(piece);
            if prev_cr && piece.starts_with_lf {
                breaks -= 1;
            }
            prev_cr = piece.ends_with_cr;
        }
        breaks
    }

    /// 조각 하나의 줄바꿈 수를 반환한다. 백그라운드 인덱싱이 막 끝난 경우 희소 인덱스에서 즉시 보정한다.
    fn piece_breaks(&self, piece: &Piece) -> u64 {
        if !self.original_breaks_ready && piece.source == SourceKind::Original {
            if piece.start == 0
                && piece.len == self.original.len_bytes()
                && let Some(idx) = self.original.sparse_index()
            {
                return idx.total_breaks;
            }
            if self.original.sparse_index().is_some() {
                return measure_source_range(self.original.as_ref(), piece.start..piece.start + piece.len)
                    .map(|(b, _, _)| b)
                    .unwrap_or(piece.breaks);
            }
        }
        piece.breaks
    }

    /// `add` 버퍼에 텍스트를 추가하고 추가 예산이 있으면 갱신한다.
    fn append_to_add(&mut self, text: &str) -> u64 {
        let start = self.add.len() as u64;
        self.add.push_str(text);
        if let Some(budget) = &self.doc_budget {
            let new_len = self.add.len() as u64;
            if new_len > self.add_reserved {
                let delta = new_len - self.add_reserved;
                if budget.try_reserve(delta) {
                    self.add_reserved = new_len;
                }
            }
        }
        start
    }

    /// 실행 취소 기록을 추가한다. 예산 초과 시 오래된 항목을 제거한다.
    fn push_undo(&mut self, mut entry: UndoEntry) {
        self.clear_redo();

        // 묶음 진행 중이면 묶음 ID 를 붙이고 단일 문자 합치기는 하지 않는다
        if let Some(group) = self.undo_group {
            if group.broken {
                return;
            }
            entry.group = group.id;
            entry.coalesce = false;
        }

        // 연속 단일 문자 삽입(줄바꿈 제외)은 하나의 실행 취소 단위로 합친다
        if entry.coalesce
            && entry.removed.is_empty()
            && !entry.inserted.contains(['\n', '\r'])
            && let Some(last) = self.undo_stack.back_mut()
            && last.coalesce
            && last.removed.is_empty()
            && !last.inserted.contains(['\n', '\r'])
            && last.offset + last.inserted.len() as u64 == entry.offset
            && last.inserted.len() + entry.inserted.len() <= 256
        {
            let before = last.estimated_bytes();
            last.inserted.push_str(&entry.inserted);
            let after = last.estimated_bytes();
            let delta = after.saturating_sub(before);
            if let Some(budget) = self.undo_budget.clone()
                && delta > 0
            {
                // 합쳐지는 마지막 항목 하나는 남기고 오래된 단위부터 비운다
                while !budget.try_reserve(delta) {
                    if self.undo_stack.len() <= 1 || !self.evict_oldest_undo() {
                        break;
                    }
                }
                self.undo_reserved += delta;
            }
            return;
        }

        let cost = entry.estimated_bytes();
        if let Some(budget) = self.undo_budget.clone() {
            if cost > budget.limit() {
                // 예산 자체보다 큰 단일 편집은 실행 취소 기록을 생략한다
                self.clear_undo_stack();
                return;
            }
            let mut reserved = budget.try_reserve(cost);
            // 예산이 생길 때까지 가장 오래된 단위(묶음은 통째로)부터 버린다
            while !reserved && self.evict_oldest_undo() {
                reserved = budget.try_reserve(cost);
            }
            // 진행 중인 묶음 자신이 밀려났다면 남은 항목도 기록하지 않는다
            if self.undo_group.is_some_and(|g| g.broken) {
                if reserved {
                    budget.release(cost);
                }
                return;
            }
            self.undo_reserved += cost;
        }
        self.undo_stack.push_back(entry);
    }

    /// 가장 오래된 실행 취소 단위를 버리고 예산을 반납한다. 묶음이면 묶음 전체를 버린다.
    /// 버릴 항목이 없으면 false.
    fn evict_oldest_undo(&mut self) -> bool {
        let Some(old) = self.undo_stack.pop_front() else { return false };
        let group = old.group;
        let mut freed = old.estimated_bytes();
        // 같은 묶음의 이어지는 항목도 함께 버려 묶음 일부만 되돌리는 일이 없게 한다
        while group != 0 && self.undo_stack.front().is_some_and(|e| e.group == group) {
            if let Some(e) = self.undo_stack.pop_front() {
                freed += e.estimated_bytes();
            }
        }
        if group != 0
            && let Some(active) = &mut self.undo_group
            && active.id == group
        {
            active.broken = true;
        }
        if let Some(budget) = &self.undo_budget {
            let release = freed.min(self.undo_reserved);
            budget.release(release);
            self.undo_reserved -= release;
        }
        true
    }

    /// 다시 실행 스택 비우기 (예산 반납 포함)
    fn clear_redo(&mut self) {
        if self.redo_stack.is_empty() {
            return;
        }
        if let Some(budget) = &self.undo_budget {
            let freed: u64 = self.redo_stack.iter().map(UndoEntry::estimated_bytes).sum();
            let release = freed.min(self.undo_reserved);
            budget.release(release);
            self.undo_reserved -= release;
        }
        self.redo_stack.clear();
    }

    /// 실행 취소 스택 전체 비우기
    fn clear_undo_stack(&mut self) {
        // 묶음 진행 중이면 앞부분이 사라졌으므로 나머지도 기록하지 않는다
        if let Some(active) = &mut self.undo_group {
            active.broken = true;
        }
        self.clear_redo();
        if let Some(budget) = &self.undo_budget
            && self.undo_reserved > 0
        {
            budget.release(self.undo_reserved);
            self.undo_reserved = 0;
        }
        self.undo_stack.clear();
    }

    /// 지정 바이트 오프셋이 속한 조각 인덱스와 조각 내 오프셋을 찾는다.
    fn locate_piece(&self, offset: u64) -> (usize, u64) {
        let mut cur = 0u64;
        // 조각을 순회하며 오프셋이 속한 위치를 찾는다
        for (idx, p) in self.pieces.iter().enumerate() {
            if offset < cur + p.len {
                return (idx, offset - cur);
            }
            cur += p.len;
        }
        (self.pieces.len(), 0)
    }

    /// 지정 오프셋이 UTF-8 문자 경계인지 확인한다.
    fn ensure_char_boundary(&self, offset: u64) -> Result<(), BufferError> {
        if offset > self.total_bytes {
            return Err(BufferError::OutOfRange(format!("{offset} > {}", self.total_bytes)));
        }
        if offset == 0 || offset == self.total_bytes {
            return Ok(());
        }
        let byte = self.byte_at(offset)?;
        // UTF-8 후속 바이트(10xxxxxx)는 문자 경계가 아니다
        if (byte & 0b1100_0000) == 0b1000_0000 {
            return Err(BufferError::NotCharBoundary(offset));
        }
        Ok(())
    }

    /// 지정 오프셋의 단일 바이트 조회
    fn byte_at(&self, offset: u64) -> Result<u8, BufferError> {
        let (idx, inner) = self.locate_piece(offset);
        let piece = self.pieces.get(idx).ok_or_else(|| BufferError::OutOfRange(offset.to_string()))?;
        let pos = piece.start + inner;
        match piece.source {
            SourceKind::Add => Ok(self.add.as_bytes()[pos as usize]),
            SourceKind::Original => {
                let mut buf = Vec::with_capacity(1);
                self.original.read_bytes(pos..pos + 1, &mut buf)?;
                Ok(buf[0])
            }
        }
    }

    /// 한 조각의 부분 범위로 새 조각 메타데이터를 만든다.
    fn slice_piece(&self, piece: &Piece, rel_start: u64, rel_len: u64) -> Result<Piece, BufferError> {
        let start = piece.start + rel_start;
        let (breaks, starts_with_lf, ends_with_cr) = match piece.source {
            SourceKind::Add => measure_bytes(&self.add.as_bytes()[start as usize..(start + rel_len) as usize]),
            SourceKind::Original => {
                if !self.original_breaks_ready
                    && self.original.sparse_index().is_none()
                    && rel_len > STREAM_CHUNK_BYTES as u64
                {
                    let mut first = Vec::with_capacity(1);
                    self.original.read_bytes(start..start + 1, &mut first)?;
                    let mut last = Vec::with_capacity(1);
                    self.original.read_bytes(start + rel_len - 1..start + rel_len, &mut last)?;
                    (0, first.first() == Some(&b'\n'), last.first() == Some(&b'\r'))
                } else {
                    measure_source_range(self.original.as_ref(), start..start + rel_len)?
                }
            }
        };
        Ok(Piece {
            source: piece.source,
            start,
            len: rel_len,
            breaks,
            starts_with_lf,
            ends_with_cr,
        })
    }

    /// 내부 삽입 수행 (실행 취소 스택을 건드리지 않음)
    fn apply_insert(&mut self, offset: u64, text: &str) -> Result<(), BufferError> {
        self.ensure_char_boundary(offset)?;
        if text.is_empty() {
            return Ok(());
        }
        let add_start = self.append_to_add(text);
        let (breaks, starts_with_lf, ends_with_cr) = measure_bytes(text.as_bytes());
        let new_piece = Piece {
            source: SourceKind::Add,
            start: add_start,
            len: text.len() as u64,
            breaks,
            starts_with_lf,
            ends_with_cr,
        };

        let (idx, inner) = self.locate_piece(offset);
        if inner == 0 {
            // 직전 조각이 add 버퍼의 바로 앞 끝과 이어지면 하나로 합친다
            if idx > 0 {
                let prev = &self.pieces[idx - 1];
                if prev.source == SourceKind::Add && prev.start + prev.len == new_piece.start {
                    let prev_start = prev.start;
                    let merged_len = prev.len + new_piece.len;
                    let (b, slf, ecr) =
                        measure_bytes(&self.add.as_bytes()[prev_start as usize..(prev_start + merged_len) as usize]);
                    self.pieces[idx - 1] = Piece {
                        source: SourceKind::Add,
                        start: prev_start,
                        len: merged_len,
                        breaks: b,
                        starts_with_lf: slf,
                        ends_with_cr: ecr,
                    };
                    self.total_bytes += text.len() as u64;
                    return Ok(());
                }
            }
            self.pieces.insert(idx, new_piece);
        } else {
            let orig = self.pieces[idx];
            let left = self.slice_piece(&orig, 0, inner)?;
            let right = self.slice_piece(&orig, inner, orig.len - inner)?;
            self.pieces.splice(idx..=idx, [left, new_piece, right]);
        }
        self.total_bytes += text.len() as u64;
        Ok(())
    }

    /// 내부 삭제 수행 (실행 취소 스택을 건드리지 않음)
    fn apply_delete(&mut self, range: Range<u64>) -> Result<(), BufferError> {
        if range.start > range.end || range.end > self.total_bytes {
            return Err(BufferError::OutOfRange(format!("{}..{}", range.start, range.end)));
        }
        self.ensure_char_boundary(range.start)?;
        self.ensure_char_boundary(range.end)?;
        if range.start == range.end {
            return Ok(());
        }

        let (start_idx, start_inner) = self.locate_piece(range.start);
        let (end_idx, end_inner) = self.locate_piece(range.end);

        let mut replacements = Vec::with_capacity(2);
        if start_inner > 0 {
            let p = self.pieces[start_idx];
            replacements.push(self.slice_piece(&p, 0, start_inner)?);
        }
        if end_inner > 0 {
            let p = self.pieces[end_idx];
            replacements.push(self.slice_piece(&p, end_inner, p.len - end_inner)?);
        }

        let remove_end = if end_inner > 0 { end_idx + 1 } else { end_idx };
        self.pieces.splice(start_idx..remove_end, replacements);
        self.total_bytes -= range.end - range.start;
        Ok(())
    }

    /// 특정 줄의 시작 바이트 오프셋과 내용 끝(줄바꿈 직전) 바이트 오프셋을 구한다.
    fn line_byte_bounds(&self, target_line: u64) -> Result<(u64, u64), BufferError> {
        let ready = self.original_breaks_ready || self.original.sparse_index().is_some();
        if ready {
            let total_lines = self.total_breaks() + 1;
            if target_line >= total_lines {
                return Err(BufferError::OutOfRange(format!("줄 {target_line} >= {total_lines}")));
            }
        }

        let line_start = if target_line == 0 {
            0
        } else if ready {
            self.nth_line_start_offset(target_line)?
        } else {
            self.nth_line_start_offset_unindexed(target_line)?
        };
        let line_end = self.find_line_end_from(line_start)?;
        Ok((line_start, line_end))
    }

    /// 백그라운드 인덱싱 완료 전 앞부분 줄 시작 오프셋을 스트리밍으로 찾는다.
    fn nth_line_start_offset_unindexed(&self, target_line: u64) -> Result<u64, BufferError> {
        let mut seen = 0u64;
        let mut pos = 0u64;
        let mut buf = Vec::with_capacity(STREAM_CHUNK_BYTES);
        let mut prev_cr = false;

        // 문서 앞부분부터 개행을 세어 목표 줄 시작 위치를 찾는다
        while pos < self.total_bytes {
            let next = (pos + STREAM_CHUNK_BYTES as u64).min(self.total_bytes);
            buf.clear();
            self.read_bytes_range(pos..next, &mut buf)?;
            let mut i = 0usize;
            if prev_cr && !buf.is_empty() && buf[0] == b'\n' {
                prev_cr = false;
                i = 1;
                if seen == target_line {
                    return Ok(pos + 1);
                }
            } else {
                prev_cr = false;
            }
            while i < buf.len() {
                let Some(rel) = memchr2(b'\n', b'\r', &buf[i..]) else { break };
                let bpos = i + rel;
                if buf[bpos] == b'\r' {
                    if bpos + 1 < buf.len() {
                        let bend = if buf[bpos + 1] == b'\n' { bpos + 2 } else { bpos + 1 };
                        seen += 1;
                        if seen == target_line {
                            return Ok(pos + bend as u64);
                        }
                        i = bend;
                    } else {
                        seen += 1;
                        prev_cr = true;
                        if seen == target_line {
                            if next < self.total_bytes && self.byte_at(next)? == b'\n' {
                                return Ok(pos + bpos as u64 + 2);
                            }
                            return Ok(pos + bpos as u64 + 1);
                        }
                        i = bpos + 1;
                    }
                } else {
                    seen += 1;
                    if seen == target_line {
                        return Ok(pos + bpos as u64 + 1);
                    }
                    i = bpos + 1;
                }
            }
            pos = next;
        }
        Err(BufferError::OutOfRange(format!("줄 {target_line}")))
    }

    /// `target_line` (1 이상) 의 시작 바이트 오프셋을 찾는다.
    fn nth_line_start_offset(&self, target_line: u64) -> Result<u64, BufferError> {
        let mut lines_before = 0u64;
        let mut byte_base = 0u64;
        let mut prev_cr = false;

        // 각 조각이 기여하는 줄바꿈 수를 누적하며 목표 줄이 속한 조각을 찾는다
        for (idx, piece) in self.pieces.iter().enumerate() {
            let boundary_merge = u64::from(prev_cr && piece.starts_with_lf);
            let effective_breaks = self.piece_breaks(piece) - boundary_merge;

            if lines_before + effective_breaks >= target_line {
                let want_break_in_piece = target_line - lines_before + boundary_merge;
                let rel = self.find_nth_break_end_in_piece(piece, want_break_in_piece)?;
                // 만약 조각 끝의 `\r` 뒤인데 다음 조각 첫 바이트가 `\n` 이면 `\n` 뒤로 넘긴다
                let abs = byte_base + rel;
                if rel == piece.len
                    && piece.ends_with_cr
                    && let Some(next) = self.pieces.get(idx + 1)
                    && next.starts_with_lf
                {
                    return Ok(abs + 1);
                }
                return Ok(abs);
            }

            lines_before += effective_breaks;
            byte_base += piece.len;
            prev_cr = piece.ends_with_cr;
        }
        Err(BufferError::OutOfRange(format!("줄 {target_line}")))
    }

    /// 조각 안에서 `nth` (1부터) 번째 줄바꿈 직후의 조각 내 상대 바이트 오프셋을 찾는다.
    fn find_nth_break_end_in_piece(&self, piece: &Piece, nth: u64) -> Result<u64, BufferError> {
        match piece.source {
            SourceKind::Add => {
                let bytes = &self.add.as_bytes()[piece.start as usize..(piece.start + piece.len) as usize];
                find_nth_break_end(bytes, nth).ok_or_else(|| BufferError::OutOfRange("줄 경계".into()))
            }
            SourceKind::Original => {
                find_nth_break_end_in_source(self.original.as_ref(), piece.start, piece.len, nth)
            }
        }
    }

    /// `line_start` 부터 다음 줄바꿈 직전(또는 문서 끝)까지의 바이트 오프셋을 찾는다.
    fn find_line_end_from(&self, line_start: u64) -> Result<u64, BufferError> {
        let mut pos = line_start;
        let (mut idx, mut inner) = self.locate_piece(line_start);
        let mut scratch = Vec::with_capacity(8192);

        // 조각을 따라가며 첫 번째 `\r` 또는 `\n` 위치를 찾는다
        while idx < self.pieces.len() {
            let piece = &self.pieces[idx];
            match piece.source {
                SourceKind::Add => {
                    let slice =
                        &self.add.as_bytes()[(piece.start + inner) as usize..(piece.start + piece.len) as usize];
                    if let Some(rel) = memchr2(b'\n', b'\r', slice) {
                        return Ok(pos + rel as u64);
                    }
                    pos += slice.len() as u64;
                }
                SourceKind::Original => {
                    let mut p = piece.start + inner;
                    let end = piece.start + piece.len;
                    while p < end {
                        let next = (p + 8192).min(end);
                        scratch.clear();
                        self.original.read_bytes(p..next, &mut scratch)?;
                        if let Some(rel) = memchr2(b'\n', b'\r', &scratch) {
                            return Ok(pos + rel as u64);
                        }
                        pos += scratch.len() as u64;
                        p = next;
                    }
                }
            }
            idx += 1;
            inner = 0;
        }
        Ok(self.total_bytes)
    }

    /// 지정 바이트 범위를 원시 바이트 벡터로 읽는다.
    fn read_bytes_range(&self, range: Range<u64>, out: &mut Vec<u8>) -> Result<(), BufferError> {
        if range.start > range.end || range.end > self.total_bytes {
            return Err(BufferError::OutOfRange(format!("{}..{}", range.start, range.end)));
        }
        if range.start == range.end {
            return Ok(());
        }
        let mut remaining = range.end - range.start;
        let (mut idx, mut inner) = self.locate_piece(range.start);

        // 필요한 바이트가 다 찰 때까지 조각을 읽는다
        while remaining > 0 && idx < self.pieces.len() {
            let piece = &self.pieces[idx];
            let avail = piece.len - inner;
            let take = avail.min(remaining);
            let abs_start = piece.start + inner;
            match piece.source {
                SourceKind::Add => {
                    out.extend_from_slice(&self.add.as_bytes()[abs_start as usize..(abs_start + take) as usize]);
                }
                SourceKind::Original => {
                    self.original.read_bytes(abs_start..abs_start + take, out)?;
                }
            }
            remaining -= take;
            idx += 1;
            inner = 0;
        }
        Ok(())
    }
}

impl TextBuffer for PieceTable {
    fn len_bytes(&self) -> u64 {
        self.total_bytes
    }

    fn len_lines(&self) -> Option<u64> {
        // 희소 인덱스가 아직 없는 대용량 백그라운드 모드인 경우 None 반환 가능
        if self.pieces.iter().any(|p| p.source == SourceKind::Original) && self.original.sparse_index().is_none() {
            return None;
        }
        Some(self.total_breaks() + 1)
    }

    fn read_line(&self, line: u64, out: &mut String) -> Result<(), BufferError> {
        let (start, end) = self.line_byte_bounds(line)?;
        self.read_range(start..end, out)
    }

    fn read_range(&self, range: Range<u64>, out: &mut String) -> Result<(), BufferError> {
        self.ensure_char_boundary(range.start)?;
        self.ensure_char_boundary(range.end)?;
        let mut bytes = Vec::with_capacity((range.end - range.start).min(4 * 1024 * 1024) as usize);
        self.read_bytes_range(range, &mut bytes)?;
        let s = String::from_utf8(bytes).map_err(|e| BufferError::NotCharBoundary(e.utf8_error().valid_up_to() as u64))?;
        out.push_str(&s);
        Ok(())
    }

    fn offset_of(&self, pos: Position) -> Result<u64, BufferError> {
        let (line_start, line_end) = self.line_byte_bounds(pos.line)?;
        let target = line_start + pos.column as u64;
        if target > line_end {
            return Err(BufferError::OutOfRange(format!("열 {} > 줄 길이 {}", pos.column, line_end - line_start)));
        }
        self.ensure_char_boundary(target)?;
        Ok(target)
    }

    fn position_of(&self, offset: u64) -> Result<Position, BufferError> {
        self.ensure_char_boundary(offset)?;

        let mut lines_before = 0u64;
        let mut cur_byte = 0u64;
        let mut prev_cr = false;

        // 오프셋 이전까지의 줄바꿈 개수를 세어 줄 번호와 줄 시작 오프셋을 구한다
        for piece in &self.pieces {
            if cur_byte + piece.len <= offset {
                let merge = u64::from(prev_cr && piece.starts_with_lf);
                lines_before += self.piece_breaks(piece) - merge;
                cur_byte += piece.len;
                prev_cr = piece.ends_with_cr;
                continue;
            }
            let prefix_len = offset - cur_byte;
            if prefix_len > 0 {
                let sub = self.slice_piece(piece, 0, prefix_len)?;
                let merge = u64::from(prev_cr && sub.starts_with_lf);
                lines_before += sub.breaks - merge;
            }
            break;
        }

        let line_start = if lines_before == 0 { 0 } else { self.nth_line_start_offset(lines_before)? };
        // 만약 offset 이 `\r\n` 중간을 가리켜서 line_start > offset 이 된 경우 바로 직전 줄로 보정
        if line_start > offset && lines_before > 0 {
            let prev_start = if lines_before == 1 { 0 } else { self.nth_line_start_offset(lines_before - 1)? };
            return Ok(Position { line: lines_before - 1, column: (offset - prev_start) as u32 });
        }
        Ok(Position { line: lines_before, column: (offset - line_start) as u32 })
    }

    fn insert(&mut self, offset: u64, text: &str) -> Result<(), BufferError> {
        if text.is_empty() {
            return self.ensure_char_boundary(offset);
        }
        self.apply_insert(offset, text)?;
        let coalesce = text.chars().count() == 1;
        self.push_undo(UndoEntry {
            offset,
            removed: String::new(),
            inserted: text.to_string(),
            coalesce,
            group: 0,
        });
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    fn delete(&mut self, range: Range<u64>) -> Result<(), BufferError> {
        if range.start == range.end {
            return self.ensure_char_boundary(range.start);
        }
        let mut removed = String::new();
        // undo 예산보다 훨씬 큰 삭제는 문자열 전체를 메모리에 올리지 않고 undo 를 비운다
        let del_len = range.end - range.start;
        let record_undo = match &self.undo_budget {
            Some(b) => del_len <= b.limit(),
            None => del_len <= crate::memory::DEFAULT_BUDGETS[5].1,
        };
        if record_undo {
            self.read_range(range.clone(), &mut removed)?;
        }
        self.apply_delete(range.clone())?;
        if record_undo {
            self.push_undo(UndoEntry {
                offset: range.start,
                removed,
                inserted: String::new(),
                coalesce: false,
                group: 0,
            });
        } else {
            self.clear_undo_stack();
        }
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    fn is_dirty(&self) -> bool {
        self.generation != self.clean_generation
    }
}

/// 바이트 슬라이스의 (줄바꿈 개수, 첫 바이트가 LF인지, 마지막 바이트가 CR인지) 측정
fn measure_bytes(bytes: &[u8]) -> (u64, bool, bool) {
    if bytes.is_empty() {
        return (0, false, false);
    }
    let starts_with_lf = bytes[0] == b'\n';
    let ends_with_cr = bytes[bytes.len() - 1] == b'\r';
    let mut breaks = 0u64;
    let mut i = 0usize;
    // memchr2 로 개행 문자를 찾아 건수를 센다
    while i < bytes.len() {
        let Some(rel) = memchr2(b'\n', b'\r', &bytes[i..]) else { break };
        let pos = i + rel;
        breaks += 1;
        if bytes[pos] == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
            i = pos + 2;
        } else {
            i = pos + 1;
        }
    }
    (breaks, starts_with_lf, ends_with_cr)
}

/// `TextSource` 의 임의 범위에서 줄바꿈 개수와 경계 플래그를 측정한다.
/// 희소 줄 인덱스가 있으면 체크포인트 사이는 O(1) 로 건너뛴다!
fn measure_source_range(source: &dyn TextSource, range: Range<u64>) -> Result<(u64, bool, bool), BufferError> {
    if range.start >= range.end {
        return Ok((0, false, false));
    }

    let mut first = Vec::with_capacity(1);
    source.read_bytes(range.start..range.start + 1, &mut first)?;
    let starts_with_lf = first[0] == b'\n';

    let mut last = Vec::with_capacity(1);
    source.read_bytes(range.end - 1..range.end, &mut last)?;
    let ends_with_cr = last[0] == b'\r';

    // 전체 범위가 원본 전체이고 희소 인덱스가 있으면 즉시 반환
    if range.start == 0
        && range.end == source.len_bytes()
        && let Some(idx) = source.sparse_index()
    {
        return Ok((idx.total_breaks, starts_with_lf, ends_with_cr));
    }

    // 부분 범위도 희소 인덱스로 중간 체크포인트 구간을 건너뛴다
    if let Some(idx) = source.sparse_index()
        && range.end - range.start > STREAM_CHUNK_BYTES as u64
    {
        let (start_line, start_cp) = idx.floor_for_offset(range.start);
        let (end_line, end_cp) = idx.floor_for_offset(range.end);
        if end_line > start_line {
            let head_breaks = count_breaks_streaming(source, start_cp..range.start)?;
            let tail_breaks = count_breaks_streaming(source, end_cp..range.end)?;
            // `range.start` 바로 앞이 `\r` 이고 `range.start` 가 `\n` 이면 `head_breaks` 에 이미 포함된 것 보정
            let split_adj = if range.start > start_cp && starts_with_lf {
                let mut prev = Vec::with_capacity(1);
                source.read_bytes(range.start - 1..range.start, &mut prev)?;
                u64::from(prev[0] == b'\r')
            } else {
                0
            };
            let total = (end_line - start_line) + tail_breaks - head_breaks + split_adj;
            return Ok((total, starts_with_lf, ends_with_cr));
        }
    }

    let breaks = count_breaks_streaming(source, range)?;
    Ok((breaks, starts_with_lf, ends_with_cr))
}

/// `TextSource` 의 범위를 청크 단위로 읽어 줄바꿈 개수를 센다.
fn count_breaks_streaming(source: &dyn TextSource, range: Range<u64>) -> Result<u64, BufferError> {
    let mut breaks = 0u64;
    let mut prev_cr = false;
    let mut pos = range.start;
    let mut buf = Vec::with_capacity(STREAM_CHUNK_BYTES);

    // 청크 단위로 읽어 경계 CRLF 까지 정확하게 계산
    while pos < range.end {
        let next = (pos + STREAM_CHUNK_BYTES as u64).min(range.end);
        buf.clear();
        source.read_bytes(pos..next, &mut buf)?;
        let (b, slf, ecr) = measure_bytes(&buf);
        breaks += b;
        if prev_cr && slf {
            breaks -= 1;
        }
        prev_cr = ecr;
        pos = next;
    }
    Ok(breaks)
}

/// 바이트 슬라이스에서 `nth` (1부터) 번째 줄바꿈 끝의 상대 바이트 오프셋
fn find_nth_break_end(bytes: &[u8], nth: u64) -> Option<u64> {
    let mut seen = 0u64;
    let mut i = 0usize;
    // 개행을 찾으며 목표 번째 개행 끝 오프셋 반환
    while i < bytes.len() {
        let rel = memchr2(b'\n', b'\r', &bytes[i..])?;
        let pos = i + rel;
        let end = if bytes[pos] == b'\r' && bytes.get(pos + 1) == Some(&b'\n') {
            pos + 2
        } else {
            pos + 1
        };
        seen += 1;
        if seen == nth {
            return Some(end as u64);
        }
        i = end;
    }
    None
}

/// `TextSource` 의 `[start .. start + len)` 범위에서 `nth` (1부터) 번째 줄바꿈 끝의 상대 오프셋
fn find_nth_break_end_in_source(
    source: &dyn TextSource,
    start: u64,
    len: u64,
    nth: u64,
) -> Result<u64, BufferError> {
    // 희소 인덱스가 있으면 시작 오프셋의 줄 번호를 구해 목표 체크포인트로 직행한다
    let mut scan_from = start;
    let mut seen = 0u64;
    if let Some(idx) = source.sparse_index() {
        let (cp_line, cp_offset) = idx.floor_for_offset(start);
        let pre = count_breaks_streaming(source, cp_offset..start)?;
        let mut adj = 0u64;
        if start > cp_offset {
            let mut pair = Vec::with_capacity(2);
            source.read_bytes(start - 1..start + 1, &mut pair)?;
            if pair.len() == 2 && pair[0] == b'\r' && pair[1] == b'\n' {
                adj = 1;
            }
        }
        let target_abs_line = cp_line + pre - adj + nth;
        let (jump_line, jump_offset) = idx.floor_for_line(target_abs_line);
        if jump_offset > start && jump_offset < start + len {
            scan_from = jump_offset;
            seen = jump_line - (cp_line + pre - adj);
        }
    }

    let end = start + len;
    let mut pos = scan_from;
    let mut buf = Vec::with_capacity(STREAM_CHUNK_BYTES);
    let mut prev_cr = false;

    // 스캔 시작점부터 청크 단위로 목표 줄바꿈을 찾는다
    while pos < end {
        let next = (pos + STREAM_CHUNK_BYTES as u64).min(end);
        buf.clear();
        source.read_bytes(pos..next, &mut buf)?;
        let mut i = 0usize;
        if prev_cr && !buf.is_empty() && buf[0] == b'\n' {
            prev_cr = false;
            i = 1;
            if seen == nth {
                return Ok((pos - start) + 1);
            }
        } else {
            prev_cr = false;
        }

        while i < buf.len() {
            let Some(rel) = memchr2(b'\n', b'\r', &buf[i..]) else { break };
            let bpos = i + rel;
            if buf[bpos] == b'\r' {
                if bpos + 1 < buf.len() {
                    let bend = if buf[bpos + 1] == b'\n' { bpos + 2 } else { bpos + 1 };
                    seen += 1;
                    if seen == nth {
                        return Ok((pos - start) + bend as u64);
                    }
                    i = bend;
                } else {
                    seen += 1;
                    prev_cr = true;
                    if seen == nth {
                        // 다음 청크가 `\n` 인지 1바이트 확인
                        if next < end {
                            let mut peek = Vec::with_capacity(1);
                            source.read_bytes(next..next + 1, &mut peek)?;
                            if peek[0] == b'\n' {
                                return Ok((pos - start) + bpos as u64 + 2);
                            }
                        }
                        return Ok((pos - start) + bpos as u64 + 1);
                    }
                    i = bpos + 1;
                }
            } else {
                seen += 1;
                if seen == nth {
                    return Ok((pos - start) + bpos as u64 + 1);
                }
                i = bpos + 1;
            }
        }
        pos = next;
    }

    Err(BufferError::OutOfRange(format!("줄 경계 {nth}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::BudgetKind;

    #[test]
    fn basic_insert_delete_and_lines() {
        let mut buf = PieceTable::from_str_copy("안녕\r\n세상\nrust\r끝");
        assert_eq!(buf.len_lines(), Some(4));
        assert!(!buf.is_dirty());

        let mut line = String::new();
        buf.read_line(0, &mut line).unwrap();
        assert_eq!(line, "안녕");
        line.clear();
        buf.read_line(1, &mut line).unwrap();
        assert_eq!(line, "세상");
        line.clear();
        buf.read_line(2, &mut line).unwrap();
        assert_eq!(line, "rust");
        line.clear();
        buf.read_line(3, &mut line).unwrap();
        assert_eq!(line, "끝");

        // "세상" 시작 오프셋에 "MDX " 삽입
        let off = buf.offset_of(Position { line: 1, column: 0 }).unwrap();
        buf.insert(off, "MDX ").unwrap();
        assert!(buf.is_dirty());
        line.clear();
        buf.read_line(1, &mut line).unwrap();
        assert_eq!(line, "MDX 세상");

        // position_of 왕복 검증
        let pos = buf.position_of(off + 4).unwrap();
        assert_eq!(pos, Position { line: 1, column: 4 });

        // 범위 삭제 후 전체 문자열 확인
        buf.delete(off..off + 4).unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "안녕\r\n세상\nrust\r끝");
    }

    #[test]
    fn utf8_char_boundary_is_checked() {
        let mut buf = PieceTable::from_str_copy("한글");
        assert!(matches!(buf.insert(1, "a"), Err(BufferError::NotCharBoundary(1))));
        assert!(matches!(buf.delete(0..2), Err(BufferError::NotCharBoundary(2))));
    }

    #[test]
    fn undo_redo_and_budget_eviction() {
        let budget = Arc::new(BudgetTracker::with_limit(BudgetKind::Undo, 250));
        let mut buf = PieceTable::from_str_copy("초기");
        buf.set_undo_budget(budget.clone());

        buf.insert(6, " 하나").unwrap();
        buf.insert(6 + " 하나".len() as u64, " 둘").unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "초기 하나 둘");

        assert!(buf.undo().unwrap().is_some());
        assert_eq!(buf.to_full_string().unwrap(), "초기 하나");
        assert!(buf.undo().unwrap().is_some());
        assert_eq!(buf.to_full_string().unwrap(), "초기");
        assert!(!buf.is_dirty());

        assert!(buf.redo().unwrap().is_some());
        assert_eq!(buf.to_full_string().unwrap(), "초기 하나");

        // 예산보다 큰 반복 편집 시 예산 한도를 넘지 않는다
        for i in 0..20 {
            let end = buf.len_bytes();
            buf.insert(end, &format!(" line-{i:04}")).unwrap();
        }
        assert!(budget.used() <= budget.limit());
    }

    #[test]
    fn replace_records_single_undo_entry() {
        let mut buf = PieceTable::from_str_copy("abc 한글 def");
        buf.replace(4..10, "XY").unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "abc XY def");
        assert_eq!(buf.undo().unwrap(), Some(10));
        assert_eq!(buf.to_full_string().unwrap(), "abc 한글 def");
        assert!(!buf.is_dirty());
        assert_eq!(buf.redo().unwrap(), Some(6));
        assert_eq!(buf.to_full_string().unwrap(), "abc XY def");
        // 문자 경계가 아니면 거부한다
        let mut hangul = PieceTable::from_str_copy("한");
        assert!(matches!(hangul.replace(0..1, "a"), Err(BufferError::NotCharBoundary(1))));
        assert_eq!(hangul.to_full_string().unwrap(), "한");
    }

    #[test]
    fn undo_group_reverts_and_redoes_all_edits_at_once() {
        let mut buf = PieceTable::from_str_copy("aa\nbb\ncc");
        buf.insert(0, "0").unwrap();
        // 위 줄부터 차례로 적용한 편집 3개를 하나로 묶는다
        buf.with_undo_group(false, |b| {
            b.insert(1, "X").unwrap();
            b.insert(5, "X").unwrap();
            b.replace(9..11, "Y").unwrap();
        });
        assert_eq!(buf.to_full_string().unwrap(), "0Xaa\nXbb\nY");
        let gen_after = buf.generation();

        // 묶음은 한 번에 되돌리고 커서는 가장 먼저 적용한 편집 위치
        assert_eq!(buf.undo().unwrap(), Some(1));
        assert_eq!(buf.to_full_string().unwrap(), "0aa\nbb\ncc");
        assert_eq!(buf.generation(), gen_after - 3);
        // 묶음 밖 편집은 따로 되돌린다
        assert_eq!(buf.undo().unwrap(), Some(0));
        assert_eq!(buf.to_full_string().unwrap(), "aa\nbb\ncc");
        assert!(!buf.is_dirty());

        assert!(buf.redo().unwrap().is_some());
        assert_eq!(buf.redo().unwrap(), Some(2));
        assert_eq!(buf.to_full_string().unwrap(), "0Xaa\nXbb\nY");
        assert_eq!(buf.generation(), gen_after);
    }

    #[test]
    fn undo_groups_merge_only_when_requested() {
        let mut buf = PieceTable::from_str_copy("a\nb");
        buf.with_undo_group(false, |b| {
            b.insert(1, "1").unwrap();
            b.insert(4, "1").unwrap();
        });
        buf.with_undo_group(true, |b| {
            b.insert(2, "2").unwrap();
            b.insert(6, "2").unwrap();
        });
        buf.with_undo_group(false, |b| {
            b.insert(3, "3").unwrap();
            b.insert(8, "3").unwrap();
        });
        assert_eq!(buf.to_full_string().unwrap(), "a123\nb123");
        buf.undo().unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "a12\nb12");
        // 이어 붙인 두 묶음은 함께 되돌린다
        buf.undo().unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "a\nb");
        assert!(!buf.can_undo());

        // 단독 편집 뒤에는 이어 붙이지 않는다
        buf.insert(0, "z").unwrap();
        buf.with_undo_group(true, |b| b.insert(1, "q").unwrap());
        buf.undo().unwrap();
        assert_eq!(buf.to_full_string().unwrap(), "za\nb");
    }

    #[test]
    fn undo_budget_evicts_whole_groups() {
        let budget = Arc::new(BudgetTracker::with_limit(BudgetKind::Undo, 600));
        let mut buf = PieceTable::from_str_copy("aaaa\nbbbb\ncccc");
        buf.set_undo_budget(budget.clone());
        buf.with_undo_group(false, |b| {
            b.insert(0, "1").unwrap();
            b.insert(6, "1").unwrap();
            b.insert(12, "1").unwrap();
        });
        // 이후 편집이 예산을 채우면 가장 오래된 묶음은 통째로 빠진다
        for _ in 0..6 {
            let end = buf.len_bytes();
            buf.insert(end, "\nline").unwrap();
        }
        assert!(budget.used() <= budget.limit());
        while buf.can_undo() {
            buf.undo().unwrap();
        }
        let text = buf.to_full_string().unwrap();
        let ones = text.matches('1').count();
        assert!(ones == 0 || ones == 3, "묶음 일부만 되돌리면 안 된다: {text:?}");

        // 묶음 하나가 예산보다 크면 묶음 전체를 기록하지 않는다
        let small = Arc::new(BudgetTracker::with_limit(BudgetKind::Undo, 150));
        let mut buf = PieceTable::from_str_copy("x\ny\nz");
        buf.set_undo_budget(small);
        buf.with_undo_group(false, |b| {
            b.insert(0, "A").unwrap();
            b.insert(3, "B").unwrap();
            b.insert(6, "C").unwrap();
        });
        assert_eq!(buf.to_full_string().unwrap(), "Ax\nBy\nCz");
        while buf.can_undo() {
            buf.undo().unwrap();
        }
        let text = buf.to_full_string().unwrap();
        assert!(text == "Ax\nBy\nCz" || text == "x\ny\nz", "묶음 일부만 되돌리면 안 된다: {text:?}");
    }

    #[test]
    fn compact_range_keeps_content_generation_and_undo() {
        let mut buf = PieceTable::from_str_copy("a\nb\nc\nd");
        buf.insert(1, "1").unwrap();
        buf.insert(4, "2").unwrap();
        buf.insert(7, "3").unwrap();
        let before_text = buf.to_full_string().unwrap();
        let before_gen = buf.generation();
        let before_pieces = buf.piece_count();

        assert!(buf.compact_range(0..buf.len_bytes(), u64::MAX).unwrap());
        assert!(buf.piece_count() < before_pieces);
        assert_eq!(buf.to_full_string().unwrap(), before_text);
        assert_eq!(buf.generation(), before_gen);
        assert_eq!(buf.len_lines(), Some(4));
        // 실행 취소 기록은 위치·글자 기준이라 합친 뒤에도 그대로 되돌린다
        while buf.can_undo() {
            buf.undo().unwrap();
        }
        assert_eq!(buf.to_full_string().unwrap(), "a\nb\nc\nd");
        assert!(!buf.is_dirty());

        // 크기 제한을 넘거나 합칠 조각이 없으면 그대로 둔다
        assert!(!buf.compact_range(0..buf.len_bytes(), 2).unwrap());
        assert!(!PieceTable::from_str_copy("abc").compact_range(0..3, u64::MAX).unwrap());
    }

    #[test]
    fn line_ranges_follow_mixed_line_endings() {
        let buf = PieceTable::from_str_copy("ab\r\n\ncd\re\r\n");
        let mut seen = Vec::new();
        buf.for_each_line_range(0, 10, |line, range| {
            let mut s = String::new();
            buf.read_range(range, &mut s)?;
            seen.push((line, s));
            Ok(())
        })
        .unwrap();
        let expect: Vec<(u64, String)> =
            [(0, "ab"), (1, ""), (2, "cd"), (3, "e"), (4, "")].iter().map(|(l, s)| (*l, s.to_string())).collect();
        assert_eq!(seen, expect);

        let mut middle = Vec::new();
        buf.for_each_line_range(2, 3, |line, _| {
            middle.push(line);
            Ok(())
        })
        .unwrap();
        assert_eq!(middle, vec![2, 3]);
    }

    #[test]
    fn sparse_line_index_works_across_many_lines() {
        let mut s = String::new();
        for i in 0..700 {
            s.push_str(&format!("line-{i:04}\n"));
        }
        let buf = PieceTable::from_string(s);
        assert_eq!(buf.len_lines(), Some(701));
        let mut line = String::new();
        buf.read_line(513, &mut line).unwrap();
        assert_eq!(line, "line-0513");
        let off = buf.offset_of(Position { line: 513, column: 5 }).unwrap();
        assert_eq!(buf.position_of(off).unwrap(), Position { line: 513, column: 5 });
    }
}
