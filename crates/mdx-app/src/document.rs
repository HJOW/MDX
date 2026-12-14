//! 열려 있는 문서 탭 상태 및 파일 입출력/인코딩/저장 로직 (PLAN.md 1.7, 1.8, 1.15, Phase 2).

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use mdx_core::buffer::{BufferError, PieceTable, Position, Selection, TextBuffer};
use mdx_core::column::{self, ColumnPos, ColumnSelection, ColumnText, TabExpansion};
use mdx_core::encoding::{self, Charset, DETECT_SAMPLE_BYTES, DetectOptions};
use mdx_core::file_info::FileInfo;
use mdx_core::language::{self, LanguageDef};
use mdx_core::large_file::{
    BlockCachedSource, StreamSaveError, stream_decode_to_temp_utf8, stream_save_piece_table,
};
use mdx_core::lines::{self, LineEnding};
use mdx_core::memory::{BudgetTracker, LARGE_FILE_THRESHOLD_BYTES};
use mdx_core::search::SearchMatch;
use mdx_markdown::{ViewMode, initial_view_mode, supports_document_mode};
use mdx_syntax::{DocumentHighlighter, SyntaxEngine};

use crate::markdown_view::MarkdownCache;

/// 동시에 같은 대상 파일을 교체할 때도 임시 파일 이름이 겹치지 않게 하는 원자 카운터.
static NEXT_ATOMIC_WRITE_ID: AtomicU64 = AtomicU64::new(1);

/// 문서 상단에 표시할 알림 배너
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocBanner {
    /// 디코딩 중 U+FFFD 대체 문자 발생 (Phase 2.5)
    LossyDecode,
    /// 외부 프로그램에 의해 디스크 파일이 변경됨 (Phase 1.15)
    ExternallyModified,
    /// 수정 중인데 다른 캐릭터셋으로 다시 열기 확인 (Phase 2.2)
    ConfirmReopenEncoding(Charset),
}

/// 편집기가 탭 문자를 그리는 방식.
///
/// egui 0.38 은 탭을 위치와 무관하게 공백 4칸 폭(`FontTweak::tab_size` 기본값)으로 그리므로,
/// 수직 선택의 표시 열 계산도 같은 기준을 써서 화면의 선택 블록과 실제 편집 위치를 맞춘다.
/// (렌더러가 탭 정지 위치로 그리도록 바뀌면 [`TabExpansion::Stops`] 로 함께 바꾼다)
pub const EDITOR_TABS: TabExpansion = TabExpansion::Fixed(4);

/// 수직(열) 선택 상태 (PLAN.md 18.1)
#[derive(Clone, Copy, Debug)]
pub struct ColumnMode {
    /// 선택 블록
    selection: ColumnSelection,
    /// 블록에 맞춰 둔 일반 선택. 다른 기능이 커서를 옮기면 값이 달라지므로 수직 선택을 끝내는 기준이 된다.
    synced_selection: Selection,
    /// 맞춰 둔 시점의 버퍼 편집 세대. 다른 경로(실행 취소, MCP 등)로 문서가 바뀌면 수직 선택을 끝낸다.
    synced_generation: u64,
    /// 직전 동작이 한 글자 입력이었다면 그 직후의 편집 세대 (연속 입력을 실행 취소 하나로 묶는 기준)
    typing_generation: Option<u64>,
}

