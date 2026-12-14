//! Windows 전용 파일 기본 프로그램 등록·해제·상태 조회 모듈 (PLAN.md Phase 14, 17.4 / HISTORY.md D-19).
//!
//! - 관리자 권한 상승(UAC) 없이 휴대용/일반 배포판 모두에서 동작하도록 현재 사용자 레지스트리
//!   (`HKEY_CURRENT_USER\Software\Classes` 및 `RegisteredApplications`) 에 표준 ProgId 와 앱 정보를 등록한다.
//! - 언어 하나가 ProgId 하나를 가진다. Markdown 은 기존 `MDX.Markdown`, 나머지는 `MDX.Source.<언어 ID>`.
//! - 이미 다른 프로그램과 연결된 확장자는 `.ext` 기본값을 쓰지 않고 후보(`OpenWithProgids`,
//!   `Capabilities`)로만 등록한다.
//! - Windows 10/11 의 `UserChoice` 해시 보호 정책을 우회하지 않으며, 확정이 필요하면
//!   `ms-settings:defaultapps` 공식 설정 페이지를 열어 사용자가 고르도록 안내한다.

use core::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use mdx_core::language;

use crate::assoc::{self, AssocOs, AssocState, AssocStatus};

/// `HKEY_CLASSES_ROOT` 루트 핸들 (시스템과 사용자 연결의 병합 보기)
const HKEY_CLASSES_ROOT: usize = 0x8000_0000;
/// `HKEY_CURRENT_USER` 루트 핸들
const HKEY_CURRENT_USER: usize = 0x8000_0001;

/// 레지스트리 읽기/쓰기 권한 상수
const KEY_READ: u32 = 0x0002_0019;
const KEY_WRITE: u32 = 0x0002_0006;
const KEY_SET_VALUE: u32 = 0x0000_0002;

/// 레지스트리 문자열 값 타입 (`REG_SZ`, `REG_EXPAND_SZ`)
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;

/// 탐색기 파일 연결 변경 통지 상수 (`SHCNE_ASSOCCHANGED`, `SHCNF_IDLIST`)
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const SHCNF_IDLIST: u32 = 0x0000_0000;

/// `ShellExecuteW` 일반 표시 상수 (`SW_SHOWNORMAL`)
const SW_SHOWNORMAL: i32 = 1;

/// MDX 의 Markdown ProgId 이름
pub const MDX_MD_PROG_ID: &str = "MDX.Markdown";

/// MDX ProgId 접두사
const MDX_PROG_ID_PREFIX: &str = "mdx.";

/// Windows 가 「연결 프로그램」에서 실행 파일을 직접 고른 경우에 기록하는 ProgId
const APPLICATION_PROG_ID: &str = r"Applications\mdx.exe";

/// MDX 가 `RegisteredApplications` 에 등록한 이름으로 바로 여는 기본 앱 설정 URI
const DEFAULT_APPS_URI: &str = "ms-settings:defaultapps?registeredAppUser=MDX";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegCreateKeyExW(
        h_key: usize,
        lp_sub_key: *const u16,
        reserved: u32,
        lp_class: *const u16,
        dw_options: u32,
        sam_desired: u32,
        lp_security_attributes: *const c_void,
        phk_result: *mut usize,
        lpdw_disposition: *mut u32,
    ) -> u32;
    fn RegOpenKeyExW(
        h_key: usize,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut usize,
    ) -> u32;
    fn RegSetValueExW(
        h_key: usize,
        lp_value_name: *const u16,
        reserved: u32,
        dw_type: u32,
        lp_data: *const u8,
        cb_data: u32,
    ) -> u32;
    fn RegQueryValueExW(
        h_key: usize,
        lp_value_name: *const u16,
        lp_reserved: *mut u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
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
    fn RegDeleteValueW(h_key: usize, lp_value_name: *const u16) -> u32;
    fn RegDeleteTreeW(h_key: usize, lp_sub_key: *const u16) -> u32;
    fn RegCloseKey(h_key: usize) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const c_void, dw_item2: *const c_void);
    fn ShellExecuteW(
        hwnd: usize,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> usize;
}

