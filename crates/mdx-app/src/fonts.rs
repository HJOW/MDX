//! 폰트 로딩, 경량 시스템 글꼴 탐색 및 테마 적용 (PLAN.md 1.12, 1.13, Phase 13 / HISTORY.md D-12, D-18).
//!
//! - 512MB 메모리 상한을 지키기 위해 전체 시스템 폰트 파일 바이트를 미리 읽지 않고,
//!   레지스트리(Windows) / `fc-list`·폴더 메타데이터(Linux)에서 글꼴 패밀리명과 파일 경로만 가볍게 스캔한다.
//! - 사용자가 설정 창에서 기본 글꼴을 선택하면 해당 글꼴 파일 1개만 온디맨드로 읽어
//!   `Monospace` / `Proportional` 최우선으로 등록하고, 나머지 누락 글리프는 `SystemFontProvider` 로 폴백한다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui;
use egui::epaint::text::{FontData, FontDefinitions, FontFamily};
use mdx_core::theme::{Color, Theme, ThemeKind};

/// 사용자에게 선택지로 제시할 글꼴 메타데이터 (파일 바이트는 선택 시에만 로드)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontCandidate {
    /// 화면에 표시하고 `config.toml` 에 저장할 글꼴 패밀리 이름
    pub family: String,
    /// 글꼴 파일 경로 (`.ttf` / `.otf` / `.ttc`)
    pub path: PathBuf,
    /// TrueType Collection(`.ttc`) 내부 페이스 인덱스
    pub ttc_index: u32,
    /// 글꼴 메타데이터 또는 패밀리 이름으로 확인한 고정폭 여부
    pub monospace: bool,
}

/// 최초 실행에서 자동 선택할 대표 고정폭 글꼴 우선순위.
const FIRST_RUN_FONT_PRIORITY: &[&str] = &["D2Coding", "NanumGothicCoding", "Consolas"];

/// 글꼴명으로 고정폭 계열인지 보수적으로 판정한다. (OS 메타데이터가 없는 폴더 폴백용)
fn is_monospace_family(family: &str) -> bool {
    let normalized = family
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>();
    [
        "mono",
        "code",
        "coding",
        "courier",
        "fixed",
        "terminal",
        "console",
        "inconsolata",
        "fira",
        "hack",
        "jetbrains",
        "iosevka",
    ]
    .iter()
    .any(|marker| normalized.contains(marker))
}

/// 최초 실행의 글꼴 선택 결과.
///
/// 바깥 `Option` 은 자동 선택을 적용하지 않음(`None`)과 최초 실행 처리함(`Some`)을 구분한다.
/// 안쪽 `Option` 은 설치 글꼴을 선택(`Some`)했는지 시스템 기본값을 유지(`None`)할지 나타낸다.
pub fn choose_initial_font_family(
    first_run: bool,
    locale: Option<&str>,
    existing_family: Option<&str>,
    available_fonts: &[FontCandidate],
) -> Option<Option<String>> {
    if !first_run
        || existing_family.is_some_and(|family| !family.trim().is_empty())
        || !locale.is_some_and(|value| {
            let lower = value.to_ascii_lowercase();
            lower.starts_with("ko") || lower.starts_with("en")
        })
    {
        return None;
    }

    // D2Coding > NanumGothicCoding > Consolas 순서를 후보 목록의 정렬과 독립적으로 유지한다.
    for preferred in FIRST_RUN_FONT_PRIORITY {
        if let Some(candidate) = available_fonts
            .iter()
            .find(|candidate| candidate.family.eq_ignore_ascii_case(preferred))
        {
            return Some(Some(candidate.family.clone()));
        }
    }

    // 명시 글꼴이 모두 없으면 OS 가 고정폭으로 표시한 후보나 고정폭 계열 이름을 사용한다.
    Some(
        available_fonts
            .iter()
            .find(|candidate| candidate.monospace || is_monospace_family(&candidate.family))
            .map(|candidate| candidate.family.clone()),
    )
}

