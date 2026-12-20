//! Git 소스 제어 UI, Diff 보기, 기록/비교, Blame 및 병합 충돌 해결 (PLAN.md Phase 8).
//!
//! VS Code `extensions/git` 의 소스 제어 패널·커밋·브랜치·스태시·헝크 스테이징·기록 비교 UX 를 따른다.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::{Color32, RichText, ScrollArea, Ui};
use mdx_core::buffer::TextBuffer;
use mdx_core::command::ids;
use mdx_core::config::AppConfig;
use mdx_git::diff::{DiffLineKind, ParsedDiff, build_hunk_patch, build_selection_patch, gutter_marks_from_diff, to_side_by_side};
use mdx_git::ops::{ConflictChoice, find_conflict_blocks, resolve_conflict_in_text};
use mdx_git::status::UntrackedChanges;
use mdx_git::{
    BlameLine, BranchInfo, CommitChangedFile, CommitEntry, GitCli, GitError, GutterChangeKind, RepoSummary, ResourceGroup,
    StashEntry, StatusEntry,
};
use serde_json::{Value, json};

use crate::editor_widget::GutterMark;
use crate::state::AppState;

/// 사이드바 Git 하위 탭
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GitSubTab {
    /// 변경 사항 (스테이지 / 작업 트리 / 충돌)
    #[default]
    Changes,
    /// 브랜치 및 원격
    Branches,
    /// 스태시
    Stashes,
    /// 커밋 기록 및 버전 비교
    History,
}

/// Diff 표시 방식 (`8.6`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffViewMode {
    /// 좌우 나란히 비교
    #[default]
    SideBySide,
    /// 한 줄씩 인라인 비교
    Inline,
}

/// 열린 Diff 창 상태 (`8.6`, `8.8`, `8.13`)
#[derive(Clone, Debug)]
pub struct GitDiffViewer {
    /// 창 제목 (예: `"Diff: README.md (작업 트리)"` 또는 `"비교: a1b2c3d ↔ 작업 버전"`)
    pub title: String,
    /// 대상 파일 상대 경로 (`None` 이면 전체)
    pub rel_path: Option<String>,
    /// 스테이징된 Diff 인지 여부 (true 면 unstage 동작 지원)
    pub staged: bool,
    /// 커밋 비교 등 읽기 전용(패치 적용 불가) 여부
    pub read_only_compare: bool,
    /// 표시 방식 (나란히 / 인라인)
    pub mode: DiffViewMode,
    /// 파싱된 Diff 목록
    pub diffs: Vec<ParsedDiff>,
    /// 선택 줄 범위 시작 (1-based 새 파일 기준)
    pub sel_start_line: Option<u32>,
    /// 선택 줄 범위 끝 (1-based 새 파일 기준)
    pub sel_end_line: Option<u32>,
}

/// 열린 Blame 창 상태 (`8.14`)
#[derive(Clone, Debug)]
pub struct GitBlameView {
    /// 파일 상대 경로
    pub rel_path: String,
    /// 줄별 작성자 정보
    pub lines: Vec<BlameLine>,
}

/// 백그라운드 원격 작업 결과
pub struct AsyncGitOutput {
    /// 결과 메시지
    pub message: String,
}

/// Git UI 및 캐시 상태 (`AppState` 에 포함)
pub struct GitPanelState {
    /// 시스템 git 사용 가능 여부 (`8.16`)
    pub available: bool,
    /// 감지된 git 버전 또는 오류 안내 (`8.16`)
    pub version_notice: Option<String>,
    /// 현재 저장소 루트 (`8.2`)
    pub repo_root: Option<PathBuf>,
    /// 실제 `.git` 디렉터리 (변경 감시용, `8.2`)
    pub git_dir: Option<PathBuf>,
    /// 현재 사이드바 하위 탭
    pub sub_tab: GitSubTab,
    /// 브랜치·ahead/behind 요약
    pub summary: RepoSummary,
    /// `git status -z` 항목 목록 (`8.3`)
    pub entries: Vec<StatusEntry>,
    /// 커밋 메시지 입력 (`8.5`)
    pub commit_message: String,
    ///직전 커밋 수정 (`--amend`, `8.5`)
    pub amend: bool,
    /// 브랜치 목록 (`8.9`)
    pub branches: Vec<BranchInfo>,
    /// 새 브랜치 이름 입력 (`8.9`)
    pub new_branch_name: String,
    /// 이름 변경 새 이름 입력 (`8.9`)
    pub rename_branch_input: String,
    /// 스태시 목록 (`8.11`)
    pub stashes: Vec<StashEntry>,
    /// 스태시 메시지 입력 (`8.11`)
    pub stash_message: String,
    /// 커밋 기록 목록 (`8.13`)
    pub commits: Vec<CommitEntry>,
    /// 기록 필터 파일 (`None` 이면 저장소 전체, `Some(path)` 이면 파일 기록)
    pub history_file_only: bool,
    /// 그래프 표시 여부 (`8.13`)
    pub history_graph: bool,
    /// 선택된 커밋 해시 (`8.13`)
    pub selected_commit: Option<String>,
    /// 선택된 커밋에서 변경된 파일 목록 (`8.13`)
    pub selected_commit_files: Vec<CommitChangedFile>,
    /// 저장소 복제 URL 입력 (`8.15`)
    pub clone_url: String,
    /// Diff 창 상태 (`8.6`, `8.8`, `8.13`)
    pub diff_viewer: Option<GitDiffViewer>,
    /// Blame 창 상태 (`8.14`)
    pub blame_view: Option<GitBlameView>,
    /// 활성 탭 기준 줄 번호(0-based) → 여백 마크 (`8.7`)
    pub active_gutter_marks: BTreeMap<u64, GutterMark>,
    /// 여백 마크가 계산된 파일 경로 + 버퍼 세대
    pub gutter_cache_key: Option<(PathBuf, u64)>,
    /// `.git` 감시로 인한 디바운스 대기 시작 시각 (`8.2`)
    pub pending_refresh_at: Option<Instant>,
    /// 마지막 자동 fetch 시각 (`8.10`)
    pub last_auto_fetch: Option<Instant>,
    /// 백그라운드 원격 작업(fetch/pull/push/clone) 수신 채널
    pub remote_rx: Option<Receiver<AsyncGitOutput>>,
}

impl Default for GitPanelState {
    fn default() -> Self {
        GitPanelState {
            available: false,
            version_notice: None,
            repo_root: None,
            git_dir: None,
            sub_tab: GitSubTab::Changes,
            summary: RepoSummary::default(),
            entries: Vec::new(),
            commit_message: String::new(),
            amend: false,
            branches: Vec::new(),
            new_branch_name: String::new(),
            rename_branch_input: String::new(),
            stashes: Vec::new(),
            stash_message: String::new(),
            commits: Vec::new(),
            history_file_only: false,
            history_graph: true,
            selected_commit: None,
            selected_commit_files: Vec::new(),
            clone_url: String::new(),
            diff_viewer: None,
            blame_view: None,
            active_gutter_marks: BTreeMap::new(),
            gutter_cache_key: None,
            pending_refresh_at: None,
            last_auto_fetch: None,
            remote_rx: None,
        }
    }
}

/// 설정된 경로 또는 PATH 에서 `GitCli` 를 얻고 버전을 검사한다. (8.16)
pub fn resolve_git_cli(config: &AppConfig) -> Result<GitCli, GitError> {
    let cli = if let Some(custom) = &config.git_path
        && !custom.trim().is_empty()
    {
        GitCli::with_path(custom.trim())
    } else {
        GitCli::discover()?
    };
    cli.check_supported_version()?;
    Ok(cli)
}

