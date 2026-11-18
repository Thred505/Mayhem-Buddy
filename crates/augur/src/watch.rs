//! `augur --watch`: reads the cards whenever they're up and logs what it read. A debug tool for the
//! first real game, until the game watcher (build step 3) exists. It captures nothing until a
//! League game window is open.

use augur_core::band::band_signature;
use augur_core::matcher::Matcher;
use augur_core::presence::cards_visible;
use augur_core::reader::{Ocr, Reading, read_cards};

#[derive(Debug, PartialEq)]
pub enum Seen {
    NoCards,
    /// The same title band as the last read: nothing to do.
    Same,
    Read(Reading),
    /// The pixel check says cards are up, but OCR didn't find two names.
    Unread(Reading),
}

#[derive(Default)]
pub struct Watch {
    last_sig: Option<u64>,
}

impl Watch {
    pub fn step(&mut self, ocr: &dyn Ocr, m: &Matcher, bgra: &[u8], w: u32, h: u32) -> Seen {
        if !cards_visible(bgra, w, h) {
            self.last_sig = None;
            return Seen::NoCards;
        }
        let sig = band_signature(bgra, w, h);
        if sig.is_some() && sig == self.last_sig {
            return Seen::Same;
        }
        self.last_sig = sig;
        let r = read_cards(ocr, m, bgra, w, h);
        if r.cards_up() { Seen::Read(r) } else { Seen::Unread(r) }
    }
}

#[cfg(windows)]
pub fn run(pack: &augur_core::pack::DataPack, logs: &std::path::Path) -> Result<(), String> {
    use crate::report::{Log, describe, save_band};
    use crate::win::capture::{capture, game_window};
    use augur_core::geometry::capture_rect;
    use std::time::{Duration, Instant};

    let ocr = crate::win::ocr::WinOcr::english().ok_or(crate::check::NO_ENGLISH_OCR)?;
    let m = Matcher::from_pack(pack);
    let mut log = Log::open(logs)?;
    log.say(&format!("Watching. Logs and unread title bands go to {}. Ctrl+C stops.", logs.display()));
    let mut watch = Watch::default();
    let mut waiting = false;
    loop {
        let Some(game) = game_window() else {
            if !waiting {
                log.say("Waiting for a League game window...");
                waiting = true;
            }
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        waiting = false;
        let cap = capture_rect(game);
        if let Some(bgra) = capture(cap) {
            let (w, h) = (cap.w as u32, cap.h as u32);
            let t = Instant::now();
            match watch.step(&ocr, &m, &bgra, w, h) {
                Seen::Read(r) => {
                    log.say(&format!("Cards: {} in {} ms", describe(&r, pack), t.elapsed().as_millis()))
                }
                Seen::Unread(r) => {
                    let saved = save_band(logs, &bgra, w, h, 20).unwrap_or_else(|e| e.into());
                    log.say(&format!(
                        "Cards up but unread ({} OCR lines). Saved {}",
                        r.lines.len(),
                        saved.display()
                    ));
                }
                Seen::NoCards | Seen::Same => {}
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(not(windows))]
pub fn run(_pack: &augur_core::pack::DataPack, _logs: &std::path::Path) -> Result<(), String> {
    Err("--watch needs Windows: it reads the League window".into())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use augur_core::matcher::Line;

    /// Answers every image with the same lines (or fails when `None`).
    pub struct FakeOcr(pub Option<Vec<Line>>);

    impl Ocr for FakeOcr {
        fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
            self.0.clone()
        }
        fn max_side(&self) -> u32 {
            2600
        }
    }

    pub fn line(text: &str, x: f32) -> Line {
        Line { text: text.into(), x, y: 0.5, h: 0.1 }
    }

    /// A 1920x1080 game screen (RGBA) with three cards: teal bodies and light frames over a busy
    /// background, drawn where the pixel check looks.
    pub fn screen_with_cards(cards: bool) -> image::RgbaImage {
        image::RgbaImage::from_fn(1920, 1080, |x, y| {
            let n = ((x * 7 + y * 13) % 40) as u8;
            let mut px = [60 + n, 100 + n, 90 + n, 255];
            if cards {
                for k in 0..3 {
                    let dx = (x as f32 - (960.0 + (k as f32 - 1.0) * 368.0)).abs();
                    if dx <= 160.0 && (193..=718).contains(&y) {
                        px = if dx >= 138.0 { [190, 190, 190, 255] } else { [1, 15, 16, 255] };
                    }
                }
            }
            image::Rgba(px)
        })
    }

    /// The capture rect of a screen image, as BGRA.
    pub fn capture_of(img: &image::RgbaImage) -> (Vec<u8>, u32, u32) {
        crate::check::capture_from_image(img)
    }

    fn matcher() -> Matcher {
        Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Symphony of War")].into_iter())
    }

    #[test]
    fn reads_once_per_band_and_resets_when_the_cards_go() {
        let ocr = FakeOcr(Some(vec![
            line("Mystic Punch", 0.2),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.8),
        ]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let mut watch = Watch::default();
        assert!(
            matches!(watch.step(&ocr, &matcher(), &cards, w, h), Seen::Read(ref r) if r.cards.len() == 3)
        );
        assert_eq!(watch.step(&ocr, &matcher(), &cards, w, h), Seen::Same);
        assert_eq!(watch.step(&ocr, &matcher(), &empty, w, h), Seen::NoCards);
        assert!(matches!(watch.step(&ocr, &matcher(), &cards, w, h), Seen::Read(_)));
    }

    #[test]
    fn cards_without_names_are_unread() {
        let ocr = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        assert!(matches!(Watch::default().step(&ocr, &matcher(), &cards, w, h), Seen::Unread(_)));
    }
}