/// 편집기에 열린 단일 문서 탭
pub struct DocumentTab {
    /// 고유 탭 ID
    pub id: u64,
    /// 연결된 파일 경로 (새 파일이면 None)
    pub path: Option<PathBuf>,
    /// 종료 시 메모 복원본을 식별하는 안정 ID. 이미 저장한 파일은 None 으로 전환한다 (18.3).
    pub recovery_id: Option<String>,
    /// 탭 표시 이름
    pub title: String,
    /// 피스 테이블 텍스트 버퍼
    pub buffer: PieceTable,
    /// 파일의 캐릭터셋
    pub charset: Charset,
    /// 파일의 줄바꿈 종류
    pub line_ending: LineEnding,
    /// 탐지 또는 수동 지정된 언어 정의
    pub language: &'static LanguageDef,
    /// 사용자가 언어를 수동 지정했는지 여부
    pub manual_language: bool,
    /// 보기 모드 (Markdown 은 문서 모드로 시작)
    pub view_mode: ViewMode,
    /// 현재 커서 및 선택 영역 (수직 선택 중에는 블록의 시작·커서 모서리)
    pub selection: Selection,
    /// 수직(열) 선택 상태. None 이면 일반 선택 (18.1). 유효성은 [`Self::column_selection`] 으로 확인한다.
    pub column_mode: Option<ColumnMode>,
    /// 마우스 드래그를 시작한 위치 (일반 위치, 표시 열 위치). 드래그 중이 아니면 None
    pub drag_origin: Option<(Position, ColumnPos)>,
    /// 한글 IME 조합 중인 문자열 (미확정 preedit)
    pub ime_preedit: Option<String>,
    /// 조합 중 밑줄을 그릴 문자 범위
    pub ime_active_range: Option<std::ops::Range<usize>>,
    /// 상단 알림 배너
    pub banner: Option<DocBanner>,
    /// 마지막으로 알고 있는 디스크 수정 시각 / 파일 크기 (외부 변경 감지용)
    pub disk_mtime: Option<SystemTime>,
    pub disk_size: Option<u64>,
    /// 현재 문서 내 검색 일치 목록
    pub search_matches: Vec<SearchMatch>,
    /// 현재 강조 중인 검색 결과 인덱스
    pub active_match: usize,
    /// 다음 프레임에 커서가 보이도록 스크롤 요청
    pub scroll_to_cursor: bool,
    /// 외부에서 지정한 줄로 스크롤 요청 (0부터)
    pub scroll_to_line: Option<u64>,
    /// 좌측 가로 스크롤 오프셋 (px)
    pub scroll_x: f32,
    /// 세로 방향 이동 시 목표 x 좌표 유지
    pub desired_x: Option<f32>,
    /// 일반 텍스트 크기 (참고용)
    pub original_file_size: u64,
    /// 32MB 초과 대용량 블록 캐시 모드 여부
    pub is_large_file: bool,
    /// 체크포인트 기반 증분 문법 강조기
    pub highlighter: DocumentHighlighter,
    /// Markdown 문서 모드 배치/텍스처 캐시
    pub md_cache: MarkdownCache,
}

impl DocumentTab {
    /// 빈 새 문서를 만든다.
    pub fn new_empty(
        id: u64,
        title: String,
        undo_budget: Arc<BudgetTracker>,
        doc_budget: Arc<BudgetTracker>,
        syntax_engine: &SyntaxEngine,
        highlight_budget: Arc<BudgetTracker>,
    ) -> Self {
        let mut buffer = PieceTable::empty();
        buffer.set_undo_budget(undo_budget);
        buffer.set_doc_budget(doc_budget);
        let lang = language::plain_text();
        let highlighter = DocumentHighlighter::new(syntax_engine, lang.id, highlight_budget);
        DocumentTab {
            id,
            path: None,
            recovery_id: None,
            title,
            buffer,
            charset: Charset::Utf8,
            line_ending: LineEnding::platform_default(),
            language: lang,
            manual_language: false,
            view_mode: ViewMode::Text,
            selection: Selection::default(),
            column_mode: None,
            drag_origin: None,
            ime_preedit: None,
            ime_active_range: None,
            banner: None,
            disk_mtime: None,
            disk_size: None,
            search_matches: Vec::new(),
            active_match: 0,
            scroll_to_cursor: false,
            scroll_to_line: None,
            scroll_x: 0.0,
            desired_x: None,
            original_file_size: 0,
            is_large_file: false,
            highlighter,
            md_cache: MarkdownCache::default(),
        }
    }