/// 현재 작업 폴더 또는 활성 파일 기준으로 Git 저장소를 탐지하고 상태를 갱신한다. (8.2, 8.16)
pub fn refresh_git_repo(state: &mut AppState) {
    let cli = match resolve_git_cli(&state.config) {
        Ok(c) => {
            state.git.available = true;
            state.git.version_notice = None;
            c
        }
        Err(err) => {
            state.git.available = false;
            state.git.version_notice = Some(err.to_string());
            state.git.repo_root = None;
            state.git.git_dir = None;
            state.git.entries.clear();
            state.git.active_gutter_marks.clear();
            return;
        }
    };

    let probe_path = state
        .workspace_root
        .clone()
        .or_else(|| state.current_tab().and_then(|t| t.path.clone()));
    let Some(probe) = probe_path else {
        state.git.repo_root = None;
        state.git.git_dir = None;
        state.git.entries.clear();
        state.git.active_gutter_marks.clear();
        return;
    };

    let Ok(root) = cli.repository_root(&probe) else {
        state.git.repo_root = None;
        state.git.git_dir = None;
        state.git.entries.clear();
        state.git.active_gutter_marks.clear();
        return;
    };

    state.git.git_dir = cli.git_dir(&root).ok();
    state.git.repo_root = Some(root.clone());
    if let Ok(sum) = cli.repo_summary(&root) {
        state.git.summary = sum;
    }
    if let Ok(entries) = cli.status(&root) {
        state.git.entries = entries;
    }
    if let Ok(branches) = cli.list_branches(&root) {
        state.git.branches = branches;
    }
    if let Ok(stashes) = cli.list_stashes(&root) {
        state.git.stashes = stashes;
    }
    refresh_history(state, &cli, &root);
    state.git.gutter_cache_key = None;
    refresh_active_gutter_marks(state);
}

/// 커밋/파일 기록을 새로 고친다. (8.13)
pub fn refresh_history(state: &mut AppState, cli: &GitCli, root: &PathBuf) {
    let rel = if state.git.history_file_only {
        active_tab_rel_path(state, root)
    } else {
        None
    };
    if let Ok(list) = cli.commit_log(root, 40, rel.as_deref(), state.git.history_graph) {
        state.git.commits = list;
    }
}

