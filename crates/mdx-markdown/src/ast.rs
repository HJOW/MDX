//! Markdown 문서 파서 (CommonMark + GFM + YAML front matter 숨김 + 제한된 안전 HTML, D-16).

use pulldown_cmark::{Alignment as CmAlignment, CodeBlockKind, Event, HeadingLevel, MetadataBlockKind, Options, Parser, Tag, TagEnd};

/// 인라인 서식 속성
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InlineStyle {
    /// 굵게
    pub bold: bool,
    /// 기울임
    pub italic: bool,
    /// 취소선
    pub strikethrough: bool,
    /// 인라인 코드
    pub code: bool,
    /// 아래 첨자 (`<sub>`)
    pub subscript: bool,
    /// 위 첨자 (`<sup>`)
    pub superscript: bool,
    /// 키보드 입력 (`<kbd>`)
    pub kbd: bool,
    /// 하이퍼링크 대상 (외부 URL, 상대 .md 경로, `#앵커`)
    pub link: Option<String>,
}

/// 인라인 텍스트 조각
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InlineRun {
    /// 텍스트 내용
    pub text: String,
    /// 적용할 서식
    pub style: InlineStyle,
}

/// 표 열 정렬
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableAlignment {
    /// 기본
    None,
    /// 왼쪽
    Left,
    /// 가운데
    Center,
    /// 오른쪽
    Right,
}

impl From<CmAlignment> for TableAlignment {
    fn from(a: CmAlignment) -> Self {
        match a {
            CmAlignment::None => TableAlignment::None,
            CmAlignment::Left => TableAlignment::Left,
            CmAlignment::Center => TableAlignment::Center,
            CmAlignment::Right => TableAlignment::Right,
        }
    }
}

/// 목록 항목
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// 작업 목록 체크 상태 (`Some(true)` = `[x]`, `Some(false)` = `[ ]`, `None` = 일반 목록)
    pub checked: Option<bool>,
    /// 항목 내부 블록들
    pub blocks: Vec<DocBlock>,
}

/// 파싱된 Markdown 문서 블록
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocBlock {
    /// 제목 (`h1`..`h6`) 및 앵커 슬러그
    Heading {
        /// 제목 수준 (1..=6)
        level: u8,
        /// `#앵커` 이동용 ID
        anchor: String,
        /// 인라인 내용
        runs: Vec<InlineRun>,
    },
    /// 문단
    Paragraph {
        /// 인라인 내용
        runs: Vec<InlineRun>,
    },
    /// 인용 블록
    BlockQuote {
        /// 내부 블록 목록
        blocks: Vec<DocBlock>,
    },
    /// 순서/비순서 목록
    List {
        /// 순서 있는 목록 여부
        ordered: bool,
        /// 시작 번호
        start: u64,
        /// 항목 목록
        items: Vec<ListItem>,
    },
    /// 코드 블록 (`is_mermaid` 가 true 면 Mermaid 도표 대상)
    CodeBlock {
        /// 언어 이름 (예: `"rust"`, `"mermaid"`)
        language: Option<String>,
        /// 코드 원문
        code: String,
        /// Mermaid 도표 여부
        is_mermaid: bool,
    },
    /// 표
    Table {
        /// 열 정렬
        alignments: Vec<TableAlignment>,
        /// 머리글 행 셀 목록
        headers: Vec<Vec<InlineRun>>,
        /// 본문 행 × 셀 목록
        rows: Vec<Vec<Vec<InlineRun>>>,
    },
    /// 수평선
    ThematicBreak,
    /// 이미지
    Image {
        /// 경로 또는 URL
        url: String,
        /// 대체 텍스트
        alt: String,
        /// 제목
        title: String,
    },
    /// 각주 정의
    FootnoteDefinition {
        /// 각주 라벨
        label: String,
        /// 내부 블록
        blocks: Vec<DocBlock>,
    },
    /// `<details>` 접기 블록
    Details {
        /// 요약 문구 (`<summary>`)
        summary: String,
        /// 내부 블록
        blocks: Vec<DocBlock>,
    },
    /// 허용되지 않은 HTML 원문 표시 (D-16)
    RawHtml(String),
}

/// 파싱된 Markdown 문서
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkdownDocument {
    /// 최상위 블록 목록 (YAML front matter 는 숨김)
    pub blocks: Vec<DocBlock>,
}

