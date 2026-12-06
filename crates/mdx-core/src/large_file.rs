//! 대용량 파일 지원 (32MB 초과 파일, PLAN.md Phase 3 / HISTORY.md D-05).
//!
//! - [`BlockCachedSource`]: 위치 지정 읽기(`seek_read`/`read_at`) + LRU 블록 캐시(256KB × `BudgetKind::LargeFileBlocks`)
//! - 백그라운드 스레드에서 [`SparseLineBuilder`] 로 희소 줄 인덱스를 비동기 구축
//! - 비 UTF-8 대용량 파일은 열 때 임시 UTF-8 파일로 스트리밍 변환([`stream_decode_to_temp_utf8`])
//! - 스트리밍 저장([`stream_save_piece_table`]) 및 스트리밍 찾기([`stream_find_in_buffer`])

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::SystemTime;

use encoding_rs::EncoderResult;

use crate::buffer::{BufferError, PieceTable, SparseLineBuilder, SparseLineIndex, TextBuffer, TextSource};
use crate::encoding::{self, Charset};
use crate::memory::{BudgetTracker, LARGE_FILE_BLOCK_BYTES};
use crate::search::{SearchOptions, build_regex};

/// 백그라운드 줄 인덱싱 시 한 번에 읽는 크기 (1MB)
const INDEX_CHUNK_BYTES: usize = 1024 * 1024;

/// 스트리밍 변환/저장 시 한 번에 처리하는 청크 크기 (256KB)
const STREAM_IO_BYTES: usize = 256 * 1024;

/// 스트리밍 검색 시 청크 경계에 걸친 일치를 놓치지 않기 위한 겹침 크기 (8KB)
const SEARCH_OVERLAP_BYTES: usize = 8 * 1024;

/// LRU 블록 캐시 내부 상태
struct BlockCacheInner {
    /// 블록 번호 → 원시 바이트
    blocks: HashMap<u64, Arc<Vec<u8>>>,
    /// 최근 사용 순서 (앞: 가장 오래됨, 뒤: 가장 최근)
    lru: VecDeque<u64>,
    /// 예산 추적기 (`BudgetKind::LargeFileBlocks`)
    budget: Arc<BudgetTracker>,
    /// 이 소스가 현재 예약 중인 바이트 수
    reserved: u64,
}

impl Drop for BlockCacheInner {
    fn drop(&mut self) {
        if self.reserved > 0 {
            self.budget.release(self.reserved);
            self.reserved = 0;
        }
    }
}

impl BlockCacheInner {
    /// 블록을 캐시에 넣고 예산 초과 시 가장 오래된 블록을 비운다.
    fn insert(&mut self, block_idx: u64, data: Arc<Vec<u8>>) {
        if self.blocks.contains_key(&block_idx) {
            self.touch(block_idx);
            return;
        }
        let cost = data.len() as u64;
        if cost > self.budget.limit() {
            return;
        }
        // 예산이 찰 때까지 LRU 맨 앞 블록을 비운다
        while !self.budget.try_reserve(cost) {
            let Some(evict_id) = self.lru.pop_front() else { break };
            if let Some(removed) = self.blocks.remove(&evict_id) {
                let rel = (removed.len() as u64).min(self.reserved);
                self.budget.release(rel);
                self.reserved -= rel;
            }
        }
        self.reserved += cost;
        self.blocks.insert(block_idx, data);
        self.lru.push_back(block_idx);
    }

    /// 최근 사용 순서를 뒤로 갱신한다.
    fn touch(&mut self, block_idx: u64) {
        if let Some(pos) = self.lru.iter().position(|&id| id == block_idx) {
            self.lru.remove(pos);
            self.lru.push_back(block_idx);
        }
    }
}