/// 시스템 폰트 폴더와 번들/사용자 `fonts/` 폴더에서 사용 가능한 글꼴 목록을 경량 스캔한다. (PLAN.md 13.3)
pub fn discover_available_fonts(
    bundled_fonts_dir: Option<&Path>,
    user_fonts_dir: Option<&Path>,
) -> Vec<FontCandidate> {
    // (소문자 패밀리 키 -> (우선순위 점수, FontCandidate))
    // 점수가 낮을수록 Regular(기본체) 에 가까워 대표 파일로 우선 채택된다
    let mut map: HashMap<String, (u8, FontCandidate)> = HashMap::new();

    // 1) OS 설치 시스템 글꼴 메타데이터 수집
    collect_system_fonts(&mut map);

    // 2) 번들/사용자 fonts/ 폴더의 글꼴 수집 (사용자 지정 폴더는 높은 우선순위 0)
    for dir in [bundled_fonts_dir, user_fonts_dir].into_iter().flatten() {
        collect_dir_fonts(dir, &mut map, 0);
    }

    let mut list: Vec<FontCandidate> = map.into_values().map(|(_, c)| c).collect();
    list.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()).then(a.family.cmp(&b.family)));
    list
}

/// 글꼴 설정을 `egui::Context` 에 적용한다. (재시작 없이 런타임 즉시 교체 지원)
///
/// 지정한 `preferred_family` 를 찾지 못하면 경고 메시지를 반환하고 기본 폴백 체인을 적용한다.
pub fn configure_fonts(
    ctx: &egui::Context,
    bundled_fonts_dir: Option<&Path>,
    user_fonts_dir: Option<&Path>,
    preferred_family: Option<&str>,
    available_fonts: Option<&[FontCandidate]>,
) -> Option<String> {
    let mut defs = FontDefinitions::default();
    let mut warning: Option<String> = None;

    let preferred = preferred_family.map(str::trim).filter(|s| !s.is_empty());
    let mut custom_primary_loaded = false;

    if let Some(wanted) = preferred {
        let candidate = find_matching_font(wanted, bundled_fonts_dir, user_fonts_dir, available_fonts);
        if let Some(cand) = candidate {
            match std::fs::read(&cand.path) {
                Ok(bytes) => {
                    let mut data = FontData::from_owned(bytes);
                    data.index = cand.ttc_index;
                    let key = "mdx_user_primary".to_string();
                    defs.font_data.insert(key.clone(), Arc::new(data));
                    defs.families.entry(FontFamily::Monospace).or_default().insert(0, key.clone());
                    defs.families.entry(FontFamily::Proportional).or_default().insert(0, key);
                    custom_primary_loaded = true;
                }
                Err(e) => {
                    warning = Some(format!("글꼴 파일 읽기 실패 ({}): {e}", cand.path.display()));
                }
            }
        } else {
            warning = Some(format!("지정한 글꼴 '{wanted}' 을(를) 찾지 못해 시스템 기본값을 사용합니다."));
        }
    }

    // 사용자 지정 기본 글꼴이 없을 때 Windows 는 가벼운 고정폭 Consolas 를 Monospace 최우선으로 사용
    #[cfg(windows)]
    if !custom_primary_loaded
        && let Some(win_dir) = std::env::var_os("WINDIR")
    {
        let consola = Path::new(&win_dir).join("Fonts").join("consola.ttf");
        if let Ok(bytes) = std::fs::read(&consola) {
            let key = "mdx_consola".to_string();
            defs.font_data.insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            defs.families.entry(FontFamily::Monospace).or_default().insert(0, key);
        }
    }
    #[cfg(not(windows))]
    let _ = custom_primary_loaded;

    // 번들/사용자 fonts/ 폴더의 보조 OFL 폰트는 폴백 체인에 추가한다
    for dir in [bundled_fonts_dir, user_fonts_dir].into_iter().flatten() {
        append_custom_fonts_in_dir(&mut defs, dir);
    }

    ctx.set_fonts(defs);
    warning
}

/// 이름 또는 파일 경로로 일치하는 `FontCandidate` 를 찾는다.
fn find_matching_font(
    wanted: &str,
    bundled_fonts_dir: Option<&Path>,
    user_fonts_dir: Option<&Path>,
    available_fonts: Option<&[FontCandidate]>,
) -> Option<FontCandidate> {
    // 직접 글꼴 파일 경로가 들어온 경우 우선 처리
    let direct_path = Path::new(wanted);
    if direct_path.is_file() && is_supported_font_ext(direct_path) {
        return Some(FontCandidate {
            family: direct_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(wanted)
                .to_string(),
            path: direct_path.to_path_buf(),
            ttc_index: 0,
            monospace: is_monospace_family(wanted),
        });
    }

    let owned_list;
    let list: &[FontCandidate] = match available_fonts {
        Some(slice) => slice,
        None => {
            owned_list = discover_available_fonts(bundled_fonts_dir, user_fonts_dir);
            &owned_list
        }
    };

    // 1) 대소문자 무시 완전 일치
    if let Some(found) = list.iter().find(|c| c.family.eq_ignore_ascii_case(wanted)) {
        return Some(found.clone());
    }
    // 2) 부분 일치 폴백
    let lower = wanted.to_lowercase();
    list.iter().find(|c| c.family.to_lowercase().contains(&lower)).cloned()
}