/// 저장소 루트 기준 파일의 상대 경로(슬래시 `/` 정규화, Windows `\\?\` 차이 보정)를 계산한다.
pub fn strip_repo_prefix(repo_root: &PathBuf, file_path: &PathBuf) -> Option<String> {
    if let Ok(rel) = file_path.strip_prefix(repo_root) {
        return Some(rel.to_string_lossy().replace('\\', "/"));
    }
    let canon_root = std::fs::canonicalize(repo_root).unwrap_or_else(|_| repo_root.clone());
    let canon_file = std::fs::canonicalize(file_path).unwrap_or_else(|_| file_path.clone());
    let rel = canon_file.strip_prefix(&canon_root).ok()?;
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// 저장소 기준 활성 탭의 상대 경로를 계산한다.
pub fn active_tab_rel_path(state: &AppState, repo_root: &PathBuf) -> Option<String> {
    let file_path = state.current_tab()?.path.as_ref()?;
    strip_repo_prefix(repo_root, file_path)
}

/// 현재 열린 파일의 편집기 여백 Git 변경 표시를 갱신한다. (8.7)
pub fn refresh_active_gutter_marks(state: &mut AppState) {
    let Some(root) = state.git.repo_root.clone() else {
        state.git.active_gutter_marks.clear();
        return;
    };
    let Some(tab) = state.current_tab() else {
        state.git.active_gutter_marks.clear();
        return;
    };
    let Some(path) = tab.path.clone() else {
        state.git.active_gutter_marks.clear();
        return;
    };
    let buf_gen = tab.buffer.generation();
    if let Some((cached_p, cached_gen)) = &state.git.gutter_cache_key
        && cached_p == &path
        && *cached_gen == buf_gen
    {
        return;
    }
    let Some(rel_str) = strip_repo_prefix(&root, &path) else {
        state.git.active_gutter_marks.clear();
        state.git.gutter_cache_key = Some((path, buf_gen));
        return;
    };
    if let Ok(cli) = resolve_git_cli(&state.config)
        && let Ok(diffs) = cli.parsed_diff(&root, Some(&rel_str), false)
    {
        let raw_marks = gutter_marks_from_diff(&diffs);
        state.git.active_gutter_marks = raw_marks
            .into_iter()
            .map(|(k, v)| {
                let mk = match v {
                    GutterChangeKind::Added => GutterMark::Added,
                    GutterChangeKind::Modified => GutterMark::Modified,
                    GutterChangeKind::Deleted => GutterMark::Deleted,
                };
                (k, mk)
            })
            .collect();
    }
    state.git.gutter_cache_key = Some((path, buf_gen));
}

/// 비동기 원격 작업 완료 및 자동 fetch 주기를 확인한다. (8.10)
pub fn poll_git_background(state: &mut AppState) {
    if let Some(rx) = &state.git.remote_rx
        && let Ok(res) = rx.try_recv()
    {
        state.git.remote_rx = None;
        state.notify(res.message);
        refresh_git_repo(state);
    }

    if let Some(at) = state.git.pending_refresh_at
        && at.elapsed() > Duration::from_millis(300)
    {
        state.git.pending_refresh_at = None;
        refresh_git_repo(state);
    }

    if state.config.git_auto_fetch_minutes > 0
        && state.git.available
        && state.git.remote_rx.is_none()
        && let Some(root) = state.git.repo_root.clone()
        && state.git.summary.upstream.is_some()
    {
        let interval = Duration::from_secs(state.config.git_auto_fetch_minutes.saturating_mul(60));
        let due = state
            .git
            .last_auto_fetch
            .map(|t| t.elapsed() >= interval)
            .unwrap_or(true);
        if due {
            state.git.last_auto_fetch = Some(Instant::now());
            spawn_remote_job(state, "fetch", root);
        }
    }
}

/// 원격 작업(fetch/pull/push/sync) 을 백그라운드 스레드에서 실행한다.
pub fn spawn_remote_job(state: &mut AppState, op: &'static str, root: PathBuf) {
    if state.git.remote_rx.is_some() {
        state.notify("다른 Git 원격 작업이 진행 중입니다.");
        return;
    }
    let Ok(cli) = resolve_git_cli(&state.config) else {
        state.notify("git 을 사용할 수 없습니다.");
        return;
    };
    let (tx, rx) = mpsc::channel();
    state.git.remote_rx = Some(rx);
    std::thread::spawn(move || {
        let res = match op {
            "fetch" => cli.fetch(&root),
            "pull" => cli.pull(&root),
            "push" => cli.push(&root),
            "sync" => cli.sync(&root),
            _ => Ok(String::new()),
        };
        let out = match res {
            Ok(msg) => AsyncGitOutput {
                message: if msg.is_empty() { format!("git {op} 완료") } else { msg },
            },
            Err(e) => AsyncGitOutput {
                message: format!("git {op} 실패: {e}"),
            },
        };
        let _ = tx.send(out);
    });
}

/// Diff 창을 연다. (8.6, 8.13)
pub fn open_diff_viewer(state: &mut AppState, rel_path: Option<String>, staged: bool) {
    let Some(root) = state.git.repo_root.clone() else { return };
    let Ok(cli) = resolve_git_cli(&state.config) else { return };
    match cli.parsed_diff(&root, rel_path.as_deref(), staged) {
        Ok(diffs) => {
            let scope = if staged { "스테이징됨" } else { "작업 트리" };
            let name = rel_path.as_deref().unwrap_or("전체 변경");
            state.git.diff_viewer = Some(GitDiffViewer {
                title: format!("Diff: {name} ({scope})"),
                rel_path,
                staged,
                read_only_compare: false,
                mode: DiffViewMode::SideBySide,
                diffs,
                sel_start_line: None,
                sel_end_line: None,
            });
        }
        Err(e) => state.notify(format!("Diff 조회 실패: {e}")),
    }
}

/// 특정 커밋과 현재 작업 버전을 비교하는 Diff 창을 연다. (8.13, AGENTS.md)
pub fn open_commit_compare_viewer(state: &mut AppState, rev: &str, rel_path: Option<String>, against_parent: bool) {
    let Some(root) = state.git.repo_root.clone() else { return };
    let Ok(cli) = resolve_git_cli(&state.config) else { return };
    let res = if against_parent {
        cli.diff_commit_against_parent(&root, rev, rel_path.as_deref())
    } else {
        cli.diff_commit_against_working(&root, rev, rel_path.as_deref())
    };
    match res {
        Ok(diffs) => {
            let short: String = rev.chars().take(7).collect();
            let target = rel_path.as_deref().unwrap_or("전체");
            let label = if against_parent {
                format!("커밋 비교: {short} (부모 vs 커밋) — {target}")
            } else {
                format!("버전 비교: {short} ↔ 현재 작업 버전 — {target}")
            };
            state.git.diff_viewer = Some(GitDiffViewer {
                title: label,
                rel_path,
                staged: false,
                read_only_compare: true,
                mode: DiffViewMode::SideBySide,
                diffs,
                sel_start_line: None,
                sel_end_line: None,
            });
        }
        Err(e) => state.notify(format!("커밋 비교 실패: {e}")),
    }
}

/// 사이드바 Git 소스 제어 패널을 그린다. (8.3 ~ 8.16)
pub fn draw_git_sidebar(
    ui: &mut Ui,
    state: &mut AppState,
    run_cmd: &mut Option<(String, Value)>,
) {
    // 8.16 git 미설치 / 구버전 안내
    if !state.git.available {
        ui.colored_label(
            Color32::from_rgb(220, 120, 90),
            state
                .git
                .version_notice
                .as_deref()
                .unwrap_or("git 을 찾을 수 없습니다. 설정에서 git 경로를 지정하세요."),
        );
        if ui.button("다시 확인").clicked() {
            refresh_git_repo(state);
        }
        return;
    }

    // 저장소가 없을 때: init / clone UI (8.15)
    if state.git.repo_root.is_none() {
        ui.label("열린 Git 저장소가 없습니다.");
        if let Some(root) = state.workspace_root.clone() {
            if ui.button("현재 폴더를 Git 저장소로 초기화 (git init)").clicked() {
                *run_cmd = Some((ids::GIT_INIT.into(), json!({ "dir": root.display().to_string() })));
            }
        } else {
            ui.small("먼저 폴더를 열면 저장소를 초기화할 수 있습니다.");
        }
        ui.separator();
        ui.label("저장소 복제 (git clone):");
        ui.add(egui::TextEdit::singleline(&mut state.git.clone_url).hint_text("https://... 또는 git@..."));
        if ui.button("대상 폴더 선택 후 복제").clicked() && !state.git.clone_url.trim().is_empty() {
            let url = state.git.clone_url.trim().to_string();
            *run_cmd = Some((ids::GIT_CLONE.into(), json!({ "url": url })));
        }
        return;
    }

    // 상단 브랜치·동기화 요약 + 하위 탭
    ui.horizontal(|ui| {
        ui.strong(&state.git.summary.branch);
        if state.git.summary.ahead > 0 || state.git.summary.behind > 0 {
            ui.small(format!("↓{} ↑{}", state.git.summary.behind, state.git.summary.ahead));
        }
        if ui.small_button("새로고침").clicked() {
            *run_cmd = Some((ids::GIT_STATUS.into(), json!({})));
        }
        if ui.small_button("동기화").clicked() {
            *run_cmd = Some((ids::GIT_SYNC.into(), json!({})));
        }
    });
    ui.horizontal(|ui| {
        ui.selectable_value(&mut state.git.sub_tab, GitSubTab::Changes, "변경");
        ui.selectable_value(&mut state.git.sub_tab, GitSubTab::Branches, "브랜치");
        ui.selectable_value(&mut state.git.sub_tab, GitSubTab::Stashes, "스태시");
        ui.selectable_value(&mut state.git.sub_tab, GitSubTab::History, "기록");
    });
    ui.separator();

    match state.git.sub_tab {
        GitSubTab::Changes => draw_git_changes_tab(ui, state, run_cmd),
        GitSubTab::Branches => draw_git_branches_tab(ui, state, run_cmd),
        GitSubTab::Stashes => draw_git_stashes_tab(ui, state, run_cmd),
        GitSubTab::History => draw_git_history_tab(ui, state, run_cmd),
    }
}

/// 변경 사항 / 커밋 / 리소스 그룹 탭 (`8.3`, `8.4`, `8.5`)
fn draw_git_changes_tab(ui: &mut Ui, state: &mut AppState, run_cmd: &mut Option<(String, Value)>) {
    ui.add(
        egui::TextEdit::multiline(&mut state.git.commit_message)
            .desired_rows(2)
            .desired_width(f32::INFINITY)
            .hint_text("커밋 메시지 입력..."),
    );
    ui.horizontal(|ui| {
        let prev_amend = state.git.amend;
        if ui.checkbox(&mut state.git.amend, "수정(amend)").changed()
            && state.git.amend
            && !prev_amend
            && state.git.commit_message.trim().is_empty()
            && let Some(root) = &state.git.repo_root
            && let Ok(cli) = resolve_git_cli(&state.config)
            && let Ok(last) = cli.last_commit_message(root)
        {
            state.git.commit_message = last;
        }
        if ui.button("커밋").clicked() {
            *run_cmd = Some((
                ids::GIT_COMMIT.into(),
                json!({
                    "message": state.git.commit_message.clone(),
                    "amend": state.git.amend,
                    "stageAll": false
                }),
            ));
        }
        if ui.button("모두 커밋").clicked() {
            *run_cmd = Some((
                ids::GIT_COMMIT.into(),
                json!({
                    "message": state.git.commit_message.clone(),
                    "amend": state.git.amend,
                    "stageAll": true
                }),
            ));
        }
    });
    ui.horizontal(|ui| {
        if ui.small_button("모두 스테이징").clicked() {
            *run_cmd = Some((ids::GIT_STAGE_ALL.into(), json!({})));
        }
        if ui.small_button("모두 취소").clicked() {
            *run_cmd = Some((ids::GIT_UNSTAGE_ALL.into(), json!({})));
        }
        if ui.small_button("Blame").clicked() {
            *run_cmd = Some((ids::GIT_BLAME.into(), json!({})));
        }
    });
    ui.separator();

    let mut merge_entries = Vec::new();
    let mut staged_entries = Vec::new();
    let mut working_entries = Vec::new();
    let mut untracked_entries = Vec::new();

    for e in &state.git.entries {
        for (grp, _st) in e.classify(UntrackedChanges::Separate) {
            match grp {
                ResourceGroup::Merge => merge_entries.push(e.clone()),
                ResourceGroup::Index => staged_entries.push(e.clone()),
                ResourceGroup::WorkingTree => working_entries.push(e.clone()),
                ResourceGroup::Untracked => untracked_entries.push(e.clone()),
            }
        }
    }

    let mut open_diff: Option<(Option<String>, bool)> = None;
    let mut open_file_rel: Option<String> = None;

    ScrollArea::vertical().show(ui, |ui| {
        if !merge_entries.is_empty() {
            egui::CollapsingHeader::new(format!("병합 충돌 ({})", merge_entries.len()))
                .default_open(true)
                .show(ui, |ui| {
                    for e in &merge_entries {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(false, format!("! {}", e.path)).clicked() {
                                open_file_rel = Some(e.path.clone());
                            }
                            if ui.small_button("+").on_hover_text("해결 완료로 스테이징").clicked() {
                                *run_cmd = Some((ids::GIT_STAGE.into(), json!({ "paths": [e.path] })));
                            }
                        });
                    }
                });
        }

        egui::CollapsingHeader::new(format!("스테이징된 변경 ({})", staged_entries.len()))
            .default_open(true)
            .show(ui, |ui| {
                for e in &staged_entries {
                    ui.horizontal(|ui| {
                        let code = e.x as char;
                        if ui.selectable_label(false, format!("{code} {}", e.path)).clicked() {
                            open_diff = Some((Some(e.path.clone()), true));
                        }
                        if ui.small_button("-").on_hover_text("스테이징 취소").clicked() {
                            *run_cmd = Some((ids::GIT_UNSTAGE.into(), json!({ "paths": [e.path] })));
                        }
                    });
                }
            });

        egui::CollapsingHeader::new(format!("변경 사항 ({})", working_entries.len()))
            .default_open(true)
            .show(ui, |ui| {
                for e in &working_entries {
                    ui.horizontal(|ui| {
                        let code = e.y as char;
                        if ui.selectable_label(false, format!("{code} {}", e.path)).clicked() {
                            open_diff = Some((Some(e.path.clone()), false));
                        }
                        if ui.small_button("+").on_hover_text("스테이징").clicked() {
                            *run_cmd = Some((ids::GIT_STAGE.into(), json!({ "paths": [e.path] })));
                        }
                        if ui.small_button("↩").on_hover_text("변경 버리기").clicked() {
                            *run_cmd = Some((ids::GIT_DISCARD.into(), json!({ "paths": [e.path], "untracked": [] })));
                        }
                    });
                }
            });

        egui::CollapsingHeader::new(format!("추적 안 됨 ({})", untracked_entries.len()))
            .default_open(true)
            .show(ui, |ui| {
                for e in &untracked_entries {
                    ui.horizontal(|ui| {
                        if ui.selectable_label(false, format!("U {}", e.path)).clicked() {
                            open_diff = Some((Some(e.path.clone()), false));
                        }
                        if ui.small_button("+").on_hover_text("스테이징").clicked() {
                            *run_cmd = Some((ids::GIT_STAGE.into(), json!({ "paths": [e.path] })));
                        }
                        if ui.small_button("↩").on_hover_text("파일 삭제(버리기)").clicked() {
                            *run_cmd = Some((ids::GIT_DISCARD.into(), json!({ "paths": [], "untracked": [e.path] })));
                        }
                    });
                }
            });
    });

    if let Some((path, staged)) = open_diff {
        open_diff_viewer(state, path, staged);
    }
    if let Some(rel) = open_file_rel
        && let Some(root) = &state.git.repo_root
    {
        let full = root.join(rel);
        let _ = state.open_path(&full);
    }
}

