//! Windows' built-in OCR (Windows.Media.Ocr), English. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::band::{self, shrink_to_fit};
use augur_core::matcher::Line;
use augur_core::reader::{
    ANSWERING_AGAIN, AtStart, LEFT_TO_END, Ocr, Ready, StuckCheck, StuckRead, WARM_LIMIT, WARM_SIZE, Warm,
    engine_for_read, gave_up_line, off_line, over_line, ready_with, warm_up_image,
};
use std::cell::{Cell, RefCell};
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
/// How long one recognition may take before it is watched as stuck.
const OCR_TIMEOUT: Duration = Duration::from_secs(3);
/// How often a running recognition is looked at.
const OCR_POLL: Duration = Duration::from_millis(10);

pub struct WinOcr {
    /// Made for a game (`ready`, or a read when that couldn't) and let go at its end (`release`), or
    /// kept by a lost session's end for the same game; without a language tag no other could be
    /// made, so the first one stays.
    engine: RefCell<Option<OcrEngine>>,
    /// When the last try to make one failed, or a read last tried: a read waits `RETRY` from it.
    tried: Cell<Option<Instant>>,
    max_side: u32,
    /// The recognizer's language tag, for each new engine; `None` when Windows didn't say.
    tag: Option<HSTRING>,
    language: String,
    /// A recognition past its limit, watched to its real end: none starts while it runs.
    stuck: StuckRead<IAsyncOperation<OcrResult>>,
    /// Lines for the log: when a recognition is watched as stuck, when it ends, when it is given up
    /// or left.
    log: Sender<String>,
}

impl WinOcr {
    /// The English OCR engine: en-US when installed, else the first installed English language
    /// (en-GB and so on). `None` when no English OCR language is installed. It says on `log` when
    /// it's stuck, and when it answers again. It keeps the engine it found; the game loop lets it go
    /// (`release`) and makes one for each game.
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
        let max_side = band::max_side(OcrEngine::MaxImageDimension().ok(), FALLBACK_MAX_DIMENSION);
        let tag = engine.RecognizerLanguage().and_then(|l| l.LanguageTag()).ok();
        let language = tag.as_ref().map_or_else(|| "unknown".into(), |t| t.to_string_lossy());
        Some(WinOcr {
            engine: RefCell::new(Some(engine)),
            tried: Cell::new(None),
            max_side,
            tag,
            language,
            stuck: StuckRead::default(),
            log,
        })
    }

    /// A new engine for the recognizer's language; `None` without a tag or when Windows refuses.
    fn make(&self) -> Option<OcrEngine> {
        let tag = self.tag.as_ref()?;
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(tag).ok()?).ok()
    }

    pub fn language(&self) -> &str {
        &self.language
    }
}

impl WinOcr {
    /// Whether an earlier recognition is still running past its limit. Then no new one is started,
    /// so a stuck engine can't pile up work and bitmaps. One that has ended is let go, and said;
    /// one that ran `GIVE_UP` is given up (once a game) with its engine, so the next read makes a
    /// new one. Without a language tag the engine can't be let go, so the same engine reads on.
    fn still_stuck(&self) -> bool {
        let running = |op: &IAsyncOperation<OcrResult>| op.Status().is_ok_and(|s| s == AsyncStatus::Started);
        match self.stuck.check(Instant::now(), running) {
            StuckCheck::Running => true,
            StuckCheck::Ended => {
                let _ = self.log.send(ANSWERING_AGAIN.into());
                false
            }
            StuckCheck::GaveUp => {
                let _ = self.log.send(gave_up_line());
                self.release();
                false
            }
            StuckCheck::Off => {
                let _ = self.log.send(off_line());
                true
            }
            StuckCheck::Clear => false,
        }
    }

    /// The engine's reading of `bmp`, or `None` when it fails, is cancelled, or isn't done within
    /// `OCR_TIMEOUT` (then it is watched until it ends).
    fn read(&self, bmp: &SoftwareBitmap) -> Option<OcrResult> {
        // Borrowed for the call alone: `release` takes the engine between games.
        let op = self.engine.borrow().as_ref()?.RecognizeAsync(bmp).ok()?;
        let start = Instant::now();
        loop {
            match op.Status().ok()? {
                AsyncStatus::Started => {}
                AsyncStatus::Completed => return op.GetResults().ok(),
                _ => return None, // Canceled or Error
            }
            if start.elapsed() >= OCR_TIMEOUT {
                // Left to run and watched: a cancelled one would say it ended at once.
                if self.stuck.park(op, Instant::now()) {
                    let _ = self.log.send(over_line(false, OCR_TIMEOUT));
                }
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

/// One small recognition on a new `engine`, of a word, so it loads what it needs before the game's
/// first read: done in its time, failed, or still running at `WARM_LIMIT`. Then it is left to run
/// and watched in `stuck` (unless one is watched already), said on `log`, so no read starts behind it.
fn warm(engine: &OcrEngine, stuck: &StuckRead<IAsyncOperation<OcrResult>>, log: &Sender<String>) -> Warm {
    let (w, h) = WARM_SIZE;
    let Some(bmp) = bitmap(&warm_up_image(), w, h) else { return Warm::Failed };
    let start = Instant::now();
    let Ok(op) = engine.RecognizeAsync(&bmp) else { return Warm::Failed };
    loop {
        match op.Status() {
            Ok(AsyncStatus::Started) => {}
            Ok(AsyncStatus::Completed) => {
                return if op.GetResults().is_ok() { Warm::Done(start.elapsed()) } else { Warm::Failed };
            }
            _ => return Warm::Failed, // Canceled or Error
        }
        if start.elapsed() >= WARM_LIMIT {
            let took = start.elapsed();
            if stuck.park(op, Instant::now()) {
                let _ = log.send(over_line(true, WARM_LIMIT));
            }
            return Warm::Slow(took);
        }
        std::thread::sleep(OCR_POLL);
    }
}

impl Ocr for WinOcr {
    fn max_side(&self) -> u32 {
        self.max_side
    }

    fn ready(&self) -> Ready {
        // A watched read that has ended is let go (and said) first. One still running from the
        // last game is that engine's: a new engine leaves it to end on its own and reads. This
        // start may give one up again.
        let running = |op: &IAsyncOperation<OcrResult>| op.Status().is_ok_and(|s| s == AsyncStatus::Started);
        match self.stuck.at_start(&self.engine, running) {
            AtStart::Ended => {
                let _ = self.log.send(ANSWERING_AGAIN.into());
            }
            AtStart::Left => {
                let _ = self.log.send(LEFT_TO_END.into());
            }
            AtStart::Clear | AtStart::Kept => {}
        }
        ready_with(
            &self.engine,
            &self.tried,
            Instant::now(),
            || self.make(),
            |e| warm(e, &self.stuck, &self.log),
        )
    }

    fn release(&self) -> bool {
        // Without a tag no other could be made: this one stays for the run.
        self.tag.is_some() && self.engine.borrow_mut().take().is_some()
    }

    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>> {
        // A stuck engine gets no new work, so none of the copies below are made.
        if self.still_stuck() {
            return None;
        }
        // None held (the game's start couldn't make one): try, at most once a `RETRY`.
        if !engine_for_read(&self.engine, &self.tried, Instant::now(), || self.make()) {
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