    /// 디스크 파일을 읽어 문서 탭을 연다. (32MB 초과 시 자동으로 대용량 블록 캐시 모드)
    #[allow(clippy::too_many_arguments)]
    pub fn open_file(
        id: u64,
        path: PathBuf,
        region_hint: Option<&str>,
        undo_budget: Arc<BudgetTracker>,
        doc_budget: Arc<BudgetTracker>,
        block_budget: Arc<BudgetTracker>,
        syntax_engine: &SyntaxEngine,
        highlight_budget: Arc<BudgetTracker>,
    ) -> Result<Self, String> {
        let meta = std::fs::metadata(&path).map_err(|e| format!("파일 메타데이터 확인 실패: {e}"))?;
        let original_file_size = meta.len();

        if original_file_size > LARGE_FILE_THRESHOLD_BYTES {
            return Self::open_large_file(
                id,
                path,
                meta,
                region_hint,
                undo_budget,
                doc_budget,
                block_budget,
                syntax_engine,
                highlight_budget,
            );
        }

        let raw = std::fs::read(&path).map_err(|e| format!("파일 읽기 실패: {e}"))?;
        let charset = encoding::detect(&raw, true, DetectOptions { region_hint: region_hint.map(str::as_bytes) });
        let decoded = encoding::decode(&raw, charset);
        let line_ending = lines::detect_line_ending(&decoded.text).unwrap_or_else(LineEnding::platform_default);
        let first_line = decoded.text.lines().next();
        let lang = language::detect_language(Some(&path), first_line);
        let view_mode = initial_view_mode(Some(&path));
        let highlighter = DocumentHighlighter::new(syntax_engine, lang.id, highlight_budget);

        let mut buffer = PieceTable::from_string(decoded.text);
        buffer.set_undo_budget(undo_budget);
        buffer.set_doc_budget(doc_budget);

        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("파일")
            .to_string();

        Ok(DocumentTab {
            id,
            path: Some(path),
            recovery_id: None,
            title,
            buffer,
            charset,
            line_ending,
            language: lang,
            manual_language: false,
            view_mode,
            selection: Selection::default(),
            column_mode: None,
            drag_origin: None,
            ime_preedit: None,
            ime_active_range: None,
            banner: if decoded.had_errors { Some(DocBanner::LossyDecode) } else { None },
            disk_mtime: meta.modified().ok(),
            disk_size: Some(meta.len()),
            search_matches: Vec::new(),
            active_match: 0,
            scroll_to_cursor: false,
            scroll_to_line: None,
            scroll_x: 0.0,
            desired_x: None,
            original_file_size,
            is_large_file: false,
            highlighter,
            md_cache: MarkdownCache::default(),
        })
    }

