//! Windows' built-in OCR (Windows.Media.Ocr), English. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::band::shrink_to_fit;
use augur_core::matcher::Line;
use augur_core::reader::{Ocr, Renew, WARM_LIMIT, WARM_SIZE, renew_with, warm_up_image};
use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use windows::Globalization::Language;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrResult};
use windows::Storage::Streams::DataWriter;
use windows::core::HSTRING;
use windows_future::{AsyncStatus, IAsyncOperation};

/// The engine refuses a bitmap with a longer side than this when it can't say.
const FALLBACK_MAX_DIMENSION: u32 = 2600;
/// How long one recognition may take before it is given up.
const OCR_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a running recognition is looked at.
const OCR_POLL: Duration = Duration::from_millis(10);

pub struct WinOcr {
    /// A new one at each game's end (`renew`), so whatever the old one kept goes with it.
    engine: RefCell<OcrEngine>,
    max_side: u32,
    /// The recognizer's language tag, for each new engine; `None` when Windows didn't say.
    tag: Option<HSTRING>,
    language: String,
    /// The recognition that timed out and was asked to cancel, kept until the engine lets go of it.
    stranded: RefCell<Option<IAsyncOperation<OcrResult>>>,
    /// Lines for the log: when a recognition is stranded, and when it ends.
    log: Sender<String>,
}

impl WinOcr {
    /// The English OCR engine: en-US when installed, else the first installed English language
    /// (en-GB and so on). `None` when no English OCR language is installed. It says on `log` when
    /// it's stuck, and when it answers again.
    pub fn english(log: Sender<String>) -> Option<WinOcr> {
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
        let tag = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).ok();
        let language = tag.as_ref().map_or_else(|| "unknown".into(), |t| t.to_string_lossy());
        Some(WinOcr {
            engine: RefCell::new(engine),
            max_side,
            tag,
            language,
            stranded: RefCell::new(None),
            log,
        })
    }

    pub fn language(&self) -> &str {
        &self.language
    }
}

impl WinOcr {
    /// Whether an earlier recognition is still running after its timeout. Then no new one is
    /// started, so a stuck engine can't pile up work and bitmaps. One that has ended is let go,
    /// and said.
    fn still_stuck(&self) -> bool {
        let mut stranded = self.stranded.borrow_mut();
        let running =
            stranded.as_ref().is_some_and(|op| op.Status().is_ok_and(|s| s == AsyncStatus::Started));
        if !running && stranded.take().is_some() {
            let _ = self.log.send("Windows OCR is answering again".into());
        }
        running
    }

    /// The engine's reading of `bmp`, or `None` when it fails, is cancelled, or isn't done within
    /// `OCR_TIMEOUT` (then it is asked to cancel).
    fn read(&self, bmp: &SoftwareBitmap) -> Option<OcrResult> {
        // Borrowed for the call alone: a renewal swaps the engine between reads.
        let op = self.engine.borrow().RecognizeAsync(bmp).ok()?;
        let start = Instant::now();
        loop {
            match op.Status().ok()? {
                AsyncStatus::Started => {}
                AsyncStatus::Completed => return op.GetResults().ok(),
                _ => return None, // Canceled or Error
            }
            if start.elapsed() >= OCR_TIMEOUT {
                let _ = op.Cancel();
                *self.stranded.borrow_mut() = Some(op);
                let _ = self.log.send(format!(
                    "Windows OCR took over {} s; card reading waits until it answers",
                    OCR_TIMEOUT.as_secs()
                ));
                return None;
            }
            std::thread::sleep(OCR_POLL);
        }
    }
}

/// `bgra` as a bitmap the engine takes.
fn bitmap(bgra: &[u8], w: u32, h: u32) -> Option<SoftwareBitmap> {
    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(bgra).ok()?;
    let buf = writer.DetachBuffer().ok()?;
    SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
        &buf,
        BitmapPixelFormat::Bgra8,
        w as i32,
        h as i32,
        BitmapAlphaMode::Ignore,
    )
    .ok()
}

/// One small recognition on a new `engine`, of a word, so it loads what it needs now and not in the
/// next game's first read: how long it took, `None` when it failed. One still running at
/// `WARM_LIMIT` is asked to cancel and says its time so far; it is then dropped with its engine,
/// not kept like a stranded read: it holds the new engine only, and the trim line says so each time.
fn warm(engine: &OcrEngine) -> Option<Duration> {
    let (w, h) = WARM_SIZE;
    let bmp = bitmap(&warm_up_image(), w, h)?;
    let start = Instant::now();
    let op = engine.RecognizeAsync(&bmp).ok()?;
    loop {
        match op.Status().ok()? {
            AsyncStatus::Started => {}
            AsyncStatus::Completed => return op.GetResults().ok().map(|_| start.elapsed()),
            _ => return None, // Canceled or Error
        }
        if start.elapsed() >= WARM_LIMIT {
            let _ = op.Cancel();
            return Some(start.elapsed());
        }
        std::thread::sleep(OCR_POLL);
    }
}

impl Ocr for WinOcr {
    fn max_side(&self) -> u32 {
        self.max_side
    }

    /// A new engine for the same language, warmed up, in place of this one; not while a
    /// recognition is stuck on it.
    fn renew(&self) -> Renew {
        let make = || {
            let tag = self.tag.as_ref()?;
            OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(tag).ok()?).ok()
        };
        renew_with(&self.engine, self.still_stuck(), make, warm)
    }

    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>> {
        // A stuck engine gets no new work, so none of the copies below are made.
        if self.still_stuck() {
            return None;
        }
        let small = shrink_to_fit(bgra, w, h, self.max_side);
        let (bgra, w, h) = match &small {
            Some((px, sw, sh)) => (px.as_slice(), *sw, *sh),
            None => (bgra, w, h),
        };
        let bmp = bitmap(bgra, w, h)?;
        let res = self.read(&bmp)?;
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
