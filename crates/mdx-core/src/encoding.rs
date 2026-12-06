//! 캐릭터셋 탐지 및 디코딩/인코딩.
//!
//! - 파일을 열 때: [`detect`] 로 캐릭터셋을 추정 → [`decode`] 로 UTF-8 문자열화
//! - 다른 캐릭터셋으로 다시 열기: 사용자가 고른 [`Charset`] 으로 [`decode`] 재실행
//! - 저장 시 캐릭터셋 지정: [`encode`] (표현 불가 문자가 있으면 오류로 알려 사용자에게 확인)
//!
//! 내부 텍스트 표현은 항상 UTF-8 이다.
//! 대용량 파일은 이 모듈의 함수를 블록 단위로 호출하는 스트리밍 경로를 Phase 3 에서 추가한다.

use encoding_rs::{EncoderResult, Encoding, UTF_8, UTF_16BE, UTF_16LE};
use thiserror::Error;

/// 캐릭터셋 탐지에 사용하는 최대 표본 크기.
/// 대용량 파일이라도 앞부분만 읽어 탐지하여 메모리 사용을 제한한다.
pub const DETECT_SAMPLE_BYTES: usize = 64 * 1024;

/// UTF-8 BOM 바이트열
pub const BOM_UTF8: &[u8] = &[0xEF, 0xBB, 0xBF];
/// UTF-16 LE BOM 바이트열
pub const BOM_UTF16LE: &[u8] = &[0xFF, 0xFE];
/// UTF-16 BE BOM 바이트열
pub const BOM_UTF16BE: &[u8] = &[0xFE, 0xFF];

/// 파일의 캐릭터셋.
///
/// UTF-8/UTF-16 은 BOM 유무까지 기억해야 저장 시 원본 형식을 그대로 유지할 수 있으므로
/// 별도 변형으로 다룬다. 그 외 레거시 인코딩(EUC-KR, Shift_JIS 등)은 encoding_rs 에 위임한다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charset {
    /// UTF-8 (BOM 없음) — 새 파일의 기본값
    #[default]
    Utf8,
    /// UTF-8 (BOM 있음)
    Utf8Bom,
    /// UTF-16 리틀 엔디언
    Utf16Le { bom: bool },
    /// UTF-16 빅 엔디언
    Utf16Be { bom: bool },
    /// ASCII 호환 레거시 인코딩 (EUC-KR(CP949), Shift_JIS, GBK, Big5, windows-125x 등)
    Legacy(&'static Encoding),
}

impl Charset {
    /// encoding_rs 의 Encoding 을 Charset 으로 변환한다. (UTF-8/16 은 BOM 없음으로 간주)
    pub fn from_encoding(enc: &'static Encoding) -> Charset {
        if enc == UTF_8 {
            Charset::Utf8
        } else if enc == UTF_16LE {
            Charset::Utf16Le { bom: false }
        } else if enc == UTF_16BE {
            Charset::Utf16Be { bom: false }
        } else {
            Charset::Legacy(enc)
        }
    }

    /// 사용자/MCP 입력 라벨을 해석한다.
    /// 예: "utf-8", "utf-8-bom", "utf-16le", "utf-16be-bom", "euc-kr", "cp949", "shift_jis"
    pub fn from_label(label: &str) -> Option<Charset> {
        let normalized = label.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "utf-8" | "utf8" => return Some(Charset::Utf8),
            "utf-8-bom" | "utf8-bom" | "utf-8 bom" | "utf-8 (bom)" => return Some(Charset::Utf8Bom),
            "utf-16le" | "utf-16" => return Some(Charset::Utf16Le { bom: false }),
            "utf-16le-bom" => return Some(Charset::Utf16Le { bom: true }),
            "utf-16be" => return Some(Charset::Utf16Be { bom: false }),
            "utf-16be-bom" => return Some(Charset::Utf16Be { bom: true }),
            "cp949" | "ms949" | "uhc" => return Some(Charset::Legacy(encoding_rs::EUC_KR)),
            _ => {}
        }
        Encoding::for_label(normalized.as_bytes()).map(Charset::from_encoding)
    }

    /// 저장 시 파일 앞에 붙일 BOM (없으면 빈 슬라이스)
    pub fn bom(&self) -> &'static [u8] {
        match self {
            Charset::Utf8Bom => BOM_UTF8,
            Charset::Utf16Le { bom: true } => BOM_UTF16LE,
            Charset::Utf16Be { bom: true } => BOM_UTF16BE,
            _ => &[],
        }
    }

    /// 대응하는 encoding_rs Encoding
    pub fn encoding(&self) -> &'static Encoding {
        match self {
            Charset::Utf8 | Charset::Utf8Bom => UTF_8,
            Charset::Utf16Le { .. } => UTF_16LE,
            Charset::Utf16Be { .. } => UTF_16BE,
            Charset::Legacy(enc) => enc,
        }
    }

    /// ASCII 호환 여부. true 이면 줄바꿈(0x0A/0x0D)을 바이트 단위로 바로 찾을 수 있다.
    /// (UTF-8 및 EUC-KR/Shift_JIS/GBK/Big5 는 다바이트 문자의 후행 바이트가 0x0A/0x0D 가 될 수 없음)
    pub fn is_ascii_compatible(&self) -> bool {
        match self {
            Charset::Utf16Le { .. } | Charset::Utf16Be { .. } => false,
            Charset::Legacy(enc) => enc.is_ascii_compatible(),
            _ => true,
        }
    }

    /// 상태 표시줄에 표시할 이름
    pub fn display_name(&self) -> String {
        match self {
            Charset::Utf8 => "UTF-8".to_string(),
            Charset::Utf8Bom => "UTF-8 (BOM)".to_string(),
            Charset::Utf16Le { bom: false } => "UTF-16 LE".to_string(),
            Charset::Utf16Le { bom: true } => "UTF-16 LE (BOM)".to_string(),
            Charset::Utf16Be { bom: false } => "UTF-16 BE".to_string(),
            Charset::Utf16Be { bom: true } => "UTF-16 BE (BOM)".to_string(),
            Charset::Legacy(enc) if *enc == encoding_rs::EUC_KR => "EUC-KR (CP949)".to_string(),
            Charset::Legacy(enc) => enc.name().to_string(),
        }
    }
}

