//! # mdx-syntax
//!
//! 프로그래밍 언어별 문법 강조 (`syntect` + `fancy-regex` 순수 Rust, PLAN.md Phase 4 / HISTORY.md D-07).
//!
//! - 스코프 → [`TokenKind`] 17종 매핑
//! - 기본 문법 집합 외 추가 문법 정의(TypeScript, TOML, Kotlin, Dockerfile, PowerShell, INI) 지연 컴파일
//! - 확장 기능의 `.sublime-syntax` 기여 등록([`SyntaxEngine::register_custom_syntax`])
//! - 체크포인트(`CHECKPOINT_INTERVAL_LINES`) 기반 증분 강조 + `BudgetKind::Highlight` LRU 캐시
//! - 대용량 파일(`HIGHLIGHT_FULL_FILE_LIMIT_BYTES`) 및 긴 줄(`MAX_HIGHLIGHT_LINE_BYTES`) 제한 준수

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ops::Range;
use std::sync::{Arc, Mutex, OnceLock};

use mdx_core::buffer::TextBuffer;
use mdx_core::language;
use mdx_core::memory::{BudgetKind, BudgetTracker, HIGHLIGHT_FULL_FILE_LIMIT_BYTES};
pub use mdx_core::theme::TokenKind;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxDefinition, SyntaxReference, SyntaxSet, SyntaxSetBuilder};

/// 상태 체크포인트 간격 (줄). 이 간격마다 파서 상태를 저장해 임의 위치부터 강조를 재개한다.
pub const CHECKPOINT_INTERVAL_LINES: u64 = 256;

/// 한 줄에서 이 길이(바이트)를 넘는 부분은 강조하지 않는다. (압축된 JS/JSON 한 줄 파일 대응)
pub const MAX_HIGHLIGHT_LINE_BYTES: usize = 20_000;

/// 대용량 파일에서 체크포인트를 따라잡기 위해 한 번에 스캔하는 최대 줄 수
const MAX_CATCHUP_LINES: u64 = 512;

