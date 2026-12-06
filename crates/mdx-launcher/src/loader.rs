//! 실행 파일과 동일 경로에 위치한 주 구현 동적 라이브러리(`mdx_app.dll` / `libmdx_app.so`) 명시적 로더 (PLAN.md 12.3).

use std::path::{Path, PathBuf};

/// 동적 라이브러리 C ABI 진입점 함수 시그니처
pub type MdxEntryFn = unsafe extern "C" fn(Option<extern "C" fn()>) -> i32;

/// 플랫폼별 주 구현 동적 라이브러리 파일 이름
#[cfg(windows)]
pub const APP_LIBRARY_FILE_NAME: &str = "mdx_app.dll";

/// 플랫폼별 주 구현 동적 라이브러리 파일 이름 (Linux)
#[cfg(target_os = "linux")]
pub const APP_LIBRARY_FILE_NAME: &str = "libmdx_app.so";

/// 플랫폼별 주 구현 동적 라이브러리 파일 이름 (macOS)
#[cfg(target_os = "macos")]
pub const APP_LIBRARY_FILE_NAME: &str = "libmdx_app.dylib";

/// 실행 파일 경로 기준으로 동일 폴더의 주 구현 동적 라이브러리 경로를 계산한다.
pub fn resolve_library_path(exe_path: &Path) -> PathBuf {
    let dir = exe_path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(APP_LIBRARY_FILE_NAME)
}

/// 동적 라이브러리를 로드하고 `mdx_entry` 심볼을 찾아 반환한다.
pub struct LoadedAppLibrary {
    #[cfg(windows)]
    module: usize,
    #[cfg(unix)]
    handle: *mut core::ffi::c_void,
    entry: MdxEntryFn,
}

impl LoadedAppLibrary {
    /// 지정 경로의 동적 라이브러리를 런타임에 명시적으로 로드한다.
    pub fn load(lib_path: &Path) -> Result<Self, String> {
        if !lib_path.is_file() {
            return Err(format!(
                "주 구현 라이브러리 파일을 찾을 수 없습니다: {}\n실행 파일과 같은 폴더에 {} 파일이 있어야 합니다.",
                lib_path.display(),
                APP_LIBRARY_FILE_NAME
            ));
        }
        platform_loader::load_library(lib_path)
    }

    /// 로드된 `mdx_entry` 진입점 함수를 호출한다.
    pub fn invoke(&self, on_gui_ready: Option<extern "C" fn()>) -> i32 {
        // SAFETY: `mdx_app` 동적 라이브러리가 내보낸 동일한 시그니처의 `extern "C"` 진입점을 호출한다.
        unsafe { (self.entry)(on_gui_ready) }
    }
}

impl Drop for LoadedAppLibrary {
    fn drop(&mut self) {
        platform_loader::unload_library(self);
    }
}

#[cfg(windows)]
mod platform_loader {
    use core::ffi::c_char;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use super::{LoadedAppLibrary, MdxEntryFn};

    /// DLL 검색 경로를 해당 DLL 폴더 우선으로 지정하는 `LoadLibraryExW` 플래그
    const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x0000_0008;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryExW(lp_lib_file_name: *const u16, h_file: usize, dw_flags: u32) -> usize;
        fn GetProcAddress(h_module: usize, lp_proc_name: *const c_char) -> *const core::ffi::c_void;
        fn FreeLibrary(h_lib_module: usize) -> i32;
        fn GetLastError() -> u32;
    }

    /// Windows 에서 `LoadLibraryExW` 로 `mdx_app.dll` 을 로드하고 `mdx_entry` 심볼을 조회한다.
    pub fn load_library(lib_path: &Path) -> Result<LoadedAppLibrary, String> {
        let wide: Vec<u16> = lib_path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        // SAFETY: NULL 종료 UTF-16 경로로 `LoadLibraryExW` 호출
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), 0, LOAD_WITH_ALTERED_SEARCH_PATH) };
        if module == 0 {
            let err = unsafe { GetLastError() };
            return Err(format!(
                "동적 라이브러리 로드 실패 ({}, Win32 오류 코드 {err})",
                lib_path.display()
            ));
        }
        // SAFETY: 유효한 모듈 핸들에서 NULL 종료 ASCII 심볼명 `"mdx_entry"` 조회
        let sym = unsafe { GetProcAddress(module, c"mdx_entry".as_ptr()) };
        if sym.is_null() {
            let err = unsafe { GetLastError() };
            unsafe {
                FreeLibrary(module);
            }
            return Err(format!(
                "라이브러리 진입점(mdx_entry)을 찾을 수 없습니다 ({}, Win32 오류 코드 {err})",
                lib_path.display()
            ));
        }
        // SAFETY: `mdx_app` 이 `#[no_mangle] pub extern "C" fn mdx_entry(Option<extern "C" fn()>) -> i32` 로 내보냄
        let entry: MdxEntryFn = unsafe { core::mem::transmute(sym) };
        Ok(LoadedAppLibrary { module, entry })
    }

    /// Windows 모듈 핸들 해제
    pub fn unload_library(lib: &mut LoadedAppLibrary) {
        if lib.module != 0 {
            // SAFETY: 자신이 로드한 모듈 핸들을 한 번만 해제한다.
            unsafe {
                FreeLibrary(lib.module);
            }
            lib.module = 0;
        }
    }
}