/// "다시 열기 / 저장 시 캐릭터셋 지정" 메뉴에 보여 줄 캐릭터셋 목록.
///
/// ISO-2022-JP 는 상태 기반 인코딩이라 줄 단위 처리와 맞지 않아 제외한다.
pub fn selectable_charsets() -> Vec<Charset> {
    // 메뉴 표시 순서: 유니코드 → 한국어 → 일본어 → 중국어 → 유럽/기타
    let legacy: [&'static Encoding; 22] = [
        encoding_rs::EUC_KR,
        encoding_rs::SHIFT_JIS,
        encoding_rs::EUC_JP,
        encoding_rs::GBK,
        encoding_rs::GB18030,
        encoding_rs::BIG5,
        encoding_rs::WINDOWS_1250,
        encoding_rs::WINDOWS_1251,
        encoding_rs::WINDOWS_1252,
        encoding_rs::WINDOWS_1253,
        encoding_rs::WINDOWS_1254,
        encoding_rs::WINDOWS_1255,
        encoding_rs::WINDOWS_1256,
        encoding_rs::WINDOWS_1257,
        encoding_rs::WINDOWS_1258,
        encoding_rs::WINDOWS_874,
        encoding_rs::ISO_8859_2,
        encoding_rs::ISO_8859_5,
        encoding_rs::ISO_8859_15,
        encoding_rs::KOI8_R,
        encoding_rs::KOI8_U,
        encoding_rs::IBM866,
    ];
    let mut list = vec![
        Charset::Utf8,
        Charset::Utf8Bom,
        Charset::Utf16Le { bom: true },
        Charset::Utf16Be { bom: true },
    ];
    // 레거시 인코딩을 메뉴 목록에 추가
    for enc in legacy {
        list.push(Charset::Legacy(enc));
    }
    list
}

/// 캐릭터셋 탐지 옵션
#[derive(Clone, Copy, Debug, Default)]
pub struct DetectOptions<'a> {
    /// 지역 힌트 (소문자 국가 최상위 도메인 형식, 예: b"kr").
    /// 애매한 경우 해당 지역 인코딩(예: EUC-KR)을 우선한다.
    pub region_hint: Option<&'a [u8]>,
}

/// 파일 앞부분 표본으로 캐릭터셋을 추정한다.
///
/// - `sample`   : 파일 앞부분 (최대 [`DETECT_SAMPLE_BYTES`] 권장)
/// - `complete` : 표본이 파일 전체이면 true (잘린 다바이트 문자 판정에 사용)
///
/// 판정 순서: BOM → UTF-16(BOM 없음) 휴리스틱 → UTF-8 유효성 → chardetng 통계 추정
pub fn detect(sample: &[u8], complete: bool, options: DetectOptions<'_>) -> Charset {
    // 1) BOM
    if sample.starts_with(BOM_UTF8) {
        return Charset::Utf8Bom;
    }
    if sample.starts_with(BOM_UTF16LE) {
        return Charset::Utf16Le { bom: true };
    }
    if sample.starts_with(BOM_UTF16BE) {
        return Charset::Utf16Be { bom: true };
    }

    // 2) BOM 없는 UTF-16: ASCII 위주 텍스트라면 짝수/홀수 위치 한쪽에 0x00 이 몰린다.
    if let Some(cs) = detect_utf16_without_bom(sample) {
        return cs;
    }

    // 3) UTF-8 유효성 (표본 끝에서 잘린 다바이트 문자는 허용)
    match std::str::from_utf8(sample) {
        Ok(_) => return Charset::Utf8,
        Err(e) => {
            let truncated_at_end = e.error_len().is_none() && !complete;
            if truncated_at_end {
                return Charset::Utf8;
            }
        }
    }

    // 4) 통계 기반 추정 (레거시 인코딩)
    let mut detector =
        chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(sample, complete);
    let guessed = detector.guess(options.region_hint, chardetng::Utf8Detection::Allow);
    Charset::from_encoding(guessed)
}

