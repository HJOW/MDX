//! A4 PDF 내보내기 백엔드 (`krilla 0.8`, PLAN.md 7.4).

use std::path::Path;

use krilla::Document;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::num::NormalizedF32;
use krilla::page::PageSettings;
use krilla::paint::{Fill, FillRule, Stroke};
use krilla::text::{Font, TextDirection};

use crate::page::PageSetup;
use crate::scene::{PrintColor, PrintDrawCmd, PrintPage};
use crate::{PrintBackend, PrintError};

/// 시스템에서 PDF 에 임베드할 비례/고정폭 폰트를 찾는다. (한글 지원 우선)
fn load_pdf_fonts() -> (Option<Font>, Option<Font>) {
    let prop_candidates: &[&str] = &[
        #[cfg(windows)]
        r"C:\Windows\Fonts\malgun.ttf",
        #[cfg(windows)]
        r"C:\Windows\Fonts\NanumGothic.ttf",
        #[cfg(windows)]
        r"C:\Windows\Fonts\arial.ttf",
        #[cfg(not(windows))]
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        #[cfg(not(windows))]
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
        #[cfg(not(windows))]
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];
    let mono_candidates: &[&str] = &[
        #[cfg(windows)]
        r"C:\Windows\Fonts\D2Coding-Ver1.3.2-20180524-all.ttc",
        #[cfg(windows)]
        r"C:\Windows\Fonts\consola.ttf",
        #[cfg(not(windows))]
        "/usr/share/fonts/truetype/nanum/NanumGothicCoding.ttf",
        #[cfg(not(windows))]
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ];

    let load_first = |paths: &[&str]| -> Option<Font> {
        for p in paths {
            if let Ok(bytes) = std::fs::read(p)
                && let Some(font) = Font::new(bytes.into(), 0)
            {
                return Some(font);
            }
        }
        None
    };

    let prop = load_first(prop_candidates);
    let mono = load_first(mono_candidates).or_else(|| prop.clone());
    (prop, mono)
}

/// [`PrintPage`] 목록을 A4 PDF 바이트열 또는 파일로 내보내는 백엔드
pub struct PdfPrintBackend {
    document: Option<Document>,
    prop_font: Option<Font>,
    mono_font: Option<Font>,
    output_bytes: Vec<u8>,
}

impl Default for PdfPrintBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfPrintBackend {
    /// 새 PDF 백엔드 인스턴스를 만든다.
    pub fn new() -> Self {
        let (prop_font, mono_font) = load_pdf_fonts();
        PdfPrintBackend {
            document: None,
            prop_font,
            mono_font,
            output_bytes: Vec::new(),
        }
    }

    /// `end()` 호출 후 완성된 PDF 바이트열을 반환한다.
    pub fn into_bytes(self) -> Vec<u8> {
        self.output_bytes
    }

    /// 페이지 목록을 한 번에 PDF 파일로 저장한다.
    pub fn export_to_file(title: &str, setup: &PageSetup, pages: &[PrintPage], path: &Path) -> Result<(), PrintError> {
        let mut backend = Self::new();
        backend.begin(title, setup)?;
        for page in pages {
            backend.page(page)?;
        }
        backend.end()?;
        let bytes = backend.into_bytes();
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
        Ok(())
    }
}

impl PrintBackend<PrintPage> for PdfPrintBackend {
    fn begin(&mut self, _title: &str, _setup: &PageSetup) -> Result<(), PrintError> {
        self.document = Some(Document::new());
        self.output_bytes.clear();
        Ok(())
    }