/// 등록에 사용하는 레지스트리 위치 묶음 (단위 테스트는 격리된 하위 키를 사용한다)
struct RegScope {
    /// 쓰기 대상 `HKCU\{prefix}`
    prefix: String,
    /// 기존 연결을 읽는 루트 핸들
    system_root: usize,
    /// 기존 연결 `.ext` 키의 부모 경로 (빈 문자열이면 루트 바로 아래)
    system_classes: String,
    /// 사용자가 확정한 기본 앱(`UserChoice`)이 있는 `HKCU` 경로
    file_exts: String,
}

impl RegScope {
    /// 실제 사용자 레지스트리
    fn production() -> Self {
        RegScope {
            prefix: "Software".into(),
            system_root: HKEY_CLASSES_ROOT,
            system_classes: String::new(),
            file_exts: r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts".into(),
        }
    }

    /// `HKCU\{root}` 아래에 모두 격리한 테스트용 위치
    #[cfg(test)]
    fn isolated(root: &str) -> Self {
        RegScope {
            prefix: root.into(),
            system_root: HKEY_CURRENT_USER,
            system_classes: format!(r"{root}\SystemClasses"),
            file_exts: format!(r"{root}\FileExts"),
        }
    }

    /// 쓰기 대상 `Classes\{name}` 키 경로
    fn class_key(&self, name: &str) -> String {
        format!(r"{}\Classes\{name}", self.prefix)
    }

    /// `Capabilities` 키 경로
    fn capabilities_key(&self) -> String {
        format!(r"{}\MDX\Capabilities", self.prefix)
    }

    /// `RegisteredApplications` 키 경로
    fn registered_apps_key(&self) -> String {
        format!(r"{}\RegisteredApplications", self.prefix)
    }

    /// 사용자가 Windows 에서 확정한 기본 앱 ProgId. 최신 `UserChoiceLatest` 를 먼저 본다.
    fn user_choice(&self, ext: &str) -> Option<String> {
        let base = format!(r"{}\.{ext}", self.file_exts);
        [r"UserChoiceLatest\ProgId", "UserChoice"]
            .iter()
            .find_map(|sub| read_reg_sz(HKEY_CURRENT_USER, &format!(r"{base}\{sub}"), Some("ProgId")))
            .filter(|p| !p.trim().is_empty())
    }

    /// 기존 연결 영역의 `.ext` 키 경로
    fn system_ext_key(&self, ext: &str) -> String {
        if self.system_classes.is_empty() {
            format!(".{ext}")
        } else {
            format!(r"{}\.{ext}", self.system_classes)
        }
    }
}

/// ProgId 가 MDX 의 것인지 판정한다.
fn is_mdx_prog_id(prog_id: &str) -> bool {
    prog_id.eq_ignore_ascii_case(APPLICATION_PROG_ID)
        || prog_id.to_ascii_lowercase().starts_with(MDX_PROG_ID_PREFIX)
}

/// 언어 ID 에 대응하는 ProgId
fn prog_id_for(language_id: &str) -> String {
    if language_id == language::MARKDOWN {
        MDX_MD_PROG_ID.to_string()
    } else {
        format!("MDX.Source.{language_id}")
    }
}

/// 언어의 모든 등록 가능 확장자를 현재 사용자(`HKCU`)에 등록한다.
pub fn register_language_association(language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    let scope = RegScope::production();
    register_under(&scope, language_id, exe_path)?;
    notify_shell_assoc_changed();
    query_under(&scope, language_id, exe_path)
}

/// 언어의 MDX 연결 등록을 현재 사용자(`HKCU`)에서 제거한다.
pub fn unregister_language_association(language_id: &str) -> Result<(), String> {
    unregister_under(&RegScope::production(), language_id)?;
    notify_shell_assoc_changed();
    Ok(())
}

/// 언어의 등록 상태를 조회한다.
pub fn query_language_association(language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    query_under(&RegScope::production(), language_id, exe_path)
}

