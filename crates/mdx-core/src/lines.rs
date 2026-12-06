//! 줄바꿈 종류 탐지와 스트리밍 줄 수 계산.
//!
//! 줄바꿈은 VS Code 와 동일하게 `\r\n`, `\n`, `\r` 세 가지를 모두 인정한다.
//! 줄 수 = 줄바꿈 개수 + 1 (빈 파일은 1줄, "a\n" 은 2줄)

use crate::encoding::Charset;

/// 줄바꿈 종류
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineEnding {
    /// `\n` (리눅스/macOS)
    #[default]
    Lf,
    /// `\r\n` (윈도우)
    CrLf,
    /// `\r` (구형 Mac OS)
    Cr,
}

impl LineEnding {
    /// 실제 줄바꿈 문자열
    pub fn as_str(&self) -> &'static str {
        match self {
            LineEnding::Lf => "\n",
            LineEnding::CrLf => "\r\n",
            LineEnding::Cr => "\r",
        }
    }

    /// 상태 표시줄 표기
    pub fn display_name(&self) -> &'static str {
        match self {
            LineEnding::Lf => "LF",
            LineEnding::CrLf => "CRLF",
            LineEnding::Cr => "CR",
        }
    }

    /// 새 파일에 사용할 플랫폼 기본 줄바꿈
    pub fn platform_default() -> LineEnding {
        if cfg!(windows) { LineEnding::CrLf } else { LineEnding::Lf }
    }
}

