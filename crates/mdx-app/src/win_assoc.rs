//! Windows 전용 `.md` 파일 기본 프로그램 등록·해제·상태 조회 모듈 (PLAN.md Phase 14 / HISTORY.md D-19).
//!
//! - 관리자 권한 상승(UAC) 없이 휴대용/일반 배포판 모두에서 동작하도록 현재 사용자 레지스트리
//!   (`HKEY_CURRENT_USER\Software\Classes` 및 `RegisteredApplications`) 에 표준 ProgId 와 앱 정보를 등록한다.
//! - Windows 10/11 의 `UserChoice` 해시 보호 정책을 우회하지 않으며, 이미 다른 앱이 고정되어 있는 경우
//!   공식 `SHOpenWithDialog` 또는 `ms-settings:defaultapps` 설정 페이지를 열어 사용자가 확정할 수 있게 안내한다.

use core::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

/// `HKEY_CURRENT_USER` 루트 핸들
const HKEY_CURRENT_USER: usize = 0x8000_0001;

/// 레지스트리 읽기/쓰기 권한 상수
const KEY_READ: u32 = 0x0002_0019;
const KEY_WRITE: u32 = 0x0002_0006;
const KEY_SET_VALUE: u32 = 0x0000_0002;

/// 레지스트리 문자열 값 타입 (`REG_SZ`)
const REG_SZ: u32 = 1;

/// 탐색기 파일 연결 변경 통지 상수 (`SHCNE_ASSOCCHANGED`, `SHCNF_IDLIST`)
const SHCNE_ASSOCCHANGED: i32 = 0x0800_0000;
const SHCNF_IDLIST: u32 = 0x0000_0000;

/// `ShellExecuteW` 일반 표시 상수 (`SW_SHOWNORMAL`)
const SW_SHOWNORMAL: i32 = 1;

/// `SHOpenWithDialog` 플래그 (`OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION`)
const OAIF_ALLOW_REGISTRATION: u32 = 0x0000_0001;
const OAIF_REGISTER_EXT: u32 = 0x0000_0002;
const OAIF_FORCE_REGISTRATION: u32 = 0x0000_0040;

/// MDX 의 Markdown ProgId 이름
pub const MDX_MD_PROG_ID: &str = "MDX.Markdown";

/// 운영 레지스트리 루트 접두사 (`HKCU\Software`)
const PROD_ROOT_PREFIX: &str = "Software";

/// `SHOpenWithDialog` 에 전달하는 `OPENASINFO` 구조체
#[repr(C)]
struct OpenAsInfo {
    pcsz_file: *const u16,
    pcsz_class: *const u16,
    oaif_in_flags: u32,
}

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
    fn RegDeleteValueW(h_key: usize, lp_value_name: *const u16) -> u32;
    fn RegDeleteTreeW(h_key: usize, lp_sub_key: *const u16) -> u32;
    fn RegCloseKey(h_key: usize) -> u32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHChangeNotify(w_event_id: i32, u_flags: u32, dw_item1: *const c_void, dw_item2: *const c_void);
    fn SHOpenWithDialog(hwnd_parent: usize, poainfo: *const OpenAsInfo) -> i32;
    fn ShellExecuteW(
        hwnd: usize,
        lp_operation: *const u16,
        lp_file: *const u16,
        lp_parameters: *const u16,
        lp_directory: *const u16,
        n_show_cmd: i32,
    ) -> usize;
}

/// 현재 `.md` 파일 연결 등록 상태
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MdAssocStatus {
    /// MDX ProgId 가 등록되어 있지 않음
    Unregistered,
    /// 현재 실행 파일 경로와 일치하게 등록되어 있음
    RegisteredCurrent {
        /// Windows 탐색기 `UserChoice` 에 고정된 ProgId (있을 경우)
        user_choice: Option<String>,
    },
    /// 등록은 되어 있으나 다른 경로의 `mdx.exe` 를 가리키고 있음 (폴더 이동 등)
    RegisteredOtherPath {
        /// 레지스트리에 저장된 기존 실행 명령 문자열
        registered_command: String,
        /// Windows 탐색기 `UserChoice` 에 고정된 ProgId (있을 경우)
        user_choice: Option<String>,
    },
}

impl MdAssocStatus {
    /// 이미 다른 프로그램이 Windows `UserChoice` 로 고정되어 있는지 여부
    pub fn is_overridden_by_other_user_choice(&self) -> bool {
        let choice = match self {
            MdAssocStatus::Unregistered => return false,
            MdAssocStatus::RegisteredCurrent { user_choice }
            | MdAssocStatus::RegisteredOtherPath { user_choice, .. } => user_choice.as_deref(),
        };
        matches!(choice, Some(p) if !p.eq_ignore_ascii_case(MDX_MD_PROG_ID))
    }

    /// 현재 `UserChoice` ProgId (있을 경우)
    pub fn user_choice(&self) -> Option<&str> {
        match self {
            MdAssocStatus::Unregistered => None,
            MdAssocStatus::RegisteredCurrent { user_choice }
            | MdAssocStatus::RegisteredOtherPath { user_choice, .. } => user_choice.as_deref(),
        }
    }
}