/// 파서 진행 중 컨테이너 프레임
enum Frame {
    Root(Vec<DocBlock>),
    Heading { level: u8, id: Option<String>, runs: Vec<InlineRun> },
    Paragraph(Vec<InlineRun>),
    BlockQuote(Vec<DocBlock>),
    List { ordered: bool, start: u64, items: Vec<ListItem> },
    ListItem { checked: Option<bool>, blocks: Vec<DocBlock> },
    CodeBlock { language: Option<String>, text: String },
    Table {
        alignments: Vec<TableAlignment>,
        headers: Vec<Vec<InlineRun>>,
        rows: Vec<Vec<Vec<InlineRun>>>,
        in_head: bool,
        current_row: Vec<Vec<InlineRun>>,
        current_cell: Vec<InlineRun>,
        in_cell: bool,
    },
    Footnote { label: String, blocks: Vec<DocBlock> },
    Image { url: String, title: String, alt: String },
    Details { summary: String, in_summary: bool, blocks: Vec<DocBlock> },
    MetadataBlock,
}

/// Markdown 원문을 [`MarkdownDocument`] 로 파싱한다.
pub fn parse_markdown(src: &str) -> MarkdownDocument {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_HEADING_ATTRIBUTES);
    opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);
    opts.insert(Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS);

    let parser = Parser::new_ext(src, opts);
    let mut stack: Vec<Frame> = vec![Frame::Root(Vec::new())];
    let mut style = InlineStyle::default();
    let mut link_stack: Vec<Option<String>> = Vec::new();
    let mut used_anchors: Vec<String> = Vec::new();

    // pulldown-cmark 이벤트를 순회하며 블록 AST 를 조립한다
    for ev in parser {
        match ev {
            Event::Start(tag) => match tag {
                Tag::MetadataBlock(MetadataBlockKind::YamlStyle | MetadataBlockKind::PlusesStyle) => {
                    stack.push(Frame::MetadataBlock);
                }
                Tag::Heading { level, id, .. } => {
                    let lvl = heading_level_num(level);
                    stack.push(Frame::Heading {
                        level: lvl,
                        id: id.map(|s| s.into_string()),
                        runs: Vec::new(),
                    });
                }
                Tag::Paragraph => {
                    stack.push(Frame::Paragraph(Vec::new()));
                }
                Tag::BlockQuote(_) => {
                    stack.push(Frame::BlockQuote(Vec::new()));
                }
                Tag::List(start) => {
                    stack.push(Frame::List {
                        ordered: start.is_some(),
                        start: start.unwrap_or(1),
                        items: Vec::new(),
                    });
                }
                Tag::Item => {
                    stack.push(Frame::ListItem { checked: None, blocks: Vec::new() });
                }
                Tag::CodeBlock(kind) => {
                    let language = match kind {
                        CodeBlockKind::Indented => None,
                        CodeBlockKind::Fenced(info) => {
                            let lang = info.split_whitespace().next().unwrap_or("").trim();
                            if lang.is_empty() { None } else { Some(lang.to_string()) }
                        }
                    };
                    stack.push(Frame::CodeBlock { language, text: String::new() });
                }
                Tag::Table(aligns) => {
                    stack.push(Frame::Table {
                        alignments: aligns.into_iter().map(TableAlignment::from).collect(),
                        headers: Vec::new(),
                        rows: Vec::new(),
                        in_head: false,
                        current_row: Vec::new(),
                        current_cell: Vec::new(),
                        in_cell: false,
                    });
                }
                Tag::TableHead => {
                    if let Some(Frame::Table { in_head, current_row, .. }) = stack.last_mut() {
                        *in_head = true;
                        current_row.clear();
                    }
                }
                Tag::TableRow => {
                    if let Some(Frame::Table { current_row, .. }) = stack.last_mut() {
                        current_row.clear();
                    }
                }
                Tag::TableCell => {
                    if let Some(Frame::Table { current_cell, in_cell, .. }) = stack.last_mut() {
                        current_cell.clear();
                        *in_cell = true;
                    }
                }
                Tag::FootnoteDefinition(label) => {
                    stack.push(Frame::Footnote { label: label.into_string(), blocks: Vec::new() });
                }
                Tag::Image { dest_url, title, .. } => {
                    stack.push(Frame::Image {
                        url: dest_url.into_string(),
                        title: title.into_string(),
                        alt: String::new(),
                    });
                }
                Tag::Emphasis => style.italic = true,
                Tag::Strong => style.bold = true,
                Tag::Strikethrough => style.strikethrough = true,
                Tag::Link { dest_url, .. } => {
                    link_stack.push(style.link.replace(dest_url.into_string()));
                }
                _ => {}
            },
            Event::End(tag_end) => match tag_end {
                TagEnd::MetadataBlock(_) => {
                    if matches!(stack.last(), Some(Frame::MetadataBlock)) {
                        stack.pop();
                    }
                }
                TagEnd::Heading(_) => {
                    if let Some(Frame::Heading { level, id, runs }) = stack.pop() {
                        let text: String = runs.iter().map(|r| r.text.as_str()).collect();
                        let base_anchor = id.unwrap_or_else(|| slugify_anchor(&text));
                        let anchor = uniquify_anchor(&base_anchor, &mut used_anchors);
                        push_block(&mut stack, DocBlock::Heading { level, anchor, runs });
                    }
                }
                TagEnd::Paragraph => {
                    if let Some(Frame::Paragraph(runs)) = stack.pop()
                        && !runs.is_empty()
                    {
                        push_block(&mut stack, DocBlock::Paragraph { runs });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    if let Some(Frame::BlockQuote(blocks)) = stack.pop() {
                        push_block(&mut stack, DocBlock::BlockQuote { blocks });
                    }
                }
                TagEnd::List(_) => {
                    if let Some(Frame::List { ordered, start, items }) = stack.pop() {
                        push_block(&mut stack, DocBlock::List { ordered, start, items });
                    }
                }
                TagEnd::Item => {
                    if let Some(Frame::ListItem { checked, blocks }) = stack.pop()
                        && let Some(Frame::List { items, .. }) = stack.last_mut()
                    {
                        items.push(ListItem { checked, blocks });
                    }
                }
                TagEnd::CodeBlock => {
                    if let Some(Frame::CodeBlock { language, text }) = stack.pop() {
                        let is_mermaid = language.as_deref().is_some_and(|l| l.eq_ignore_ascii_case("mermaid"));
                        push_block(&mut stack, DocBlock::CodeBlock { language, code: text, is_mermaid });
                    }
                }
                TagEnd::TableCell => {
                    if let Some(Frame::Table { current_row, current_cell, in_cell, .. }) = stack.last_mut() {
                        current_row.push(std::mem::take(current_cell));
                        *in_cell = false;
                    }
                }
                TagEnd::TableHead => {
                    if let Some(Frame::Table { headers, current_row, in_head, .. }) = stack.last_mut() {
                        *headers = std::mem::take(current_row);
                        *in_head = false;
                    }
                }
                TagEnd::TableRow => {
                    if let Some(Frame::Table { rows, current_row, in_head, .. }) = stack.last_mut()
                        && !*in_head
                    {
                        rows.push(std::mem::take(current_row));
                    }
                }
                TagEnd::Table => {
                    if let Some(Frame::Table { alignments, headers, rows, .. }) = stack.pop() {
                        push_block(&mut stack, DocBlock::Table { alignments, headers, rows });
                    }
                }
                TagEnd::FootnoteDefinition => {
                    if let Some(Frame::Footnote { label, blocks }) = stack.pop() {
                        push_block(&mut stack, DocBlock::FootnoteDefinition { label, blocks });
                    }
                }
                TagEnd::Image => {
                    if let Some(Frame::Image { url, title, alt }) = stack.pop() {
                        push_block(&mut stack, DocBlock::Image { url, alt, title });
                    }
                }
                TagEnd::Emphasis => style.italic = false,
                TagEnd::Strong => style.bold = false,
                TagEnd::Strikethrough => style.strikethrough = false,
                TagEnd::Link => {
                    style.link = link_stack.pop().flatten();
                }
                _ => {}
            },
            Event::Text(t) => {
                if matches!(stack.last(), Some(Frame::MetadataBlock)) {
                    continue;
                }
                if let Some(Frame::Details { in_summary: true, summary, .. }) = stack.last_mut() {
                    summary.push_str(&t);
                    continue;
                }
                push_inline_text(&mut stack, &t, &style);
            }
            Event::Code(t) => {
                let mut code_style = style.clone();
                code_style.code = true;
                push_inline_text(&mut stack, &t, &code_style);
            }
            Event::SoftBreak => {
                push_inline_text(&mut stack, " ", &style);
            }
            Event::HardBreak => {
                push_inline_text(&mut stack, "\n", &style);
            }
            Event::Rule => {
                push_block(&mut stack, DocBlock::ThematicBreak);
            }
            Event::TaskListMarker(checked) => {
                if let Some(Frame::ListItem { checked: c, .. }) = stack.last_mut() {
                    *c = Some(checked);
                }
            }
            Event::FootnoteReference(label) => {
                let mut f_style = style.clone();
                f_style.superscript = true;
                push_inline_text(&mut stack, &format!("[{}]", label), &f_style);
            }
            Event::Html(html) | Event::InlineHtml(html) => {
                handle_html_fragment(&html, &mut stack, &mut style);
            }
            _ => {}
        }
    }

    // 닫히지 않은 `<details>` 가 있으면 안전하게 플러시
    while stack.len() > 1 {
        match stack.pop() {
            Some(Frame::Details { summary, blocks, .. }) => {
                push_block(&mut stack, DocBlock::Details { summary, blocks });
            }
            Some(Frame::Paragraph(runs)) if !runs.is_empty() => {
                push_block(&mut stack, DocBlock::Paragraph { runs });
            }
            _ => {}
        }
    }

    let blocks = match stack.pop() {
        Some(Frame::Root(b)) => b,
        _ => Vec::new(),
    };
    MarkdownDocument { blocks }
}