/// BOM 없는 UTF-16 추정 (0x00 바이트 분포 휴리스틱)
fn detect_utf16_without_bom(sample: &[u8]) -> Option<Charset> {
    // 너무 짧은 표본은 판단하지 않는다
    const MIN_SAMPLE: usize = 16;
    if sample.len() < MIN_SAMPLE {
        return None;
    }
    let pairs = sample.len() / 2;
    let (mut zero_even, mut zero_odd) = (0usize, 0usize);
    // 2바이트 단위로 짝수/홀수 위치의 0x00 개수를 센다
    for pair in sample.as_chunks::<2>().0 {
        if pair[0] == 0 {
            zero_even += 1;
        }
        if pair[1] == 0 {
            zero_odd += 1;
        }
    }
    let ratio = |n: usize| n as f64 / pairs as f64;
    if ratio(zero_odd) > 0.3 && ratio(zero_even) < 0.05 {
        Some(Charset::Utf16Le { bom: false })
    } else if ratio(zero_even) > 0.3 && ratio(zero_odd) < 0.05 {
        Some(Charset::Utf16Be { bom: false })
    } else {
        None
    }
}

/// 디코딩 결과
#[derive(Debug)]
pub struct Decoded {
    /// UTF-8 로 변환된 텍스트
    pub text: String,
    /// 잘못된 바이트열이 있어 U+FFFD 로 치환되었는지 여부
    /// (true 이면 UI 에서 "다른 캐릭터셋으로 다시 열기"를 권장한다)
    pub had_errors: bool,
}

/// 바이트열을 지정한 캐릭터셋으로 디코딩한다. 앞의 BOM 은 제거한다.
pub fn decode(bytes: &[u8], charset: Charset) -> Decoded {
    let body = strip_bom(bytes, charset);
    let (text, had_errors) = charset.encoding().decode_without_bom_handling(body);
    Decoded { text: text.into_owned(), had_errors }
}

/// 캐릭터셋에 해당하는 BOM 이 앞에 있으면 제거한 슬라이스를 돌려준다.
fn strip_bom(bytes: &[u8], charset: Charset) -> &[u8] {
    let bom: &[u8] = match charset {
        Charset::Utf8 | Charset::Utf8Bom => BOM_UTF8,
        Charset::Utf16Le { .. } => BOM_UTF16LE,
        Charset::Utf16Be { .. } => BOM_UTF16BE,
        Charset::Legacy(_) => &[],
    };
    bytes.strip_prefix(bom).unwrap_or(bytes)
}

/// 인코딩 오류
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EncodeError {
    /// 대상 캐릭터셋으로 표현할 수 없는 문자가 있음
    #[error("'{ch}' (U+{code:04X}) 문자는 {charset} 으로 저장할 수 없습니다 (바이트 위치 {byte_offset})", code = *ch as u32)]
    Unmappable {
        /// 표현 불가 문자
        ch: char,
        /// UTF-8 텍스트 내 바이트 위치
        byte_offset: usize,
        /// 대상 캐릭터셋 이름
        charset: String,
    },
}

/// 텍스트를 지정한 캐릭터셋으로 인코딩한다. (BOM 포함)
///
/// 표현할 수 없는 문자가 있으면 [`EncodeError::Unmappable`] 을 돌려준다.
/// 이때 UI 는 "취소 / '?' 로 치환 후 저장" 을 사용자에게 묻고, 치환을 고르면 [`encode_lossy`] 를 쓴다.
pub fn encode(text: &str, charset: Charset) -> Result<Vec<u8>, EncodeError> {
    encode_impl(text, charset, false)
}

/// 표현할 수 없는 문자를 '?' 로 치환하여 인코딩한다. (BOM 포함)
pub fn encode_lossy(text: &str, charset: Charset) -> Vec<u8> {
    encode_impl(text, charset, true).expect("치환 모드에서는 오류가 발생하지 않음")
}

