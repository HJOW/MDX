//! Server-Sent Events 읽기.

use std::io::{BufRead, BufReader, Read};

/// 이벤트 하나의 최대 크기. 잘못된 서버가 메모리를 채우지 못하게 한다.
const MAX_EVENT_BYTES: usize = 16 * 1024 * 1024;

/// SSE 스트림에서 `data:` 내용을 차례로 읽는다. 이벤트 종류는 세 API 모두 JSON 안에도 들어 있어 쓰지 않는다.
pub struct SseReader<R> {
    reader: BufReader<R>,
}

impl<R: Read> SseReader<R> {
    /// 응답 본문에서 만든다.
    pub fn new(reader: R) -> Self {
        SseReader { reader: BufReader::new(reader) }
    }

    /// 다음 이벤트의 데이터를 돌려준다. 스트림이 끝나면 `None`.
    pub fn next_data(&mut self) -> std::io::Result<Option<String>> {
        let mut data: Option<String> = None;
        let mut line = Vec::new();
        // 빈 줄이 나올 때까지 data 줄을 모은다 (여러 줄이면 줄바꿈으로 잇는 것이 표준)
        loop {
            line.clear();
            let limit = (MAX_EVENT_BYTES + 1) as u64;
            if self.reader.by_ref().take(limit).read_until(b'\n', &mut line)? == 0 {
                return Ok(data);
            }
            if line.len() + data.as_ref().map_or(0, String::len) > MAX_EVENT_BYTES {
                return Err(std::io::Error::other("SSE event too large"));
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line.is_empty() {
                if data.is_some() {
                    return Ok(data);
                }
                continue;
            }
            // data 이외의 줄(event, id, 주석)은 건너뛴다
            if let Some(rest) = line.strip_prefix(b"data:") {
                let text = String::from_utf8_lossy(rest.strip_prefix(b" ").unwrap_or(rest));
                match &mut data {
                    Some(data) => {
                        data.push('\n');
                        data.push_str(&text);
                    }
                    None => data = Some(text.into_owned()),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events_with_mixed_line_endings() {
        let raw = ": ping\r\n\r\nevent: a\r\ndata: {\"x\":1}\r\n\r\ndata:한\ndata: 글\n\n\ndata: [DONE]";
        let mut sse = SseReader::new(raw.as_bytes());
        assert_eq!(sse.next_data().unwrap().as_deref(), Some("{\"x\":1}"));
        assert_eq!(sse.next_data().unwrap().as_deref(), Some("한\n글"));
        assert_eq!(sse.next_data().unwrap().as_deref(), Some("[DONE]"));
        assert_eq!(sse.next_data().unwrap(), None);
    }
}