    /// 32MB 초과 대용량 파일을 블록 캐시 + 백그라운드 줄 인덱싱 모드로 연다. (Phase 3.1~3.3)
    #[allow(clippy::too_many_arguments)]
    fn open_large_file(
        id: u64,
        path: PathBuf,
        meta: std::fs::Metadata,
        region_hint: Option<&str>,
        undo_budget: Arc<BudgetTracker>,
        doc_budget: Arc<BudgetTracker>,
        block_budget: Arc<BudgetTracker>,
        syntax_engine: &SyntaxEngine,
        highlight_budget: Arc<BudgetTracker>,
    ) -> Result<Self, String> {
        use std::io::Read;
        let mut f = File::open(&path).map_err(|e| format!("대용량 파일 열기 실패: {e}"))?;
        let mut sample = Vec::with_capacity(DETECT_SAMPLE_BYTES);
        (&mut f)
            .take(DETECT_SAMPLE_BYTES as u64)
            .read_to_end(&mut sample)
            .map_err(|e| format!("표본 읽기 실패: {e}"))?;
        let charset = encoding::detect(
            &sample,
            false,
            DetectOptions { region_hint: region_hint.map(str::as_bytes) },
        );
        let decoded_sample = encoding::decode(&sample, charset);
        let line_ending =
            lines::detect_line_ending(&decoded_sample.text).unwrap_or_else(LineEnding::platform_default);
        let first_line = decoded_sample.text.lines().next();
        let lang = language::detect_language(Some(&path), first_line);

        let (source, had_errors) = if charset == Charset::Utf8 {
            let src = BlockCachedSource::open_utf8(&path, block_budget)
                .map_err(|e| format!("블록 캐시 열기 실패: {e}"))?;
            (src, decoded_sample.had_errors)
        } else {
            let (tmp_utf8, err) = stream_decode_to_temp_utf8(&path, charset)
                .map_err(|e| format!("임시 UTF-8 변환 실패: {e}"))?;
            let src = BlockCachedSource::open_converted_temp(
                tmp_utf8,
                path.clone(),
                meta.len(),
                meta.modified().ok(),
                block_budget,
            )
            .map_err(|e| format!("임시 파일 블록 캐시 열기 실패: {e}"))?;
            (src, err)
        };

        let mut buffer = PieceTable::from_source(Box::new(source));
        buffer.set_undo_budget(undo_budget);
        buffer.set_doc_budget(doc_budget);
        let highlighter = DocumentHighlighter::new(syntax_engine, lang.id, highlight_budget);

        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("파일")
            .to_string();

        Ok(DocumentTab {
            id,
            path: Some(path),
            recovery_id: None,
            title,
            buffer,
            charset,
            line_ending,
            language: lang,
            manual_language: false,
            view_mode: ViewMode::Text,
            selection: Selection::default(),
            column_mode: None,
            drag_origin: None,
            ime_preedit: None,
            ime_active_range: None,
            banner: if had_errors { Some(DocBanner::LossyDecode) } else { None },
            disk_mtime: meta.modified().ok(),
            disk_size: Some(meta.len()),
            search_matches: Vec::new(),
            active_match: 0,
            scroll_to_cursor: false,
            scroll_to_line: None,
            scroll_x: 0.0,
            desired_x: None,
            original_file_size: meta.len(),
            is_large_file: true,
            highlighter,
            md_cache: MarkdownCache::default(),
        })
    }

    /// 파일을 다른 캐릭터셋으로 다시 연다. (Phase 2.2 / Phase 3.3)
    pub fn reopen_with_encoding(
        &mut self,
        charset: Charset,
        undo_budget: Arc<BudgetTracker>,
        doc_budget: Arc<BudgetTracker>,
        block_budget: Arc<BudgetTracker>,
    ) -> Result<(), String> {
        let Some(path) = self.path.clone() else {
            return Err("저장되지 않은 새 파일은 디스크에서 다시 열 수 없습니다".to_string());
        };
        let meta = std::fs::metadata(&path).map_err(|e| format!("파일 확인 실패: {e}"))?;
        if meta.len() > LARGE_FILE_THRESHOLD_BYTES {
            let (source, had_errors) = if charset == Charset::Utf8 {
                (
                    BlockCachedSource::open_utf8(&path, block_budget).map_err(|e| e.to_string())?,
                    false,
                )
            } else {
                let (tmp, err) = stream_decode_to_temp_utf8(&path, charset).map_err(|e| e.to_string())?;
                let src = BlockCachedSource::open_converted_temp(
                    tmp,
                    path.clone(),
                    meta.len(),
                    meta.modified().ok(),
                    block_budget,
                )
                .map_err(|e| e.to_string())?;
                (src, err)
            };
            let mut buffer = PieceTable::from_source(Box::new(source));
            buffer.set_undo_budget(undo_budget);
            buffer.set_doc_budget(doc_budget);
            self.buffer = buffer;
            self.charset = charset;
            self.is_large_file = true;
            self.selection = Selection::default();
            self.column_mode = None;
            self.ime_preedit = None;
            self.disk_mtime = meta.modified().ok();
            self.disk_size = Some(meta.len());
            self.original_file_size = meta.len();
            self.banner = if had_errors { Some(DocBanner::LossyDecode) } else { None };
            return Ok(());
        }

        let raw = std::fs::read(&path).map_err(|e| format!("파일 읽기 실패: {e}"))?;
        let decoded = encoding::decode(&raw, charset);
        self.line_ending = lines::detect_line_ending(&decoded.text).unwrap_or(self.line_ending);
        let first_line = decoded.text.lines().next();
        if !self.manual_language {
            self.language = language::detect_language(Some(&path), first_line);
        }
        let mut buffer = PieceTable::from_string(decoded.text);
        buffer.set_undo_budget(undo_budget);
        buffer.set_doc_budget(doc_budget);
        self.buffer = buffer;
        self.charset = charset;
        self.is_large_file = false;
        self.highlighter.invalidate_from(0);
        self.selection = Selection::default();
        self.column_mode = None;
        self.ime_preedit = None;
        self.disk_mtime = meta.modified().ok();
        self.disk_size = Some(meta.len());
        self.original_file_size = raw.len() as u64;
        self.banner = if decoded.had_errors { Some(DocBanner::LossyDecode) } else { None };
        Ok(())
    }