/// 브랜치·원격 관리 탭 (`8.9`, `8.10`)
fn draw_git_branches_tab(ui: &mut Ui, state: &mut AppState, run_cmd: &mut Option<(String, Value)>) {
    ui.horizontal(|ui| {
        if ui.button("Fetch").clicked() {
            *run_cmd = Some((ids::GIT_FETCH.into(), json!({})));
        }
        if ui.button("Pull").clicked() {
            *run_cmd = Some((ids::GIT_PULL.into(), json!({})));
        }
        if ui.button("Push").clicked() {
            *run_cmd = Some((ids::GIT_PUSH.into(), json!({})));
        }
        if ui.button("Sync").clicked() {
            *run_cmd = Some((ids::GIT_SYNC.into(), json!({})));
        }
    });
    ui.separator();

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.git.new_branch_name)
                .desired_width(130.0)
                .hint_text("새 브랜치 이름"),
        );
        if ui.button("생성").clicked() && !state.git.new_branch_name.trim().is_empty() {
            let name = state.git.new_branch_name.trim().to_string();
            state.git.new_branch_name.clear();
            *run_cmd = Some((ids::GIT_CREATE_BRANCH.into(), json!({ "name": name, "checkout": true })));
        }
    });
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.git.rename_branch_input)
                .desired_width(130.0)
                .hint_text("현재 브랜치 새 이름"),
        );
        if ui.button("이름 변경").clicked() && !state.git.rename_branch_input.trim().is_empty() {
            let new_name = state.git.rename_branch_input.trim().to_string();
            state.git.rename_branch_input.clear();
            *run_cmd = Some((
                ids::GIT_RENAME_BRANCH.into(),
                json!({ "oldName": state.git.summary.branch, "newName": new_name }),
            ));
        }
    });
    ui.separator();

    let branches = state.git.branches.clone();
    ScrollArea::vertical().show(ui, |ui| {
        for b in branches {
            ui.horizontal(|ui| {
                let prefix = if b.is_current { "● " } else { "  " };
                let label = if b.is_remote { format!("{prefix}[원격] {}", b.name) } else { format!("{prefix}{}", b.name) };
                if ui.selectable_label(b.is_current, label).clicked() && !b.is_current {
                    *run_cmd = Some((ids::GIT_CHECKOUT.into(), json!({ "branch": b.name })));
                }
                if !b.is_current && !b.is_remote && ui.small_button("삭제").clicked() {
                    *run_cmd = Some((ids::GIT_DELETE_BRANCH.into(), json!({ "name": b.name, "force": false })));
                }
            });
        }
    });
}

/// 스태시 관리 탭 (`8.11`)
fn draw_git_stashes_tab(ui: &mut Ui, state: &mut AppState, run_cmd: &mut Option<(String, Value)>) {
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.git.stash_message)
                .desired_width(140.0)
                .hint_text("스태시 설명(선택)"),
        );
        if ui.button("저장").clicked() {
            let msg = state.git.stash_message.trim().to_string();
            state.git.stash_message.clear();
            *run_cmd = Some((ids::GIT_STASH.into(), json!({ "message": msg, "includeUntracked": true })));
        }
    });
    ui.separator();
    let stashes = state.git.stashes.clone();
    ScrollArea::vertical().show(ui, |ui| {
        if stashes.is_empty() {
            ui.small("저장된 스태시가 없습니다.");
        }
        for s in stashes {
            ui.group(|ui| {
                ui.label(format!("{}: {}", s.selector, s.message));
                ui.horizontal(|ui| {
                    if ui.small_button("적용").clicked() {
                        *run_cmd = Some((ids::GIT_STASH_APPLY.into(), json!({ "index": s.index })));
                    }
                    if ui.small_button("꺼내기(Pop)").clicked() {
                        *run_cmd = Some((ids::GIT_STASH_POP.into(), json!({ "index": s.index })));
                    }
                    if ui.small_button("삭제").clicked() {
                        *run_cmd = Some((ids::GIT_STASH_DROP.into(), json!({ "index": s.index })));
                    }
                });
            });
        }
    });
}

/// 커밋/파일 기록 및 선택 버전 비교 탭 (`8.13`, AGENTS.md)
fn draw_git_history_tab(ui: &mut Ui, state: &mut AppState, _run_cmd: &mut Option<(String, Value)>) {
    let mut reload = false;
    ui.horizontal(|ui| {
        if ui.checkbox(&mut state.git.history_file_only, "현재 파일만").changed() {
            reload = true;
        }
        if ui.checkbox(&mut state.git.history_graph, "그래프").changed() {
            reload = true;
        }
    });
    if reload && let Some(root) = state.git.repo_root.clone() && let Ok(cli) = resolve_git_cli(&state.config) {
        refresh_history(state, &cli, &root);
    }

    let mut compare_req: Option<(String, Option<String>, bool)> = None;
    let mut select_commit: Option<String> = None;
    let selected_hash = state.git.selected_commit.clone();

    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
        for c in &state.git.commits {
            let is_sel = selected_hash.as_deref() == Some(c.hash.as_str());
            let title = if c.graph_prefix.is_empty() {
                format!("{} {} ({})", c.short_hash, c.subject, c.date)
            } else {
                format!("{} {} {} ({})", c.graph_prefix, c.short_hash, c.subject, c.date)
            };
            if ui.selectable_label(is_sel, title).clicked() {
                select_commit = Some(c.hash.clone());
            }
            if !c.refs.is_empty() {
                ui.small(RichText::new(&c.refs).color(Color32::from_rgb(90, 170, 230)));
            }
        }
    });

    if let Some(hash) = select_commit {
        state.git.selected_commit = Some(hash.clone());
        if let Some(root) = &state.git.repo_root
            && let Ok(cli) = resolve_git_cli(&state.config)
        {
            state.git.selected_commit_files = cli.commit_changed_files(root, &hash).unwrap_or_default();
        }
    }

    if let Some(rev) = state.git.selected_commit.clone() {
        ui.separator();
        ui.horizontal(|ui| {
            if ui.small_button("현재 버전과 비교").clicked() {
                let f = if state.git.history_file_only {
                    state.git.repo_root.as_ref().and_then(|r| active_tab_rel_path(state, r))
                } else {
                    None
                };
                compare_req = Some((rev.clone(), f, false));
            }
            if ui.small_button("커밋 변경(부모 대비)").clicked() {
                compare_req = Some((rev.clone(), None, true));
            }
        });
        for f in &state.git.selected_commit_files {
            ui.horizontal(|ui| {
                ui.small(format!("{} {}", f.status, f.path));
                if ui.small_button("현재와 비교").clicked() {
                    compare_req = Some((rev.clone(), Some(f.path.clone()), false));
                }
            });
        }
    }

    if let Some((rev, path, parent)) = compare_req {
        open_commit_compare_viewer(state, &rev, path, parent);
    }
}

