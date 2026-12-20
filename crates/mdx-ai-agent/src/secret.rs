//! API 키 보관 (PLAN.md 22.1).
//!
//! - Windows: DPAPI 로 현재 사용자 계정에 묶어 암호화한다. 다른 PC·계정으로 설정 파일을 옮기면 풀 수 없다.
//! - Linux: 공통으로 쓸 수 있는 키 저장소가 없어 원문을 저장하고, 설정 파일 권한을 소유자 전용(0600)으로 둔다.

use serde::{Deserialize, Serialize};

/// 파일에 저장되는 키
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scheme", content = "data", rename_all = "lowercase")]
pub enum StoredSecret {
    /// Windows DPAPI 로 암호화한 바이트 (16진수)
    Dpapi(String),
    /// 암호화하지 않은 값 (파일 권한으로 보호)
    Plain(String),
}

/// 키를 저장 형식으로 바꾼다. 빈 키는 저장하지 않는다.
pub fn seal(key: &str) -> Result<Option<StoredSecret>, String> {
    if key.is_empty() { Ok(None) } else { platform::seal(key).map(Some) }
}

/// 저장된 키를 푼다. 다른 PC·계정에서 만든 값이면 실패한다.
pub fn open(stored: &StoredSecret) -> Result<String, String> {
    match stored {
        StoredSecret::Plain(key) => Ok(key.clone()),
        StoredSecret::Dpapi(hex) => platform::open_dpapi(hex),
    }
}

/// Windows 구현
#[cfg(windows)]
mod platform {
    use core::ffi::c_void;

    use super::StoredSecret;

    /// Win32 `DATA_BLOB`
    #[repr(C)]
    struct DataBlob {
        size: u32,
        data: *mut u8,
    }

    /// 암호화·복호화 중 Windows 확인 창을 띄우지 않는다
    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *const DataBlob,
            description: *const u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *const DataBlob,
            description: *mut *mut u16,
            entropy: *const DataBlob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(memory: *mut c_void) -> *mut c_void;
    }

    /// DPAPI 함수 하나를 실행하고 결과를 복사한 뒤 Windows 가 할당한 메모리를 돌려준다.
    fn run(input: &[u8], protect: bool) -> Result<Vec<u8>, String> {
        let size = u32::try_from(input.len()).map_err(|_| "값이 너무 깁니다".to_string())?;
        // 입력은 읽기만 하므로 *mut 로 바꿔도 내용이 변하지 않는다
        let input = DataBlob { size, data: input.as_ptr().cast_mut() };
        let mut output = DataBlob { size: 0, data: core::ptr::null_mut() };
        let null = core::ptr::null_mut();
        // SAFETY: 입력은 호출 동안 유효하고, 선택 인자는 null 을 허용하며, 성공하면 output 은 LocalFree 로 해제한다
        unsafe {
            let ok = if protect {
                let none = core::ptr::null();
                CryptProtectData(&input, none, core::ptr::null(), null, null, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            } else {
                let none = core::ptr::null_mut();
                CryptUnprotectData(&input, none, core::ptr::null(), null, null, CRYPTPROTECT_UI_FORBIDDEN, &mut output)
            };
            if ok == 0 || output.data.is_null() {
                return Err(format!("DPAPI: {}", std::io::Error::last_os_error()));
            }
            let bytes = core::slice::from_raw_parts(output.data, output.size as usize).to_vec();
            LocalFree(output.data.cast());
            Ok(bytes)
        }
    }

    /// DPAPI 로 암호화한다.
    pub fn seal(key: &str) -> Result<StoredSecret, String> {
        let bytes = run(key.as_bytes(), true)?;
        Ok(StoredSecret::Dpapi(bytes.iter().map(|b| format!("{b:02x}")).collect()))
    }

    /// DPAPI 로 푼다.
    pub fn open_dpapi(hex: &str) -> Result<String, String> {
        let bytes: Option<Vec<u8>> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
            .collect();
        let bytes = run(&bytes.ok_or("저장된 키 형식 오류")?, false)?;
        String::from_utf8(bytes).map_err(|_| "저장된 키 형식 오류".to_string())
    }
}

/// Windows 이외의 구현
#[cfg(not(windows))]
mod platform {
    use super::StoredSecret;

    /// 원문을 그대로 둔다. (파일 권한은 저장할 때 제한)
    pub fn seal(key: &str) -> Result<StoredSecret, String> {
        Ok(StoredSecret::Plain(key.to_string()))
    }

    /// Windows 에서 만든 설정 파일은 풀 수 없다.
    pub fn open_dpapi(_hex: &str) -> Result<String, String> {
        Err("Windows 에서 저장한 키입니다".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_roundtrips_without_plain_text_on_windows() {
        let key = "sk-test-한글-1234";
        let stored = seal(key).unwrap().unwrap();
        assert_eq!(open(&stored).unwrap(), key);
        assert_eq!(seal("").unwrap(), None);
        if cfg!(windows) {
            assert!(!serde_json::to_string(&stored).unwrap().contains("sk-test"));
            // 손상된 값은 패닉 없이 실패한다
            assert!(open(&StoredSecret::Dpapi("zz".into())).is_err());
            assert!(open(&StoredSecret::Dpapi("0011".into())).is_err());
        }
    }
}
