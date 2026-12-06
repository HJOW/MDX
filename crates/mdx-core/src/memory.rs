//! 메모리 예산 관리.
//!
//! 요구사항: 저사양 PC 용으로 메모리 사용량 512MB 제한 (AGENTS.md 세부 기능 7).
//! 측정 기준과 강제 방식은 HISTORY.md 결정 사항 D-06 참고. (추천안: 내부 예산 관리 + 회귀 측정)
//!
//! 각 캐시(문법 강조, 이미지, Mermaid, 실행 취소 기록 등)는 [`BudgetTracker`] 로 자기 사용량을 등록하고,
//! 예산을 넘기면 오래된 항목부터 버린다(LRU). 이렇게 하면 기능이 늘어나도 전체 상한을 지킬 수 있다.

use std::sync::atomic::{AtomicU64, Ordering};

/// 1 KiB
pub const KIB: u64 = 1024;
/// 1 MiB
pub const MIB: u64 = 1024 * KIB;

/// 프로세스 전체 메모리 사용량 목표 상한 (512MB)
pub const MEMORY_LIMIT_BYTES: u64 = 512 * MIB;

/// 이 크기를 넘는 파일은 대용량 모드(블록 캐시)로 연다. (D-05)
pub const LARGE_FILE_THRESHOLD_BYTES: u64 = 32 * MIB;

/// 대용량 모드에서 원본 파일을 읽는 블록 크기
pub const LARGE_FILE_BLOCK_BYTES: u64 = 256 * KIB;

/// 이 크기를 넘는 파일은 문법 강조를 화면에 보이는 영역만 수행한다.
pub const HIGHLIGHT_FULL_FILE_LIMIT_BYTES: u64 = 8 * MIB;

/// 캐시 종류 (예산 항목)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BudgetKind {
    /// 전체 로드된 문서들의 텍스트 합
    Documents,
    /// 대용량 파일 블록 캐시
    LargeFileBlocks,
    /// 문법 강조 결과 캐시
    Highlight,
    /// 문서 모드 레이아웃 + 이미지 캐시
    DocumentRender,
    /// Mermaid 도표 렌더링 캐시
    Mermaid,
    /// 실행 취소 기록
    Undo,
    /// 확장 기능 (WASM 메모리 합)
    Extensions,
    /// 기타 (git 출력, 검색 결과 등)
    Misc,
}

/// 예산 배분표 (초안). 나머지 128MB 는 UI/렌더러/폰트 아틀라스 등 추적하지 않는 기본 사용량으로 남겨 둔다.
/// 합계: 128(기본) + 128 + 32 + 32 + 64 + 32 + 32 + 32 + 32 = 512MB
pub const DEFAULT_BUDGETS: &[(BudgetKind, u64)] = &[
    (BudgetKind::Documents, 128 * MIB),
    (BudgetKind::LargeFileBlocks, 32 * MIB),
    (BudgetKind::Highlight, 32 * MIB),
    (BudgetKind::DocumentRender, 64 * MIB),
    (BudgetKind::Mermaid, 32 * MIB),
    (BudgetKind::Undo, 32 * MIB),
    (BudgetKind::Extensions, 32 * MIB),
    (BudgetKind::Misc, 32 * MIB),
];

/// 추적하지 않는 기본 사용량 (UI 프레임워크, GPU 드라이버, 폰트 등) 추정치
pub const UNTRACKED_BASELINE_BYTES: u64 = 128 * MIB;

/// 기본 예산표에서 항목의 한도를 찾는다.
pub fn default_budget(kind: BudgetKind) -> u64 {
    DEFAULT_BUDGETS.iter().find(|(k, _)| *k == kind).map(|(_, v)| *v).unwrap_or(0)
}

/// 하나의 예산 항목 사용량 추적기 (스레드 안전)
#[derive(Debug)]
pub struct BudgetTracker {
    /// 예산 종류
    kind: BudgetKind,
    /// 한도 (바이트)
    limit: u64,
    /// 현재 사용량 (바이트)
    used: AtomicU64,
}

impl BudgetTracker {
    /// 기본 예산표의 한도로 추적기를 만든다.
    pub fn new(kind: BudgetKind) -> Self {
        Self::with_limit(kind, default_budget(kind))
    }

    /// 한도를 직접 지정하여 만든다.
    pub fn with_limit(kind: BudgetKind, limit: u64) -> Self {
        BudgetTracker { kind, limit, used: AtomicU64::new(0) }
    }

    /// 예산 종류
    pub fn kind(&self) -> BudgetKind {
        self.kind
    }

    /// 한도
    pub fn limit(&self) -> u64 {
        self.limit
    }

    /// 현재 사용량
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::Relaxed)
    }

    /// `bytes` 만큼 사용을 예약한다. 한도를 넘으면 false 를 돌려주며, 호출 측은 캐시를 비운 뒤 재시도한다.
    pub fn try_reserve(&self, bytes: u64) -> bool {
        let mut current = self.used.load(Ordering::Relaxed);
        // CAS 루프: 다른 스레드와 경합해도 한도를 넘지 않도록 한다
        loop {
            let Some(next) = current.checked_add(bytes) else { return false };
            if next > self.limit {
                return false;
            }
            match self.used.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }

    /// 예약했던 사용량을 반납한다.
    pub fn release(&self, bytes: u64) {
        // 반납량이 사용량보다 크면 0 으로 맞춘다 (계산 오류로 음수가 되는 것을 방지)
        let mut current = self.used.load(Ordering::Relaxed);
        // CAS 루프 (MSRV 1.85 호환을 위해 fetch_update/try_update 대신 직접 구현)
        loop {
            let next = current.saturating_sub(bytes);
            match self.used.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Relaxed) {
                Ok(_) => return,
                Err(actual) => current = actual,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budgets_fit_within_limit() {
        let tracked: u64 = DEFAULT_BUDGETS.iter().map(|(_, v)| v).sum();
        assert!(tracked + UNTRACKED_BASELINE_BYTES <= MEMORY_LIMIT_BYTES);
    }

    #[test]
    fn reserve_and_release() {
        let t = BudgetTracker::with_limit(BudgetKind::Misc, 100);
        assert!(t.try_reserve(60));
        assert!(!t.try_reserve(50));
        t.release(30);
        assert!(t.try_reserve(50));
        assert_eq!(t.used(), 80);
        t.release(1000);
        assert_eq!(t.used(), 0);
    }
}
