//! `git status -z` 출력 해석 및 리소스 그룹 분류.
//!
//! VS Code (MIT 라이선스) 의 다음 코드를 Rust 로 옮겼다:
//! - extensions/git/src/git.ts        `GitStatusParser`
//! - extensions/git/src/repository.ts 상태 코드 분류 switch 문
//! - extensions/git/src/api/git.d.ts  `Status` 열거형
//!
//! Copyright (c) 2015 - present Microsoft Corporation. 전문은 THIRD_PARTY_NOTICES.md 참고.

/// 파일 상태 (VS Code `Status` 열거형과 1:1 대응)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileStatus {
    /// 인덱스: 수정됨
    IndexModified,
    /// 인덱스: 추가됨
    IndexAdded,
    /// 인덱스: 삭제됨
    IndexDeleted,
    /// 인덱스: 이름 변경됨
    IndexRenamed,
    /// 인덱스: 복사됨
    IndexCopied,
    /// 작업 트리: 수정됨
    Modified,
    /// 작업 트리: 삭제됨
    Deleted,
    /// 추적되지 않음
    Untracked,
    /// 무시됨
    Ignored,
    /// 추가 예정 (git add -N)
    IntentToAdd,
    /// 이름 변경 예정
    IntentToRename,
    /// 파일 종류 변경 (일반 파일 ↔ 심볼릭 링크 등)
    TypeChanged,
    /// 충돌: 우리 쪽에서 추가
    AddedByUs,
    /// 충돌: 상대 쪽에서 추가
    AddedByThem,
    /// 충돌: 우리 쪽에서 삭제
    DeletedByUs,
    /// 충돌: 상대 쪽에서 삭제
    DeletedByThem,
    /// 충돌: 양쪽 모두 추가
    BothAdded,
    /// 충돌: 양쪽 모두 삭제
    BothDeleted,
    /// 충돌: 양쪽 모두 수정
    BothModified,
}

/// 소스 제어 패널의 리소스 그룹 (VS Code `ResourceGroupType`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceGroup {
    /// 병합 충돌
    Merge,
    /// 스테이징된 변경 사항
    Index,
    /// 변경 사항 (작업 트리)
    WorkingTree,
    /// 추적되지 않는 파일 (설정에 따라 WorkingTree 에 섞어 표시)
    Untracked,
}

/// `git status -z` 의 항목 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusEntry {
    /// 인덱스 상태 문자 (X)
    pub x: u8,
    /// 작업 트리 상태 문자 (Y)
    pub y: u8,
    /// 저장소 기준 경로. 이름 변경/복사 항목이면 "원래" 경로
    pub path: String,
    /// 이름 변경/복사 항목의 "새" 경로 (VS Code `rename` 필드에 해당)
    pub rename: Option<String>,
}

/// `git status -z` 출력 전체를 해석한다.
///
/// 형식: `XY<공백>경로\0` 이며, 이름 변경/복사(X 또는 Y 가 'R', X 가 'C')는 `XY<공백>새경로\0원래경로\0`.
/// 경로가 '/' 로 끝나는 항목(중첩 저장소)은 VS Code 와 같이 제외한다.
pub fn parse_status_z(raw: &[u8]) -> Vec<StatusEntry> {
    let mut result = Vec::new();
    let mut i = 0usize;

    // 항목을 하나씩 읽는다. 최소 항목 "XY p\0" 은 5바이트 (불완전한 꼬리 항목은 버림)
    while i + 4 < raw.len() {
        let x = raw[i];
        let y = raw[i + 1];
        // raw[i + 2] 는 공백
        let mut pos = i + 3;

        let mut rename = None;
        if x == b'R' || y == b'R' || x == b'C' {
            let Some(end) = find_nul(raw, pos) else { break };
            rename = Some(String::from_utf8_lossy(&raw[pos..end]).into_owned());
            pos = end + 1;
        }

        let Some(end) = find_nul(raw, pos) else { break };
        let path = String::from_utf8_lossy(&raw[pos..end]).into_owned();
        i = end + 1;

        // 중첩 저장소 제외
        if !path.ends_with('/') {
            result.push(StatusEntry { x, y, path, rename });
        }
    }
    result
}

/// `from` 이후 첫 NUL 바이트 위치
fn find_nul(raw: &[u8], from: usize) -> Option<usize> {
    raw.get(from..)?.iter().position(|&b| b == 0).map(|p| from + p)
}

