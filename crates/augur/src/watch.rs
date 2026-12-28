//! `augur --watch`: the raw card reader, for debugging, beside the game watcher that `augur.exe`
//! runs. It reads the cards whenever they're up and logs what it read; it captures nothing until a
//! League game window is open.

use augur_core::band::band_signature;
use augur_core::matcher::Matcher;
use augur_core::presence::cards_visible;
use augur_core::reader::{Ocr, Reading, Ready, read_cards};
use std::cell::Cell;
use std::time::{Duration, Instant};

/// A band read well is trusted for this long, then read again. The memo is Hexsight's idea
/// (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).
const REUSE_MAX: Duration = Duration::from_secs(10);
/// A band that gave no cards (or an engine failure) is tried again this often. After two such
/// looks in a row, any band waits this long: one unread look can be the cards fading in or a hover.
const UNREAD_RETRY: Duration = Duration::from_secs(2);
/// A read that left a card unread is trusted only this long the first time, then read once more:
/// the card may read once the mouse moves off it or its title finishes fading in.
pub(crate) const PARTIAL_REUSE: Duration = UNREAD_RETRY;
/// After a click on the cards, with the last look unread (`Watch::read_soon`): a band unlike the last
/// unread one is read this long after that read, not after `UNREAD_RETRY`, so a set that follows the pick
/// reads soon after it's up.
const SOON_GAP: Duration = Duration::from_millis(400);
/// Such early reads until the cards read again: what a screen that keeps changing after a pick (the
/// shop's scene moving, the shard cards) can cost on top of the 2 s retry.
const SOON_READS: u8 = 5;
/// After the pixel check has said no for this long in a row, the cards are read anyway, and again
/// each time this long passes: in case it misses them on some screen (a resolution, HDR or colour
/// setting nobody has tried). The full read is Hexsight's idea, its FULL_READ_EVERY
/// (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).
const FULL_READ_EVERY: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
pub enum Seen {
    NoCards,
    /// Nothing to do: the same band as a recent read, an unread band tried a moment ago, or any
    /// band shortly after two unread looks in a row; after a click, a changed band sooner
    /// (`Watch::read_soon`).
    Same,
    /// The cards read. `overruled` is true when a full read found every card though the pixel check
    /// said no: from then on the pixel check is skipped, and the cards count as up until a read
    /// finds none.
    Read {
        reading: Reading,
        overruled: bool,
    },
    /// The pixel check says cards are up, but OCR didn't find two names. `evidence` is true when
    /// this band came back unread on two reads in a row, once for the band: the first unread look
    /// is often the cards still fading in, so its image tells nothing.
    Unread {
        reading: Reading,
        evidence: bool,
    },
}

/// What identifies a title band: its signature (when it has one) and the capture size.
type Key = (Option<u64>, u32, u32);

#[derive(Debug, Default)]
pub struct Watch {
    /// The last band read well with a working engine, from the title band or the whole capture,
    /// and how long it's trusted.
    read: Option<(Key, Instant, Duration)>,
    /// The band whose read left a card unread: its next read is trusted the usual time, read in
    /// full or not, so a card that never reads costs one retry.
    partial: Option<Key>,
    /// The last band that came back unread, and the reads in a row that gave it.
    unread: Option<(Key, Instant)>,
    unread_reads: u8,
    /// The unread looks in a row, of any band.
    unread_streak: u8,
    /// A card was clicked and the last look was unread (`read_soon`).
    soon: bool,
    /// And a click on the cards since waits for this look (`read_soon`).
    soon_clicked: bool,
    /// The early reads made since the cards last read. Kept when the cards go.
    soon_reads: u8,
    /// Since when the pixel check has said no in a row with no full read: its first "no" after a
    /// "yes", after an overrule or at the Watch's first look, or the last full read. Kept when the
    /// cards go, so the first look after they go (maybe still fading out) is never a full read.
    unseen_since: Option<Instant>,
    /// A full read found every card the pixel check missed: it is skipped until a read finds none.
    overruled: bool,
    /// The last look ran OCR, whatever it found: for the timing log.
    read_text: bool,
}

impl Watch {
    /// One look at a capture (BGRA, `w` x `h`) without the overlay's marks in it.
    pub fn step(&mut self, ocr: &dyn Ocr, m: &Matcher, bgra: &[u8], w: u32, h: u32, now: Instant) -> Seen {
        self.look(ocr, m, bgra, w, h, now, false)
    }

    /// One look, with `marks_up` when the overlay's card marks show in captures and are blanked
    /// out of this one (`ink`). Their strips cover the rows the pixel check reads, so it's skipped:
    /// the cards count as up until a read finds fewer than two, which means they're gone.
    #[allow(clippy::too_many_arguments)] // `step`'s capture and clock, and whether the marks are up
    pub fn look(
        &mut self,
        ocr: &dyn Ocr,
        m: &Matcher,
        bgra: &[u8],
        w: u32,
        h: u32,
        now: Instant,
        marks_up: bool,
    ) -> Seen {
        let noted = Noted { ocr, ran: Cell::new(false) };
        let seen = self.look_at(&noted, m, bgra, w, h, now, marks_up);
        self.read_text = noted.ran.get();
        seen
    }