/// 대용량 UTF-8 원본 파일용 블록 캐시 저장소
pub struct BlockCachedSource {
    file: File,
    len_bytes: u64,
    /// 실제 원본 파일 경로 (외부 수정 감지용)
    source_path: PathBuf,
    expected_size: u64,
    expected_mtime: Option<SystemTime>,
    /// 비 UTF-8 변환 시 생성된 임시 UTF-8 파일 (Drop 시 삭제)
    temp_file_to_delete: Option<PathBuf>,
    cache: Mutex<BlockCacheInner>,
    sparse_index: Arc<RwLock<Option<Arc<SparseLineIndex>>>>,
    stop_indexing: Arc<AtomicBool>,
}

impl Drop for BlockCachedSource {
    fn drop(&mut self) {
        self.stop_indexing.store(true, Ordering::Release);
        if let Some(tmp) = &self.temp_file_to_delete {
            let _ = std::fs::remove_file(tmp);
        }
    }
}

impl BlockCachedSource {
    /// UTF-8 대용량 파일을 블록 캐시 모드로 열고 백그라운드 희소 줄 인덱싱을 시작한다.
    pub fn open_utf8(path: &Path, budget: Arc<BudgetTracker>) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        let len_bytes = meta.len();
        let mtime = meta.modified().ok();
        Self::open_internal(path, path.to_path_buf(), len_bytes, mtime, None, budget)
    }

    /// 이미 UTF-8 임시 파일로 변환된 경로를 원본 메타데이터와 함께 연다.
    pub fn open_converted_temp(
        temp_utf8_path: PathBuf,
        original_path: PathBuf,
        original_size: u64,
        original_mtime: Option<SystemTime>,
        budget: Arc<BudgetTracker>,
    ) -> io::Result<Self> {
        Self::open_internal(
            &temp_utf8_path.clone(),
            original_path,
            original_size,
            original_mtime,
            Some(temp_utf8_path),
            budget,
        )
    }

    /// 공통 초기화 및 백그라운드 줄 인덱싱 스레드 시작
    fn open_internal(
        backing_path: &Path,
        source_path: PathBuf,
        expected_size: u64,
        expected_mtime: Option<SystemTime>,
        temp_file_to_delete: Option<PathBuf>,
        budget: Arc<BudgetTracker>,
    ) -> io::Result<Self> {
        let file = File::open(backing_path)?;
        let len_bytes = file.metadata()?.len();
        let sparse_index = Arc::new(RwLock::new(None));
        let stop_indexing = Arc::new(AtomicBool::new(false));

        let idx_target = Arc::clone(&sparse_index);
        let stop_flag = Arc::clone(&stop_indexing);
        let bg_path = backing_path.to_path_buf();
        std::thread::Builder::new()
            .name("mdx-large-indexer".into())
            .spawn(move || {
                if let Ok(mut f) = File::open(&bg_path) {
                    let mut builder = SparseLineBuilder::new();
                    let mut buf = vec![0u8; INDEX_CHUNK_BYTES];
                    // 파일 끝까지 1MB 단위로 읽어 희소 줄 인덱스를 만든다
                    while !stop_flag.load(Ordering::Acquire) {
                        match f.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => builder.feed(&buf[..n]),
                            Err(_) => return,
                        }
                    }
                    if !stop_flag.load(Ordering::Acquire)
                        && let Ok(mut guard) = idx_target.write()
                    {
                        *guard = Some(Arc::new(builder.finish()));
                    }
                }
            })?;

        Ok(BlockCachedSource {
            file,
            len_bytes,
            source_path,
            expected_size,
            expected_mtime,
            temp_file_to_delete,
            cache: Mutex::new(BlockCacheInner {
                blocks: HashMap::new(),
                lru: VecDeque::new(),
                budget,
                reserved: 0,
            }),
            sparse_index,
            stop_indexing,
        })
    }

    /// 블록 1개(256KB)를 캐시에서 가져오거나 디스크에서 위치 지정 읽기한다.
    fn get_block(&self, block_idx: u64) -> Result<Arc<Vec<u8>>, BufferError> {
        {
            let mut guard = self.cache.lock().map_err(|_| BufferError::OutOfRange("캐시 잠금".into()))?;
            if let Some(b) = guard.blocks.get(&block_idx).cloned() {
                guard.touch(block_idx);
                return Ok(b);
            }
        }

        let offset = block_idx * LARGE_FILE_BLOCK_BYTES;
        if offset >= self.len_bytes {
            return Err(BufferError::OutOfRange(format!("블록 {block_idx}")));
        }
        let to_read = (self.len_bytes - offset).min(LARGE_FILE_BLOCK_BYTES) as usize;
        let mut buf = vec![0u8; to_read];
        read_exact_at(&self.file, offset, &mut buf)?;
        let arc = Arc::new(buf);

        let mut guard = self.cache.lock().map_err(|_| BufferError::OutOfRange("캐시 잠금".into()))?;
        guard.insert(block_idx, Arc::clone(&arc));
        Ok(arc)
    }
}