/// 인코딩 공통 구현
fn encode_impl(text: &str, charset: Charset, lossy: bool) -> Result<Vec<u8>, EncodeError> {
    let mut out = Vec::with_capacity(text.len() + 4);
    out.extend_from_slice(charset.bom());

    match charset {
        Charset::Utf8 | Charset::Utf8Bom => out.extend_from_slice(text.as_bytes()),
        // encoding_rs 는 UTF-16 인코더를 제공하지 않으므로 직접 변환한다
        Charset::Utf16Le { .. } => {
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        Charset::Utf16Be { .. } => {
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
        }
        Charset::Legacy(enc) => {
            let mut encoder = enc.new_encoder();
            let mut read_total = 0usize;
            // 출력 버퍼가 부족하면 늘리고, 표현 불가 문자를 만나면 오류 또는 '?' 치환 후 계속
            loop {
                let remaining = &text[read_total..];
                let needed = encoder
                    .max_buffer_length_from_utf8_without_replacement(remaining.len())
                    .unwrap_or(remaining.len() * 4);
                out.reserve(needed.max(16));
                let (result, read) =
                    encoder.encode_from_utf8_to_vec_without_replacement(remaining, &mut out, true);
                read_total += read;
                match result {
                    EncoderResult::InputEmpty => break,
                    EncoderResult::OutputFull => continue,
                    EncoderResult::Unmappable(ch) => {
                        if lossy {
                            out.push(b'?');
                        } else {
                            return Err(EncodeError::Unmappable {
                                ch,
                                byte_offset: read_total - ch.len_utf8(),
                                charset: charset.display_name(),
                            });
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bom_detection() {
        assert_eq!(detect(b"\xEF\xBB\xBFabc", true, DetectOptions::default()), Charset::Utf8Bom);
        assert_eq!(detect(b"\xFF\xFEa\x00", true, DetectOptions::default()), Charset::Utf16Le { bom: true });
        assert_eq!(detect(b"\xFE\xFF\x00a", true, DetectOptions::default()), Charset::Utf16Be { bom: true });
    }

    #[test]
    fn utf8_and_truncated_utf8() {
        let s = "안녕하세요 hello".as_bytes();
        assert_eq!(detect(s, true, DetectOptions::default()), Charset::Utf8);
        // 표본 끝에서 다바이트 문자가 잘린 경우에도 UTF-8 로 본다
        assert_eq!(detect(&s[..4], false, DetectOptions::default()), Charset::Utf8);
    }

    #[test]
    fn euc_kr_detection_and_roundtrip() {
        let text = "한글 텍스트 파일입니다. 캐릭터셋 탐지 테스트용 문장입니다.";
        let bytes = encode(text, Charset::Legacy(encoding_rs::EUC_KR)).unwrap();
        let detected = detect(&bytes, true, DetectOptions { region_hint: Some(b"kr") });
        assert_eq!(detected, Charset::Legacy(encoding_rs::EUC_KR));
        let decoded = decode(&bytes, detected);
        assert!(!decoded.had_errors);
        assert_eq!(decoded.text, text);
    }

    #[test]
    fn utf16_roundtrip_with_bom() {
        let text = "abc 한글";
        for cs in [Charset::Utf16Le { bom: true }, Charset::Utf16Be { bom: true }] {
            let bytes = encode(text, cs).unwrap();
            assert_eq!(detect(&bytes, true, DetectOptions::default()), cs);
            assert_eq!(decode(&bytes, cs).text, text);
        }
    }

    #[test]
    fn utf16_without_bom_heuristic() {
        let bytes = encode("plain ascii text in utf-16", Charset::Utf16Le { bom: false }).unwrap();
        assert_eq!(detect(&bytes, true, DetectOptions::default()), Charset::Utf16Le { bom: false });
    }

    #[test]
    fn unmappable_character_reports_error_and_lossy_replaces() {
        let cs = Charset::Legacy(encoding_rs::EUC_KR);
        let err = encode("a😀b", cs).unwrap_err();
        assert_eq!(
            err,
            EncodeError::Unmappable { ch: '😀', byte_offset: 1, charset: cs.display_name() }
        );
        assert_eq!(encode_lossy("a😀b", cs), b"a?b");
    }

    #[test]
    fn label_parsing() {
        assert_eq!(Charset::from_label("CP949"), Some(Charset::Legacy(encoding_rs::EUC_KR)));
        assert_eq!(Charset::from_label("utf-8-bom"), Some(Charset::Utf8Bom));
        assert_eq!(Charset::from_label("shift_jis"), Some(Charset::Legacy(encoding_rs::SHIFT_JIS)));
        assert_eq!(Charset::from_label("no-such-charset"), None);
    }
}