    /// 저장 전 지정 캐릭터셋으로 표현할 수 없는 문자가 있는지 확인한다. (Phase 2.3)
    pub fn check_unmappable(&self, charset: Charset) -> Result<Option<(usize, usize, char)>, String> {
        if self.is_large_file {
            // 대용량 파일은 스트리밍 저장 중 직접 확인한다
            return Ok(None);
        }
        let text = self.buffer.to_full_string().map_err(|e| e.to_string())?;
        match encoding::encode(&text, charset) {
            Ok(_) => Ok(None),
            Err(encoding::EncodeError::Unmappable { ch, byte_offset, .. }) => {
                let prefix = &text[..byte_offset.min(text.len())];
                let line = prefix.bytes().filter(|&b| b == b'\n').count() + 1;
                let line_start = prefix.rfind('\n').map(|i| i + 1).unwrap_or(0);
                let col = prefix[line_start..].chars().count() + 1;
                Ok(Some((line, col, ch)))
            }
        }
    }

    /// 문서를 지정 경로와 캐릭터셋으로 원자적 저장한다. (대용량 모드는 스트리밍 저장)
    pub fn save_to(&mut self, target_path: &Path, charset: Charset, allow_lossy: bool) -> Result<(), String> {
        let saved_size = if self.is_large_file {
            stream_save_piece_table(&self.buffer, target_path, charset, allow_lossy).map_err(|e| match e {
                StreamSaveError::Encode(err) => err.to_string(),
                other => other.to_string(),
            })?;
            std::fs::metadata(target_path).map(|m| m.len()).unwrap_or(self.buffer.len_bytes())
        } else {
            let text = self.buffer.to_full_string().map_err(|e| e.to_string())?;
            let bytes = if allow_lossy {
                encoding::encode_lossy(&text, charset)
            } else {
                encoding::encode(&text, charset).map_err(|e| e.to_string())?
            };
            atomic_write_bytes(target_path, &bytes)?;
            bytes.len() as u64
        };

        let meta = std::fs::metadata(target_path).ok();
        self.path = Some(target_path.to_path_buf());
        self.title = target_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("파일")
            .to_string();
        self.charset = charset;
        self.original_file_size = saved_size;
        self.disk_mtime = meta.as_ref().and_then(|m| m.modified().ok());
        self.disk_size = meta.as_ref().map(|m| m.len());
        if !self.manual_language {
            let mut first_line = String::new();
            let _ = self.buffer.read_line(0, &mut first_line);
            self.language = language::detect_language(Some(target_path), Some(first_line.as_str()));
        }
        // `.md` 를 다른 확장자로 저장한 경우 문서 모드(읽기 전용)에 남지 않게 한다
        self.normalize_view_mode();
        self.buffer.mark_clean();
        self.banner = None;
        Ok(())
    }

    /// 줄바꿈 형식을 일괄 변환한다. (Phase 2.7: LF ↔ CRLF)
    pub fn convert_line_ending(&mut self, target: LineEnding) -> Result<bool, String> {
        if self.line_ending == target {
            return Ok(false);
        }
        let text = self.buffer.to_full_string().map_err(|e| e.to_string())?;
        let mut out = String::with_capacity(text.len());
        let bytes = text.as_bytes();
        let mut i = 0usize;
        let sep = target.as_str();
        // 기존 `\r\n`, `\n`, `\r` 을 모두 대상 줄바꿈 문자열로 통일
        while i < bytes.len() {
            if bytes[i] == b'\r' {
                out.push_str(sep);
                if bytes.get(i + 1) == Some(&b'\n') {
                    i += 2;
                } else {
                    i += 1;
                }
            } else if bytes[i] == b'\n' {
                out.push_str(sep);
                i += 1;
            } else {
                let ch = text[i..].chars().next().unwrap();
                out.push(ch);
                i += ch.len_utf8();
            }
        }
        let len = self.buffer.len_bytes();
        self.buffer.delete(0..len).map_err(|e| e.to_string())?;
        self.buffer.insert(0, &out).map_err(|e| e.to_string())?;
        self.line_ending = target;
        self.clamp_selection();
        Ok(true)
    }