impl TextSource for BlockCachedSource {
    fn len_bytes(&self) -> u64 {
        self.len_bytes
    }

    fn read_bytes(&self, range: Range<u64>, out: &mut Vec<u8>) -> Result<(), BufferError> {
        if range.start > range.end || range.end > self.len_bytes {
            return Err(BufferError::OutOfRange(format!("{}..{} (len={})", range.start, range.end, self.len_bytes)));
        }
        if range.start == range.end {
            return Ok(());
        }
        let mut pos = range.start;
        // 요청 범위에 걸친 블록들을 순서대로 복사한다
        while pos < range.end {
            let block_idx = pos / LARGE_FILE_BLOCK_BYTES;
            let inner = (pos % LARGE_FILE_BLOCK_BYTES) as usize;
            let block = self.get_block(block_idx)?;
            let avail = block.len().saturating_sub(inner);
            let need = (range.end - pos) as usize;
            let take = avail.min(need);
            if take == 0 {
                return Err(BufferError::OutOfRange(format!("블록 경계 {pos}")));
            }
            out.extend_from_slice(&block[inner..inner + take]);
            pos += take as u64;
        }
        Ok(())
    }

    fn sparse_index(&self) -> Option<Arc<SparseLineIndex>> {
        self.sparse_index.read().ok().and_then(|g| g.clone())
    }

    fn validate_unchanged(&self) -> Result<(), BufferError> {
        let meta = std::fs::metadata(&self.source_path)?;
        if meta.len() != self.expected_size || meta.modified().ok() != self.expected_mtime {
            return Err(BufferError::SourceChanged);
        }
        Ok(())
    }
}

/// 플랫폼별 위치 지정 읽기(pread / seek_read)
fn read_exact_at(file: &File, mut offset: u64, mut buf: &mut [u8]) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        // 부분 읽기 가능성에 대비해 버퍼가 다 찰 때까지 반복
        while !buf.is_empty() {
            let n = file.seek_read(buf, offset)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "파일 끝 도달"));
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        while !buf.is_empty() {
            let n = file.read_at(buf, offset)?;
            if n == 0 {
                return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "파일 끝 도달"));
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
}