/// 지원 글꼴 확장자(`.ttf` / `.otf` / `.ttc`)인지 확인한다.
fn is_supported_font_ext(path: &Path) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    matches!(ext.as_str(), "ttf" | "otf" | "ttc")
}

/// 후보 맵에 우선순위를 비교해 대표 글꼴 항목을 삽입한다.
fn insert_candidate(map: &mut HashMap<String, (u8, FontCandidate)>, rank: u8, cand: FontCandidate) {
    let key = cand.family.trim().to_lowercase();
    if key.is_empty() {
        return;
    }
    match map.get(&key) {
        Some((existing_rank, _)) if *existing_rank <= rank => {}
        _ => {
            map.insert(key, (rank, cand));
        }
    }
}

/// Windows 레지스트리 글꼴 표시 이름에서 `(TrueType)` 꼬리표와 스타일 변형 접미사를 분리해
/// `(정규화된 패밀리 이름, 스타일 우선순위 점수)` 를 반환한다. (점수 1 = Regular 기본체)
pub fn normalize_font_registry_name(raw_name: &str) -> (String, u8) {
    let mut name = raw_name.trim().to_string();
    // "(TrueType)", "(OpenType)", "(All res)" 등 괄호 꼬리표 제거
    for suffix in ["(TrueType)", "(OpenType)", "(All res)", "(VGA res)"] {
        if let Some(stripped) = name.strip_suffix(suffix) {
            name = stripped.trim().to_string();
        }
    }
    let lower = name.to_ascii_lowercase();
    // 스타일 변형 접미사를 판별해 Regular 기본체가 우선 선택되도록 점수 부여
    let style_suffixes: &[(&str, u8)] = &[
        (" bold italic", 5),
        (" bold oblique", 5),
        (" semibold italic", 5),
        (" light italic", 5),
        (" medium italic", 5),
        (" italic", 4),
        (" oblique", 4),
        (" bold", 3),
        (" semibold", 3),
        (" extrabold", 4),
        (" black", 4),
        (" light", 3),
        (" semilight", 3),
        (" extralight", 4),
        (" thin", 4),
        (" medium", 2),
        (" regular", 1),
    ];
    for (sfx, rank) in style_suffixes {
        if lower.ends_with(sfx) {
            let trimmed_len = name.len() - sfx.len();
            let base = name[..trimmed_len].trim();
            if !base.is_empty() {
                return (base.to_string(), *rank);
            }
        }
    }
    (name, 1)
}

/// 지정 폴더의 `.ttf` / `.otf` / `.ttc` 파일 목록을 스캔해 후보 맵에 추가한다.
fn collect_dir_fonts(dir: &Path, map: &mut HashMap<String, (u8, FontCandidate)>, base_rank: u8) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // 폴더 내 글꼴 파일 순회 (하위 폴더 1단계까지)
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let Ok(sub_entries) = std::fs::read_dir(&path) else { continue };
            for sub in sub_entries.flatten() {
                let sp = sub.path();
                if sp.is_file() && is_supported_font_ext(&sp) {
                    add_file_stem_candidate(&sp, map, base_rank);
                }
            }
            continue;
        }
        if path.is_file() && is_supported_font_ext(&path) {
            add_file_stem_candidate(&path, map, base_rank);
        }
    }
}

/// 파일 이름(확장자 제외)을 글꼴 패밀리 후보로 등록한다.
fn add_file_stem_candidate(path: &Path, map: &mut HashMap<String, (u8, FontCandidate)>, base_rank: u8) {
    let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else { return };
    let cleaned = stem.replace(['_', '-'], " ");
    let (family, style_rank) = normalize_font_registry_name(&cleaned);
    let monospace = is_monospace_family(&family);
    insert_candidate(
        map,
        base_rank.saturating_add(style_rank),
        FontCandidate {
            family,
            path: path.to_path_buf(),
            ttc_index: 0,
            monospace,
        },
    );
}

