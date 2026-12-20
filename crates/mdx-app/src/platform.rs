//! 플랫폼 의존 기능 격리 모듈 (콘솔 연결, 프로세스 메모리 실측 등).

/// 프로세스 메모리 사용량 측정 결과 (바이트)
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessMemory {
    /// Windows: Private Working Set(또는 Commit), Linux: PSS(또는 RSS)
    pub private_bytes: u64,
    /// Windows: WorkingSetSize, Linux: VmRSS
    pub working_set_bytes: u64,
}

/// Windows 릴리스(`windows_subsystem = "windows"`) 실행 파일에서
/// CLI 인자(--info 등)를 처리할 때 부모 콘솔에 표준 출력을 연결한다.
#[cfg(windows)]
pub fn attach_parent_console_if_needed() {
    /// 부모 프로세스 콘솔 ID 상수
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    // SAFETY: Windows API 호출이며 반환값 실패(GUI 더블클릭 실행 등)는 무시한다.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// 비 Windows 환경에서는 아무 작업도 하지 않는다.
#[cfg(not(windows))]
pub fn attach_parent_console_if_needed() {}

/// 현재 프로세스의 메모리 사용량을 측정한다. (D-06 기준)
#[cfg(windows)]
pub fn current_process_memory() -> Option<ProcessMemory> {
    use core::ffi::c_void;

    /// Win32 `PROCESS_MEMORY_COUNTERS_EX` 구조체
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemoryCountersEx {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }

    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            ppsmem_counters: *mut ProcessMemoryCountersEx,
            cb: u32,
        ) -> i32;
    }

    let mut counters = ProcessMemoryCountersEx {
        cb: size_of::<ProcessMemoryCountersEx>() as u32,
        ..Default::default()
    };
    // SAFETY: GetCurrentProcess() 는 현재 프로세스 의사 핸들이며 counters 크기를 정확히 전달한다.
    let ok = unsafe {
        K32GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut counters,
            size_of::<ProcessMemoryCountersEx>() as u32,
        )
    };
    if ok == 0 {
        return None;
    }
    Some(ProcessMemory {
        private_bytes: counters.private_usage as u64,
        working_set_bytes: counters.working_set_size as u64,
    })
}

/// Linux: `/proc/self/smaps_rollup` 의 PSS 와 `/proc/self/status` 의 VmRSS 를 읽는다.
#[cfg(target_os = "linux")]
pub fn current_process_memory() -> Option<ProcessMemory> {
    let mut pss_kb = None;
    if let Ok(smaps) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        // smaps_rollup 에서 Pss: 항목 탐색
        for line in smaps.lines() {
            if let Some(rest) = line.strip_prefix("Pss:") {
                pss_kb = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok());
                break;
            }
        }
    }
    let mut rss_kb = 0u64;
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        // status 에서 VmRSS: 항목 탐색
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                rss_kb = rest.split_whitespace().next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
                break;
            }
        }
    }
    let rss_bytes = rss_kb * 1024;
    let pss_bytes = pss_kb.map(|k| k * 1024).unwrap_or(rss_bytes);
    Some(ProcessMemory {
        private_bytes: pss_bytes,
        working_set_bytes: rss_bytes,
    })
}

/// 기타 OS 폴백
#[cfg(not(any(windows, target_os = "linux")))]
pub fn current_process_memory() -> Option<ProcessMemory> {
    None
}

/// 운영체제 사용자 로캘 문자열(예: `"ko-KR"`, `"en-US"`)을 조회한다.
pub fn system_locale() -> Option<String> {
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetUserDefaultLocaleName(lp_locale_name: *mut u16, cch_locale_name: i32) -> i32;
        }
        let mut buf = [0u16; 85];
        // SAFETY: 버퍼 크기(85)를 정확히 전달해 NULL 종료 UTF-16 로캘 이름을 받는다.
        let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), buf.len() as i32) };
        if len > 1 {
            let s = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(v) = std::env::var(key) {
                let trimmed = v.split('.').next().unwrap_or(&v).replace('_', "-");
                if !trimmed.is_empty() && trimmed != "C" && trimmed != "POSIX" {
                    return Some(trimmed);
                }
            }
        }
        None
    }
}

/// 로캘 문자열에서 `mdx_core::encoding::DetectOptions::region_hint` 로 쓸 국가 코드를 뽑는다.
pub fn region_hint_from_locale(locale: Option<&str>) -> Option<&'static str> {
    let loc = locale?.to_ascii_lowercase();
    if loc.starts_with("ko") || loc.ends_with("-kr") {
        Some("kr")
    } else if loc.starts_with("ja") || loc.ends_with("-jp") {
        Some("jp")
    } else if loc.contains("zh-tw") || loc.contains("zh-hk") || loc.contains("hant") {
        Some("tw")
    } else if loc.starts_with("zh") || loc.ends_with("-cn") {
        Some("cn")
    } else {
        None
    }
}

/// 경로를 사람이 읽는 형태로 바꾼다. Windows 의 정규화된 경로 앞에 붙는 `\\?\` 를 뗀다.
pub fn display_path(path: &std::path::Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        // `\\?\UNC\` 는 네트워크 경로라 그대로 떼면 다른 뜻이 된다
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_string(),
        _ => text,
    }
}

/// 외부 URL(http/https/mailto) 을 운영체제 기본 브라우저로 연다. (PLAN.md 5.5)
pub fn open_external_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:")) {
        return Err(format!("허용되지 않은 URL 스킴: {url}"));
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("브라우저 실행 실패: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("브라우저 실행 실패: {e}"))?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("브라우저 실행 실패: {e}"))?;
        Ok(())
    }
}