/// 현재 최상단 컨테이너에 블록을 추가한다.
fn push_block(stack: &mut [Frame], block: DocBlock) {
    match stack.last_mut() {
        Some(Frame::Root(b))
        | Some(Frame::BlockQuote(b))
        | Some(Frame::ListItem { blocks: b, .. })
        | Some(Frame::Footnote { blocks: b, .. })
        | Some(Frame::Details { blocks: b, .. }) => b.push(block),
        _ => {}
    }
}

/// 현재 인라인/코드/이미지 프레임에 텍스트를 덧붙인다.
fn push_inline_text(stack: &mut [Frame], text: &str, style: &InlineStyle) {
    match stack.last_mut() {
        Some(Frame::Heading { runs, .. }) | Some(Frame::Paragraph(runs)) => {
            append_run(runs, text, style);
        }
        Some(Frame::Table { current_cell, in_cell: true, .. }) => {
            append_run(current_cell, text, style);
        }
        Some(Frame::CodeBlock { text: buf, .. }) => buf.push_str(text),
        Some(Frame::Image { alt, .. }) => alt.push_str(text),
        // 빈 줄 없이 이어진 목록의 항목은 문단으로 감싸지 않고 글자만 온다
        Some(Frame::Details { blocks, .. } | Frame::ListItem { blocks, .. }) => {
            if let Some(DocBlock::Paragraph { runs }) = blocks.last_mut() {
                append_run(runs, text, style);
            } else {
                blocks.push(DocBlock::Paragraph {
                    runs: vec![InlineRun { text: text.to_string(), style: style.clone() }],
                });
            }
        }
        _ => {}
    }
}