/// Windows 레지스트리(HKLM + HKCU Fonts)에서 시스템 글꼴 메타데이터를 0바이트 파일 읽기로 수집한다.
#[cfg(windows)]
fn collect_system_fonts(map: &mut HashMap<String, (u8, FontCandidate)>) {
    use std::os::windows::ffi::OsStrExt;

    /// Windows 레지스트리 루트 핸들 상수
    const HKEY_CURRENT_USER: usize = 0x8000_0001;
    const HKEY_LOCAL_MACHINE: usize = 0x8000_0002;
    /// 읽기 전용 레지스트리 접근 권한 (`KEY_READ`)
    const KEY_READ: u32 = 0x0002_0019;
    /// 문자열 값 타입 (`REG_SZ`)
    const REG_SZ: u32 = 1;
    /// 열거 종료 코드 (`ERROR_NO_MORE_ITEMS`)
    const ERROR_NO_MORE_ITEMS: u32 = 259;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegOpenKeyExW(
            h_key: usize,
            lp_sub_key: *const u16,
            ul_options: u32,
            sam_desired: u32,
            phk_result: *mut usize,
        ) -> u32;
        fn RegEnumValueW(
            h_key: usize,
            dw_index: u32,
            lp_value_name: *mut u16,
            lpcch_value_name: *mut u32,
            lp_reserved: *mut u32,
            lp_type: *mut u32,
            lp_data: *mut u8,
            lpcb_data: *mut u32,
        ) -> u32;
        fn RegCloseKey(h_key: usize) -> u32;
    }

    let win_fonts_dir = std::env::var_os("WINDIR")
        .map(|w| PathBuf::from(w).join("Fonts"))
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows\Fonts"));
    let subkey: Vec<u16> = std::ffi::OsStr::new(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // 시스템(HKLM) 및 현재 사용자(HKCU) 폰트 레지스트리 키를 순차 열거한다
    for root in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let mut hkey: usize = 0;
        // SAFETY: NULL 종료 UTF-16 서브키로 읽기 전용 레지스트리 키 열기
        let status = unsafe { RegOpenKeyExW(root, subkey.as_ptr(), 0, KEY_READ, &mut hkey) };
        if status != 0 {
            continue;
        }
        let mut index = 0u32;
        let mut name_buf = vec![0u16; 512];
        let mut data_buf = vec![0u8; 1024];

        // 등록된 모든 폰트 값(이름 -> 파일 경로)을 순회
        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut val_type = 0u32;
            // SAFETY: 버퍼 크기와 유효한 열린 레지스트리 핸들을 전달한다.
            let res = unsafe {
                RegEnumValueW(
                    hkey,
                    index,
                    name_buf.as_mut_ptr(),
                    &mut name_len,
                    std::ptr::null_mut(),
                    &mut val_type,
                    data_buf.as_mut_ptr(),
                    &mut data_len,
                )
            };
            if res == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if res != 0 || val_type != REG_SZ || data_len < 2 {
                continue;
            }

            let raw_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let u16_count = (data_len as usize) / 2;
            let mut wide_data = Vec::with_capacity(u16_count);
            let (chunks, _) = data_buf[..u16_count * 2].as_chunks::<2>();
            for &[lo, hi] in chunks {
                let code = u16::from_le_bytes([lo, hi]);
                if code == 0 {
                    break;
                }
                wide_data.push(code);
            }
            let file_str = String::from_utf16_lossy(&wide_data);
            let file_path = {
                let p = PathBuf::from(file_str.trim());
                if p.is_absolute() { p } else { win_fonts_dir.join(p) }
            };
            if !is_supported_font_ext(&file_path) || !file_path.is_file() {
                continue;
            }

            // "Gulim & GulimChe & Dotum & DotumChe (TrueType)" 같은 TTC 다중 페이스 처리
            let (base_cleaned, base_rank) = normalize_font_registry_name(&raw_name);
            let parts: Vec<&str> = base_cleaned.split('&').map(str::trim).filter(|s| !s.is_empty()).collect();
            for (face_idx, part) in parts.iter().enumerate() {
                let (family, rank) = normalize_font_registry_name(part);
                let monospace = is_monospace_family(&family);
                insert_candidate(
                    map,
                    base_rank.max(rank),
                    FontCandidate {
                        family,
                        path: file_path.clone(),
                        ttc_index: face_idx as u32,
                        monospace,
                    },
                );
            }
        }
        // SAFETY: 열린 레지스트리 핸들 정리
        unsafe {
            RegCloseKey(hkey);
        }
    }
}