    /// 디스크에서 파일이 외부 수정되었는지 확인한다. (Phase 1.15)
    pub fn check_external_change(&mut self) -> bool {
        let Some(path) = &self.path else { return false };
        let Ok(meta) = std::fs::metadata(path) else { return false };
        let mtime = meta.modified().ok();
        let size = Some(meta.len());
        if mtime != self.disk_mtime || size != self.disk_size {
            self.banner = Some(DocBanner::ExternallyModified);
            return true;
        }
        false
    }

    /// 현재 버퍼 기준 파일 정보 (상태 표시줄용)
    pub fn file_info(&self) -> FileInfo {
        FileInfo {
            path: self.path.clone(),
            size_bytes: self.buffer.len_bytes(),
            line_count: self.buffer.len_lines(),
            charset: self.charset,
            line_ending: self.line_ending,
            language: self.language,
        }
    }

    /// Markdown 문서 모드/텍스트 모드 탭을 지원하는 파일인지 여부
    pub fn supports_markdown_modes(&self) -> bool {
        supports_document_mode(self.path.as_deref()) || self.language.id == language::MARKDOWN
    }

    /// Markdown 이 아닌 문서는 항상 편집 가능한 텍스트 모드로 맞춘다. (16.3)
    pub fn normalize_view_mode(&mut self) {
        if !self.supports_markdown_modes() {
            self.view_mode = ViewMode::Text;
        }
    }

    /// 커서/선택 영역을 현재 버퍼 범위 안으로 보정한다.
    pub fn clamp_selection(&mut self) {
        let lines = self.buffer.len_lines().unwrap_or(1).max(1);
        let clamp_pos = |mut p: Position| -> Position {
            if p.line >= lines {
                p.line = lines - 1;
            }
            let mut line_text = String::new();
            let _ = self.buffer.read_line(p.line, &mut line_text);
            let max_col = line_text.len() as u32;
            if p.column > max_col {
                p.column = max_col;
            }
            while p.column > 0 && !line_text.is_char_boundary(p.column as usize) {
                p.column -= 1;
            }
            p
        };
        self.selection.anchor = clamp_pos(self.selection.anchor);
        self.selection.head = clamp_pos(self.selection.head);
    }

    // ── 수직(열) 선택 및 동시 편집 (18.1) ──

    /// 유효한 수직 선택 블록. 다른 기능이 커서를 옮겼거나 문서를 바꿨으면 None.
    pub fn column_selection(&self) -> Option<ColumnSelection> {
        let mode = self.column_mode.as_ref()?;
        (mode.synced_selection == self.selection && mode.synced_generation == self.buffer.generation())
            .then_some(mode.selection)
    }

    /// 다른 기능 때문에 어긋난 수직 선택 상태를 정리한다. (편집기 프레임 시작 시 호출)
    pub fn drop_stale_column_mode(&mut self) {
        if self.column_mode.is_some() && self.column_selection().is_none() {
            self.column_mode = None;
        }
    }

    /// 수직 선택을 설정한다. 일반 선택은 블록 모서리(가상 공간이면 줄 끝)로 맞춰
    /// 상태 표시줄·MCP·강조 갱신 등 일반 선택을 쓰는 기능이 그대로 동작하게 한다.
    pub fn set_column_selection(&mut self, sel: ColumnSelection) {
        self.sync_column_mode(sel, None);
    }