/// 인접한 동일 스타일 런은 하나로 합친다.
fn append_run(runs: &mut Vec<InlineRun>, text: &str, style: &InlineStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = runs.last_mut()
        && &last.style == style
    {
        last.text.push_str(text);
        return;
    }
    runs.push(InlineRun { text: text.to_string(), style: style.clone() });
}

/// 제한된 안전 HTML(`<br>`, `<img>`, `<details>/<summary>`, `<sub>/<sup>`, `<kbd>`)만 해석하고 나머지는 원문 표시한다. (D-16)
fn handle_html_fragment(raw: &str, stack: &mut Vec<Frame>, style: &mut InlineStyle) {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();

    if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
        push_inline_text(stack, "\n", style);
        return;
    }
    if lower == "<sub>" {
        style.subscript = true;
        return;
    }
    if lower == "</sub>" {
        style.subscript = false;
        return;
    }
    if lower == "<sup>" {
        style.superscript = true;
        return;
    }
    if lower == "</sup>" {
        style.superscript = false;
        return;
    }
    if lower == "<kbd>" {
        style.kbd = true;
        return;
    }
    if lower == "</kbd>" {
        style.kbd = false;
        return;
    }
    if lower.starts_with("<details") {
        stack.push(Frame::Details {
            summary: String::new(),
            in_summary: false,
            blocks: Vec::new(),
        });
        return;
    }
    if lower == "</details>" {
        if let Some(Frame::Details { summary, blocks, .. }) = stack.pop() {
            push_block(stack, DocBlock::Details { summary, blocks });
        }
        return;
    }
    if lower == "<summary>" {
        if let Some(Frame::Details { in_summary, .. }) = stack.last_mut() {
            *in_summary = true;
        }
        return;
    }
    if lower == "</summary>" {
        if let Some(Frame::Details { in_summary, .. }) = stack.last_mut() {
            *in_summary = false;
        }
        return;
    }
    if lower.starts_with("<img ")
        && let Some(src) = extract_html_attr(trimmed, "src")
    {
        let alt = extract_html_attr(trimmed, "alt").unwrap_or_default();
        let title = extract_html_attr(trimmed, "title").unwrap_or_default();
        push_block(stack, DocBlock::Image { url: src, alt, title });
        return;
    }

    // 그 외 HTML 은 실행/렌더링하지 않고 원문 그대로 표시
    if matches!(stack.last(), Some(Frame::Paragraph(_)) | Some(Frame::Heading { .. })) {
        push_inline_text(stack, trimmed, style);
    } else {
        push_block(stack, DocBlock::RawHtml(trimmed.to_string()));
    }
}