/// Linux / Unix: `fc-list` 출력으로 시스템 글꼴 패밀리·경로·인덱스를 경량 수집하고, 실패 시 표준 폰트 폴더를 스캔한다.
#[cfg(not(windows))]
fn collect_system_fonts(map: &mut HashMap<String, (u8, FontCandidate)>) {
    if let Ok(out) = std::process::Command::new("fc-list")
        .args(["--format=%{family[0]}\t%{file}\t%{index}\t%{style[0]}\t%{spacing}\n"])
        .output()
        && out.status.success()
    {
        let stdout = String::from_utf8_lossy(&out.stdout);
        // fc-list 의 각 줄(패밀리, 파일 경로, 인덱스, 스타일)을 파싱
        for line in stdout.lines() {
            let mut cols = line.split('\t');
            let Some(family) = cols.next().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(file) = cols.next().map(str::trim).filter(|s| !s.is_empty()) else {
                continue;
            };
            let ttc_index = cols.next().and_then(|s| s.trim().parse::<u32>().ok()).unwrap_or(0);
            let style = cols.next().unwrap_or("").trim().to_ascii_lowercase();
            let spacing = cols.next().and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(0);
            let path = PathBuf::from(file);
            if !is_supported_font_ext(&path) || !path.is_file() {
                continue;
            }
            let rank = if style.is_empty() || style == "regular" || style == "book" || style == "normal" {
                1
            } else if style.contains("medium") {
                2
            } else if style.contains("bold") || style.contains("italic") {
                4
            } else {
                3
            };
            insert_candidate(
                map,
                rank,
                FontCandidate {
                    family: family.to_string(),
                    path,
                    ttc_index,
                    monospace: spacing == 100,
                },
            );
        }
        if !map.is_empty() {
            return;
        }
    }

    // fc-list 미설치 시 표준 폰트 디렉터리 스캔 폴백
    let mut dirs = vec![PathBuf::from("/usr/share/fonts"), PathBuf::from("/usr/local/share/fonts")];
    if let Some(home) = std::env::var_os("HOME") {
        let h = PathBuf::from(home);
        dirs.push(h.join(".local/share/fonts"));
        dirs.push(h.join(".fonts"));
    }
    for dir in dirs {
        collect_dir_fonts(&dir, map, 1);
    }
}

/// 지정 폴더의 `.ttf` / `.otf` / `.ttc` 폰트 파일을 폴백 체인에 추가한다.
fn append_custom_fonts_in_dir(defs: &mut FontDefinitions, dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    // 폴더 내 폰트 파일을 순회해 폴백 등록
    for entry in entries.flatten() {
        let path = entry.path();
        if !is_supported_font_ext(&path) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(&path) {
            let name = format!(
                "mdx_custom_{}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("font")
            );
            defs.font_data.insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
            defs.families.entry(FontFamily::Monospace).or_default().push(name.clone());
            defs.families.entry(FontFamily::Proportional).or_default().push(name);
        }
    }
}

/// `mdx_core::theme::Color` 를 `egui::Color32` 로 변환한다.
pub fn to_color32(c: Color) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