    /// Whether the last look ran OCR: a `Read`, an `Unread`, or a `NoCards` from a full read, a
    /// look with the marks up or an overrule's end. Not a `Same`, nor a pixel "no" short of a full
    /// read.
    pub fn read_text(&self) -> bool {
        self.read_text
    }

    /// Whether a card was chosen and the last look found cards it couldn't read, before each look. Then a
    /// band unlike the last unread one is read `SOON_GAP` after that read, `SOON_READS` times at most until
    /// the cards read again, rather than after `UNREAD_RETRY`: the next set may be up. The same band still
    /// waits: its pixels read the same. `clicked` when a click on the cards since the last look waits for
    /// this one: then such a band is read now, not `SOON_GAP` on, as a set the click took may be gone from
    /// the next look.
    pub fn read_soon(&mut self, on: bool, clicked: bool) {
        (self.soon, self.soon_clicked) = (on, clicked);
    }

    #[allow(clippy::too_many_arguments)] // as `look`
    fn look_at(
        &mut self,
        ocr: &dyn Ocr,
        m: &Matcher,
        bgra: &[u8],
        w: u32,
        h: u32,
        now: Instant,
        marks_up: bool,
    ) -> Seen {
        let since = |at: Instant| now.saturating_duration_since(at);
        // The pixel check says no: no cards, unless it has said so for `FULL_READ_EVERY` and a full
        // read finds them.
        let pixel_no = !self.overruled && !marks_up && !cards_visible(bgra, w, h);
        if pixel_no {
            let unseen_since = *self.unseen_since.get_or_insert(now);
            self.forget();
            if since(unseen_since) < FULL_READ_EVERY {
                return Seen::NoCards;
            }
            self.unseen_since = Some(now);
        } else if !self.overruled {
            // It sees cards: the count starts again at its next "no".
            self.unseen_since = None;
        }
        // Still here though the pixel check said no: this look is a full read.
        let full_read = pixel_no;
        let sig = band_signature(bgra, w, h);
        let key = (sig, w, h);
        let read_fresh = sig.is_some() && self.read.is_some_and(|(k, at, keep)| k == key && since(at) < keep);
        // From the second unread look, any band: one that keeps changing (the scene behind moving)
        // would be read at every look.
        let unread_recent = self
            .unread
            .is_some_and(|(k, at)| since(at) < UNREAD_RETRY && (k == key || self.unread_streak >= 2));
        // After a click, a band unlike the last unread one: the next set may be up.
        let soon = unread_recent
            && self.soon
            && self.soon_reads < SOON_READS
            && self.unread.is_some_and(|(k, at)| k != key && (self.soon_clicked || since(at) >= SOON_GAP));
        if read_fresh || (unread_recent && !soon) {
            return Seen::Same;
        }
        if soon {
            self.soon_reads += 1;
        }
        let r = read_cards(ocr, m, bgra, w, h);
        // A full read counts only with every card of its layout read: a false one would need a
        // whole row of augment names on a screen without cards.
        let up = if full_read { r.slots.iter().all(Option::is_some) } else { r.cards_up() };
        if up {
            (self.unread, self.unread_reads, self.unread_streak, self.soon_reads) = (None, 0, 0, 0);
            let full = r.slots.iter().all(Option::is_some);
            let keep = if full || self.partial == Some(key) { REUSE_MAX } else { PARTIAL_REUSE };
            self.partial = (!full).then_some(key);
            self.read = (sig.is_some() && !r.engine_failed).then_some((key, now, keep));
            self.overruled |= full_read;
            Seen::Read { reading: r, overruled: full_read }
        } else if full_read {
            // Not every card: no cards, and the next full read 30 s on.
            self.forget();
            Seen::NoCards
        } else if self.overruled {
            // The cards the pixel check missed are gone. Its 30 s start again at its next "no".
            *self = Watch::default();
            Seen::NoCards
        } else if marks_up {
            // Without the pixel check, fewer than two cards read is the cards gone.
            self.forget();
            Seen::NoCards
        } else {
            let again = self.unread.is_some_and(|(k, _)| k == key);
            self.unread_reads = if again { self.unread_reads.saturating_add(1) } else { 1 };
            self.read = None;
            self.unread = Some((key, now));
            self.unread_streak = self.unread_streak.saturating_add(1);
            Seen::Unread { reading: r, evidence: self.unread_reads == 2 }
        }
    }

    /// Forget the cards, as when they go. The full reads keep their pace, and the early reads their count.
    fn forget(&mut self) {
        *self = Watch { unseen_since: self.unseen_since, soon_reads: self.soon_reads, ..Watch::default() };
    }
}

/// The engine, noting whether a look called it.
struct Noted<'a> {
    ocr: &'a dyn Ocr,
    ran: Cell<bool>,
}

impl Ocr for Noted<'_> {
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        self.ran.set(true);
        self.ocr.recognize(bgra, w, h)
    }
    fn max_side(&self) -> u32 {
        self.ocr.max_side()
    }
}

/// Watch mode's game boundary. Each League game runs in a process of its own (`process_of`), so a
/// game window whose process isn't the last one seen starts a game, the run's first included; the
/// same game's window doesn't, whether it's back after a minimize hid it or a new one (a
/// window-mode change may make one). A window whose process can't be read (0: it closed meanwhile)
/// is no boundary. Then the card reader starts the game as the app's does: the last engine is let
/// go (a read stuck on it is left to end on its own), and one is made and warmed for this game,
/// with the stuck-read limit, one give-up a game, starting again (`Ocr::ready`). Without a language
/// tag the engine can't be let go, so it reads on, as in the app, and the limit still starts again.
#[derive(Default)]
pub struct Games {
    last: Option<u32>,
}