/// 내장 추가 문법 정의 (Apache License 2.0, MDX 자체 작성)
const EXTRA_SYNTAXES: &[(&str, &str)] = &[
    ("typescript", include_str!("../../../assets/syntaxes/typescript.sublime-syntax")),
    ("toml", include_str!("../../../assets/syntaxes/toml.sublime-syntax")),
    ("kotlin", include_str!("../../../assets/syntaxes/kotlin.sublime-syntax")),
    ("dockerfile", include_str!("../../../assets/syntaxes/dockerfile.sublime-syntax")),
    ("powershell", include_str!("../../../assets/syntaxes/powershell.sublime-syntax")),
    ("ini", include_str!("../../../assets/syntaxes/ini.sublime-syntax")),
    ("properties", include_str!("../../../assets/syntaxes/ini.sublime-syntax")),
    ("sql", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("postgres", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("postgresql", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("mysql", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("mariadb", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("sqlite", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("tsql", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
    ("plsql", include_str!("../../../assets/syntaxes/sql.sublime-syntax")),
];

/// 내장 문법으로 강조되는 언어 ID 목록 (PLAN.md 17.4).
///
/// 문법을 컴파일하지 않고 판정하기 위한 정적 표다. 메모리를 아끼기 위한 것이며,
/// [`SyntaxEngine::get_syntax`] 결과와 일치하는지는 단위 테스트가 확인한다.
/// 확장 기능이 [`SyntaxEngine::register_custom_syntax`] 로 추가한 언어는 포함하지 않는다.
const HIGHLIGHTED_LANGUAGE_IDS: &[&str] = &[
    "markdown", "rust", "c", "cpp", "csharp", "java", "kotlin", "go", "python", "javascript",
    "typescript", "json", "yaml", "toml", "xml", "html", "css", "sql", "shellscript", "powershell",
    "bat", "lua", "ruby", "php", "perl", "r", "scala", "haskell", "objective-c", "objective-cpp",
    "latex", "makefile", "dockerfile", "ini", "properties", "diff",
];

/// 내장 문법 강조를 지원하는 언어인지 문법 컴파일 없이 판정한다.
pub fn supports_highlighting(language_id: &str) -> bool {
    HIGHLIGHTED_LANGUAGE_IDS.contains(&language_id)
}

/// 한 줄 안의 강조 구간
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    /// 줄 내 UTF-8 바이트 범위
    pub range: Range<usize>,
    /// 토큰 분류
    pub kind: TokenKind,
}

/// 줄 단위 강조기 인터페이스
pub trait LineHighlighter {
    /// 줄 사이에 전달되는 파서 상태
    type State: Clone;

    /// 문서 첫 줄의 초기 상태
    fn initial_state(&self) -> Self::State;

    /// 한 줄을 강조하고 `state` 를 다음 줄 상태로 갱신한다.
    /// `line` 에는 줄바꿈 문자가 포함되지 않는다.
    fn highlight_line(&self, line: &str, state: &mut Self::State, out: &mut Vec<HighlightSpan>);
}

/// 강조 엔진이 연결되기 전/지원하지 않는 언어에 쓰는 강조기 (전체를 일반 텍스트로 처리)
#[derive(Debug, Default, Clone, Copy)]
pub struct PlainHighlighter;

impl LineHighlighter for PlainHighlighter {
    type State = ();

    fn initial_state(&self) -> Self::State {}

    fn highlight_line(&self, line: &str, _state: &mut Self::State, out: &mut Vec<HighlightSpan>) {
        if !line.is_empty() {
            out.push(HighlightSpan { range: 0..line.len(), kind: TokenKind::Plain });
        }
    }
}

/// 컴파일된 단일 언어 문법 세트 (지연 로딩 단위)
#[derive(Clone)]
pub struct CompiledLanguageSyntax {
    syntax_set: Arc<SyntaxSet>,
    syntax_name: String,
}

impl CompiledLanguageSyntax {
    /// 해당 언어의 초기 파서 상태
    pub fn initial_state(&self) -> (ParseState, ScopeStack) {
        let syn = self.syntax_ref();
        (ParseState::new(syn), ScopeStack::new())
    }

    /// `SyntaxReference` 조회
    fn syntax_ref(&self) -> &SyntaxReference {
        self.syntax_set
            .find_syntax_by_name(&self.syntax_name)
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text())
    }

    /// 한 줄을 강조하고 파서 상태/스코프 스택을 갱신한다.
    pub fn highlight_line(
        &self,
        line: &str,
        state: &mut (ParseState, ScopeStack),
        out: &mut Vec<HighlightSpan>,
    ) {
        out.clear();
        if line.is_empty() {
            return;
        }
        if line.len() > MAX_HIGHLIGHT_LINE_BYTES {
            out.push(HighlightSpan { range: 0..line.len(), kind: TokenKind::Plain });
            return;
        }
        let mut with_nl = String::with_capacity(line.len() + 1);
        with_nl.push_str(line);
        with_nl.push('\n');

        let Ok(ops) = state.0.parse_line(&with_nl, &self.syntax_set) else {
            out.push(HighlightSpan { range: 0..line.len(), kind: TokenKind::Plain });
            return;
        };

        let mut cur = 0usize;
        // syntect 연산 목록을 순회하며 UTF-8 바이트 범위와 TokenKind 를 기록한다
        for (offset, op) in ops {
            let clamped = offset.min(line.len());
            if clamped > cur {
                let kind = map_scope_stack(state.1.as_slice());
                push_merged_span(out, cur..clamped, kind);
                cur = clamped;
            }
            let _ = state.1.apply(&op);
        }
        if cur < line.len() {
            let kind = map_scope_stack(state.1.as_slice());
            push_merged_span(out, cur..line.len(), kind);
        }
    }
}

/// 인접한 동일 토큰 종류 스팬을 합쳐 메모리/갈레이 분할을 줄인다.
fn push_merged_span(out: &mut Vec<HighlightSpan>, range: Range<usize>, kind: TokenKind) {
    if let Some(last) = out.last_mut()
        && last.kind == kind
        && last.range.end == range.start
    {
        last.range.end = range.end;
        return;
    }
    out.push(HighlightSpan { range, kind });
}

/// syntect 스코프 스택을 [`TokenKind`] 로 매핑한다.
pub fn map_scope_stack(scopes: &[Scope]) -> TokenKind {
    // 가장 안쪽(구체적인) 스코프부터 거꾸로 검사한다
    for scope in scopes.iter().rev() {
        let s = scope.build_string();
        let lower = s.as_str();
        if lower.starts_with("comment") {
            return TokenKind::Comment;
        }
        if lower.starts_with("invalid") {
            return TokenKind::Invalid;
        }
        if lower.starts_with("markup.heading") || lower.starts_with("entity.name.section") {
            return TokenKind::Heading;
        }
        if lower.starts_with("markup.underline.link") || lower.starts_with("meta.link") {
            return TokenKind::Link;
        }
        if lower.starts_with("string") {
            return TokenKind::String;
        }
        if lower.starts_with("constant.numeric") {
            return TokenKind::Number;
        }
        if lower.starts_with("constant.character.escape") || lower.starts_with("constant.language") || lower.starts_with("constant") {
            return TokenKind::Constant;
        }
        if lower.starts_with("entity.name.tag") || lower.starts_with("meta.tag") {
            return TokenKind::Tag;
        }
        if lower.starts_with("entity.other.attribute-name") {
            return TokenKind::Attribute;
        }
        if lower.starts_with("entity.name.function") || lower.starts_with("support.function") || lower.starts_with("meta.function-call") {
            return TokenKind::Function;
        }
        if lower.starts_with("entity.name.type")
            || lower.starts_with("entity.name.class")
            || lower.starts_with("entity.name.struct")
            || lower.starts_with("entity.name.enum")
            || lower.starts_with("support.type")
        {
            return TokenKind::Type;
        }
        if lower.starts_with("keyword.operator") {
            return TokenKind::Operator;
        }
        if lower.starts_with("keyword") || lower.starts_with("storage.modifier") || lower.starts_with("storage.type") {
            return TokenKind::Keyword;
        }
        if lower.starts_with("meta.preprocessor") || lower.starts_with("entity.name.macro") || lower.starts_with("support.macro") {
            return TokenKind::Macro;
        }
        if lower.starts_with("punctuation") {
            return TokenKind::Punctuation;
        }
        if lower.starts_with("variable") || lower.starts_with("support.variable") {
            return TokenKind::Variable;
        }
    }
    TokenKind::Plain
}

/// 언어별 문법 정의를 지연 로드하는 공유 레지스트리 (PLAN.md 4.6)
#[derive(Default)]
pub struct SyntaxEngine {
    default_set: OnceLock<Arc<SyntaxSet>>,
    /// 추가/확장 문법 원문 (`language_id` -> `.sublime-syntax` 내용)
    custom_sources: Mutex<HashMap<String, String>>,
    /// 이미 컴파일된 언어별 문법 핸들 (`language_id` -> `Option<CompiledLanguageSyntax>`)
    compiled: Mutex<HashMap<String, Option<CompiledLanguageSyntax>>>,
}

impl SyntaxEngine {
    /// 새 지연 로딩 문법 엔진 생성
    pub fn new() -> Self {
        let mut custom = HashMap::new();
        for (lang_id, src) in EXTRA_SYNTAXES {
            custom.insert((*lang_id).to_string(), (*src).to_string());
        }
        SyntaxEngine {
            default_set: OnceLock::new(),
            custom_sources: Mutex::new(custom),
            compiled: Mutex::new(HashMap::new()),
        }
    }

    /// 확장 기능 등에서 `.sublime-syntax` 원문을 등록한다. (해당 언어 첫 사용 시 지연 컴파일)
    pub fn register_custom_syntax(&self, language_id: impl Into<String>, sublime_syntax_src: impl Into<String>) {
        let id = language_id.into();
        if let Ok(mut guard) = self.custom_sources.lock() {
            guard.insert(id.clone(), sublime_syntax_src.into());
        }
        if let Ok(mut comp) = self.compiled.lock() {
            comp.remove(&id);
        }
    }

    /// 이미 컴파일·캐시된 언어 수 (지연 로딩 검증용)
    pub fn loaded_language_count(&self) -> usize {
        self.compiled.lock().map(|g| g.len()).unwrap_or(0)
    }

    /// 지정 언어 ID 에 맞는 문법 핸들을 지연 로드해 반환한다.
    pub fn get_syntax(&self, language_id: &str) -> Option<CompiledLanguageSyntax> {
        let norm = language_id.trim().to_ascii_lowercase();
        if norm.is_empty() || norm == language::PLAIN_TEXT {
            return None;
        }
        if let Ok(guard) = self.compiled.lock()
            && let Some(cached) = guard.get(&norm)
        {
            return cached.clone();
        }

        // 1) 추가/확장 `.sublime-syntax` 원문이 있으면 해당 언어만 단독 빌드
        let custom_src = self
            .custom_sources
            .lock()
            .ok()
            .and_then(|g| g.get(&norm).cloned());
        if let Some(src) = custom_src
            && let Ok(def) = SyntaxDefinition::load_from_str(&src, true, None)
        {
            let name = def.name.clone();
            let mut builder = SyntaxSetBuilder::new();
            builder.add(def);
            let ss = Arc::new(builder.build());
            let compiled = CompiledLanguageSyntax { syntax_set: ss, syntax_name: name };
            if let Ok(mut guard) = self.compiled.lock() {
                guard.insert(norm, Some(compiled.clone()));
            }
            return Some(compiled);
        }

        // 2) 기본 syntect 문법 세트 지연 초기화 후 매핑
        let defaults = self
            .default_set
            .get_or_init(|| Arc::new(SyntaxSet::load_defaults_newlines()));
        let syn = find_in_defaults(defaults, &norm);
        let result = syn.map(|s| CompiledLanguageSyntax {
            syntax_set: Arc::clone(defaults),
            syntax_name: s.name.clone(),
        });
        if let Ok(mut guard) = self.compiled.lock() {
            guard.insert(norm, result.clone());
        }
        result
    }
}

/// `mdx_core::language` ID 를 syntect 기본 문법과 연결한다.
fn find_in_defaults<'a>(ss: &'a SyntaxSet, language_id: &str) -> Option<&'a SyntaxReference> {
    let token = match language_id {
        "rust" => "rs",
        "c" => "c",
        "cpp" => "cpp",
        "csharp" => "cs",
        "java" => "java",
        "go" => "go",
        "python" => "py",
        "javascript" => "js",
        "json" => "json",
        "yaml" => "yaml",
        "xml" => "xml",
        "html" => "html",
        "css" => "css",
        "scss" => "scss",
        "sql" => "sql",
        "shellscript" => "sh",
        "bat" => "bat",
        "lua" => "lua",
        "ruby" => "rb",
        "php" => "php",
        "perl" => "pl",
        "r" => "r",
        "scala" => "scala",
        "haskell" => "hs",
        "objective-c" => "m",
        "objective-cpp" => "mm",
        "latex" => "tex",
        "makefile" => "Makefile",
        "diff" => "diff",
        "markdown" => "md",
        _ => language_id,
    };
    ss.find_syntax_by_extension(token)
        .or_else(|| ss.find_syntax_by_token(language_id))
}

/// 문서 하나의 체크포인트 기반 증분 강조 캐시 (PLAN.md 4.3, 4.4)
pub struct DocumentHighlighter {
    language_id: String,
    syntax: Option<CompiledLanguageSyntax>,
    checkpoints: BTreeMap<u64, (ParseState, ScopeStack)>,
    line_cache: HashMap<u64, Vec<HighlightSpan>>,
    lru: VecDeque<u64>,
    budget: Arc<BudgetTracker>,
    reserved: u64,
}

impl Drop for DocumentHighlighter {
    fn drop(&mut self) {
        if self.reserved > 0 {
            self.budget.release(self.reserved);
            self.reserved = 0;
        }
    }
}

impl DocumentHighlighter {
    /// 지정 언어에 대한 문서 강조 캐시를 만든다.
    pub fn new(engine: &SyntaxEngine, language_id: &str, budget: Arc<BudgetTracker>) -> Self {
        let syntax = engine.get_syntax(language_id);
        DocumentHighlighter {
            language_id: language_id.to_string(),
            syntax,
            checkpoints: BTreeMap::new(),
            line_cache: HashMap::new(),
            lru: VecDeque::new(),
            budget,
            reserved: 0,
        }
    }

    /// 현재 언어 ID
    pub fn language_id(&self) -> &str {
        &self.language_id
    }

    /// 언어가 변경되면 문법을 새로 로드하고 캐시를 비운다. (Phase 4.5)
    pub fn set_language(&mut self, engine: &SyntaxEngine, language_id: &str) {
        if self.language_id == language_id {
            return;
        }
        self.language_id = language_id.to_string();
        self.syntax = engine.get_syntax(language_id);
        self.invalidate_from(0);
    }

    /// 지정 줄 이후의 체크포인트 및 캐시된 줄 결과를 무효화한다. (편집 직후 호출)
    pub fn invalidate_from(&mut self, from_line: u64) {
        self.checkpoints.retain(|&cp_line, _| cp_line <= from_line);
        let to_remove: Vec<u64> = self.line_cache.keys().copied().filter(|&l| l >= from_line).collect();
        for l in to_remove {
            if let Some(removed) = self.line_cache.remove(&l) {
                let bytes = estimate_spans_bytes(&removed);
                let rel = bytes.min(self.reserved);
                self.budget.release(rel);
                self.reserved -= rel;
            }
        }
        self.lru.retain(|&l| l < from_line);
    }

    /// 화면에 보이는 줄 하나의 강조 구간을 반환한다. (캐시 적중 시 즉시 반환)
    pub fn highlight_visible_line(&mut self, buffer: &dyn TextBuffer, line: u64, line_text: &str) -> Vec<HighlightSpan> {
        let Some(syntax) = self.syntax.clone() else {
            return Vec::new();
        };
        if line_text.is_empty() || line_text.len() > MAX_HIGHLIGHT_LINE_BYTES {
            return Vec::new();
        }
        if let Some(cached) = self.line_cache.get(&line).cloned() {
            self.touch_lru(line);
            return cached;
        }

        // 대용량 파일(8MB 초과)에서는 앞부분부터 끝까지 상태를 따라가지 않고, 가까운 체크포인트나 무상태로 처리
        let is_large = buffer.len_bytes() > HIGHLIGHT_FULL_FILE_LIMIT_BYTES;
        let (start_line, mut state) = match self.checkpoints.range(..=line).next_back() {
            Some((&cp_line, st)) if !is_large || line - cp_line <= MAX_CATCHUP_LINES => (cp_line, st.clone()),
            _ if !is_large => (0, syntax.initial_state()),
            _ => (line, syntax.initial_state()),
        };

        if line - start_line > MAX_CATCHUP_LINES * 4 && is_large {
            let mut spans = Vec::new();
            syntax.highlight_line(line_text, &mut state, &mut spans);
            return spans;
        }

        let mut tmp_line = String::with_capacity(256);
        let mut spans = Vec::new();
        // 체크포인트에서 대상 줄까지 순차적으로 상태를 진행시키며 체크포인트 간격마다 저장
        for cur in start_line..=line {
            if cur > start_line && cur.is_multiple_of(CHECKPOINT_INTERVAL_LINES) {
                self.checkpoints.insert(cur, state.clone());
            }
            if cur == line {
                syntax.highlight_line(line_text, &mut state, &mut spans);
            } else {
                tmp_line.clear();
                if buffer.read_line(cur, &mut tmp_line).is_err() {
                    break;
                }
                if tmp_line.len() <= MAX_HIGHLIGHT_LINE_BYTES {
                    syntax.highlight_line(&tmp_line, &mut state, &mut spans);
                }
            }
        }
        if (line + 1).is_multiple_of(CHECKPOINT_INTERVAL_LINES) {
            self.checkpoints.insert(line + 1, state);
        }

        self.insert_cached(line, spans.clone());
        spans
    }

    /// LRU 순서 갱신
    fn touch_lru(&mut self, line: u64) {
        if let Some(pos) = self.lru.iter().position(|&l| l == line) {
            self.lru.remove(pos);
            self.lru.push_back(line);
        }
    }

    /// 캐시에 줄 결과를 저장하고 예산 초과 시 가장 오래된 줄부터 비운다.
    fn insert_cached(&mut self, line: u64, spans: Vec<HighlightSpan>) {
        let cost = estimate_spans_bytes(&spans);
        if cost > self.budget.limit() {
            return;
        }
        while !self.budget.try_reserve(cost) {
            let Some(old_line) = self.lru.pop_front() else { break };
            if let Some(old_spans) = self.line_cache.remove(&old_line) {
                let rel = estimate_spans_bytes(&old_spans).min(self.reserved);
                self.budget.release(rel);
                self.reserved -= rel;
            }
        }
        self.reserved += cost;
        self.line_cache.insert(line, spans);
        self.lru.push_back(line);
    }
}

/// 스팬 벡터의 대략적인 메모리 사용량 (바이트)
fn estimate_spans_bytes(spans: &[HighlightSpan]) -> u64 {
    (std::mem::size_of::<Vec<HighlightSpan>>() + std::mem::size_of_val(spans) + 32) as u64
}

/// 기본 [`BudgetKind::Highlight`] 추적기 생성 도우미
pub fn new_highlight_budget() -> Arc<BudgetTracker> {
    Arc::new(BudgetTracker::new(BudgetKind::Highlight))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdx_core::buffer::PieceTable;

    #[test]
    fn plain_highlighter_covers_whole_line() {
        let h = PlainHighlighter;
        let mut out = Vec::new();
        h.highlight_line("let x = 1;", &mut (), &mut out);
        assert_eq!(out, vec![HighlightSpan { range: 0..10, kind: TokenKind::Plain }]);
    }

    #[test]
    fn lazy_loads_only_requested_languages_and_highlights_rust() {
        let engine = SyntaxEngine::new();
        assert_eq!(engine.loaded_language_count(), 0);

        let budget = new_highlight_budget();
        let mut doc_hl = DocumentHighlighter::new(&engine, "rust", budget);
        assert_eq!(engine.loaded_language_count(), 1);

        let pt = PieceTable::from_str_copy("fn main() {\n    let x = \"hi\"; // 주석\n}\n");
        let spans = doc_hl.highlight_visible_line(&pt, 1, "    let x = \"hi\"; // 주석");
        assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(spans.iter().any(|s| s.kind == TokenKind::String));
        assert!(spans.iter().any(|s| s.kind == TokenKind::Comment));
    }

    #[test]
    fn custom_extra_syntaxes_compile_and_highlight() {
        let engine = SyntaxEngine::new();
        let budget = new_highlight_budget();
        for (lang_id, sample) in [
            ("typescript", "export const x: string = 'hello'; // ts"),
            ("toml", "[package]\nname = \"mdx\" # comment"),
            ("kotlin", "fun greet(name: String) = \"hi\""),
            ("dockerfile", "FROM rust:1.95\nRUN cargo build"),
            ("powershell", "$name = \"MDX\"; Write-Host $name"),
            ("ini", "[core]\nautocrlf = true ; comment"),
        ] {
            let mut hl = DocumentHighlighter::new(&engine, lang_id, Arc::clone(&budget));
            let pt = PieceTable::from_str_copy(sample);
            let first = sample.lines().next().unwrap();
            let spans = hl.highlight_visible_line(&pt, 0, first);
            assert!(!spans.is_empty(), "{lang_id} 강조 결과 비어 있음");
        }
    }

    #[test]
    fn static_highlight_table_matches_engine() {
        let engine = SyntaxEngine::new();
        // 내장 언어 표 전체에 대해 정적 판정과 실제 문법 조회 결과를 비교한다
        for lang in language::LANGUAGES {
            assert_eq!(
                supports_highlighting(lang.id),
                engine.get_syntax(lang.id).is_some(),
                "{} 의 강조 지원 판정이 실제와 다름",
                lang.id
            );
        }
        // 표에 내장 언어가 아닌 ID 가 섞이지 않았는지 확인
        assert!(HIGHLIGHTED_LANGUAGE_IDS.iter().all(|id| language::LANGUAGES.iter().any(|l| l.id == *id)));
    }

    #[test]
    fn checkpoints_and_invalidation_work_across_edits() {
        let engine = SyntaxEngine::new();
        let budget = Arc::new(BudgetTracker::with_limit(BudgetKind::Highlight, 8192));
        let mut hl = DocumentHighlighter::new(&engine, "rust", Arc::clone(&budget));

        let mut code = String::new();
        for i in 0..300 {
            code.push_str(&format!("let v_{i} = {i};\n"));
        }
        let pt = PieceTable::from_string(code);
        let spans = hl.highlight_visible_line(&pt, 270, "let v_270 = 270;");
        assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(hl.checkpoints.contains_key(&256));
        assert!(budget.used() <= budget.limit());

        hl.invalidate_from(260);
        assert!(hl.checkpoints.contains_key(&256));
        assert!(!hl.line_cache.contains_key(&270));
    }

    #[test]
    fn sql_syntax_highlights_keywords_types_strings_comments_and_dialects() {
        let engine = SyntaxEngine::new();
        let budget = new_highlight_budget();
        let mut hl = DocumentHighlighter::new(&engine, "SQL", Arc::clone(&budget));
        // 내장 EXTRA_SYNTAXES 단독 컴파일이므로 거대 기본 세트 초기화 없이 1개 언어만 로드
        assert_eq!(engine.loaded_language_count(), 1);

        let sample = "\
/* 다중 줄
   SQL 주석 */
WITH active_users AS (
    SELECT u.id, COUNT(*) OVER (PARTITION BY u.dept) AS cnt -- 인라인 주석
    FROM `users` u
    WHERE u.name = 'O''Brien' AND u.age >= 20 AND u.tag = :tag AND u.meta::JSONB IS NOT NULL
)
SELECT * FROM active_users WHERE id = $1;
";
        let pt = PieceTable::from_str_copy(sample);

        // 1) 다중 줄 블록 주석의 2번째 줄
        let l1 = hl.highlight_visible_line(&pt, 1, "   SQL 주석 */");
        assert!(l1.iter().all(|s| s.kind == TokenKind::Comment));

        // 2) SELECT / COUNT() / OVER / 주석
        let l3_txt = "    SELECT u.id, COUNT(*) OVER (PARTITION BY u.dept) AS cnt -- 인라인 주석";
        let l3 = hl.highlight_visible_line(&pt, 3, l3_txt);
        assert!(l3.iter().any(|s| s.kind == TokenKind::Keyword));
        assert!(l3.iter().any(|s| s.kind == TokenKind::Function));
        assert!(l3.iter().any(|s| s.kind == TokenKind::Comment));

        // 3) 문자열 / 숫자 / 바인드 변수 / 자료형 / 상수 / 연산자
        let l5_txt = "    WHERE u.name = 'O''Brien' AND u.age >= 20 AND u.tag = :tag AND u.meta::JSONB IS NOT NULL";
        let l5 = hl.highlight_visible_line(&pt, 5, l5_txt);
        assert!(l5.iter().any(|s| s.kind == TokenKind::String));
        assert!(l5.iter().any(|s| s.kind == TokenKind::Number));
        assert!(l5.iter().any(|s| s.kind == TokenKind::Variable));
        assert!(l5.iter().any(|s| s.kind == TokenKind::Type));
        assert!(l5.iter().any(|s| s.kind == TokenKind::Constant));
        assert!(l5.iter().any(|s| s.kind == TokenKind::Operator));

        // 4) SQL 방언 별칭(postgres, mysql, sqlite, tsql, plsql) 모두 강조 지원 확인
        for alias in ["postgres", "postgresql", "mysql", "sqlite", "tsql", "plsql"] {
            let mut ahl = DocumentHighlighter::new(&engine, alias, Arc::clone(&budget));
            let apt = PieceTable::from_str_copy("SELECT 1 AS ok;");
            let spans = ahl.highlight_visible_line(&apt, 0, "SELECT 1 AS ok;");
            assert!(spans.iter().any(|s| s.kind == TokenKind::Keyword), "{alias} 키워드 강조 누락");
        }
    }
}