/// 편집기 상단에 병합 충돌 해결 배너를 그린다. (`8.12`)
pub fn draw_conflict_banner_if_needed(ui: &mut Ui, state: &mut AppState) {
    let text = match state.current_tab().and_then(|t| t.buffer.to_full_string().ok()) {
        Some(t) if t.contains("<<<<<<<") => t,
        _ => return,
    };
    let blocks = find_conflict_blocks(&text);
    if blocks.is_empty() {
        return;
    }

    let mut action: Option<(usize, ConflictChoice)> = None;
    egui::Frame::NONE
        .fill(Color32::from_rgb(75, 45, 35))
        .inner_margin(6.0)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(
                    Color32::from_rgb(255, 210, 140),
                    format!("병합 충돌 {}건 감지됨 (첫 충돌 {}줄):", blocks.len(), blocks[0].start_line + 1),
                );
                if ui.small_button("현재 변경 수락 (Current)").clicked() {
                    action = Some((0, ConflictChoice::Current));
                }
                if ui.small_button("들어오는 변경 수락 (Incoming)").clicked() {
                    action = Some((0, ConflictChoice::Incoming));
                }
                if ui.small_button("둘 다 수락 (Both)").clicked() {
                    action = Some((0, ConflictChoice::Both));
                }
            });
        });

    if let Some((idx, choice)) = action
        && let Some(resolved) = resolve_conflict_in_text(&text, idx, choice)
        && let Some(tab) = state.current_tab_mut()
    {
        let total = tab.buffer.len_bytes();
        let _ = tab.buffer.delete(0..total);
        let _ = tab.buffer.insert(0, &resolved);
        tab.highlighter.invalidate_from(0);
        state.git.gutter_cache_key = None;
    }
}

/// Diff 뷰어 모달 창을 그린다. (`8.6`, `8.8`, `8.13`)
pub fn show_diff_viewer_modal(ctx: &egui::Context, state: &mut AppState) {
    let Some(mut viewer) = state.git.diff_viewer.take() else { return };
    let mut keep_open = true;
    let mut patch_to_apply: Option<(&'static str, String)> = None;
    let title = viewer.title.clone();

    egui::Window::new(title)
        .open(&mut keep_open)
        .default_width(860.0)
        .default_height(560.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut viewer.mode, DiffViewMode::SideBySide, "나란히 보기");
                ui.selectable_value(&mut viewer.mode, DiffViewMode::Inline, "인라인 보기");
                if !viewer.read_only_compare {
                    ui.separator();
                    let sel_label = match (viewer.sel_start_line, viewer.sel_end_line) {
                        (Some(a), Some(b)) => format!("선택 줄: {}~{}", a.min(b), a.max(b)),
                        _ => "줄 클릭으로 선택 범위 지정".into(),
                    };
                    ui.small(sel_label);
                    if let (Some(a), Some(b)) = (viewer.sel_start_line, viewer.sel_end_line)
                        && let Some(first) = viewer.diffs.first()
                        && let Some(patch) = build_selection_patch(&first.file_header, &first.hunks, a, b, viewer.staged)
                    {
                        if viewer.staged {
                            if ui.small_button("선택 줄 스테이징 취소").clicked() {
                                patch_to_apply = Some(("unstage", patch.clone()));
                            }
                        } else {
                            if ui.small_button("선택 줄 스테이징").clicked() {
                                patch_to_apply = Some(("stage", patch.clone()));
                            }
                            if ui.small_button("선택 줄 되돌리기").clicked() {
                                patch_to_apply = Some(("revert", patch));
                            }
                        }
                    }
                }
            });
            ui.separator();

            let mut clicked_line: Option<(u32, bool)> = None;
            ScrollArea::both().show(ui, |ui| {
                if viewer.diffs.is_empty() {
                    ui.label("표시할 변경 사항이 없습니다.");
                    return;
                }
                for file_diff in &viewer.diffs {
                    for hdr in &file_diff.file_header {
                        ui.small(RichText::new(hdr).monospace().color(Color32::GRAY));
                    }
                    for hunk in &file_diff.hunks {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&hunk.header).monospace().color(Color32::from_rgb(100, 170, 240)));
                            if !viewer.read_only_compare {
                                let hp = build_hunk_patch(&file_diff.file_header, hunk);
                                if viewer.staged {
                                    if ui.small_button("헝크 스테이징 취소").clicked() {
                                        patch_to_apply = Some(("unstage", hp.clone()));
                                    }
                                } else {
                                    if ui.small_button("헝크 스테이징").clicked() {
                                        patch_to_apply = Some(("stage", hp.clone()));
                                    }
                                    if ui.small_button("헝크 되돌리기").clicked() {
                                        patch_to_apply = Some(("revert", hp));
                                    }
                                }
                            }
                        });

                        match viewer.mode {
                            DiffViewMode::Inline => {
                                for line in &hunk.lines {
                                    let (bg, prefix, text_c) = diff_line_colors(Some(line.kind));
                                    let ln_tag = line.new_line.or(line.old_line).unwrap_or(0);
                                    let resp = egui::Frame::NONE
                                        .fill(bg)
                                        .show(ui, |ui| {
                                            ui.label(
                                                RichText::new(format!("{ln_tag:>4} {prefix}{}", line.text))
                                                    .monospace()
                                                    .color(text_c),
                                            )
                                        })
                                        .inner;
                                    if resp.clicked() && let Some(nl) = line.new_line {
                                        clicked_line = Some((nl, ui.input(|i| i.modifiers.shift)));
                                    }
                                }
                            }
                            DiffViewMode::SideBySide => {
                                let rows = to_side_by_side(hunk);
                                let col_w = (ui.available_width() * 0.48).max(200.0);
                                for row in rows {
                                    ui.horizontal(|ui| {
                                        let (obg, _, oc) = diff_line_colors(row.old_kind);
                                        ui.allocate_ui(egui::vec2(col_w, 18.0), |ui| {
                                            egui::Frame::NONE.fill(obg).show(ui, |ui| {
                                                let txt = match (row.old_line, &row.old_text) {
                                                    (Some(n), Some(t)) => format!("{n:>4} {t}"),
                                                    _ => String::new(),
                                                };
                                                ui.label(RichText::new(txt).monospace().color(oc));
                                            });
                                        });
                                        let (nbg, _, nc) = diff_line_colors(row.new_kind);
                                        let resp = ui
                                            .allocate_ui(egui::vec2(col_w, 18.0), |ui| {
                                                egui::Frame::NONE
                                                    .fill(nbg)
                                                    .show(ui, |ui| {
                                                        let txt = match (row.new_line, &row.new_text) {
                                                            (Some(n), Some(t)) => format!("{n:>4} {t}"),
                                                            _ => String::new(),
                                                        };
                                                        ui.label(RichText::new(txt).monospace().color(nc))
                                                    })
                                                    .inner
                                            })
                                            .inner;
                                        if resp.clicked() && let Some(nl) = row.new_line {
                                            clicked_line = Some((nl, ui.input(|i| i.modifiers.shift)));
                                        }
                                    });
                                }
                            }
                        }
                    }
                }
            });
            if let Some((nl, extend)) = clicked_line {
                update_diff_line_selection(&mut viewer, nl, extend);
            }
        });

    if let Some((op, patch)) = patch_to_apply
        && let Some(root) = state.git.repo_root.clone()
        && let Ok(cli) = resolve_git_cli(&state.config)
    {
        let res = match op {
            "stage" => cli.stage_patch(&root, &patch),
            "unstage" => cli.unstage_patch(&root, &patch),
            "revert" => cli.revert_patch(&root, &patch),
            _ => Ok(()),
        };
        match res {
            Ok(()) => {
                refresh_git_repo(state);
                // 열린 diff 뷰어도 즉시 최신화
                if !viewer.read_only_compare
                    && let Ok(updated) = cli.parsed_diff(&root, viewer.rel_path.as_deref(), viewer.staged)
                {
                    viewer.diffs = updated;
                    viewer.sel_start_line = None;
                    viewer.sel_end_line = None;
                }
            }
            Err(e) => state.notify(format!("패치 적용 실패: {e}")),
        }
    }

    if keep_open {
        state.git.diff_viewer = Some(viewer);
    }
}