    fn page(&mut self, page: &PrintPage) -> Result<(), PrintError> {
        let doc = self
            .document
            .as_mut()
            .ok_or_else(|| PrintError::Backend("begin() 전에 page() 가 호출됨".into()))?;
        let settings = PageSettings::from_wh(page.setup.width_pt(), page.setup.height_pt())
            .ok_or_else(|| PrintError::Backend("잘못된 용지 크기".into()))?;
        let mut pdf_page = doc.start_page_with(settings);
        let mut surface = pdf_page.surface();

        // 각 그리기 명령을 PDF 표면에 순서대로 기록
        for cmd in &page.cmds {
            match cmd {
                PrintDrawCmd::Rect { x, y, w, h, fill, stroke } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x, *y);
                    pb.line_to(*x + *w, *y);
                    pb.line_to(*x + *w, *y + *h);
                    pb.line_to(*x, *y + *h);
                    pb.close();
                    if let Some(path) = pb.finish() {
                        surface.set_fill(fill.map(|c| Fill {
                            paint: to_rgb(c).into(),
                            opacity: to_opacity(c.a),
                            rule: FillRule::NonZero,
                        }));
                        surface.set_stroke(stroke.map(|(c, sw)| Stroke {
                            paint: to_rgb(c).into(),
                            width: sw,
                            opacity: to_opacity(c.a),
                            ..Default::default()
                        }));
                        surface.draw_path(&path);
                    }
                }
                PrintDrawCmd::Line { x1, y1, x2, y2, color, width } => {
                    let mut pb = PathBuilder::new();
                    pb.move_to(*x1, *y1);
                    pb.line_to(*x2, *y2);
                    if let Some(path) = pb.finish() {
                        surface.set_fill(None);
                        surface.set_stroke(Some(Stroke {
                            paint: to_rgb(*color).into(),
                            width: *width,
                            opacity: to_opacity(color.a),
                            ..Default::default()
                        }));
                        surface.draw_path(&path);
                    }
                }
                PrintDrawCmd::Text { x, y, font_size, monospace, color, text, .. } => {
                    let font = if *monospace {
                        self.mono_font.as_ref().or(self.prop_font.as_ref())
                    } else {
                        self.prop_font.as_ref().or(self.mono_font.as_ref())
                    };
                    if let Some(font) = font {
                        surface.set_stroke(None);
                        surface.set_fill(Some(Fill {
                            paint: to_rgb(*color).into(),
                            opacity: to_opacity(color.a),
                            rule: FillRule::NonZero,
                        }));
                        // 기준선 위치 보정 (y 는 상단 기준이므로 font_size * 0.85 를 더함)
                        let baseline_y = *y + *font_size * 0.85;
                        surface.draw_text(
                            Point::from_xy(*x, baseline_y),
                            font.clone(),
                            *font_size,
                            text,
                            false,
                            TextDirection::Auto,
                        );
                    }
                }
                PrintDrawCmd::ImagePng { x, y, w, h, png_bytes } => {
                    if let Ok(img) = Image::from_png(png_bytes.as_ref().clone().into(), true)
                        && let Some(sz) = Size::from_wh(*w, *h)
                    {
                        surface.push_transform(&Transform::from_translate(*x, *y));
                        surface.draw_image(img, sz);
                        surface.pop();
                    }
                }
            }
        }

        surface.finish();
        pdf_page.finish();
        Ok(())
    }

    fn end(&mut self) -> Result<(), PrintError> {
        let doc = self
            .document
            .take()
            .ok_or_else(|| PrintError::Backend("진행 중인 PDF 문서가 없습니다".into()))?;
        self.output_bytes = doc
            .finish()
            .map_err(|e| PrintError::Backend(format!("PDF 직렬화 실패: {e:?}")))?;
        Ok(())
    }
}

fn to_rgb(c: PrintColor) -> rgb::Color {
    rgb::Color::new(c.r, c.g, c.b)
}

fn to_opacity(a: u8) -> NormalizedF32 {
    NormalizedF32::new(a as f32 / 255.0).unwrap_or(NormalizedF32::ONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_valid_a4_pdf_bytes() {
        let setup = PageSetup::a4();
        let pages = [PrintPage {
            page_number: 1,
            total_pages: 1,
            setup,
            cmds: vec![
                PrintDrawCmd::Rect {
                    x: 56.7,
                    y: 56.7,
                    w: 200.0,
                    h: 40.0,
                    fill: Some(PrintColor::rgb(245, 245, 245)),
                    stroke: Some((PrintColor::BLACK, 1.0)),
                },
                PrintDrawCmd::Text {
                    x: 64.0,
                    y: 66.0,
                    font_size: 14.0,
                    bold: true,
                    italic: false,
                    monospace: false,
                    color: PrintColor::BLACK,
                    text: "MDX A4 PDF 테스트".into(),
                },
            ],
        }];
        let mut backend = PdfPrintBackend::new();
        backend.begin("테스트", &setup).unwrap();
        backend.page(&pages[0]).unwrap();
        backend.end().unwrap();
        let pdf = backend.into_bytes();
        assert!(pdf.starts_with(b"%PDF-"));
        assert!(pdf.len() > 500);
    }
}