/// 선택한 MDX 테마를 egui `Visuals` 에 반영한다.
pub fn apply_egui_theme(ctx: &egui::Context, theme: &Theme, font_size: f32) {
    let mut visuals = match theme.kind {
        ThemeKind::Light => egui::Visuals::light(),
        ThemeKind::Dark => egui::Visuals::dark(),
    };
    let bg = to_color32(theme.ui.background);
    let panel = to_color32(theme.ui.panel_background);
    let fg = to_color32(theme.ui.foreground);
    let accent = to_color32(theme.ui.accent);
    let border = to_color32(theme.ui.border);
    let selection = to_color32(theme.ui.selection);
    let current_line = to_color32(theme.ui.current_line);
    let inactive_bg = to_color32(theme.ui.tab_inactive_background);
    let hovered_bg = to_color32(theme.ui.status_bar_background);

    visuals.panel_fill = panel;
    visuals.window_fill = panel;
    visuals.window_stroke = egui::Stroke::new(1.0, border);
    visuals.extreme_bg_color = bg;
    visuals.faint_bg_color = current_line;
    visuals.selection.bg_fill = selection;
    visuals.selection.stroke = egui::Stroke::new(1.0, accent);

    visuals.widgets.noninteractive.bg_fill = panel;
    visuals.widgets.noninteractive.weak_bg_fill = panel;
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, fg);
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, border);

    visuals.widgets.inactive.bg_fill = inactive_bg;
    visuals.widgets.inactive.weak_bg_fill = inactive_bg;
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, fg);
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, border);

    visuals.widgets.hovered.bg_fill = hovered_bg;
    visuals.widgets.hovered.weak_bg_fill = hovered_bg;
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.5, fg);
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, accent);

    visuals.widgets.active.bg_fill = selection;
    visuals.widgets.active.weak_bg_fill = selection;
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.5, fg);
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0, accent);

    visuals.widgets.open.bg_fill = hovered_bg;
    visuals.widgets.open.weak_bg_fill = hovered_bg;
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0, fg);
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0, accent);

    visuals.hyperlink_color = to_color32(theme.syntax.link);

    let mut style = (*ctx.global_style()).clone();
    style.visuals = visuals;
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::monospace(font_size.clamp(9.0, 36.0)),
    );
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::proportional((font_size * 0.95).clamp(10.0, 28.0)),
    );
    ctx.set_global_style(Arc::new(style));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 테스트용 글꼴 후보를 파일 바이트 없이 만든다.
    fn candidate(family: &str, monospace: bool) -> FontCandidate {
        FontCandidate {
            family: family.into(),
            path: PathBuf::from(format!("{family}.ttf")),
            ttc_index: 0,
            monospace,
        }
    }

    #[test]
    fn normalizes_registry_font_names_and_ranks_regular_first() {
        assert_eq!(normalize_font_registry_name("Consolas (TrueType)"), ("Consolas".into(), 1));
        assert_eq!(normalize_font_registry_name("Consolas Bold (TrueType)"), ("Consolas".into(), 3));
        assert_eq!(
            normalize_font_registry_name("Consolas Bold Italic (TrueType)"),
            ("Consolas".into(), 5)
        );
        assert_eq!(
            normalize_font_registry_name("Malgun Gothic Regular (TrueType)"),
            ("Malgun Gothic".into(), 1)
        );
    }

    #[test]
    fn discovers_system_fonts_without_loading_bytes() {
        let fonts = discover_available_fonts(None, None);
        #[cfg(windows)]
        assert!(!fonts.is_empty(), "Windows 시스템 글꼴 목록이 1개 이상 발견되어야 함");
        let _ = fonts;
    }

    #[test]
    fn first_run_prefers_d2coding_then_nanum_then_consolas() {
        let all = [
            candidate("Consolas", true),
            candidate("NanumGothicCoding", true),
            candidate("D2Coding", true),
        ];
        assert_eq!(
            choose_initial_font_family(true, Some("ko-KR"), None, &all),
            Some(Some("D2Coding".into()))
        );
        assert_eq!(
            choose_initial_font_family(true, Some("en-US"), None, &all[0..2]),
            Some(Some("NanumGothicCoding".into()))
        );
        assert_eq!(
            choose_initial_font_family(true, Some("en-US"), None, &all[..1]),
            Some(Some("Consolas".into()))
        );
    }

    #[test]
    fn first_run_falls_back_to_monospace_then_system_default() {
        let mono = [candidate("Arial", false), candidate("DejaVu Sans Mono", true)];
        assert_eq!(
            choose_initial_font_family(true, Some("ko-KR"), None, &mono),
            Some(Some("DejaVu Sans Mono".into()))
        );

        let proportional = [candidate("Arial", false), candidate("Noto Sans", false)];
        assert_eq!(
            choose_initial_font_family(true, Some("en-GB"), None, &proportional),
            Some(None)
        );
    }

    #[test]
    fn first_run_selection_preserves_existing_settings_and_unsupported_locales() {
        let fonts = [candidate("D2Coding", true)];
        assert_eq!(
            choose_initial_font_family(false, Some("ko-KR"), Some("Custom"), &fonts),
            None
        );
        assert_eq!(
            choose_initial_font_family(true, Some("ko-KR"), Some("Custom"), &fonts),
            None
        );
        assert_eq!(
            choose_initial_font_family(true, Some("ja-JP"), None, &fonts),
            None
        );
    }
}