/// UTF-8 텍스트(표본)에서 가장 많이 쓰인 줄바꿈 종류를 찾는다. 줄바꿈이 없으면 None.
pub fn detect_line_ending(text: &str) -> Option<LineEnding> {
    let bytes = text.as_bytes();
    let (mut lf, mut crlf, mut cr) = (0usize, 0usize, 0usize);
    let mut i = 0;
    // 바이트를 순회하며 세 종류의 줄바꿈 개수를 센다
    while i < bytes.len() {
        match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    if lf == 0 && crlf == 0 && cr == 0 {
        None
    } else if crlf >= lf && crlf >= cr {
        Some(LineEnding::CrLf)
    } else if lf >= cr {
        Some(LineEnding::Lf)
    } else {
        Some(LineEnding::Cr)
    }
}

/// 원본 바이트를 읽는 단위
#[derive(Clone, Copy, Debug)]
enum Unit {
    /// ASCII 호환 인코딩: 바이트 단위로 0x0A/0x0D 탐색
    Byte,
    /// UTF-16 LE: 2바이트 단위
    U16Le,
    /// UTF-16 BE: 2바이트 단위
    U16Be,
}

/// 파일 전체를 메모리에 올리지 않고 블록 단위로 줄 수를 세는 카운터.
///
/// 사용법: `new` → `feed`(블록마다 반복) → `finish`
/// 대용량 파일에서는 백그라운드 스레드에서 실행하고, 완료 전까지 상태 표시줄에 "계산 중"을 표시한다.
#[derive(Debug)]
pub struct LineCounter {
    unit: Unit,
    /// 지금까지 센 줄바꿈 개수
    breaks: u64,
    /// 직전 블록이 `\r` 로 끝났는지 (블록 경계에 걸친 `\r\n` 처리용)
    pending_cr: bool,
    /// UTF-16 에서 블록 경계에 걸려 남은 홀수 바이트
    carry: Option<u8>,
}

impl LineCounter {
    /// 캐릭터셋에 맞는 카운터를 만든다.
    pub fn new(charset: Charset) -> LineCounter {
        let unit = match charset {
            Charset::Utf16Le { .. } => Unit::U16Le,
            Charset::Utf16Be { .. } => Unit::U16Be,
            _ => Unit::Byte,
        };
        LineCounter { unit, breaks: 0, pending_cr: false, carry: None }
    }

    /// 다음 블록을 입력한다.
    pub fn feed(&mut self, chunk: &[u8]) {
        match self.unit {
            Unit::Byte => self.feed_bytes(chunk),
            Unit::U16Le | Unit::U16Be => self.feed_u16(chunk),
        }
    }

    /// 줄 수를 돌려준다. (줄바꿈 개수 + 1)
    pub fn finish(self) -> u64 {
        self.breaks + 1
    }

    /// ASCII 호환 인코딩 처리 (memchr 로 줄바꿈 문자만 빠르게 탐색)
    fn feed_bytes(&mut self, chunk: &[u8]) {
        // 블록 안의 모든 \r, \n 위치를 순회
        for i in memchr::memchr2_iter(b'\n', b'\r', chunk) {
            if chunk[i] == b'\r' {
                self.breaks += 1;
            } else {
                let after_cr = if i == 0 { self.pending_cr } else { chunk[i - 1] == b'\r' };
                if !after_cr {
                    self.breaks += 1;
                }
            }
        }
        if let Some(&last) = chunk.last() {
            self.pending_cr = last == b'\r';
        }
    }

    /// UTF-16 처리 (2바이트 코드 유닛 단위)
    fn feed_u16(&mut self, chunk: &[u8]) {
        let mut rest = chunk;
        // 직전 블록에서 남은 1바이트가 있으면 이번 블록 첫 바이트와 합쳐 처리
        if let Some(first) = self.carry.take() {
            match rest.split_first() {
                Some((&second, tail)) => {
                    self.on_unit([first, second]);
                    rest = tail;
                }
                None => {
                    self.carry = Some(first);
                    return;
                }
            }
        }
        let (pairs, remainder) = rest.as_chunks::<2>();
        // 코드 유닛 단위 순회
        for &pair in pairs {
            self.on_unit(pair);
        }
        if let [odd] = remainder {
            self.carry = Some(*odd);
        }
    }

    /// UTF-16 코드 유닛 하나 처리
    fn on_unit(&mut self, raw: [u8; 2]) {
        let unit = match self.unit {
            Unit::U16Be => u16::from_be_bytes(raw),
            _ => u16::from_le_bytes(raw),
        };
        match unit {
            0x000D => {
                self.breaks += 1;
                self.pending_cr = true;
            }
            0x000A => {
                if !self.pending_cr {
                    self.breaks += 1;
                }
                self.pending_cr = false;
            }
            _ => self.pending_cr = false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::{Charset, encode};

    /// 한 번에 입력해서 줄 수를 센다
    fn count(bytes: &[u8], cs: Charset) -> u64 {
        let mut c = LineCounter::new(cs);
        c.feed(bytes);
        c.finish()
    }

    #[test]
    fn counts_all_line_break_kinds() {
        assert_eq!(count(b"", Charset::Utf8), 1);
        assert_eq!(count(b"a", Charset::Utf8), 1);
        assert_eq!(count(b"a\n", Charset::Utf8), 2);
        assert_eq!(count(b"a\r\nb\r\n", Charset::Utf8), 3);
        assert_eq!(count(b"a\rb", Charset::Utf8), 2);
        assert_eq!(count(b"a\n\nb\r\r\nc", Charset::Utf8), 5);
    }

    #[test]
    fn crlf_split_across_chunks() {
        let mut c = LineCounter::new(Charset::Utf8);
        c.feed(b"a\r");
        c.feed(b"\nb");
        assert_eq!(c.finish(), 2);
    }

    #[test]
    fn utf16_split_across_odd_chunks() {
        let cs = Charset::Utf16Le { bom: true };
        let bytes = encode("가\r\n나\n다", cs).unwrap();
        // 1바이트씩 쪼개서 넣어도 결과가 같아야 한다
        let mut c = LineCounter::new(cs);
        for b in &bytes {
            c.feed(std::slice::from_ref(b));
        }
        assert_eq!(c.finish(), 3);
        assert_eq!(count(&encode("a\rb", Charset::Utf16Be { bom: false }).unwrap(), Charset::Utf16Be { bom: false }), 2);
    }

    #[test]
    fn line_ending_detection() {
        assert_eq!(detect_line_ending("a\r\nb\r\nc\n"), Some(LineEnding::CrLf));
        assert_eq!(detect_line_ending("a\nb\n"), Some(LineEnding::Lf));
        assert_eq!(detect_line_ending("a\rb\r"), Some(LineEnding::Cr));
        assert_eq!(detect_line_ending("abc"), None);
    }
}
