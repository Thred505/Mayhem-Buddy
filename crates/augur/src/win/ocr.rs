//! Windows' built-in OCR (Windows.Media.Ocr), English. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::band::shrink_to_fit;
use augur_core::matcher::Line;
use augur_core::reader::Ocr;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;

/// The engine refuses a bitmap with a longer side than this when it can't say.
const FALLBACK_MAX_DIMENSION: u32 = 2600;

pub struct WinOcr {
    engine: OcrEngine,
    max_side: u32,
    language: String,
}

impl WinOcr {
    /// The English OCR engine: en-US when installed, else the first installed English language
    /// (en-GB and so on). `None` when no English OCR language is installed.
    pub fn english() -> Option<WinOcr> {
        let us = Language::CreateLanguage(&HSTRING::from("en-US"))
            .ok()
            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok());
        let engine = us.or_else(|| {
            OcrEngine::AvailableRecognizerLanguages().ok()?.into_iter().find_map(|lang| {
                let english = lang
                    .LanguageTag()
                    .is_ok_and(|t| t.to_string_lossy().to_ascii_lowercase().starts_with("en"));
                if english { OcrEngine::TryCreateFromLanguage(&lang).ok() } else { None }
            })
        })?;
        let max_side = OcrEngine::MaxImageDimension().unwrap_or(FALLBACK_MAX_DIMENSION);
        let language = engine
            .RecognizerLanguage()
            .and_then(|l| l.LanguageTag())
            .map(|t| t.to_string_lossy())
            .unwrap_or_else(|_| "unknown".into());
        Some(WinOcr { engine, max_side, language })
    }

    pub fn language(&self) -> &str {
        &self.language
    }
}

impl Ocr for WinOcr {
    fn max_side(&self) -> u32 {
        self.max_side
    }

    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>> {
        let small = shrink_to_fit(bgra, w, h, self.max_side);
        let (bgra, w, h) = match &small {
            Some((px, sw, sh)) => (px.as_slice(), *sw, *sh),
            None => (bgra, w, h),
        };
        let writer = DataWriter::new().ok()?;
        writer.WriteBytes(bgra).ok()?;
        let buf = writer.DetachBuffer().ok()?;
        let bmp = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
            &buf,
            BitmapPixelFormat::Bgra8,
            w as i32,
            h as i32,
            BitmapAlphaMode::Ignore,
        )
        .ok()?;
        let res = self.engine.RecognizeAsync(&bmp).ok()?.join().ok()?;
        let mut out = Vec::new();
        for line in res.Lines().ok()? {
            let text = line.Text().map(|t| t.to_string_lossy()).unwrap_or_default();
            let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, 0f32, 0f32);
            for word in line.Words().ok()? {
                if let Ok(r) = word.BoundingRect() {
                    x0 = x0.min(r.X);
                    y0 = y0.min(r.Y);
                    x1 = x1.max(r.X + r.Width);
                    y1 = y1.max(r.Y + r.Height);
                }
            }
            if x1 > 0.0 {
                out.push(Line {
                    text,
                    x: (x0 + x1) / 2.0 / w as f32,
                    y: (y0 + y1) / 2.0 / h as f32,
                    h: (y1 - y0) / h as f32,
                });
            }
        }
        Some(out)
    }
}