    /// 수직 선택을 끝내고 커서 모서리에 커서만 남긴다.
    pub fn exit_column_mode(&mut self) {
        if self.column_selection().is_some() {
            self.selection = Selection::caret(self.selection.head);
        }
        self.column_mode = None;
    }

    /// 수직 선택 블록의 글자 (줄마다 문서 줄바꿈으로 이음). 수직 선택이 아니거나 폭 0 블록이면 None.
    pub fn column_text(&self) -> Option<String> {
        let sel = self.column_selection().filter(|s| !s.is_zero_width())?;
        column::block_text(&self.buffer, &sel, EDITOR_TABS, self.line_ending.as_str()).ok()
    }

    /// 수직 선택 블록의 모든 줄에 글자를 넣는다. 블록에 폭이 있으면 블록 내용을 바꾼다. (입력, IME 확정, 붙여넣기)
    ///
    /// 여러 줄 글자는 줄 수가 블록 줄 수와 같으면 위 줄부터 한 줄씩 나눠 넣고, 다르면 블록 내용을 지운 뒤
    /// 블록 왼쪽 위에 일반 붙여넣기처럼 넣고 수직 선택을 끝낸다. 문서가 바뀌었으면 true.
    pub fn column_insert(&mut self, text: &str) -> bool {
        let Some(sel) = self.column_selection() else { return false };
        let before = self.buffer.generation();
        if text.contains(['\n', '\r']) {
            let lines = column::paste_lines(text);
            if lines.len() > 1 && lines.len() as u64 == sel.line_count() {
                let result =
                    column::replace_block(&mut self.buffer, &sel, ColumnText::PerLine(&lines), EDITOR_TABS, false);
                return self.finish_column_edit(sel, result, false, before);
            }
            return self.paste_over_column(sel, text);
        }
        // 이어지는 한 글자 입력은 실행 취소 하나로 묶는다 (사이에 다른 편집이 있었으면 새로 시작)
        let single = text.chars().count() == 1;
        let merge = single && self.column_mode.and_then(|m| m.typing_generation) == Some(before);
        let result = column::replace_block(&mut self.buffer, &sel, ColumnText::Same(text), EDITOR_TABS, merge);
        self.finish_column_edit(sel, result, single, before)
    }

    /// 수직 선택 Backspace. 문서가 바뀌었으면 true.
    pub fn column_backspace(&mut self) -> bool {
        let Some(sel) = self.column_selection() else { return false };
        let before = self.buffer.generation();
        let result = column::backspace_block(&mut self.buffer, &sel, EDITOR_TABS);
        self.finish_column_edit(sel, result, false, before)
    }

    /// 수직 선택 Delete. 문서가 바뀌었으면 true.
    pub fn column_delete_forward(&mut self) -> bool {
        let Some(sel) = self.column_selection() else { return false };
        let before = self.buffer.generation();
        let result = column::delete_forward_block(&mut self.buffer, &sel, EDITOR_TABS);
        self.finish_column_edit(sel, result, false, before)
    }

    /// 수직 선택 블록 내용을 지운다. (잘라내기, 선택 삭제, IME 조합 시작) 문서가 바뀌었으면 true.
    pub fn column_delete(&mut self) -> bool {
        let Some(sel) = self.column_selection() else { return false };
        let before = self.buffer.generation();
        let result = column::delete_block(&mut self.buffer, &sel, EDITOR_TABS);
        self.finish_column_edit(sel, result, false, before)
    }

    /// 블록과 줄 수가 다른 여러 줄 글자를 붙여넣는다: 블록 내용을 지우고 블록 왼쪽 위에 그대로 넣은 뒤
    /// 수직 선택을 끝낸다. 실행 취소 한 번으로 되돌린다.
    fn paste_over_column(&mut self, sel: ColumnSelection, text: &str) -> bool {
        let before = self.buffer.generation();
        let top_left = ColumnPos { line: sel.first_line(), col: sel.left() };
        let inserted = self.buffer.with_undo_group(false, |buf| -> Result<u64, BufferError> {
            column::delete_block(buf, &sel, EDITOR_TABS)?;
            let pos = column::position_of_column(buf, top_left, EDITOR_TABS)?;
            let off = buf.offset_of(pos)?;
            buf.insert(off, text)?;
            Ok(off + text.len() as u64)
        });
        self.column_mode = None;
        match inserted.and_then(|end| self.buffer.position_of(end)) {
            Ok(pos) => self.selection = Selection::caret(pos),
            Err(_) => self.clamp_selection(),
        }
        let changed = self.buffer.generation() != before;
        if changed {
            self.highlighter.invalidate_from(sel.first_line());
        }
        self.desired_x = None;
        self.scroll_to_cursor = true;
        changed
    }

