//! 상태 표시줄(화면 우측 하단)에 표시할 파일 정보.
//!
//! 표시 항목: 파일 용량, 줄 수, 캐릭터셋 (+ 줄바꿈 종류, 언어)
//! [`inspect_file`] 은 파일 전체를 메모리에 올리지 않고 고정 크기 블록으로 읽는다.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::encoding::{self, Charset, DETECT_SAMPLE_BYTES, DetectOptions};
use crate::language::{self, LanguageDef};
use crate::lines::{self, LineCounter, LineEnding};

/// 줄 수 계산 시 한 번에 읽는 블록 크기 (메모리 사용량 고정)
pub const LINE_COUNT_CHUNK_BYTES: usize = 1024 * 1024;

/// 파일 정보
#[derive(Debug, Clone)]
pub struct FileInfo {
    /// 파일 경로 (저장되지 않은 새 문서는 None)
    pub path: Option<PathBuf>,
    /// 파일 크기 (바이트)
    pub size_bytes: u64,
    /// 줄 수 (대용량 파일에서 백그라운드 계산이 끝나기 전에는 None)
    pub line_count: Option<u64>,
    /// 캐릭터셋
    pub charset: Charset,
    /// 줄바꿈 종류
    pub line_ending: LineEnding,
    /// 언어
    pub language: &'static LanguageDef,
}

impl FileInfo {
    /// 상태 표시줄 문자열 예: "12.3 KB | 345줄 | UTF-8 | CRLF | Rust"
    pub fn status_text(&self) -> String {
        let lines = match self.line_count {
            Some(n) => format!("{n}줄"),
            None => "줄 수 계산 중…".to_string(),
        };
        format!(
            "{} | {} | {} | {} | {}",
            format_size(self.size_bytes),
            lines,
            self.charset.display_name(),
            self.line_ending.display_name(),
            self.language.display_name
        )
    }
}

/// 바이트 크기를 사람이 읽기 쉬운 문자열로 변환 (1024 단위)
pub fn format_size(bytes: u64) -> String {
    /// 단위 표
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit = 0;
    // 1024 미만이 될 때까지 단위를 올린다
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

/// 파일을 블록 단위로 읽어 정보를 수집한다.
///
/// 메모리 사용량: 표본 버퍼(64KB) + 블록 버퍼(1MB) 로 고정. 파일 크기와 무관하다.
/// GUI 에서는 대용량 파일일 때 이 함수를 백그라운드 스레드에서 호출한다.
pub fn inspect_file(path: &Path, options: DetectOptions<'_>) -> io::Result<FileInfo> {
    let mut file = File::open(path)?;
    let size_bytes = file.metadata()?.len();

    // 1) 앞부분 표본으로 캐릭터셋/줄바꿈/셔뱅 판정
    let mut sample = Vec::with_capacity(DETECT_SAMPLE_BYTES.min(size_bytes as usize));
    (&mut file).take(DETECT_SAMPLE_BYTES as u64).read_to_end(&mut sample)?;
    let complete = sample.len() as u64 == size_bytes;
    let charset = encoding::detect(&sample, complete, options);
    let decoded = encoding::decode(&sample, charset);
    let line_ending = lines::detect_line_ending(&decoded.text).unwrap_or_else(LineEnding::platform_default);
    let first_line = decoded.text.lines().next();
    let language = language::detect_language(Some(path), first_line);

    // 2) 줄 수: 표본부터 시작해 나머지를 블록 단위로 이어서 센다
    let mut counter = LineCounter::new(charset);
    counter.feed(&sample);
    drop(decoded);
    drop(sample);
    let mut chunk = vec![0u8; LINE_COUNT_CHUNK_BYTES];
    // 파일 끝까지 블록 읽기 반복
    loop {
        let n = file.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        counter.feed(&chunk[..n]);
    }

    Ok(FileInfo {
        path: Some(path.to_path_buf()),
        size_bytes,
        line_count: Some(counter.finish()),
        charset,
        line_ending,
        language,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_formatting() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1023), "1023 B");
        assert_eq!(format_size(1536), "1.5 KB");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn inspect_temp_file() {
        let dir = std::env::temp_dir().join(format!("mdx-core-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.rs");
        std::fs::write(&path, "fn main() {\r\n    println!(\"안녕\");\r\n}\r\n").unwrap();

        let info = inspect_file(&path, DetectOptions::default()).unwrap();
        assert_eq!(info.line_count, Some(4));
        assert_eq!(info.charset, Charset::Utf8);
        assert_eq!(info.line_ending, LineEnding::CrLf);
        assert_eq!(info.language.id, "rust");

        std::fs::remove_dir_all(&dir).ok();
    }
}