/// 현재 실행 파일(`mdx.exe`)을 `.md` 파일 기본 프로그램으로 사용자 레지스트리(`HKCU`)에 등록한다.
pub fn register_md_association(exe_path: &Path) -> Result<MdAssocStatus, String> {
    register_md_under(PROD_ROOT_PREFIX, exe_path)?;
    notify_shell_assoc_changed();
    Ok(query_md_association_status(exe_path))
}

/// 현재 사용자 레지스트리(`HKCU`)에서 MDX 의 `.md` 연결 등록을 제거한다.
pub fn unregister_md_association() -> Result<(), String> {
    unregister_md_under(PROD_ROOT_PREFIX)?;
    notify_shell_assoc_changed();
    Ok(())
}

/// 현재 실행 파일(`mdx.exe`) 기준 `.md` 파일 연결 등록 상태를 조회한다.
pub fn query_md_association_status(exe_path: &Path) -> MdAssocStatus {
    let user_choice = read_reg_sz(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\.md\UserChoice",
        Some("ProgId"),
    );
    query_md_under(PROD_ROOT_PREFIX, exe_path, user_choice)
}

/// Windows 공식 「기본 앱」 설정 페이지(`ms-settings:defaultapps`)를 연다. (PLAN.md 14.2)
pub fn open_default_apps_settings() -> Result<(), String> {
    let op = to_wide("open");
    let target = to_wide("ms-settings:defaultapps");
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

/// Windows 공식 「연결 프로그램」 선택 대화상자(`SHOpenWithDialog`)를 `.md` 대상으로 연다.
pub fn open_md_open_with_dialog() -> Result<(), String> {
    let ext = to_wide(".md");
    let info = OpenAsInfo {
        pcsz_file: ext.as_ptr(),
        pcsz_class: std::ptr::null(),
        oaif_in_flags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION,
    };
    // SAFETY: 유효한 `OPENASINFO` 포인터를 표준 Shell32 API 에 전달한다.
    let hr = unsafe { SHOpenWithDialog(0, &info) };
    // S_OK (0) 또는 사용자 취소(ERROR_CANCELLED = 0x800704C7)는 정상 흐름으로 처리
    if hr < 0 && hr != -2147023673 {
        return Err(format!("연결 프로그램 대화상자 열기 실패 (HRESULT 0x{:08X})", hr as u32));
    }
    Ok(())
}

/// 지정한 `HKCU\{root_prefix}` 아래에 `.md` 연결 및 앱 등록 키를 기록한다. (단위 테스트 격리 지원)
fn register_md_under(root_prefix: &str, exe_path: &Path) -> Result<(), String> {
    let exe_str = exe_path.to_string_lossy();
    let open_cmd = expected_open_command(exe_path);
    let default_icon = format!("\"{exe_str}\",0");
    let caps_rel = format!(r"{root_prefix}\MDX\Capabilities");

    // 1) ProgId: HKCU\{root}\Classes\MDX.Markdown
    let prog_key = format!(r"{root_prefix}\Classes\{MDX_MD_PROG_ID}");
    write_reg_sz(HKEY_CURRENT_USER, &prog_key, None, "Markdown Document")?;
    write_reg_sz(HKEY_CURRENT_USER, &format!(r"{prog_key}\DefaultIcon"), None, &default_icon)?;
    write_reg_sz(
        HKEY_CURRENT_USER,
        &format!(r"{prog_key}\shell\open\command"),
        None,
        &open_cmd,
    )?;

    // 2) Applications\mdx.exe 등록
    let app_key = format!(r"{root_prefix}\Classes\Applications\mdx.exe");
    write_reg_sz(HKEY_CURRENT_USER, &app_key, Some("FriendlyAppName"), "MDX")?;
    write_reg_sz(HKEY_CURRENT_USER, &format!(r"{app_key}\SupportedTypes"), Some(".md"), "")?;
    write_reg_sz(
        HKEY_CURRENT_USER,
        &format!(r"{app_key}\shell\open\command"),
        None,
        &open_cmd,
    )?;

    // 3) .md 확장자 OpenWithProgids 등록 (기본값이 비어 있으면 MDX.Markdown 으로 설정)
    let ext_key = format!(r"{root_prefix}\Classes\.md");
    let existing_default = read_reg_sz(HKEY_CURRENT_USER, &ext_key, None).unwrap_or_default();
    if existing_default.trim().is_empty() {
        write_reg_sz(HKEY_CURRENT_USER, &ext_key, None, MDX_MD_PROG_ID)?;
    }
    write_reg_sz(
        HKEY_CURRENT_USER,
        &format!(r"{ext_key}\OpenWithProgids"),
        Some(MDX_MD_PROG_ID),
        "",
    )?;

    // 4) Windows 10/11 기본 앱(RegisteredApplications / Capabilities) 등록
    write_reg_sz(HKEY_CURRENT_USER, &caps_rel, Some("ApplicationName"), "MDX")?;
    write_reg_sz(
        HKEY_CURRENT_USER,
        &caps_rel,
        Some("ApplicationDescription"),
        "MDX Text & Markdown Editor",
    )?;
    write_reg_sz(
        HKEY_CURRENT_USER,
        &format!(r"{caps_rel}\FileAssociations"),
        Some(".md"),
        MDX_MD_PROG_ID,
    )?;
    write_reg_sz(
        HKEY_CURRENT_USER,
        &format!(r"{root_prefix}\RegisteredApplications"),
        Some("MDX"),
        &caps_rel,
    )?;

    Ok(())
}

/// 지정한 `HKCU\{root_prefix}` 아래의 MDX `.md` 연결 등록 키를 제거한다.
fn unregister_md_under(root_prefix: &str) -> Result<(), String> {
    delete_reg_tree(HKEY_CURRENT_USER, &format!(r"{root_prefix}\Classes\{MDX_MD_PROG_ID}"));
    delete_reg_tree(HKEY_CURRENT_USER, &format!(r"{root_prefix}\Classes\Applications\mdx.exe"));
    delete_reg_tree(HKEY_CURRENT_USER, &format!(r"{root_prefix}\MDX\Capabilities"));
    delete_reg_value(HKEY_CURRENT_USER, &format!(r"{root_prefix}\RegisteredApplications"), "MDX");
    delete_reg_value(
        HKEY_CURRENT_USER,
        &format!(r"{root_prefix}\Classes\.md\OpenWithProgids"),
        MDX_MD_PROG_ID,
    );

    let ext_key = format!(r"{root_prefix}\Classes\.md");
    if read_reg_sz(HKEY_CURRENT_USER, &ext_key, None).is_some_and(|v| v.eq_ignore_ascii_case(MDX_MD_PROG_ID)) {
        delete_reg_value(HKEY_CURRENT_USER, &ext_key, "");
    }
    Ok(())
}

/// 지정한 `HKCU\{root_prefix}` 아래의 등록 상태를 조회한다.
fn query_md_under(root_prefix: &str, exe_path: &Path, user_choice: Option<String>) -> MdAssocStatus {
    let cmd_key = format!(r"{root_prefix}\Classes\{MDX_MD_PROG_ID}\shell\open\command");
    let Some(registered_command) = read_reg_sz(HKEY_CURRENT_USER, &cmd_key, None) else {
        return MdAssocStatus::Unregistered;
    };
    let expected = expected_open_command(exe_path);
    if registered_command.eq_ignore_ascii_case(&expected) {
        MdAssocStatus::RegisteredCurrent { user_choice }
    } else {
        MdAssocStatus::RegisteredOtherPath {
            registered_command,
            user_choice,
        }
    }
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

/// 레지스트리 `REG_SZ` 문자열 값을 읽는다. 키나 값이 없으면 `None`.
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
    if probe != 0 || val_type != REG_SZ || data_len < 2 {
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

    #[test]
    fn registers_detects_path_change_and_unregisters_in_isolated_registry_root() {
        let test_root = format!(r"Software\MDX_AssocTest_{}", std::process::id());
        // 이전 잔여 키 정리
        delete_reg_tree(HKEY_CURRENT_USER, &test_root);

        let exe_v1 = PathBuf::from(r"C:\Apps\MDX_v1\mdx.exe");
        let exe_v2 = PathBuf::from(r"C:\Apps\MDX_v2\mdx.exe");

        assert_eq!(query_md_under(&test_root, &exe_v1, None), MdAssocStatus::Unregistered);

        // 1) 등록 및 현재 경로 일치 확인
        register_md_under(&test_root, &exe_v1).unwrap();
        assert_eq!(
            query_md_under(&test_root, &exe_v1, None),
            MdAssocStatus::RegisteredCurrent { user_choice: None }
        );
        // RegisteredApplications / Capabilities 키가 정상 생성되었는지 검증
        assert_eq!(
            read_reg_sz(HKEY_CURRENT_USER, &format!(r"{test_root}\RegisteredApplications"), Some("MDX")).as_deref(),
            Some(format!(r"{test_root}\MDX\Capabilities").as_str())
        );

        // 2) 실행 파일 폴더 이동 시 경로 불일치 감지
        assert!(matches!(
            query_md_under(&test_root, &exe_v2, None),
            MdAssocStatus::RegisteredOtherPath { .. }
        ));

        // 3) 새 경로로 재등록 시 다시 일치
        register_md_under(&test_root, &exe_v2).unwrap();
        assert_eq!(
            query_md_under(&test_root, &exe_v2, Some("AppXOther".into())),
            MdAssocStatus::RegisteredCurrent {
                user_choice: Some("AppXOther".into())
            }
        );
        assert!(
            query_md_under(&test_root, &exe_v2, Some("AppXOther".into())).is_overridden_by_other_user_choice()
        );

        // 4) 등록 해제 후 Unregistered 복귀 및 테스트 키 완전 정리
        unregister_md_under(&test_root).unwrap();
        assert_eq!(query_md_under(&test_root, &exe_v2, None), MdAssocStatus::Unregistered);
        delete_reg_tree(HKEY_CURRENT_USER, &test_root);
    }
}
