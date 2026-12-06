//! Windows 실행 파일(`mdx.exe`) 아이콘 및 버전 정보(`VS_VERSION_INFO`) 리소스 생성·링크 스크립트 (PLAN.md 11.6, 12.2).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 빌드 스크립트 진입점
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.toml");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let Ok(out_dir) = env::var("OUT_DIR").map(PathBuf::from) else {
        return;
    };

    // 1) 최소 32x32 32bpp RGBA BMP-in-ICO 아이콘 파일 생성
    let ico_path = out_dir.join("mdx.ico");
    if write_ico_32(&ico_path).is_err() {
        return;
    }

    // 2) RC 리소스 스크립트 작성 (아이콘 + 버전 정보)
    let version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let mut parts = version.split('.').map(|s| s.parse::<u16>().unwrap_or(0));
    let v0 = parts.next().unwrap_or(0);
    let v1 = parts.next().unwrap_or(1);
    let v2 = parts.next().unwrap_or(0);
    let rc_content = format!(
        r#"1 ICON "{ico}"
1 VERSIONINFO
FILEVERSION {v0},{v1},{v2},0
PRODUCTVERSION {v0},{v1},{v2},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "ProductName", "MDX\0"
      VALUE "FileDescription", "MDX Text & Markdown Editor\0"
      VALUE "FileVersion", "{version}\0"
      VALUE "ProductVersion", "{version}\0"
      VALUE "InternalName", "mdx.exe\0"
      VALUE "OriginalFilename", "mdx.exe\0"
      VALUE "LegalCopyright", "Apache License 2.0\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#,
        ico = ico_path.to_string_lossy().replace('\\', "/")
    );

    let rc_path = out_dir.join("mdx.rc");
    let res_path = out_dir.join("mdx.res");
    if fs::write(&rc_path, rc_content).is_err() {
        return;
    }

    // 3) Windows SDK rc.exe 또는 llvm-rc 탐색 후 컴파일해 링크 인자 전달
    let Some(rc_exe) = find_rc_compiler() else {
        return;
    };
    let ok = if rc_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains("llvm-rc"))
    {
        Command::new(&rc_exe)
            .args(["/FO", &res_path.to_string_lossy(), &rc_path.to_string_lossy()])
            .status()
            .is_ok_and(|s| s.success())
    } else {
        Command::new(&rc_exe)
            .args(["/nologo", "/fo"])
            .arg(&res_path)
            .arg(&rc_path)
            .status()
            .is_ok_and(|s| s.success())
    };
    if ok && res_path.is_file() {
        println!("cargo:rustc-link-arg-bin=mdx={}", res_path.display());
    }
}

/// 32x32 32-bit BGRA ICO 파일을 생성한다. (외부 이미지/도구 불필요)
fn write_ico_32(path: &Path) -> std::io::Result<()> {
    /// 아이콘 가로 크기(픽셀)
    const W: usize = 32;
    /// 아이콘 세로 크기(픽셀)
    const H: usize = 32;
    let xor_size = W * H * 4;
    let and_stride = 4;
    let and_size = and_stride * H;
    let dib_header = 40usize;
    let img_bytes = dib_header + xor_size + and_size;

    let mut out = Vec::with_capacity(22 + img_bytes);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.push(W as u8);
    out.push(H as u8);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&(img_bytes as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());

    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(W as i32).to_le_bytes());
    out.extend_from_slice(&((H * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&((xor_size + and_size) as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]);

    // 픽셀 데이터 기록 (하단 -> 상단 순, BGRA)
    for y_inv in 0..H {
        let y = H - 1 - y_inv;
        for x in 0..W {
            let border = x <= 1 || y <= 1 || x >= W - 2 || y >= H - 2;
            let in_m = (7..=24).contains(&y)
                && ((7..=10).contains(&x)
                    || (21..=24).contains(&x)
                    || (y <= 18
                        && ((x as isize - (y as isize)).abs() <= 1
                            || ((31 - x as isize) - y as isize).abs() <= 1)));
            let (r, g, b, a) = if in_m {
                (255u8, 255u8, 255u8, 255u8)
            } else if border {
                (90u8, 165u8, 250u8, 255u8)
            } else {
                (30u8, 64u8, 145u8, 255u8)
            };
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out.resize(out.len() + and_size, 0);
    fs::write(path, out)
}

/// PATH 또는 Windows SDK 에서 `rc.exe` / `llvm-rc` 를 찾는다.
fn find_rc_compiler() -> Option<PathBuf> {
    if let Some(path_var) = env::var_os("PATH") {
        // PATH 의 각 디렉터리에서 rc 컴파일러 탐색
        for dir in env::split_paths(&path_var) {
            for name in ["rc.exe", "llvm-rc", "llvm-rc.exe"] {
                let p = dir.join(name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let sdk_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(sdk_bin) {
        let mut candidates: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path().join("x64").join("rc.exe"))
            .filter(|p| p.is_file())
            .collect();
        candidates.sort();
        if let Some(latest) = candidates.pop() {
            return Some(latest);
        }
    }
    None
}