/// Blame 창을 그린다. (`8.14`)
pub fn show_blame_modal(ctx: &egui::Context, state: &mut AppState) {
    let Some(blame) = state.git.blame_view.clone() else { return };
    let mut keep_open = true;
    egui::Window::new(format!("Blame: {}", blame.rel_path))
        .open(&mut keep_open)
        .default_width(720.0)
        .default_height(460.0)
        .show(ctx, |ui| {
            ScrollArea::vertical().show(ui, |ui| {
                for b in &blame.lines {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("{:>4}  {}  {:<12}", b.line, b.commit, b.author))
                                .monospace()
                                .color(Color32::from_rgb(130, 175, 225)),
                        );
                        ui.label(RichText::new(&b.summary).small());
                    });
                }
            });
        });
    if !keep_open {
        state.git.blame_view = None;
    }
}

/// Diff 줄 클릭 시 1-based 선택 범위를 갱신한다.
fn update_diff_line_selection(viewer: &mut GitDiffViewer, line_1: u32, extend: bool) {
    if extend && viewer.sel_start_line.is_some() {
        viewer.sel_end_line = Some(line_1);
    } else {
        viewer.sel_start_line = Some(line_1);
        viewer.sel_end_line = Some(line_1);
    }
}

/// Diff 줄 종류별 배경색/접두/글자색
fn diff_line_colors(kind: Option<DiffLineKind>) -> (Color32, &'static str, Color32) {
    match kind {
        Some(DiffLineKind::Added) => (Color32::from_rgba_unmultiplied(40, 130, 60, 45), "+", Color32::from_rgb(150, 230, 165)),
        Some(DiffLineKind::Removed) => (Color32::from_rgba_unmultiplied(160, 50, 50, 45), "-", Color32::from_rgb(240, 150, 150)),
        Some(DiffLineKind::Context) => (Color32::TRANSPARENT, " ", Color32::LIGHT_GRAY),
        None => (Color32::TRANSPARENT, " ", Color32::DARK_GRAY),
    }
}