    /// 수직 편집 결과를 반영한다. 새 블록으로 다시 맞추고 문법 강조를 블록 첫 줄부터 다시 계산하게 한다.
    /// (편집이 실패하면 이전 블록을 유지한다)
    fn finish_column_edit(
        &mut self,
        old: ColumnSelection,
        result: Result<ColumnSelection, BufferError>,
        typing: bool,
        before: u64,
    ) -> bool {
        let next = result.unwrap_or(old);
        let changed = self.buffer.generation() != before;
        let typing_generation = (typing && changed).then(|| self.buffer.generation());
        self.sync_column_mode(next, typing_generation);
        if changed {
            self.highlighter.invalidate_from(old.first_line());
        }
        self.scroll_to_cursor = true;
        changed
    }

    /// 수직 선택 상태를 저장하고 일반 선택을 블록 모서리에 맞춘다.
    fn sync_column_mode(&mut self, sel: ColumnSelection, typing_generation: Option<u64>) {
        let to_position = |p: ColumnPos| {
            column::position_of_column(&self.buffer, p, EDITOR_TABS).unwrap_or(Position { line: p.line, column: 0 })
        };
        self.selection = Selection { anchor: to_position(sel.anchor), head: to_position(sel.head) };
        self.clamp_selection();
        self.column_mode = Some(ColumnMode {
            selection: sel,
            synced_selection: self.selection,
            synced_generation: self.buffer.generation(),
            typing_generation,
        });
        self.desired_x = None;
    }
}

/// 임시 파일에 쓴 뒤 대상 경로로 원자적 교체한다.
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("폴더 생성 실패: {e}"))?;
    }
    let file_name = target.file_name().and_then(|n| n.to_str()).unwrap_or("mdx");
    let write_id = NEXT_ATOMIC_WRITE_ID.fetch_add(1, Ordering::Relaxed);
    let tmp = target.with_file_name(format!(
        ".{file_name}.mdx-tmp-{}-{write_id}",
        std::process::id()
    ));
    {
        let f = File::create(&tmp).map_err(|e| format!("임시 파일 생성 실패: {e}"))?;
        let mut w = BufWriter::new(f);
        w.write_all(bytes).map_err(|e| format!("임시 파일 쓰기 실패: {e}"))?;
        w.flush().map_err(|e| format!("임시 파일 플러시 실패: {e}"))?;
        w.get_ref().sync_all().map_err(|e| format!("디스크 동기화 실패: {e}"))?;
    }
    // Windows 에서는 MoveFileExW 로 기존 파일을 유지한 채 같은 볼륨에서 원자적으로 교체한다.
    #[cfg(windows)]
    {
        if let Err(e) = replace_file_windows(&tmp, target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("파일 교체 실패: {e}"));
        }
    }
    #[cfg(not(windows))]
    {
        if let Err(e) = std::fs::rename(&tmp, target) {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("파일 교체 실패: {e}"));
        }
    }
    Ok(())
}

/// Windows 에서 임시 파일을 대상 파일로 대체하고 캐시를 디스크까지 플러시한다.
#[cfg(windows)]
fn replace_file_windows(source: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(existing: *const u16, replacement: *const u16, flags: u32) -> i32;
    }

    let source_wide: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let target_wide: Vec<u16> = target.as_os_str().encode_wide().chain(Some(0)).collect();
    // 유효한 NUL 종료 UTF-16 경로와 같은 볼륨 이동이므로 Win32 호출은 안전하다.
    let ok = unsafe {
        MoveFileExW(
            source_wide.as_ptr(),
            target_wide.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}