impl Games {
    /// A game window of `process` is up: what `Ocr::ready` gave when it starts a new game, else
    /// `None`.
    pub fn window(&mut self, process: u32, ocr: &dyn Ocr) -> Option<Ready> {
        if process == 0 {
            return None;
        }
        let new = self.last != Some(process);
        self.last = Some(process);
        new.then(|| {
            ocr.release();
            ocr.ready()
        })
    }
}

#[cfg(windows)]
pub fn run(pack: &augur_core::pack::DataPack, logs: &std::path::Path) -> Result<(), String> {
    use crate::report::{Log, describe, save_band};
    use crate::win::capture::{Capturer, game_window, process_of};
    use augur_core::geometry::{Rect, capture_rect};

    // The engine's own lines: when it's stuck, and when it answers again.
    let (ocr_log, ocr_said) = std::sync::mpsc::channel();
    let ocr = crate::win::ocr::WinOcr::english(ocr_log).ok_or(crate::check::NO_ENGLISH_OCR)?;
    let m = Matcher::from_pack(pack);
    let mut log = Log::open(logs)?;
    log.say(&format!(
        "Watching. Logs and unread title bands go to {}. Ctrl+C stops.",
        crate::paths::shown(logs)
    ));
    let mut watch = Watch::default();
    let mut games = Games::default();
    // What was last logged, so each change is logged once.
    let mut waiting = false;
    let mut seen_rect: Option<Rect> = None;
    let mut background = false;
    let mut capture_failed = false;
    let mut cards_up = false;
    let (mut capturer, mut bgra) = (Capturer::default(), Vec::new());
    loop {
        let Some(game) = game_window() else {
            if !waiting {
                log.say("Waiting for a League game window...");
                waiting = true;
            }
            seen_rect = None;
            std::thread::sleep(Duration::from_secs(5));
            continue;
        };
        waiting = false;
        if seen_rect != Some(game.rect) {
            let r = game.rect;
            log.say(&format!("League window {}x{} at {},{}", r.w, r.h, r.x, r.y));
            seen_rect = Some(game.rect);
        }
        // A new game's process: the card reader starts it fresh, as the app's game start does.
        if let Some(ready) = games.window(process_of(game.id), &ocr) {
            for line in ocr_said.try_iter() {
                log.say(&line);
            }
            if let Some(line) = crate::resources::ready_line(ready, crate::resources::Kept::No, None, None) {
                log.say(&line);
            }
        }
        if !game.foreground {
            if !background {
                log.say("League window is in the background; not capturing");
                background = true;
            }
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }
        if background {
            log.say("League window is in front again");
            background = false;
        }
        let cap = capture_rect(game.rect);
        match cap.pixel_size().and_then(|size| capturer.capture(cap, &mut bgra).then_some(size)) {
            None => {
                if !capture_failed {
                    log.say("Capture failed");
                    capture_failed = true;
                }
            }
            Some((w, h)) => {
                if capture_failed {
                    log.say("Capture working again");
                    capture_failed = false;
                }
                let t = Instant::now();
                let seen = watch.step(&ocr, &m, &bgra, w, h, t);
                for line in ocr_said.try_iter() {
                    log.say(&line);
                }
                match (&seen, cards_up) {
                    (Seen::NoCards, true) => log.say("Cards gone"),
                    (Seen::NoCards, false) => {}
                    (Seen::Read { overruled: true, .. }, _) => {
                        log.say("Cards read though the pixel check missed them")
                    }
                    (_, false) => log.say("Cards up (pixel check)"),
                    (_, true) => {}
                }
                cards_up = !matches!(seen, Seen::NoCards);
                match seen {
                    Seen::Read { reading: r, .. } => {
                        log.say(&format!("Cards: {} in {} ms", describe(&r, pack), t.elapsed().as_millis()))
                    }
                    Seen::Unread { reading, evidence } => {
                        let what = if reading.engine_failed {
                            "OCR engine failed".to_string()
                        } else {
                            format!("Cards up but unread ({} OCR lines)", reading.lines.len())
                        };
                        if evidence {
                            match save_band(logs, &bgra, w, h, crate::run::BANDS_KEPT) {
                                Ok(path) => {
                                    log.say(&format!("{what}. Saved {}", augur_core::cache::file_name(&path)))
                                }
                                Err(e) => {
                                    log.say(&format!("{what}."));
                                    log.say(&format!("Couldn't save the title band: {e}"));
                                }
                            }
                        }
                    }
                    Seen::NoCards | Seen::Same => {}
                }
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
    use augur_core::reader::StuckRead;
    use std::cell::{Cell, RefCell};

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
        screen_sized(1920, 1080, cards)
    }

    /// The same screen at `w` x `h`, the cards scaled to the height.
    pub fn screen_sized(w: u32, h: u32, cards: bool) -> image::RgbaImage {
        let s = h as f32 / 1080.0;
        image::RgbaImage::from_fn(w, h, |x, y| {
            let n = ((x * 7 + y * 13) % 40) as u8;
            let mut px = [60 + n, 100 + n, 90 + n, 255];
            if cards {
                for k in 0..3 {
                    let dx = (x as f32 - (w as f32 / 2.0 + (k as f32 - 1.0) * 368.0 * s)).abs();
                    if dx <= 160.0 * s && (193.0 * s..=718.0 * s).contains(&(y as f32)) {
                        px = if dx >= 138.0 * s { [190, 190, 190, 255] } else { [1, 15, 16, 255] };
                    }
                }
            }
            image::Rgba(px)
        })
    }

    /// `capture` (`w` x `h`) with a block of the middle card's title set to the shade `v`: another
    /// title band, inside the columns the band signature covers and clear of the pixel check's points.
    pub fn retitled(capture: &[u8], w: u32, h: u32, v: u8) -> Vec<u8> {
        let (top, rows) = augur_core::geometry::band_rows(h);
        let (top, rows, w) = (top as usize, rows as usize, w as usize);
        let half = w / 25;
        let mut out = capture.to_vec();
        for y in top + rows / 3..top + rows * 2 / 3 {
            for x in w / 2 - half..w / 2 + half {
                let i = (y * w + x) * 4;
                out[i..i + 3].copy_from_slice(&[v, v, v]);
            }
        }
        out
    }

    /// Both captures still show the cards, and their title bands differ: a test that changes the
    /// band really changes it.
    pub fn bands_differ(a: &[u8], b: &[u8], w: u32, h: u32) -> bool {
        cards_visible(a, w, h) && cards_visible(b, w, h) && band_signature(a, w, h) != band_signature(b, w, h)
    }

    /// The capture rect of a screen image, as BGRA.
    pub fn capture_of(img: &image::RgbaImage) -> (Vec<u8>, u32, u32) {
        crate::check::capture_from_image(img)
    }

    fn matcher() -> Matcher {
        Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Symphony of War")].into_iter())
    }

    fn three() -> FakeOcr {
        FakeOcr(Some(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]))
    }

    fn secs(base: Instant, s: u64) -> Instant {
        base + Duration::from_secs(s)
    }

    #[test]
    fn reuses_a_good_band_read_for_ten_seconds_and_resets_when_the_cards_go() {
        let ocr = three();
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        assert!(
            matches!(watch.step(&ocr, &m, &cards, w, h, t0), Seen::Read { reading: ref r, .. } if r.cards.len() == 3)
        );
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, secs(t0, 9)), Seen::Same);
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, secs(t0, 11)), Seen::Read { .. }), "10 s is up");
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, secs(t0, 12)), Seen::Same);
        assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, 13)), Seen::NoCards);
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, secs(t0, 14)), Seen::Read { .. }));
    }

    #[test]
    fn with_the_marks_up_the_pixel_check_is_skipped() {
        // The marks' blanked strips cover the rows the pixel check reads: it would say no.
        let (empty, w, h) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        assert_eq!(watch.step(&three(), &m, &empty, w, h, t0), Seen::NoCards, "the pixel check says no");
        let mut watch = Watch::default();
        let seen = watch.look(&three(), &m, &empty, w, h, t0, true);
        assert!(
            matches!(seen, Seen::Read { overruled: false, reading: ref r } if r.cards.len() == 3),
            "{seen:?}"
        );
        assert_eq!(
            watch.look(&three(), &m, &empty, w, h, secs(t0, 1), true),
            Seen::Same,
            "the band read is kept"
        );
    }

    #[test]
    fn with_the_marks_up_a_read_of_fewer_than_two_cards_means_the_cards_are_gone() {
        let ocr = Counted::new(three());
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let picked = retitled(&cards, w, h, 255);
        assert!(bands_differ(&cards, &picked, w, h));
        let (m, t0) = (matcher(), Instant::now());
        let at = |millis| t0 + Duration::from_millis(millis);
        let one = || FakeOcr(Some(vec![line("Sneakerhead", 0.5)]));
        // Without marks, one name on a screen the pixel check says has cards is unread: the
        // marks stay.
        let mut watch = Watch::default();
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, t0), Seen::Read { .. }));
        ocr.answer(one());
        assert!(matches!(watch.step(&ocr, &m, &picked, w, h, at(200)), Seen::Unread { .. }));
        // With them, it's the cards gone, and the next look reads again: no unread wait.
        let mut watch = Watch::default();
        ocr.answer(three());
        assert!(matches!(watch.look(&ocr, &m, &cards, w, h, t0, true), Seen::Read { .. }));
        ocr.answer(one());
        assert_eq!(watch.look(&ocr, &m, &picked, w, h, at(200), true), Seen::NoCards);
        let calls = ocr.calls.get();
        assert_eq!(watch.look(&ocr, &m, &picked, w, h, at(400), true), Seen::NoCards);
        assert!(ocr.calls.get() > calls, "read again");
        // The marks gone, the pixel check is back: no cards on an empty screen, no OCR.
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let calls = ocr.calls.get();
        assert_eq!(watch.look(&ocr, &m, &empty, w, h, at(600), false), Seen::NoCards);
        assert_eq!(ocr.calls.get(), calls);
    }

    #[test]
    fn an_unread_band_is_retried_every_two_seconds_and_is_evidence_on_its_second_read_only() {
        let ocr = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        let first = watch.step(&ocr, &m, &cards, w, h, t0);
        assert!(matches!(first, Seen::Unread { evidence: false, .. }), "{first:?}");
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, secs(t0, 1)), Seen::Same);
        let second = watch.step(&ocr, &m, &cards, w, h, secs(t0, 2));
        assert!(matches!(second, Seen::Unread { evidence: true, .. }), "{second:?}");
        let third = watch.step(&ocr, &m, &cards, w, h, secs(t0, 4));
        assert!(matches!(third, Seen::Unread { evidence: false, .. }), "once for the band: {third:?}");
        // The cards going starts over.
        assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, 5)), Seen::NoCards);
        let back = watch.step(&ocr, &m, &cards, w, h, secs(t0, 6));
        assert!(matches!(back, Seen::Unread { evidence: false, .. }), "{back:?}");
    }

    #[test]
    fn a_changed_unread_band_waits_for_the_retry_too() {
        let ocr = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        // The same cards with the middle title changed: another band.
        let other = retitled(&cards, w, h, 255);
        assert!(bands_differ(&cards, &other, w, h));
        let (m, t0) = (matcher(), Instant::now());
        let at = |millis| t0 + Duration::from_millis(millis);
        let mut watch = Watch::default();
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, t0), Seen::Unread { evidence: false, .. }));
        // One unread look doesn't hold back another band: the cards may have finished fading in.
        // A band unlike the last read's is no evidence.
        let second = watch.step(&ocr, &m, &other, w, h, at(500));
        assert!(matches!(second, Seen::Unread { evidence: false, .. }), "{second:?}");
        // Two in a row: any band waits for the retry.
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, at(1000)), Seen::Same);
        let again = watch.step(&ocr, &m, &cards, w, h, at(2500));
        assert!(matches!(again, Seen::Unread { evidence: false, .. }), "{again:?}");
        // The same band on two reads in a row is.
        let steady = watch.step(&ocr, &m, &cards, w, h, at(4500));
        assert!(matches!(steady, Seen::Unread { evidence: true, .. }), "{steady:?}");
    }

    #[test]
    fn after_a_click_a_changed_unread_band_is_read_soon_five_times_at_most_until_the_cards_read() {
        let shop = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let bands = [255, 0, 128].map(|v| retitled(&cards, w, h, v));
        for (a, b) in [(0, 1), (1, 2), (0, 2)] {
            assert!(bands_differ(&bands[a], &bands[b], w, h), "bands {a} and {b}");
        }
        let (m, t0) = (matcher(), Instant::now());
        let at = |millis: u64| t0 + Duration::from_millis(millis);
        // A look every 200 ms for 6 s from `from`, each a band of its own (the shop's scene moving, a set
        // fading out as the next fades in): the times OCR ran.
        let reads = |watch: &mut Watch, soon: bool, from: u64| -> Vec<u64> {
            (0..30)
                .map(|i| from + i * 200)
                .filter(|&ms| {
                    watch.read_soon(soon, false);
                    watch.step(&shop, &m, &bands[(ms / 200 % 3) as usize], w, h, at(ms));
                    watch.read_text()
                })
                .collect()
        };
        assert_eq!(
            reads(&mut Watch::default(), false, 0),
            [0, 200, 2200, 4200],
            "no click: 2 s after two unread"
        );
        let mut watch = Watch::default();
        assert_eq!(
            reads(&mut watch, true, 0),
            [0, 200, 600, 1000, 1400, 1800, 2200, 4200],
            "400 ms after the last unread read, five times, then every 2 s"
        );
        // A look without cards keeps the count; a read of the cards starts it again.
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        assert_eq!(watch.step(&shop, &m, &empty, w, h, at(6_000)), Seen::NoCards);
        assert_eq!(reads(&mut watch, true, 6_200), [6_200, 6_400, 8_400, 10_400], "none left");
        assert!(matches!(watch.step(&three(), &m, &cards, w, h, at(12_400)), Seen::Read { .. }));
        assert_eq!(
            reads(&mut watch, true, 12_600),
            [12_600, 12_800, 13_200, 13_600, 14_000, 14_400, 14_800, 16_800],
            "five again"
        );
    }

    #[test]
    fn a_look_a_click_waits_for_reads_a_changed_unread_band_without_the_gap() {
        // A click on the next set before it read: the look after it may be the last that shows the set.
        let shop = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let bands = [255, 0, 128].map(|v| retitled(&cards, w, h, v));
        let (m, t0) = (matcher(), Instant::now());
        let look = |watch: &mut Watch, band: usize, ms: u64, clicked: bool| {
            watch.read_soon(true, clicked);
            watch.step(&shop, &m, &bands[band], w, h, t0 + Duration::from_millis(ms));
            watch.read_text()
        };
        // Two unread looks read, then the back-off: 200 ms after the last unread read.
        let two_unread = || {
            let mut watch = Watch::default();
            assert!(look(&mut watch, 0, 0, false) && look(&mut watch, 1, 200, false));
            watch
        };
        assert!(
            !look(&mut two_unread(), 2, 400, false),
            "no click waiting: 400 ms after the last unread read"
        );
        assert!(look(&mut two_unread(), 2, 400, true), "a click waiting: at once");
        assert!(!look(&mut two_unread(), 1, 400, true), "the same band: it reads the same");
        // The read at a click's look is one of the five.
        let mut watch = two_unread();
        assert!(look(&mut watch, 2, 400, true));
        let early: Vec<u64> = (3..13u64)
            .map(|i| i * 200)
            .filter(|&ms| look(&mut watch, (ms / 200 % 3) as usize, ms, false))
            .collect();
        assert_eq!(early, [800, 1200, 1600, 2000], "four more");
        // The five early reads spent: a click waiting doesn't add one.
        let mut watch = two_unread();
        let early: Vec<u64> = (2..12u64)
            .map(|i| i * 200)
            .filter(|&ms| look(&mut watch, (ms / 200 % 3) as usize, ms, false))
            .collect();
        assert_eq!(early, [600, 1000, 1400, 1800, 2200]);
        assert!(!look(&mut watch, 0, 2_400, true), "none left");
    }

    #[test]
    fn after_a_click_the_same_unread_band_still_waits_two_seconds() {
        // Shard cards that hold still, or a tooltip: the same pixels read the same.
        let shop = FakeOcr(Some(vec![line("Shop", 0.5)]));
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        let ran: Vec<u64> = (0..30u64)
            .map(|i| i * 200)
            .filter(|&ms| {
                watch.read_soon(true, false);
                watch.step(&shop, &m, &cards, w, h, t0 + Duration::from_millis(ms));
                watch.read_text()
            })
            .collect();
        assert_eq!(ran, [0, 2_000, 4_000]);
    }

    #[test]
    fn an_engine_failure_is_retried_not_remembered() {
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        let first = watch.step(&FakeOcr(None), &m, &cards, w, h, t0);
        assert!(matches!(first, Seen::Unread { ref reading, .. } if reading.engine_failed), "{first:?}");
        // The engine comes back: the same band reads at the next retry, not after ten seconds.
        let next = watch.step(&three(), &m, &cards, w, h, secs(t0, 2));
        assert!(matches!(next, Seen::Read { .. }), "{next:?}");
    }

    #[test]
    fn a_whole_capture_read_is_remembered() {
        /// The band image (short) finds one card; the whole capture finds three.
        struct BandThenWhole;
        impl Ocr for BandThenWhole {
            fn recognize(&self, _bgra: &[u8], _w: u32, h: u32) -> Option<Vec<Line>> {
                Some(if h < 400 {
                    vec![line("Mystic Punch", 0.26)]
                } else {
                    vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]
                })
            }
            fn max_side(&self) -> u32 {
                2600
            }
        }
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        let first = watch.step(&BandThenWhole, &m, &cards, w, h, t0);
        assert!(
            matches!(first, Seen::Read { reading: ref r, .. } if !r.from_band && r.cards.len() == 3),
            "{first:?}"
        );
        assert_eq!(watch.step(&BandThenWhole, &m, &cards, w, h, secs(t0, 1)), Seen::Same);
        let again = watch.step(&BandThenWhole, &m, &cards, w, h, secs(t0, 11));
        assert!(matches!(again, Seen::Read { .. }), "10 s is up: {again:?}");
    }

    #[test]
    fn a_read_that_left_a_card_unread_is_read_again_once_after_two_seconds() {
        let two = || FakeOcr(Some(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]));
        let ocr = Counted::new(two());
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (m, t0) = (matcher(), Instant::now());
        let at = |millis| t0 + Duration::from_millis(millis);
        let mut watch = Watch::default();
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, t0), Seen::Read { .. }));
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, at(1_900)), Seen::Same);
        let calls = ocr.calls.get();
        assert!(matches!(watch.step(&ocr, &m, &cards, w, h, at(2_000)), Seen::Read { .. }), "read again");
        assert!(ocr.calls.get() > calls);
        // The same band still missing that card: the usual ten seconds now (a card that never reads
        // costs one retry, not a read every two seconds).
        assert_eq!(watch.step(&ocr, &m, &cards, w, h, at(11_900)), Seen::Same);
        // A band whose second read finds every card is read in full.
        let mut watch = Watch::default();
        ocr.answer(two());
        watch.step(&ocr, &m, &cards, w, h, t0);
        ocr.answer(three());
        let full = watch.step(&ocr, &m, &cards, w, h, at(2_000));
        assert!(matches!(full, Seen::Read { reading: ref r, .. } if r.cards.len() == 3), "{full:?}");
    }

    /// Answers every image with the lines it is set to (or fails when `None`), counting the images.
    struct Counted {
        lines: RefCell<Option<Vec<Line>>>,
        calls: Cell<u32>,
    }

    impl Counted {
        fn new(ocr: FakeOcr) -> Counted {
            Counted { lines: RefCell::new(ocr.0), calls: Cell::new(0) }
        }
        fn answer(&self, ocr: FakeOcr) {
            *self.lines.borrow_mut() = ocr.0;
        }
    }

    impl Ocr for Counted {
        fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
            self.calls.set(self.calls.get() + 1);
            self.lines.borrow().clone()
        }
        fn max_side(&self) -> u32 {
            2600
        }
    }

    fn shop() -> FakeOcr {
        FakeOcr(Some(vec![line("Shop", 0.5)]))
    }

    #[test]
    fn without_cards_a_full_read_comes_every_thirty_seconds() {
        let ocr = Counted::new(shop());
        let (empty, w, h) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        for s in [0, 1, 29] {
            assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, s)), Seen::NoCards);
        }
        assert_eq!(ocr.calls.get(), 0, "no full read before 30 s");
        assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, 30)), Seen::NoCards);
        let first = ocr.calls.get();
        assert!(first > 0, "a full read at 30 s");
        for s in [31, 59] {
            assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, s)), Seen::NoCards);
        }
        assert_eq!(ocr.calls.get(), first, "the next one waits another 30 s");
        assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, 60)), Seen::NoCards);
        assert!(ocr.calls.get() > first, "a full read at 60 s");
    }

    #[test]
    fn a_full_read_that_finds_cards_overrules_the_pixel_check_until_a_read_finds_none() {
        let ocr = Counted::new(three());
        // Cards up that the pixel check doesn't see.
        let (missed, w, h) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, t0), Seen::NoCards);
        let full = watch.step(&ocr, &m, &missed, w, h, secs(t0, 30));
        assert!(
            matches!(full, Seen::Read { ref reading, overruled: true } if reading.cards.len() == 3),
            "{full:?}"
        );
        // The pixel check still says no; the cards stay up, on the usual memo.
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 31)), Seen::Same);
        let again = watch.step(&ocr, &m, &missed, w, h, secs(t0, 41));
        assert!(matches!(again, Seen::Read { overruled: false, .. }), "10 s is up: {again:?}");
        // The cards go: the next read finds nothing.
        ocr.answer(shop());
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 45)), Seen::Same);
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 51)), Seen::NoCards);
        // The pixel check rules again, and its 30 s start at its first "no", at 52 s.
        let calls = ocr.calls.get();
        for s in [52, 81] {
            assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, s)), Seen::NoCards);
        }
        assert_eq!(ocr.calls.get(), calls, "no full read before 82 s");
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 82)), Seen::NoCards);
        assert!(ocr.calls.get() > calls, "a full read at 82 s");
    }

    #[test]
    fn a_full_read_waits_for_thirty_seconds_in_a_row_without_cards() {
        let ocr = Counted::new(three());
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        for s in [0, 20, 40] {
            assert!(matches!(
                watch.step(&ocr, &m, &cards, w, h, secs(t0, s)),
                Seen::Read { .. } | Seen::Same
            ));
        }
        // The cards go; a real engine reads no names now.
        ocr.answer(shop());
        let calls = ocr.calls.get();
        for s in [41, 70] {
            assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, s)), Seen::NoCards);
        }
        assert_eq!(ocr.calls.get(), calls, "no full read on the first looks after the cards go");
        assert_eq!(watch.step(&ocr, &m, &empty, w, h, secs(t0, 71)), Seen::NoCards);
        assert!(ocr.calls.get() > calls, "a full read after 30 s in a row of no");
    }

    #[test]
    fn a_full_read_that_finds_two_names_of_three_is_no_cards() {
        let ocr = Counted::new(FakeOcr(Some(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)])));
        let (missed, w, h) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, t0), Seen::NoCards);
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 30)), Seen::NoCards);
        let calls = ocr.calls.get();
        assert!(calls > 0, "the full read ran");
        // Not overruled: the next look is the pixel check's alone, and the next full read 30 s on.
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 59)), Seen::NoCards);
        assert_eq!(ocr.calls.get(), calls);
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 60)), Seen::NoCards);
        assert!(ocr.calls.get() > calls, "a full read at 60 s");
    }

    #[test]
    fn an_engine_failure_on_a_full_read_is_no_cards() {
        let ocr = Counted::new(FakeOcr(None));
        let (missed, w, h) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        let mut watch = Watch::default();
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, t0), Seen::NoCards);
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 30)), Seen::NoCards);
        let calls = ocr.calls.get();
        assert!(calls > 0, "the full read ran");
        // Not overruled: the next look is the pixel check's alone.
        assert_eq!(watch.step(&ocr, &m, &missed, w, h, secs(t0, 31)), Seen::NoCards);
        assert_eq!(ocr.calls.get(), calls);
    }

    #[test]
    fn read_text_says_whether_a_look_ran_ocr_whatever_it_found() {
        let ocr = Counted::new(shop());
        let (cards, w, h) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        let (m, t0) = (matcher(), Instant::now());
        // A look at `s` seconds, checked against the engine's own count.
        let look = |watch: &mut Watch, bgra: &[u8], s: u64, marks_up: bool| {
            let before = ocr.calls.get();
            let seen = watch.look(&ocr, &m, bgra, w, h, secs(t0, s), marks_up);
            assert_eq!(watch.read_text(), ocr.calls.get() > before, "at {s} s: {seen:?}");
            (seen, watch.read_text())
        };
        let mut watch = Watch::default();
        assert_eq!(look(&mut watch, &empty, 0, false), (Seen::NoCards, false), "a pixel no");
        assert_eq!(look(&mut watch, &empty, 30, false), (Seen::NoCards, true), "a full read finds nothing");
        assert_eq!(look(&mut watch, &empty, 31, true), (Seen::NoCards, true), "the marks up, fewer than two");
        ocr.answer(three());
        assert!(matches!(look(&mut watch, &cards, 32, false), (Seen::Read { .. }, true)));
        assert_eq!(look(&mut watch, &cards, 33, false), (Seen::Same, false), "the memo");
        ocr.answer(shop());
        assert!(matches!(look(&mut watch, &cards, 44, false), (Seen::Unread { .. }, true)));
        assert_eq!(look(&mut watch, &cards, 45, false), (Seen::Same, false), "the unread retry waits");
        // An overrule's end: the cards the pixel check missed are gone.
        let mut watch = Watch::default();
        ocr.answer(three());
        look(&mut watch, &empty, 0, false);
        assert!(matches!(look(&mut watch, &empty, 30, false), (Seen::Read { overruled: true, .. }, true)));
        ocr.answer(shop());
        assert_eq!(look(&mut watch, &empty, 41, false), (Seen::NoCards, true));
    }

    /// Says, in order, when the engine was let go and readied.
    struct Starts(RefCell<Vec<&'static str>>);

    impl Ocr for Starts {
        fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
            None
        }
        fn max_side(&self) -> u32 {
            2600
        }
        fn ready(&self) -> Ready {
            self.0.borrow_mut().push("ready");
            Ready::Made { made: Duration::ZERO, warm: augur_core::reader::Warm::Done(Duration::ZERO) }
        }
        fn release(&self) -> bool {
            self.0.borrow_mut().push("release");
            true
        }
    }

    #[test]
    fn a_new_game_process_starts_the_card_reader_again_and_the_same_one_doesn_t() {
        let ocr = Starts(RefCell::new(Vec::new()));
        let mut games = Games::default();
        // The run's first game window: `english`'s engine only found the language, so this game
        // gets its own, as the app's games do.
        assert!(matches!(games.window(7, &ocr), Some(Ready::Made { .. })));
        assert_eq!(*ocr.0.borrow(), ["release", "ready"]);
        // The same game's window on the next pass, back after a minimize hid it, or a new window of
        // the same game (a window-mode change may make one): the same process.
        assert_eq!(games.window(7, &ocr), None);
        assert_eq!(games.window(7, &ocr), None);
        // The next game's process: the last game's engine goes, then one is made for this game.
        assert!(games.window(9, &ocr).is_some());
        assert_eq!(games.window(9, &ocr), None);
        // Any process that isn't the last one is another game, one seen before included.
        assert!(games.window(7, &ocr).is_some());
        assert_eq!(*ocr.0.borrow(), ["release", "ready", "release", "ready", "release", "ready"]);
    }

    #[test]
    fn a_window_whose_process_can_t_be_read_is_no_new_game() {
        let ocr = Starts(RefCell::new(Vec::new()));
        let mut games = Games::default();
        // 0: the window closed before its process was read. Before any game, and mid-game: no game
        // starts, and the game goes on.
        assert_eq!(games.window(0, &ocr), None);
        assert!(games.window(7, &ocr).is_some());
        assert_eq!(games.window(0, &ocr), None);
        assert_eq!(games.window(7, &ocr), None);
        assert_eq!(*ocr.0.borrow(), ["release", "ready"]);
    }

    /// An engine for its stuck reads alone: `ready` runs the real `StuckRead::at_start` and holds an
    /// engine, and `release` lets it go, as `WinOcr`'s do. An op is a flag: still running while it's
    /// true.
    struct Stuck {
        stuck: StuckRead<std::rc::Rc<Cell<bool>>>,
        engine: RefCell<Option<()>>,
    }

    impl Ocr for Stuck {
        fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<Line>> {
            None
        }
        fn max_side(&self) -> u32 {
            2600
        }
        fn ready(&self) -> Ready {
            self.stuck.at_start(&self.engine, |op| op.get());
            *self.engine.borrow_mut() = Some(());
            Ready::Already
        }
        fn release(&self) -> bool {
            self.engine.borrow_mut().take().is_some()
        }
    }

    #[test]
    fn each_new_game_window_gives_one_stuck_read_up_and_the_same_game_still_only_one() {
        use augur_core::reader::{GIVE_UP, StuckCheck};
        let ocr = Stuck { stuck: StuckRead::default(), engine: RefCell::new(Some(())) };
        let hang = || std::rc::Rc::new(Cell::new(true));
        let t0 = Instant::now();
        let mut games = Games::default();
        games.window(1, &ocr);
        // A game: the first read stuck 20 s is given up; a second stays off for the game.
        ocr.stuck.park(hang(), t0);
        assert_eq!(ocr.stuck.check(t0 + GIVE_UP, |op| op.get()), StuckCheck::GaveUp);
        ocr.stuck.park(hang(), t0 + GIVE_UP);
        assert_eq!(ocr.stuck.check(t0 + GIVE_UP * 2, |op| op.get()), StuckCheck::Off);
        // The same window again (a minimize): still the same game, still off.
        games.window(1, &ocr);
        assert_eq!(ocr.stuck.check(t0 + GIVE_UP * 3, |op| op.get()), StuckCheck::Running);
        // The next game's window: the read stuck on the last engine is left, and this game may
        // give one up again.
        assert!(games.window(2, &ocr).is_some());
        assert_eq!(ocr.stuck.check(t0 + GIVE_UP * 3, |op| op.get()), StuckCheck::Clear);
        ocr.stuck.park(hang(), t0 + GIVE_UP * 3);
        assert_eq!(ocr.stuck.check(t0 + GIVE_UP * 4, |op| op.get()), StuckCheck::GaveUp);
    }
}