/// Git 커맨드들을 `CommandRegistry<AppState>` 에 등록한다. (GUI/팔레트/MCP 공용)
pub fn register_git_commands(reg: &mut mdx_core::command::CommandRegistry<AppState>) {
    use mdx_core::command::{CommandError, CommandKind, CommandMeta};

    let require_repo = |s: &mut AppState| -> Result<(GitCli, PathBuf), CommandError> {
        let cli = resolve_git_cli(&s.config).map_err(|e| CommandError::Unavailable(e.to_string()))?;
        let root = s
            .git
            .repo_root
            .clone()
            .ok_or_else(|| CommandError::Unavailable("열린 Git 저장소가 없습니다".into()))?;
        Ok((cli, root))
    };

    reg.register(
        CommandMeta::new(ids::GIT_STATUS, "Git: 상태 새로고침")
            .description("Git 저장소 상태·브랜치·스태시·기록을 갱신하고 목록을 반환한다")
            .kind(CommandKind::ReadOnly),
        |s, _| {
            refresh_git_repo(s);
            let root = s
                .git
                .repo_root
                .as_ref()
                .map(|p| p.display().to_string());
            let entries: Vec<Value> = s
                .git
                .entries
                .iter()
                .flat_map(|e| {
                    e.classify(UntrackedChanges::Separate).into_iter().map(move |(grp, st)| {
                        json!({ "path": e.path, "group": format!("{grp:?}"), "status": format!("{st:?}") })
                    })
                })
                .collect();
            Ok(json!({
                "available": s.git.available,
                "repoRoot": root,
                "summary": s.git.summary,
                "entries": entries
            }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STAGE, "Git: 파일 스테이징")
            .description("지정한 상대 경로 파일들을 스테이징한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "paths": { "type": "array", "items": { "type": "string" } } },
                "required": ["paths"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let paths = extract_string_array(&args, "paths")?;
            cli.stage_files(&root, &paths).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "staged": paths }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STAGE_ALL, "Git: 모두 스테이징")
            .description("저장소의 모든 변경 사항을 스테이징한다")
            .kind(CommandKind::Mutating),
        move |s, _| {
            let (cli, root) = require_repo(s)?;
            cli.stage_all(&root).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_UNSTAGE, "Git: 스테이징 취소")
            .description("지정한 파일의 스테이징을 취소한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "paths": { "type": "array", "items": { "type": "string" } } },
                "required": ["paths"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let paths = extract_string_array(&args, "paths")?;
            cli.unstage_files(&root, &paths).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "unstaged": paths }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_UNSTAGE_ALL, "Git: 모두 스테이징 취소")
            .description("모든 스테이징된 변경을 취소한다")
            .kind(CommandKind::Mutating),
        move |s, _| {
            let (cli, root) = require_repo(s)?;
            cli.unstage_all(&root).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "ok": true }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_DISCARD, "Git: 변경 버리기")
            .description("지정한 파일의 작업 트리 변경을 되돌린다 (미추적 파일은 삭제)")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "paths": { "type": "array", "items": { "type": "string" } },
                    "untracked": { "type": "array", "items": { "type": "string" } }
                }
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let paths = extract_string_array(&args, "paths").unwrap_or_default();
            let untracked = extract_string_array(&args, "untracked").unwrap_or_default();
            cli.discard_files(&root, &paths, &untracked).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "discarded": paths, "deleted": untracked }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_COMMIT, "Git: 커밋")
            .description("스테이징된 변경 사항을 커밋한다 (amend / stageAll 선택 가능)")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" },
                    "amend": { "type": "boolean" },
                    "stageAll": { "type": "boolean" }
                },
                "required": ["message"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let message = args
                .get("message")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .ok_or_else(|| CommandError::InvalidArgs("커밋 메시지가 비어 있습니다".into()))?
                .to_string();
            let amend = args.get("amend").and_then(Value::as_bool).unwrap_or(false);
            let stage_all = args.get("stageAll").and_then(Value::as_bool).unwrap_or(false);
            let out = cli
                .commit(&root, &mdx_git::CommitOptions { message, amend, stage_all })
                .map_err(|e| CommandError::Failed(e.to_string()))?;
            s.git.commit_message.clear();
            s.git.amend = false;
            refresh_git_repo(s);
            s.notify("커밋 완료");
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_DIFF, "Git: Diff 보기")
            .description("작업 트리 또는 스테이징 영역의 Diff 를 조회하고 창에 연다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "staged": { "type": "boolean" },
                    "show": { "type": "boolean", "description": "Diff 창을 열지 여부 (기본 true)" }
                }
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let path = args.get("path").and_then(Value::as_str).map(str::to_string);
            let staged = args.get("staged").and_then(Value::as_bool).unwrap_or(false);
            let diffs = cli
                .parsed_diff(&root, path.as_deref(), staged)
                .map_err(|e| CommandError::Failed(e.to_string()))?;
            if args.get("show").and_then(Value::as_bool).unwrap_or(true) {
                open_diff_viewer(s, path, staged);
            }
            Ok(json!({ "diffs": diffs }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STAGE_HUNK, "Git: 선택 줄/헝크 스테이징")
            .description("현재 열린 파일의 지정 줄 범위 패치를 스테이징한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "startLine", "endLine"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let path = args.get("path").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("path".into()))?;
            let start = args.get("startLine").and_then(Value::as_u64).ok_or_else(|| CommandError::InvalidArgs("startLine".into()))? as u32;
            let end = args.get("endLine").and_then(Value::as_u64).ok_or_else(|| CommandError::InvalidArgs("endLine".into()))? as u32;
            let diffs = cli.parsed_diff(&root, Some(path), false).map_err(|e| CommandError::Failed(e.to_string()))?;
            let first = diffs.first().ok_or_else(|| CommandError::Unavailable("변경 헝크 없음".into()))?;
            let patch = build_selection_patch(&first.file_header, &first.hunks, start, end, false)
                .ok_or_else(|| CommandError::Unavailable("선택 범위에 변경 줄 없음".into()))?;
            cli.stage_patch(&root, &patch).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "stagedLines": [start, end] }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_REVERT_HUNK, "Git: 선택 줄/헝크 되돌리기")
            .description("작업 트리의 지정 줄 범위 변경을 되돌린다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "startLine": { "type": "integer", "minimum": 1 },
                    "endLine": { "type": "integer", "minimum": 1 }
                },
                "required": ["path", "startLine", "endLine"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let path = args.get("path").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("path".into()))?;
            let start = args.get("startLine").and_then(Value::as_u64).ok_or_else(|| CommandError::InvalidArgs("startLine".into()))? as u32;
            let end = args.get("endLine").and_then(Value::as_u64).ok_or_else(|| CommandError::InvalidArgs("endLine".into()))? as u32;
            let diffs = cli.parsed_diff(&root, Some(path), false).map_err(|e| CommandError::Failed(e.to_string()))?;
            let first = diffs.first().ok_or_else(|| CommandError::Unavailable("변경 헝크 없음".into()))?;
            let patch = build_selection_patch(&first.file_header, &first.hunks, start, end, false)
                .ok_or_else(|| CommandError::Unavailable("선택 범위에 변경 줄 없음".into()))?;
            cli.revert_patch(&root, &patch).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "revertedLines": [start, end] }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_CHECKOUT, "Git: 브랜치 전환")
            .description("지정한 브랜치로 체크아웃한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "branch": { "type": "string" } },
                "required": ["branch"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let branch = args.get("branch").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("branch".into()))?;
            cli.checkout(&root, branch).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "branch": branch }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_CREATE_BRANCH, "Git: 브랜치 생성")
            .description("새 브랜치를 만든다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "checkout": { "type": "boolean" }
                },
                "required": ["name"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let name = args.get("name").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("name".into()))?;
            let checkout = args.get("checkout").and_then(Value::as_bool).unwrap_or(true);
            cli.create_branch(&root, name, checkout).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "branch": name }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_RENAME_BRANCH, "Git: 브랜치 이름 변경")
            .description("브랜치 이름을 변경한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "oldName": { "type": "string" }, "newName": { "type": "string" } },
                "required": ["oldName", "newName"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let old_name = args.get("oldName").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("oldName".into()))?;
            let new_name = args.get("newName").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("newName".into()))?;
            cli.rename_branch(&root, old_name, new_name).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "branch": new_name }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_DELETE_BRANCH, "Git: 브랜치 삭제")
            .description("로컬 브랜치를 삭제한다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({
                "type": "object",
                "properties": { "name": { "type": "string" }, "force": { "type": "boolean" } },
                "required": ["name"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let name = args.get("name").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("name".into()))?;
            let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
            cli.delete_branch(&root, name, force).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "deleted": name }))
        },
    )
    .unwrap();

    for (cmd_id, title, op, kind) in [
        (ids::GIT_FETCH, "Git: Fetch", "fetch", CommandKind::ReadOnly),
        (ids::GIT_PULL, "Git: Pull", "pull", CommandKind::Mutating),
        (ids::GIT_PUSH, "Git: Push", "push", CommandKind::Destructive),
        (ids::GIT_SYNC, "Git: Sync", "sync", CommandKind::Destructive),
    ] {
        reg.register(
            CommandMeta::new(cmd_id, title).description("원격 저장소와 동기화 작업을 수행한다").kind(kind),
            move |s, _| {
                let (_cli, root) = require_repo(s)?;
                spawn_remote_job(s, op, root);
                Ok(json!({ "started": op }))
            },
        )
        .unwrap();
    }

    reg.register(
        CommandMeta::new(ids::GIT_STASH, "Git: 스태시 저장")
            .description("현재 변경 사항을 스태시에 저장한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string" },
                    "includeUntracked": { "type": "boolean" }
                }
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let msg = args.get("message").and_then(Value::as_str);
            let untracked = args.get("includeUntracked").and_then(Value::as_bool).unwrap_or(true);
            let out = cli.stash_push(&root, msg, untracked).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STASH_APPLY, "Git: 스태시 적용")
            .description("스태시를 적용한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({ "type": "object", "properties": { "index": { "type": "integer", "minimum": 0 } } })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let idx = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let out = cli.stash_apply(&root, idx).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STASH_POP, "Git: 스태시 꺼내기")
            .description("스태시를 적용하고 목록에서 제거한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({ "type": "object", "properties": { "index": { "type": "integer", "minimum": 0 } } })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let idx = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let out = cli.stash_pop(&root, idx).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_STASH_DROP, "Git: 스태시 삭제")
            .description("지정한 스태시를 삭제한다")
            .kind(CommandKind::Destructive)
            .args_schema(json!({ "type": "object", "properties": { "index": { "type": "integer", "minimum": 0 } } })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let idx = args.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let out = cli.stash_drop(&root, idx).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_LOG, "Git: 커밋 기록 보기")
            .description("저장소 커밋 기록 목록을 조회하고 사이드바 기록 탭을 연다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1 },
                    "show": { "type": "boolean", "description": "사이드바 기록 탭을 열지 여부 (기본 true)" }
                }
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(40) as usize;
            let commits = cli.commit_log(&root, limit, None, true).map_err(|e| CommandError::Failed(e.to_string()))?;
            if !args.get("show").and_then(Value::as_bool).unwrap_or(true) {
                return Ok(json!({ "commits": commits }));
            }
            s.git.commits = commits.clone();
            s.git.history_file_only = false;
            s.sidebar_open = true;
            s.sidebar_tab = crate::state::SidebarTab::Git;
            s.git.sub_tab = GitSubTab::History;
            Ok(json!({ "commits": commits }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_FILE_HISTORY, "Git: 현재 파일 기록 보기")
            .description("활성 파일의 커밋 변경 기록을 조회한다")
            .kind(CommandKind::ReadOnly),
        move |s, _| {
            let (cli, root) = require_repo(s)?;
            let rel = active_tab_rel_path(s, &root)
                .ok_or_else(|| CommandError::Unavailable("저장소 내 열린 파일 없음".into()))?;
            let commits = cli.commit_log(&root, 40, Some(&rel), false).map_err(|e| CommandError::Failed(e.to_string()))?;
            s.git.commits = commits.clone();
            s.git.history_file_only = true;
            s.sidebar_open = true;
            s.sidebar_tab = crate::state::SidebarTab::Git;
            s.git.sub_tab = GitSubTab::History;
            Ok(json!({ "path": rel, "commits": commits }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_COMPARE_COMMIT, "Git: 선택한 커밋과 현재 버전 비교")
            .description("지정한 커밋 해시/리비전과 현재 작업 트리 버전을 비교한다")
            .kind(CommandKind::ReadOnly)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "rev": { "type": "string" },
                    "path": { "type": "string" },
                    "againstParent": { "type": "boolean" }
                },
                "required": ["rev"]
            })),
        move |s, args| {
            let (cli, root) = require_repo(s)?;
            let rev = args.get("rev").and_then(Value::as_str).ok_or_else(|| CommandError::InvalidArgs("rev".into()))?;
            let path = args.get("path").and_then(Value::as_str).map(str::to_string);
            let against_parent = args.get("againstParent").and_then(Value::as_bool).unwrap_or(false);
            let diffs = if against_parent {
                cli.diff_commit_against_parent(&root, rev, path.as_deref())
            } else {
                cli.diff_commit_against_working(&root, rev, path.as_deref())
            }
            .map_err(|e| CommandError::Failed(e.to_string()))?;
            open_commit_compare_viewer(s, rev, path, against_parent);
            Ok(json!({ "diffs": diffs }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_BLAME, "Git: 줄별 작성자 (Blame)")
            .description("현재 열린 파일의 줄별 마지막 수정 커밋·작성자를 조회한다")
            .kind(CommandKind::ReadOnly),
        move |s, _| {
            let (cli, root) = require_repo(s)?;
            let rel = active_tab_rel_path(s, &root)
                .ok_or_else(|| CommandError::Unavailable("저장소 내 열린 파일 없음".into()))?;
            let lines = cli.blame_file(&root, &rel).map_err(|e| CommandError::Failed(e.to_string()))?;
            s.git.blame_view = Some(GitBlameView { rel_path: rel.clone(), lines: lines.clone() });
            Ok(json!({ "path": rel, "lines": lines }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_RESOLVE_CONFLICT, "Git: 병합 충돌 해결")
            .description("현재 파일의 지정 충돌 블록에 대해 current / incoming / both 를 선택해 반영한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": {
                    "blockIndex": { "type": "integer", "minimum": 0 },
                    "choice": { "type": "string", "enum": ["current", "incoming", "both"] }
                },
                "required": ["choice"]
            })),
        move |s, args| {
            let idx = args.get("blockIndex").and_then(Value::as_u64).unwrap_or(0) as usize;
            let choice = match args.get("choice").and_then(Value::as_str) {
                Some("current") => ConflictChoice::Current,
                Some("incoming") => ConflictChoice::Incoming,
                Some("both") => ConflictChoice::Both,
                _ => return Err(CommandError::InvalidArgs("choice".into())),
            };
            let tab = s.current_tab_mut().ok_or_else(|| CommandError::Unavailable("열린 탭 없음".into()))?;
            let text = tab.buffer.to_full_string().map_err(|e| CommandError::Failed(e.to_string()))?;
            let resolved = resolve_conflict_in_text(&text, idx, choice)
                .ok_or_else(|| CommandError::Unavailable("해당 충돌 블록을 찾을 수 없습니다".into()))?;
            let total = tab.buffer.len_bytes();
            tab.buffer.delete(0..total).map_err(|e| CommandError::Failed(e.to_string()))?;
            tab.buffer.insert(0, &resolved).map_err(|e| CommandError::Failed(e.to_string()))?;
            tab.highlighter.invalidate_from(0);
            Ok(json!({ "resolvedBlock": idx }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_INIT, "Git: 저장소 초기화")
            .description("지정한 폴더 또는 현재 작업 폴더에 새 Git 저장소를 초기화한다")
            .kind(CommandKind::Mutating)
            .args_schema(json!({ "type": "object", "properties": { "dir": { "type": "string" } } })),
        move |s, args| {
            let cli = resolve_git_cli(&s.config).map_err(|e| CommandError::Unavailable(e.to_string()))?;
            let dir = args
                .get("dir")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .or_else(|| s.workspace_root.clone())
                .ok_or_else(|| CommandError::Unavailable("대상 폴더가 없습니다".into()))?;
            let out = cli.init_repo(&dir).map_err(|e| CommandError::Failed(e.to_string()))?;
            refresh_git_repo(s);
            Ok(json!({ "output": out }))
        },
    )
    .unwrap();

    reg.register(
        CommandMeta::new(ids::GIT_CLONE, "Git: 저장소 복제 (Clone)")
            .description("URL 에서 Git 저장소를 복제한다 (시스템 credential helper 사용)")
            .kind(CommandKind::Mutating)
            .args_schema(json!({
                "type": "object",
                "properties": { "url": { "type": "string" }, "targetDir": { "type": "string" } },
                "required": ["url"]
            })),
        move |s, args| {
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| CommandError::InvalidArgs("url".into()))?
                .to_string();
            let target = args.get("targetDir").and_then(Value::as_str).map(PathBuf::from);
            if let Some(dir) = target {
                let cli = resolve_git_cli(&s.config).map_err(|e| CommandError::Unavailable(e.to_string()))?;
                let out = cli.clone_repo(&url, &dir).map_err(|e| CommandError::Failed(e.to_string()))?;
                let _ = s.open_path(&dir);
                refresh_git_repo(s);
                Ok(json!({ "output": out, "dir": dir.display().to_string() }))
            } else {
                // UI 에서 폴더 선택 다이얼로그를 띄우도록 요청
                s.request_clone_url = Some(url);
                Ok(json!({ "promptTarget": true }))
            }
        },
    )
    .unwrap();
}

/// JSON 인자 객체에서 문자열 배열 필드를 추출한다.
fn extract_string_array(args: &Value, key: &str) -> Result<Vec<String>, mdx_core::command::CommandError> {
    let arr = args
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| mdx_core::command::CommandError::InvalidArgs(key.into()))?;
    Ok(arr.iter().filter_map(Value::as_str).map(str::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::build_command_registry;

    #[test]
    fn git_commands_handle_status_commit_history_compare_and_conflict() {
        let Ok(cli) = GitCli::discover() else {
            return;
        };
        let reg = build_command_registry();
        let mut s = AppState::new(false);
        let dir = std::env::temp_dir().join(format!("mdx_git_ui_cmd_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        reg.execute(&mut s, ids::GIT_INIT, json!({ "dir": dir.display().to_string() })).unwrap();
        s.open_folder(dir.clone());
        cli.run(Some(&dir), ["config", "user.name", "MDX"]).unwrap();
        cli.run(Some(&dir), ["config", "user.email", "mdx@example.com"]).unwrap();

        let p = dir.join("note.md");
        std::fs::write(&p, "hello\n").unwrap();
        reg.execute(&mut s, ids::GIT_STAGE, json!({ "paths": ["note.md"] })).unwrap();
        reg.execute(&mut s, ids::GIT_COMMIT, json!({ "message": "init note" })).unwrap();

        // 파일 수정 후 열어서 여백 마크, 비교, Blame, 충돌 해결 확인
        std::fs::write(&p, "hello\nchanged line\n").unwrap();
        s.open_path(&p).unwrap();
        refresh_active_gutter_marks(&mut s);
        assert!(!s.git.active_gutter_marks.is_empty());

        let log_res = reg.execute(&mut s, ids::GIT_LOG, json!({ "limit": 5 })).unwrap();
        let rev = log_res["commits"][0]["hash"].as_str().unwrap().to_string();
        let cmp_res = reg.execute(&mut s, ids::GIT_COMPARE_COMMIT, json!({ "rev": rev, "path": "note.md" })).unwrap();
        assert!(!cmp_res["diffs"].as_array().unwrap().is_empty());

        let blame_res = reg.execute(&mut s, ids::GIT_BLAME, json!({})).unwrap();
        assert!(!blame_res["lines"].as_array().unwrap().is_empty());

        // 충돌 해결 커맨드 확인
        if let Some(tab) = s.current_tab_mut() {
            let len = tab.buffer.len_bytes();
            tab.buffer.delete(0..len).unwrap();
            tab.buffer
                .insert(0, "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> feat\n")
                .unwrap();
        }
        reg.execute(&mut s, ids::GIT_RESOLVE_CONFLICT, json!({ "blockIndex": 0, "choice": "incoming" }))
            .unwrap();
        assert_eq!(s.current_tab().unwrap().buffer.to_full_string().unwrap(), "b\n");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