/// Windows 공식 「기본 앱」 설정의 MDX 페이지를 연다. 지원하지 않는 버전은 기본 앱 첫 화면이 열린다.
pub fn open_default_apps_settings() -> Result<(), String> {
    let op = to_wide("open");
    let target = to_wide(DEFAULT_APPS_URI);
    // SAFETY: NULL 종료 UTF-16 문자열로 공식 Windows 설정 URI 실행
    let res = unsafe {
        ShellExecuteW(
            0,
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if res <= 32 {
        return Err(format!("Windows 기본 앱 설정 열기 실패 (코드 {res})"));
    }
    Ok(())
}

/// 확장자에 이미 다른 프로그램의 연결이 있는지 확인한다.
fn has_foreign_association(scope: &RegScope, ext: &str) -> bool {
    if scope.user_choice(ext).is_some_and(|p| !is_mdx_prog_id(&p)) {
        return true;
    }
    let locations = [
        (scope.system_root, scope.system_ext_key(ext)),
        (HKEY_CURRENT_USER, scope.class_key(&format!(".{ext}"))),
    ];
    locations.iter().any(|(root, key)| {
        let foreign_default = read_reg_sz(*root, key, None)
            .is_some_and(|v| !v.trim().is_empty() && !is_mdx_prog_id(&v));
        foreign_default
            || enum_value_names(*root, &format!(r"{key}\OpenWithProgids"))
                .iter()
                .any(|name| !name.is_empty() && !is_mdx_prog_id(name))
    })
}

/// 확장자를 열 때 MDX 가 실행되는 상태인지 확인한다.
fn is_effective_default(scope: &RegScope, ext: &str) -> bool {
    if let Some(choice) = scope.user_choice(ext) {
        return is_mdx_prog_id(&choice);
    }
    read_reg_sz(scope.system_root, &scope.system_ext_key(ext), None)
        .or_else(|| read_reg_sz(HKEY_CURRENT_USER, &scope.class_key(&format!(".{ext}")), None))
        .is_some_and(|v| is_mdx_prog_id(&v))
}

/// 지정 위치에 언어의 ProgId, 앱 정보, 확장자 연결을 기록한다.
fn register_under(scope: &RegScope, language_id: &str, exe_path: &Path) -> Result<(), String> {
    let lang = assoc::ensure_registrable(AssocOs::Windows, language_id)?;
    let exe_str = exe_path.to_string_lossy();
    let open_cmd = expected_open_command(exe_path);
    let default_icon = format!("\"{exe_str}\",0");
    let prog_id = prog_id_for(lang.id);
    let type_name = if lang.id == language::MARKDOWN {
        "Markdown Document".to_string()
    } else {
        format!("{} Source File", lang.display_name)
    };

    // 1) ProgId: HKCU\{prefix}\Classes\{ProgId}
    let prog_key = scope.class_key(&prog_id);
    write_reg_sz(HKEY_CURRENT_USER, &prog_key, None, &type_name)?;
    write_reg_sz(HKEY_CURRENT_USER, &format!(r"{prog_key}\DefaultIcon"), None, &default_icon)?;
    write_reg_sz(HKEY_CURRENT_USER, &format!(r"{prog_key}\shell\open\command"), None, &open_cmd)?;

    // 2) Applications\mdx.exe 등록
    let app_key = scope.class_key(APPLICATION_PROG_ID);
    write_reg_sz(HKEY_CURRENT_USER, &app_key, Some("FriendlyAppName"), "MDX")?;
    write_reg_sz(HKEY_CURRENT_USER, &format!(r"{app_key}\shell\open\command"), None, &open_cmd)?;

    // 3) Windows 10/11 기본 앱(RegisteredApplications / Capabilities) 등록
    let caps = scope.capabilities_key();
    write_reg_sz(HKEY_CURRENT_USER, &caps, Some("ApplicationName"), "MDX")?;
    write_reg_sz(HKEY_CURRENT_USER, &caps, Some("ApplicationDescription"), "MDX Text & Markdown Editor")?;
    write_reg_sz(HKEY_CURRENT_USER, &scope.registered_apps_key(), Some("MDX"), &caps)?;

    // 4) 확장자별 연결. 기존 연결이 있으면 `.ext` 기본값을 건드리지 않는다.
    for ext in &lang.extensions {
        let dotted = format!(".{ext}");
        let ext_key = scope.class_key(&dotted);
        if !has_foreign_association(scope, ext) {
            write_reg_sz(HKEY_CURRENT_USER, &ext_key, None, &prog_id)?;
        }
        write_reg_sz(HKEY_CURRENT_USER, &format!(r"{ext_key}\OpenWithProgids"), Some(&prog_id), "")?;
        write_reg_sz(HKEY_CURRENT_USER, &format!(r"{app_key}\SupportedTypes"), Some(&dotted), "")?;
        write_reg_sz(HKEY_CURRENT_USER, &format!(r"{caps}\FileAssociations"), Some(&dotted), &prog_id)?;
    }
    Ok(())
}

/// 지정 위치에서 언어 하나의 MDX 연결만 제거하고, 남은 언어가 없으면 공용 키도 제거한다.
fn unregister_under(scope: &RegScope, language_id: &str) -> Result<(), String> {
    let lang = assoc::ensure_registrable(AssocOs::Windows, language_id)?;
    let prog_id = prog_id_for(lang.id);
    let app_key = scope.class_key(APPLICATION_PROG_ID);
    let caps = scope.capabilities_key();

    delete_reg_tree(HKEY_CURRENT_USER, &scope.class_key(&prog_id));
    for ext in &lang.extensions {
        let dotted = format!(".{ext}");
        let ext_key = scope.class_key(&dotted);
        delete_reg_value(HKEY_CURRENT_USER, &format!(r"{ext_key}\OpenWithProgids"), &prog_id);
        if read_reg_sz(HKEY_CURRENT_USER, &ext_key, None).is_some_and(|v| v.eq_ignore_ascii_case(&prog_id)) {
            delete_reg_value(HKEY_CURRENT_USER, &ext_key, "");
        }
        delete_reg_value(HKEY_CURRENT_USER, &format!(r"{app_key}\SupportedTypes"), &dotted);
        delete_reg_value(HKEY_CURRENT_USER, &format!(r"{caps}\FileAssociations"), &dotted);
    }

    // 다른 언어가 하나라도 남아 있으면 공용 키를 유지한다
    let remaining = assoc::registrable_languages(AssocOs::Windows)
        .iter()
        .any(|l| is_registered(scope, &prog_id_for(l.id)));
    if remaining {
        return Ok(());
    }
    delete_reg_tree(HKEY_CURRENT_USER, &caps);
    delete_reg_value(HKEY_CURRENT_USER, &scope.registered_apps_key(), "MDX");

    // 사용자가 Windows 에서 `mdx.exe` 를 직접 골라 둔 다른 확장자가 있으면 `Applications\mdx.exe` 는 보존한다
    let used_by_user_choice = language::LANGUAGES
        .iter()
        .flat_map(|l| l.extensions.iter())
        .filter(|ext| !lang.extensions.contains(*ext))
        .any(|ext| scope.user_choice(ext).is_some_and(|p| p.eq_ignore_ascii_case(APPLICATION_PROG_ID)));
    if !used_by_user_choice {
        delete_reg_tree(HKEY_CURRENT_USER, &app_key);
    }
    Ok(())
}

/// ProgId 의 열기 명령이 있는지 확인한다.
fn is_registered(scope: &RegScope, prog_id: &str) -> bool {
    let key = format!(r"{}\shell\open\command", scope.class_key(prog_id));
    read_reg_sz(HKEY_CURRENT_USER, &key, None).is_some()
}

/// 지정 위치 기준 언어의 등록 상태를 조회한다.
fn query_under(scope: &RegScope, language_id: &str, exe_path: &Path) -> Result<AssocStatus, String> {
    let lang = assoc::ensure_registrable(AssocOs::Windows, language_id)?;
    let prog_id = prog_id_for(lang.id);
    let cmd_key = format!(r"{}\shell\open\command", scope.class_key(&prog_id));
    let Some(registered_command) = read_reg_sz(HKEY_CURRENT_USER, &cmd_key, None) else {
        return Ok(AssocStatus::unregistered());
    };
    let state = if registered_command.eq_ignore_ascii_case(&expected_open_command(exe_path)) {
        AssocState::Registered
    } else {
        AssocState::RegisteredOtherPath
    };

    let mut missing = Vec::new();
    let mut pending = Vec::new();
    // 확장자마다 후보 등록 여부와 실제 기본 앱 여부를 확인한다
    for ext in &lang.extensions {
        let open_with = format!(r"{}\OpenWithProgids", scope.class_key(&format!(".{ext}")));
        if !enum_value_names(HKEY_CURRENT_USER, &open_with)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(&prog_id))
        {
            missing.push((*ext).to_string());
        } else if !is_effective_default(scope, ext) {
            pending.push((*ext).to_string());
        }
    }
    Ok(AssocStatus { state, missing, pending })
}

/// 실행 파일 경로로 표준 열기 명령 문자열(`"<exe>" "%1"`)을 생성한다.
fn expected_open_command(exe_path: &Path) -> String {
    format!("\"{}\" \"%1\"", exe_path.to_string_lossy())
}

/// Windows 탐색기에 파일 연결 변경 사항을 즉시 통지한다.
fn notify_shell_assoc_changed() {
    // SAFETY: 표준 Shell32 캐시 갱신 통지 호출
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
    }
}

