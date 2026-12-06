//! 텍스트 편집 보조 도구 (AGENTS.md 세부 기능 13).
//!
//! - 양 끝 공백 제거 (문서/선택 양 끝, 또는 각 줄 양 끝, 또는 줄 끝 공백 제거)
//! - 비정상 공백 치환 (화면상 공백처럼 보이지만 코드값이 일반 ASCII 공백 `U+0020` 이 아닌 문자를 `U+0020` 으로 변경)

/// 줄 끝(개행)은 유지하면서 각 줄의 앞뒤 공백을 제거한다.
pub fn trim_line_ends(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut line_start = 0usize;
    let mut i = 0usize;

    // `\r\n`, `\n`, `\r` 경계를 보존하면서 각 줄 본문만 trim
    while i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            let line = &text[line_start..i];
            out.push_str(line.trim());
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                out.push_str("\r\n");
                i += 2;
            } else {
                out.push(bytes[i] as char);
                i += 1;
            }
            line_start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(text[line_start..].trim());
    out
}

/// 문서(또는 선택 영역) 전체의 앞뒤 공백만 제거한다.
pub fn trim_document_ends(text: &str) -> String {
    text.trim().to_string()
}

/// 각 줄의 뒤쪽(trailing) 공백만 제거한다.
pub fn trim_trailing_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut line_start = 0usize;
    let mut i = 0usize;

    // 줄 끝의 스페이스/탭 등 공백만 제거하고 개행은 그대로 둔다
    while i < bytes.len() {
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
            let line = &text[line_start..i];
            out.push_str(line.trim_end());
            if bytes[i] == b'\r' && bytes.get(i + 1) == Some(&b'\n') {
                out.push_str("\r\n");
                i += 2;
            } else {
                out.push(bytes[i] as char);
                i += 1;
            }
            line_start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(text[line_start..].trim_end());
    out
}

/// 화면상 공백처럼 보이나 일반 공백(`U+0020`)·탭(`\t`)·개행(`\n`, `\r`)이 아닌 문자인지 판별한다.
pub fn is_abnormal_whitespace(c: char) -> bool {
    if matches!(c, ' ' | '\t' | '\n' | '\r') {
        return false;
    }
    c.is_whitespace()
        || matches!(
            c,
            '\u{00A0}' // NO-BREAK SPACE
            | '\u{180E}' // MONGOLIAN VOWEL SEPARATOR
            | '\u{200B}' // ZERO WIDTH SPACE
            | '\u{200C}' // ZERO WIDTH NON-JOINER
            | '\u{200D}' // ZERO WIDTH JOINER
            | '\u{2060}' // WORD JOINER
            | '\u{FEFF}' // ZERO WIDTH NO-BREAK SPACE / BOM
            | '\u{3164}' // HANGUL FILLER
        )
}

/// 비정상 공백 문자를 일반 ASCII 공백(`' '`, `U+0020`)으로 치환하고 (변환된 문자열, 치환 개수) 를 반환한다.
pub fn normalize_abnormal_whitespace(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0usize;
    // 모든 문자를 순회하며 비정상 공백을 일반 공백으로 바꾼다
    for c in text.chars() {
        if is_abnormal_whitespace(c) {
            out.push(' ');
            count += 1;
        } else {
            out.push(c);
        }
    }
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_lines_preserving_line_endings() {
        let src = "  hello  \r\n\t world \t\n  안녕  ";
        assert_eq!(trim_line_ends(src), "hello\r\nworld\n안녕");
        assert_eq!(trim_trailing_whitespace(src), "  hello\r\n\t world\n  안녕");
        assert_eq!(trim_document_ends("  \n hello \n "), "hello");
    }

    #[test]
    fn normalizes_abnormal_spaces() {
        let src = "a\u{00A0}b\u{3000}c\u{200B}d\te\nf ";
        let (out, count) = normalize_abnormal_whitespace(src);
        assert_eq!(count, 3);
        assert_eq!(out, "a b c d\te\nf ");
    }
}