/// 추적되지 않는 파일 표시 방식 (VS Code `git.untrackedChanges` 설정)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UntrackedChanges {
    /// 변경 사항 그룹에 섞어서 표시
    #[default]
    Mixed,
    /// 별도 그룹으로 표시
    Separate,
    /// 표시하지 않음
    Hidden,
}

impl StatusEntry {
    /// 항목이 속하는 (그룹, 상태) 목록. 한 파일이 인덱스와 작업 트리 양쪽에 나타날 수 있다.
    pub fn classify(&self, untracked: UntrackedChanges) -> Vec<(ResourceGroup, FileStatus)> {
        use FileStatus::*;
        use ResourceGroup::*;

        // 추적 안 됨/무시됨/충돌 상태는 XY 두 글자 조합으로 먼저 판정
        let untracked_group = || match untracked {
            UntrackedChanges::Mixed => Some(WorkingTree),
            UntrackedChanges::Separate => Some(ResourceGroup::Untracked),
            UntrackedChanges::Hidden => None,
        };
        match (self.x, self.y) {
            (b'?', b'?') => return untracked_group().map(|g| vec![(g, FileStatus::Untracked)]).unwrap_or_default(),
            (b'!', b'!') => return untracked_group().map(|g| vec![(g, Ignored)]).unwrap_or_default(),
            (b'D', b'D') => return vec![(Merge, BothDeleted)],
            (b'A', b'U') => return vec![(Merge, AddedByUs)],
            (b'U', b'D') => return vec![(Merge, DeletedByThem)],
            (b'U', b'A') => return vec![(Merge, AddedByThem)],
            (b'D', b'U') => return vec![(Merge, DeletedByUs)],
            (b'A', b'A') => return vec![(Merge, BothAdded)],
            (b'U', b'U') => return vec![(Merge, BothModified)],
            _ => {}
        }

        let mut out = Vec::with_capacity(2);
        // X: 인덱스 상태
        match self.x {
            b'M' => out.push((Index, IndexModified)),
            b'A' => out.push((Index, IndexAdded)),
            b'D' => out.push((Index, IndexDeleted)),
            b'R' => out.push((Index, IndexRenamed)),
            b'C' => out.push((Index, IndexCopied)),
            b'T' => out.push((Index, TypeChanged)),
            _ => {}
        }
        // Y: 작업 트리 상태
        match self.y {
            b'M' => out.push((WorkingTree, Modified)),
            b'D' => out.push((WorkingTree, Deleted)),
            b'A' => out.push((WorkingTree, IntentToAdd)),
            b'R' => out.push((WorkingTree, IntentToRename)),
            b'T' => out.push((WorkingTree, TypeChanged)),
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_entries() {
        let raw = b" M src/main.rs\0?? new file.txt\0A  \xED\x95\x9C\xEA\xB8\x80.md\0";
        let entries = parse_status_z(raw);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], StatusEntry { x: b' ', y: b'M', path: "src/main.rs".into(), rename: None });
        assert_eq!(entries[1].path, "new file.txt");
        assert_eq!(entries[2].path, "한글.md");
    }

    #[test]
    fn parses_rename_entry() {
        let raw = b"R  new.rs\0old.rs\0 D gone.rs\0";
        let entries = parse_status_z(raw);
        assert_eq!(entries[0].rename.as_deref(), Some("new.rs"));
        assert_eq!(entries[0].path, "old.rs");
        assert_eq!(entries[1].path, "gone.rs");
    }

    #[test]
    fn skips_nested_repo_and_incomplete_tail() {
        let raw = b"?? sub/\0 M a.rs\0 M trunc";
        let entries = parse_status_z(raw);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "a.rs");
    }

    #[test]
    fn classifies_like_vscode() {
        let e = |x: u8, y: u8| StatusEntry { x, y, path: "f".into(), rename: None };
        let mixed = UntrackedChanges::Mixed;
        assert_eq!(
            e(b'M', b'M').classify(mixed),
            vec![(ResourceGroup::Index, FileStatus::IndexModified), (ResourceGroup::WorkingTree, FileStatus::Modified)]
        );
        assert_eq!(e(b'U', b'U').classify(mixed), vec![(ResourceGroup::Merge, FileStatus::BothModified)]);
        assert_eq!(e(b'?', b'?').classify(mixed), vec![(ResourceGroup::WorkingTree, FileStatus::Untracked)]);
        assert_eq!(
            e(b'?', b'?').classify(UntrackedChanges::Separate),
            vec![(ResourceGroup::Untracked, FileStatus::Untracked)]
        );
        assert!(e(b'?', b'?').classify(UntrackedChanges::Hidden).is_empty());
    }
}