/// Rust 문자열을 NULL 종료 UTF-16 벡터로 변환한다.
fn to_wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

/// 레지스트리 키를 생성/열어 `REG_SZ` 문자열 값을 기록한다.
fn write_reg_sz(root: usize, sub_key: &str, value_name: Option<&str>, data: &str) -> Result<(), String> {
    let w_sub = to_wide(sub_key);
    let mut hkey: usize = 0;
    let mut disp: u32 = 0;
    // SAFETY: NULL 종료 UTF-16 서브키로 현재 사용자 레지스트리 키 생성/열기
    let status = unsafe {
        RegCreateKeyExW(
            root,
            w_sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            &mut disp,
        )
    };
    if status != 0 {
        return Err(format!("레지스트리 키 열기 실패 ({sub_key}, 오류 {status})"));
    }
    let w_name = value_name.map(to_wide);
    let name_ptr = w_name.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let w_data = to_wide(data);
    let byte_len = (w_data.len() * size_of::<u16>()) as u32;
    // SAFETY: 열린 핸들과 UTF-16 바이트 길이를 정확히 전달해 값 기록
    let set_status = unsafe {
        RegSetValueExW(
            hkey,
            name_ptr,
            0,
            REG_SZ,
            w_data.as_ptr().cast::<u8>(),
            byte_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if set_status != 0 {
        return Err(format!("레지스트리 값 쓰기 실패 ({sub_key}, 오류 {set_status})"));
    }
    Ok(())
}

/// 레지스트리 문자열 값을 읽는다. 키나 값이 없으면 `None`.
fn read_reg_sz(root: usize, sub_key: &str, value_name: Option<&str>) -> Option<String> {
    let w_sub = to_wide(sub_key);
    let mut hkey: usize = 0;
    // SAFETY: 읽기 전용으로 레지스트리 키 열기
    if unsafe { RegOpenKeyExW(root, w_sub.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return None;
    }
    let w_name = value_name.map(to_wide);
    let name_ptr = w_name.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let mut val_type = 0u32;
    let mut data_len = 0u32;
    // SAFETY: 1차 호출로 필요한 바이트 길이 조회
    let probe = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            std::ptr::null_mut(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut data_len,
        )
    };
    if probe != 0 || !matches!(val_type, REG_SZ | REG_EXPAND_SZ) || data_len < 2 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf = vec![0u8; data_len as usize];
    // SAFETY: 조회된 길이만큼 확보한 버퍼로 값 읽기
    let read_res = unsafe {
        RegQueryValueExW(
            hkey,
            name_ptr,
            std::ptr::null_mut(),
            &mut val_type,
            buf.as_mut_ptr(),
            &mut data_len,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if read_res != 0 {
        return None;
    }
    let u16_count = (data_len as usize) / 2;
    let (chunks, _) = buf[..u16_count * 2].as_chunks::<2>();
    let mut wide = Vec::with_capacity(u16_count);
    for &[lo, hi] in chunks {
        let code = u16::from_le_bytes([lo, hi]);
        if code == 0 {
            break;
        }
        wide.push(code);
    }
    Some(String::from_utf16_lossy(&wide))
}

/// 키의 값 이름 목록을 읽는다. 키가 없으면 빈 목록.
fn enum_value_names(root: usize, sub_key: &str) -> Vec<String> {
    let w_sub = to_wide(sub_key);
    let mut hkey: usize = 0;
    // SAFETY: 읽기 전용으로 레지스트리 키 열기
    if unsafe { RegOpenKeyExW(root, w_sub.as_ptr(), 0, KEY_READ, &mut hkey) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    // ProgId 이름은 짧으므로 1KB 버퍼면 충분하고, 넘치는 값은 열거를 멈춘다
    let mut buf = [0u16; 512];
    // 더 이상 값이 없을 때까지 순서대로 읽는다
    for index in 0u32.. {
        let mut len = buf.len() as u32;
        // SAFETY: 버퍼 길이를 정확히 전달하며 값 데이터는 요청하지 않는다
        let status = unsafe {
            RegEnumValueW(
                hkey,
                index,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    // SAFETY: 위에서 연 핸들 닫기
    unsafe {
        RegCloseKey(hkey);
    }
    names
}

/// 레지스트리에서 단일 값을 삭제한다. (존재하지 않으면 무시)
fn delete_reg_value(root: usize, sub_key: &str, value_name: &str) {
    let w_sub = to_wide(sub_key);
    let mut hkey: usize = 0;
    // SAFETY: 값 삭제 권한으로 키 열기
    if unsafe { RegOpenKeyExW(root, w_sub.as_ptr(), 0, KEY_SET_VALUE, &mut hkey) } != 0 {
        return;
    }
    let w_name = to_wide(value_name);
    let name_ptr = if value_name.is_empty() {
        std::ptr::null()
    } else {
        w_name.as_ptr()
    };
    // SAFETY: 열린 핸들에서 값 삭제 후 핸들 닫기
    unsafe {
        let _ = RegDeleteValueW(hkey, name_ptr);
        RegCloseKey(hkey);
    }
}

/// 레지스트리 하위 트리를 재귀 삭제한다. (존재하지 않으면 무시)
fn delete_reg_tree(root: usize, sub_key: &str) {
    let w_sub = to_wide(sub_key);
    // SAFETY: 지정한 서브키 트리를 삭제한다.
    unsafe {
        let _ = RegDeleteTreeW(root, w_sub.as_ptr());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// 격리 루트를 만들고, 테스트가 실패해도 삭제되도록 감싼다.
    struct TestRoot(String);

    impl TestRoot {
        /// 테스트 이름별로 겹치지 않는 루트를 만든다.
        fn new(name: &str) -> Self {
            let root = format!(r"Software\MDX_AssocTest_{}_{name}", std::process::id());
            delete_reg_tree(HKEY_CURRENT_USER, &root);
            TestRoot(root)
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            delete_reg_tree(HKEY_CURRENT_USER, &self.0);
        }
    }

    /// 격리 루트의 `Classes` 하위 값을 읽는다.
    fn class_value(scope: &RegScope, key: &str, name: Option<&str>) -> Option<String> {
        read_reg_sz(HKEY_CURRENT_USER, &scope.class_key(key), name)
    }

    /// 언어 상태를 조회한다.
    fn status(scope: &RegScope, id: &str, exe: &Path) -> AssocStatus {
        query_under(scope, id, exe).unwrap()
    }

    #[test]
    fn registers_detects_path_change_and_unregisters_in_isolated_registry_root() {
        let root = TestRoot::new("path");
        let scope = RegScope::isolated(&root.0);
        let exe_v1 = PathBuf::from(r"C:\Apps\MDX_v1\mdx.exe");
        let exe_v2 = PathBuf::from(r"C:\Apps\MDX_v2\mdx.exe");

        assert_eq!(status(&scope, "markdown", &exe_v1), AssocStatus::unregistered());

        // 1) 기존 연결이 없으면 등록 즉시 기본 앱
        register_under(&scope, "markdown", &exe_v1).unwrap();
        assert!(status(&scope, "markdown", &exe_v1).is_complete());
        assert_eq!(class_value(&scope, ".md", None).as_deref(), Some(MDX_MD_PROG_ID));
        assert_eq!(
            read_reg_sz(HKEY_CURRENT_USER, &scope.registered_apps_key(), Some("MDX")).as_deref(),
            Some(scope.capabilities_key().as_str())
        );

        // 2) 실행 파일 폴더 이동 시 경로 불일치 감지 후 재등록
        assert_eq!(status(&scope, "markdown", &exe_v2).state, AssocState::RegisteredOtherPath);
        register_under(&scope, "markdown", &exe_v2).unwrap();
        assert!(status(&scope, "markdown", &exe_v2).is_complete());

        // 3) 해제하면 공용 키까지 정리
        unregister_under(&scope, "markdown").unwrap();
        assert_eq!(status(&scope, "markdown", &exe_v2), AssocStatus::unregistered());
        assert!(class_value(&scope, ".md", None).is_none());
        assert!(class_value(&scope, APPLICATION_PROG_ID, Some("FriendlyAppName")).is_none());
        assert!(read_reg_sz(HKEY_CURRENT_USER, &scope.registered_apps_key(), Some("MDX")).is_none());
    }

    #[test]
    fn keeps_existing_associations_and_reports_pending_extensions() {
        let root = TestRoot::new("foreign");
        let scope = RegScope::isolated(&root.0);
        let exe = PathBuf::from(r"C:\Apps\MDX\mdx.exe");
        // 시스템 연결(.js), 다른 앱의 후보 등록(.mjs), 사용자 기존 기본값(.cjs)
        write_reg_sz(HKEY_CURRENT_USER, &scope.system_ext_key("js"), None, "JSFile").unwrap();
        write_reg_sz(
            HKEY_CURRENT_USER,
            &format!(r"{}\OpenWithProgids", scope.system_ext_key("mjs")),
            Some("VSCode.mjs"),
            "",
        )
        .unwrap();
        write_reg_sz(HKEY_CURRENT_USER, &scope.class_key(".cjs"), None, "Other.cjs").unwrap();

        register_under(&scope, "javascript", &exe).unwrap();

        assert!(class_value(&scope, ".js", None).is_none());
        assert!(class_value(&scope, ".mjs", None).is_none());
        assert_eq!(class_value(&scope, ".cjs", None).as_deref(), Some("Other.cjs"));
        assert_eq!(class_value(&scope, ".jsx", None).as_deref(), Some("MDX.Source.javascript"));
        let st = status(&scope, "javascript", &exe);
        assert_eq!(st.state, AssocState::Registered);
        assert_eq!(st.pending, ["js", "mjs", "cjs"]);
        assert!(!st.is_complete());

        // 사용자가 Windows 에서 확정하면 완료 (UserChoiceLatest 가 UserChoice 보다 우선)
        for (ext, sub, choice) in [
            ("js", "UserChoice", "Other.js"),
            ("js", r"UserChoiceLatest\ProgId", "MDX.Source.javascript"),
            ("mjs", "UserChoice", APPLICATION_PROG_ID),
            ("cjs", "UserChoice", "MDX.Source.javascript"),
        ] {
            write_reg_sz(
                HKEY_CURRENT_USER,
                &format!(r"{}\.{ext}\{sub}", scope.file_exts),
                Some("ProgId"),
                choice,
            )
            .unwrap();
        }
        assert!(status(&scope, "javascript", &exe).is_complete());

        unregister_under(&scope, "javascript").unwrap();
        assert_eq!(class_value(&scope, ".cjs", None).as_deref(), Some("Other.cjs"));
        assert!(class_value(&scope, ".jsx", None).is_none());
        // `.mjs` 가 `Applications\mdx.exe` 로 확정돼 있어도 자신의 언어를 해제하는 것이므로 키를 지운다
        assert!(class_value(&scope, APPLICATION_PROG_ID, Some("FriendlyAppName")).is_none());
    }

    #[test]
    fn unregisters_one_language_and_keeps_others() {
        let root = TestRoot::new("multi");
        let scope = RegScope::isolated(&root.0);
        let exe = PathBuf::from(r"C:\Apps\MDX\mdx.exe");
        register_under(&scope, "markdown", &exe).unwrap();
        register_under(&scope, "rust", &exe).unwrap();
        register_under(&scope, "python", &exe).unwrap();

        unregister_under(&scope, "rust").unwrap();
        assert_eq!(status(&scope, "rust", &exe), AssocStatus::unregistered());
        assert!(status(&scope, "markdown", &exe).is_complete());
        assert!(status(&scope, "python", &exe).is_complete());
        let caps_files = format!(r"{}\FileAssociations", scope.capabilities_key());
        let names = enum_value_names(HKEY_CURRENT_USER, &caps_files);
        assert!(!names.iter().any(|n| n == ".rs"));
        assert!(names.iter().any(|n| n == ".py") && names.iter().any(|n| n == ".md"));
        assert!(class_value(&scope, APPLICATION_PROG_ID, Some("FriendlyAppName")).is_some());

        // 사용자가 다른 언어의 확장자에 mdx.exe 를 직접 골라 뒀다면 Applications 키는 남긴다
        write_reg_sz(
            HKEY_CURRENT_USER,
            &format!(r"{}\.go\UserChoiceLatest\ProgId", scope.file_exts),
            Some("ProgId"),
            APPLICATION_PROG_ID,
        )
        .unwrap();
        unregister_under(&scope, "markdown").unwrap();
        unregister_under(&scope, "python").unwrap();
        assert!(read_reg_sz(HKEY_CURRENT_USER, &scope.registered_apps_key(), Some("MDX")).is_none());
        assert!(class_value(&scope, APPLICATION_PROG_ID, Some("FriendlyAppName")).is_some());
    }

    #[test]
    fn legacy_markdown_registration_is_reported_and_completed() {
        let root = TestRoot::new("legacy");
        let scope = RegScope::isolated(&root.0);
        let exe = PathBuf::from(r"C:\Apps\MDX\mdx.exe");
        // 이전 버전은 `.md` 하나만 등록했다
        write_reg_sz(
            HKEY_CURRENT_USER,
            &format!(r"{}\shell\open\command", scope.class_key(MDX_MD_PROG_ID)),
            None,
            &expected_open_command(&exe),
        )
        .unwrap();
        write_reg_sz(HKEY_CURRENT_USER, &scope.class_key(".md"), None, MDX_MD_PROG_ID).unwrap();
        write_reg_sz(HKEY_CURRENT_USER, &format!(r"{}\OpenWithProgids", scope.class_key(".md")), Some(MDX_MD_PROG_ID), "")
            .unwrap();

        let st = status(&scope, "markdown", &exe);
        assert_eq!(st.state, AssocState::Registered);
        assert_eq!(st.missing, ["markdown", "mdown", "mkd", "mkdn"]);

        register_under(&scope, "markdown", &exe).unwrap();
        assert!(status(&scope, "markdown", &exe).is_complete());
    }

    #[test]
    fn rejects_directly_executed_and_unsupported_languages() {
        let root = TestRoot::new("reject");
        let scope = RegScope::isolated(&root.0);
        let exe = PathBuf::from(r"C:\Apps\MDX\mdx.exe");
        for id in ["bat", "plaintext", "swift", "unknown"] {
            assert!(register_under(&scope, id, &exe).is_err(), "{id} 는 거부해야 함");
        }
        assert!(class_value(&scope, ".bat", None).is_none());
    }
}