/// HTML 태그 문자열에서 `attr="..."` 또는 `attr='...'` 속성 값을 뽑는다.
fn extract_html_attr(tag: &str, attr: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let needle = format!("{attr}=");
    let idx = lower.find(&needle)?;
    let rest = tag[idx + needle.len()..].trim_start();
    let quote = rest.chars().next()?;
    if quote == '"' || quote == '\'' {
        let after = &rest[1..];
        let end = after.find(quote)?;
        Some(after[..end].to_string())
    } else {
        let end = rest.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(rest.len());
        Some(rest[..end].to_string())
    }
}

/// `HeadingLevel` → 1..=6
fn heading_level_num(lvl: HeadingLevel) -> u8 {
    match lvl {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// 제목 문자열을 `#앵커` 슬러그로 변환한다. (한글/영문/숫자 보존)
pub fn slugify_anchor(title: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in title.trim().chars() {
        if ch.is_alphanumeric() {
            for lc in ch.to_lowercase() {
                slug.push(lc);
            }
            prev_dash = false;
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// 중복 앵커에 `-1`, `-2` 접미사를 붙인다.
fn uniquify_anchor(base: &str, used: &mut Vec<String>) -> String {
    if !used.iter().any(|a| a == base) {
        used.push(base.to_string());
        return base.to_string();
    }
    let mut n = 1usize;
    loop {
        let cand = format!("{base}-{n}");
        if !used.iter().any(|a| a == &cand) {
            used.push(cand.clone());
            return cand;
        }
        n += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_text_of_tight_and_nested_list_items() {
        /// 목록을 "글자[하위 항목]" 형태로 펼친다.
        fn outline(blocks: &[DocBlock]) -> String {
            blocks
                .iter()
                .map(|b| match b {
                    DocBlock::Paragraph { runs } => runs.iter().map(|r| r.text.as_str()).collect(),
                    DocBlock::List { items, .. } => {
                        let items: Vec<String> = items.iter().map(|i| outline(&i.blocks)).collect();
                        format!("[{}]", items.join("|"))
                    }
                    _ => "?".to_string(),
                })
                .collect()
        }
        let outline_of = |src: &str| outline(&parse_markdown(src).blocks);
        assert_eq!(outline_of("- 하나 **굵게**\n- `코드` 둘\n"), "[하나 굵게|코드 둘]");
        assert_eq!(outline_of("1. 하나\n   이어짐\n2. 둘\n"), "[하나 이어짐|둘]");
        assert_eq!(outline_of("- 위\n  - 아래 1\n  - 아래 2\n- 다음\n"), "[위[아래 1|아래 2]|다음]");
        assert_eq!(outline_of("- [x] 완료\n- [ ] 남음\n"), "[완료|남음]");
        // 빈 줄이 있는 목록은 이전과 같다
        assert_eq!(outline_of("- 하나\n\n- 둘\n"), "[하나|둘]");
    }

    #[test]
    fn parses_gfm_frontmatter_and_safe_html() {
        let src = "\
---
title: hidden
---
# 제목 테스트

문단 with **굵게** 그리고 ~~취소선~~<br>줄바꿈 <kbd>Ctrl+S</kbd>.

- [x] 완료 작업
- [ ] 남은 작업

| 이름 | 값 |
|---|---|
| 한글 | 123 |

```mermaid
graph TD
  A-->B
```

<script>alert(1)</script>
";
        let doc = parse_markdown(src);
        assert!(matches!(&doc.blocks[0], DocBlock::Heading { level: 1, anchor, .. } if anchor == "제목-테스트"));
        assert!(matches!(&doc.blocks[1], DocBlock::Paragraph { .. }));
        assert!(matches!(&doc.blocks[2], DocBlock::List { items, .. } if items[0].checked == Some(true) && items[1].checked == Some(false)));
        assert!(matches!(&doc.blocks[3], DocBlock::Table { headers, rows, .. } if headers.len() == 2 && rows.len() == 1));
        assert!(matches!(&doc.blocks[4], DocBlock::CodeBlock { is_mermaid: true, .. }));
        assert!(matches!(&doc.blocks[5], DocBlock::RawHtml(h) if h.contains("<script>")));
    }
}