#[cfg(unix)]
mod platform_loader {
    use core::ffi::{CStr, c_char, c_int, c_void};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    use super::{LoadedAppLibrary, MdxEntryFn};

    /// `dlopen` 플래그 (`RTLD_NOW | RTLD_LOCAL`)
    const RTLD_NOW: c_int = 2;

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flag: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        fn dlerror() -> *const c_char;
        fn dlclose(handle: *mut c_void) -> c_int;
    }

    /// 가장 최근의 `dlerror()` 메시지를 문자열로 읽는다.
    unsafe fn last_dl_error() -> String {
        // SAFETY: `dlerror` 는 NULL 또는 NULL 종료 C 문자열 포인터를 반환한다.
        let p = unsafe { dlerror() };
        if p.is_null() {
            "알 수 없는 동적 로더 오류".into()
        } else {
            unsafe { CStr::from_ptr(p).to_string_lossy().into_owned() }
        }
    }

    /// Unix(Linux) 에서 `dlopen` 으로 `libmdx_app.so` 를 로드하고 `mdx_entry` 심볼을 조회한다.
    pub fn load_library(lib_path: &Path) -> Result<LoadedAppLibrary, String> {
        let c_path = CString::new(lib_path.as_os_str().as_bytes())
            .map_err(|_| "라이브러리 경로에 NULL 바이트가 포함되어 있습니다.".to_string())?;
        // SAFETY: 유효한 C 문자열 경로로 `dlopen` 호출
        let handle = unsafe { dlopen(c_path.as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            let reason = unsafe { last_dl_error() };
            return Err(format!("동적 라이브러리 로드 실패 ({}): {reason}", lib_path.display()));
        }
        // SAFETY: 유효한 동적 라이브러리 핸들에서 `mdx_entry` 심볼 조회
        let sym = unsafe { dlsym(handle, c"mdx_entry".as_ptr()) };
        if sym.is_null() {
            let reason = unsafe { last_dl_error() };
            unsafe {
                dlclose(handle);
            }
            return Err(format!(
                "라이브러리 진입점(mdx_entry)을 찾을 수 없습니다 ({}): {reason}",
                lib_path.display()
            ));
        }
        // SAFETY: `mdx_app` 이 동일한 C ABI 시그니처로 내보낸 함수 포인터
        let entry: MdxEntryFn = unsafe { core::mem::transmute(sym) };
        Ok(LoadedAppLibrary { handle, entry })
    }

    /// Unix 동적 라이브러리 핸들 해제
    pub fn unload_library(lib: &mut LoadedAppLibrary) {
        if !lib.handle.is_null() {
            // SAFETY: 자신이 연 핸들을 한 번만 닫는다.
            unsafe {
                dlclose(lib.handle);
            }
            lib.handle = std::ptr::null_mut();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_library_in_same_directory_as_executable() {
        let exe = Path::new("/opt/mdx/mdx");
        let resolved = resolve_library_path(exe);
        assert_eq!(resolved, Path::new("/opt/mdx").join(APP_LIBRARY_FILE_NAME));
    }
}