/// 비 UTF-8 대용량 파일을 임시 UTF-8 파일로 스트리밍 변환한다. (Phase 3.3)
///
/// 반환값: `(임시 UTF-8 파일 경로, 디코딩 중 U+FFFD 대체 발생 여부)`
pub fn stream_decode_to_temp_utf8(src_path: &Path, charset: Charset) -> io::Result<(PathBuf, bool)> {
    let mut reader = BufReader::with_capacity(STREAM_IO_BYTES, File::open(src_path)?);
    let tmp_name = format!(
        "mdx-utf8-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    );
    let tmp_path = std::env::temp_dir().join(tmp_name);
    let mut writer = BufWriter::with_capacity(STREAM_IO_BYTES, File::create(&tmp_path)?);

    let mut decoder = charset.encoding().new_decoder_without_bom_handling();
    let mut in_buf = vec![0u8; STREAM_IO_BYTES];
    let mut out_buf = String::with_capacity(STREAM_IO_BYTES * 2);
    let mut first_chunk = true;
    let mut had_errors = false;
    let mut carry_len = 0usize;
    let bom = charset.bom();

    // 청크 단위로 읽어 UTF-8 임시 파일로 점진 변환
    loop {
        let n = reader.read(&mut in_buf[carry_len..])?;
        let total = carry_len + n;
        let last = n == 0;
        let mut slice = &in_buf[..total];
        if first_chunk {
            first_chunk = false;
            if !bom.is_empty() && slice.starts_with(bom) {
                slice = &slice[bom.len()..];
            } else if charset == Charset::Utf8 && slice.starts_with(encoding::BOM_UTF8) {
                slice = &slice[encoding::BOM_UTF8.len()..];
            }
        }
        // UTF-16 홀수 바이트 경계 처리
        let mut next_carry = Vec::new();
        if !last && matches!(charset, Charset::Utf16Le { .. } | Charset::Utf16Be { .. }) && slice.len() % 2 == 1 {
            next_carry.push(slice[slice.len() - 1]);
            slice = &slice[..slice.len() - 1];
        }

        let mut offset = 0usize;
        loop {
            out_buf.clear();
            let (_res, read, err) = decoder.decode_to_string(&slice[offset..], &mut out_buf, last);
            had_errors |= err;
            writer.write_all(out_buf.as_bytes())?;
            offset += read;
            if offset >= slice.len() {
                break;
            }
        }

        carry_len = next_carry.len();
        if carry_len > 0 {
            in_buf[..carry_len].copy_from_slice(&next_carry);
        }
        if last {
            break;
        }
    }

    writer.flush()?;
    Ok((tmp_path, had_errors))
}

/// 대용량 저장 오류
#[derive(Debug, thiserror::Error)]
pub enum StreamSaveError {
    /// 대상 캐릭터셋으로 표현 불가한 문자
    #[error("{0}")]
    Encode(#[from] encoding::EncodeError),
    /// 버퍼 읽기 오류
    #[error("{0}")]
    Buffer(#[from] BufferError),
    /// 입출력 또는 파일 잠금 오류
    #[error("파일 저장 오류: {0}")]
    Io(#[from] io::Error),
}

/// 피스 테이블을 스트리밍으로 대상 캐릭터셋 인코딩 → 임시 파일 → 원자적 교체한다. (Phase 3.4)
pub fn stream_save_piece_table(
    buffer: &PieceTable,
    target_path: &Path,
    charset: Charset,
    allow_lossy: bool,
) -> Result<(), StreamSaveError> {
    if let Some(parent) = target_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = target_path.file_name().and_then(|n| n.to_str()).unwrap_or("mdx");
    let tmp = target_path.with_file_name(format!(".{file_name}.mdx-save-{}", std::process::id()));

    let write_res = (|| -> Result<(), StreamSaveError> {
        let mut writer = BufWriter::with_capacity(STREAM_IO_BYTES, File::create(&tmp)?);
        writer.write_all(charset.bom())?;

        match charset {
            Charset::Utf8 | Charset::Utf8Bom => {
                buffer.write_to(&mut writer)?;
            }
            Charset::Utf16Le { .. } | Charset::Utf16Be { .. } => {
                let be = matches!(charset, Charset::Utf16Be { .. });
                let mut pos = 0u64;
                let total = buffer.len_bytes();
                let mut chunk = String::with_capacity(STREAM_IO_BYTES);
                // UTF-8 문자 경계를 맞추어 청크 단위로 UTF-16 변환 후 쓰기
                while pos < total {
                    let end = buffer.floor_char_boundary((pos + STREAM_IO_BYTES as u64).min(total))?;
                    let next = if end <= pos { total } else { end };
                    chunk.clear();
                    buffer.read_range(pos..next, &mut chunk)?;
                    for unit in chunk.encode_utf16() {
                        let b = if be { unit.to_be_bytes() } else { unit.to_le_bytes() };
                        writer.write_all(&b)?;
                    }
                    pos = next;
                }
            }
            Charset::Legacy(enc) => {
                let mut encoder = enc.new_encoder();
                let mut pos = 0u64;
                let total = buffer.len_bytes();
                let mut chunk = String::with_capacity(STREAM_IO_BYTES);
                let mut encoded = Vec::with_capacity(STREAM_IO_BYTES * 2);
                while pos < total {
                    let end = buffer.floor_char_boundary((pos + STREAM_IO_BYTES as u64).min(total))?;
                    let next = if end <= pos { total } else { end };
                    let is_last = next >= total;
                    chunk.clear();
                    buffer.read_range(pos..next, &mut chunk)?;

                    let mut read_total = 0usize;
                    loop {
                        let rem = &chunk[read_total..];
                        encoded.clear();
                        let needed = encoder.max_buffer_length_from_utf8_without_replacement(rem.len()).unwrap_or(rem.len() * 4);
                        encoded.reserve(needed.max(16));
                        let (res, read) = encoder.encode_from_utf8_to_vec_without_replacement(rem, &mut encoded, is_last);
                        writer.write_all(&encoded)?;
                        read_total += read;
                        match res {
                            EncoderResult::InputEmpty => break,
                            EncoderResult::OutputFull => continue,
                            EncoderResult::Unmappable(ch) => {
                                if allow_lossy {
                                    writer.write_all(b"?")?;
                                } else {
                                    let abs_off = pos as usize + read_total.saturating_sub(ch.len_utf8());
                                    return Err(StreamSaveError::Encode(encoding::EncodeError::Unmappable {
                                        ch,
                                        byte_offset: abs_off,
                                        charset: charset.display_name(),
                                    }));
                                }
                            }
                        }
                    }
                    pos = next;
                }
            }
        }
        writer.flush()?;
        writer.get_ref().sync_all()?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }

    replace_file_with_retry(&tmp, target_path)?;
    Ok(())
}

/// Windows 파일 잠금(백신/인덱서 일시 잠금 등)을 고려해 재시도 후 교체한다.
fn replace_file_with_retry(tmp: &Path, target: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        if std::fs::rename(tmp, target).is_ok() {
            return Ok(());
        }
        // 잠시 대기하며 기존 파일 삭제/교체를 최대 5회 재시도
        for attempt in 0..5 {
            let _ = std::fs::remove_file(target);
            match std::fs::rename(tmp, target) {
                Ok(()) => return Ok(()),
                Err(_) if attempt < 4 => std::thread::sleep(std::time::Duration::from_millis(40)),
                Err(e) => {
                    let _ = std::fs::remove_file(tmp);
                    return Err(io::Error::new(
                        e.kind(),
                        format!("대상 파일이 다른 프로그램에 의해 잠겨 있어 교체할 수 없습니다: {e}"),
                    ));
                }
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if let Err(e) = std::fs::rename(tmp, target) {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        Ok(())
    }
}

/// 대용량 버퍼 스트리밍 찾기 결과 (절대 바이트 범위)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamMatch {
    /// 시작 바이트 오프셋
    pub start: u64,
    /// 끝 바이트 오프셋
    pub end: u64,
}

/// 대용량 버퍼를 256KB 청크로 스트리밍하며 검색 일치 위치를 찾는다. (Phase 3.5)
pub fn stream_find_in_buffer(
    buffer: &PieceTable,
    opts: &SearchOptions,
    from_offset: u64,
    max_hits: usize,
) -> Result<Vec<StreamMatch>, String> {
    let re = build_regex(opts)?;
    let total = buffer.len_bytes();
    let mut hits = Vec::new();
    let mut pos = buffer.floor_char_boundary(from_offset.min(total)).map_err(|e| e.to_string())?;
    let mut chunk = String::with_capacity(STREAM_IO_BYTES + SEARCH_OVERLAP_BYTES);

    // 겹침 창(overlap)을 두어 청크 경계에 걸친 검색어도 놓치지 않는다
    while pos < total && hits.len() < max_hits {
        let raw_end = (pos + STREAM_IO_BYTES as u64).min(total);
        let end = buffer.floor_char_boundary(raw_end).map_err(|e| e.to_string())?;
        let next = if end <= pos { total } else { end };

        chunk.clear();
        buffer.read_range(pos..next, &mut chunk).map_err(|e| e.to_string())?;

        for m in re.find_iter(&chunk) {
            let abs_start = pos + m.start() as u64;
            let abs_end = pos + m.end() as u64;
            if hits.last().is_some_and(|prev: &StreamMatch| abs_start < prev.end) {
                continue;
            }
            hits.push(StreamMatch { start: abs_start, end: abs_end });
            if hits.len() >= max_hits {
                break;
            }
        }

        if next >= total {
            break;
        }
        let overlap_start = next.saturating_sub(SEARCH_OVERLAP_BYTES as u64);
        let stepped = buffer.floor_char_boundary(overlap_start).map_err(|e| e.to_string())?;
        pos = if stepped <= pos { next } else { stepped };
    }

    Ok(hits)
}

/// `OpenOptions` 재사용 여부 확인용 더미 참조 제거
#[allow(dead_code)]
fn _touch_open_options(_: OpenOptions) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Position;
    use crate::memory::BudgetKind;

    #[test]
    fn block_cached_source_reads_evicts_lru_and_indexes_in_background() {
        let dir = std::env::temp_dir().join(format!("mdx_large_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("big.txt");

        // 약 1.1MB 테스트 파일 생성 (256KB 블록 5개)
        {
            let mut w = BufWriter::new(File::create(&path).unwrap());
            for i in 0..24_000 {
                writeln!(w, "line-{i:06} 한글 테스트 데이터 0123456789 abcdefghij").unwrap();
            }
            w.flush().unwrap();
        }

        // 블록 캐시 한도를 512KB (2블록) 로 제한해 LRU 방출을 강제
        let block_budget = Arc::new(BudgetTracker::with_limit(BudgetKind::LargeFileBlocks, 512 * 1024));
        let src = BlockCachedSource::open_utf8(&path, Arc::clone(&block_budget)).unwrap();
        let mut pt = PieceTable::from_source(Box::new(src));

        // 백그라운드 인덱싱 완료 대기
        for _ in 0..100 {
            if pt.len_lines().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(pt.len_lines(), Some(24_001));

        let mut line = String::new();
        pt.read_line(20_000, &mut line).unwrap();
        assert!(line.starts_with("line-020000 한글"));
        assert!(block_budget.used() <= block_budget.limit());

        // 스트리밍 찾기 검증
        let hits = stream_find_in_buffer(
            &pt,
            &SearchOptions { query: "023999".into(), ..Default::default() },
            0,
            10,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);

        // 편집 후 스트리밍 저장 검증
        let off = pt.offset_of(Position { line: 0, column: 0 }).unwrap();
        pt.insert(off, "EDITED ").unwrap();
        let out_path = dir.join("out.txt");
        stream_save_piece_table(&pt, &out_path, Charset::Utf8, false).unwrap();
        let first_line = std::fs::read_to_string(&out_path).unwrap().lines().next().unwrap().to_string();
        assert!(first_line.starts_with("EDITED line-000000"));

        drop(pt);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn streams_euc_kr_to_temp_utf8() {
        let dir = std::env::temp_dir().join(format!("mdx_euckr_stream_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("euckr.txt");

        let original_text = "안녕하세요\r\n대용량 EUC-KR 테스트\r\n".repeat(5000);
        let bytes = encoding::encode(&original_text, Charset::Legacy(encoding_rs::EUC_KR)).unwrap();
        std::fs::write(&path, bytes).unwrap();

        let (tmp, had_err) = stream_decode_to_temp_utf8(&path, Charset::Legacy(encoding_rs::EUC_KR)).unwrap();
        assert!(!had_err);
        let decoded = std::fs::read_to_string(&tmp).unwrap();
        assert_eq!(decoded, original_text);

        let _ = std::fs::remove_file(&tmp);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
