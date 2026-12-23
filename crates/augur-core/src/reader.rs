//! One read of a capture: the title band first, the whole capture when the band gives fewer than
//! two cards. The OCR engine sits behind a trait, so this runs (with a fake) on Linux. Adapted from
//! Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use crate::band::{band_to_capture, title_band};
use crate::geometry::{Layout, card_span, layout_of, pitch, slot_center, slot_of};
use crate::matcher::{Card, Line, Matcher};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

pub trait Ocr {
    /// Text lines in a BGRA image, with places as fractions of the image. `None` when the engine
    /// failed, or there is none and none could be made.
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>>;
    /// The largest side the engine accepts.
    fn max_side(&self) -> u32;
    /// Make the engine for a game and warm it up, unless one is made. The game loop's engine lives
    /// from a game's start to its end (`release`), so none is held between games, except one a lost
    /// session's end kept for the same game. An `Ocr` the game loop holds that wraps another must
    /// pass this and `release` on: the defaults do nothing. (One made for a single look, as the card
    /// watcher's is, needn't.)
    fn ready(&self) -> Ready {
        Ready::NotNeeded
    }
    /// Let the engine go: the game is over. `true` when one was let go.
    fn release(&self) -> bool {
        false
    }
}

/// How a new engine's warm-up went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warm {
    /// It read the word in this time.
    Done(Duration),
    /// It was still reading at `WARM_LIMIT`, after this long: left running and watched as a stuck
    /// read (`StuckRead`), so card reading waits until it answers.
    Slow(Duration),
    /// It failed.
    Failed,
}

/// What `Ocr::ready` did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    /// An engine was made in this time and warmed up as `warm` says; it's kept either way.
    Made { made: Duration, warm: Warm },
    /// One is held already: it couldn't be let go (no language tag), or a lost session's end kept it
    /// for the same game.
    Already,
    /// None could be made: a read tries again, at most once a `RETRY`.
    Failed,
    /// There is no engine to make: no OCR this run.
    NotNeeded,
}

/// The longest the game loop waits for a new engine's warm-up: one still running then is left to
/// run and watched; it runs at a game's start, where the loading screen gives tens of seconds
/// before the first cards.
pub const WARM_LIMIT: Duration = Duration::from_secs(1);

/// How often a read may try to make an engine when there is none.
pub const RETRY: Duration = Duration::from_secs(5);

/// The warm-up image's size: a small band's.
pub const WARM_SIZE: (u32, u32) = (256, 64);

/// The warm-up's image, BGRA: the word AUGMENT in block capitals, black on white. It has text, so
/// a warm-up runs the engine's reading of words and not only its search for lines.
pub fn warm_up_image() -> Vec<u8> {
    // 5x7 capitals, each cell 5 px square, a cell between letters, the word in the middle with
    // white around it (25 px at the sides, 14 above).
    const LETTERS: [[&str; 7]; 7] = [
        [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"], // A
        ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."], // U
        [".###.", "#...#", "#....", "#.###", "#...#", "#...#", ".###."], // G
        ["#...#", "##.##", "#.#.#", "#.#.#", "#...#", "#...#", "#...#"], // M
        ["#####", "#....", "#....", "####.", "#....", "#....", "#####"], // E
        ["#...#", "##..#", "#.#.#", "#..##", "#...#", "#...#", "#...#"], // N
        ["#####", "..#..", "..#..", "..#..", "..#..", "..#..", "..#.."], // T
    ];
    const CELL: u32 = 5;
    const PITCH: u32 = 6 * CELL;
    let (w, h) = WARM_SIZE;
    let (left0, top) = ((w - (7 * PITCH - CELL)) / 2, (h - 7 * CELL) / 2);
    let mut image = vec![255u8; (w * h * 4) as usize];
    for (k, rows) in LETTERS.iter().enumerate() {
        let left = left0 + PITCH * k as u32;
        for (row, cells) in rows.iter().enumerate() {
            for (col, _) in cells.bytes().enumerate().filter(|&(_, c)| c == b'#') {
                let (x0, y0) = (left + col as u32 * CELL, top + row as u32 * CELL);
                for y in y0..y0 + CELL {
                    for x in x0..x0 + CELL {
                        let at = ((y * w + x) * 4) as usize;
                        image[at..at + 3].fill(0);
                    }
                }
            }
        }
    }
    image
}

/// `Ocr::ready` for an engine kept in `current`: nothing when one is there; else `make` one, warm
/// it with `warm`: one small recognition, which says how it went (done, still running at
/// `WARM_LIMIT` and left to run, or failed); the engine is kept however it went. When
/// none can be made, `tried` is set to `now`, so a read waits `RETRY` before it tries.
pub fn ready_with<E>(
    current: &RefCell<Option<E>>,
    tried: &Cell<Option<Instant>>,
    now: Instant,
    make: impl FnOnce() -> Option<E>,
    warm: impl FnOnce(&E) -> Warm,
) -> Ready {
    if current.borrow().is_some() {
        return Ready::Already;
    }
    let started = Instant::now();
    let Some(new) = make() else {
        tried.set(Some(now));
        return Ready::Failed;
    };
    let made = started.elapsed();
    let warm = warm(&new);
    *current.borrow_mut() = Some(new);
    Ready::Made { made, warm }
}

/// How long a watched recognition may run before it is given up (once a game): left to end on its
/// own, its engine let go, so a new one reads. Without a language tag the engine can't be let go,
/// so the same engine reads on.
pub const GIVE_UP: Duration = Duration::from_secs(20);

/// What `StuckRead::check` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StuckCheck {
    /// None is watched: a read may start.
    Clear,
    /// The watched one still runs: no read starts.
    Running,
    /// The watched one has ended and is let go now: a read may start (`ANSWERING_AGAIN`).
    Ended,
    /// The watched one ran `GIVE_UP` and is let go of, to end on its own: its engine should go too,
    /// and a read may start (`gave_up_line`). Once a game's start (`at_start`).
    GaveUp,
    /// A second one this game ran `GIVE_UP`: it isn't given up (one a game, so abandoned reads
    /// can't pile up engines), so reads wait until the next game's start. Said once (`off_line`);
    /// later checks say `Running`.
    Off,
}

/// What `StuckRead::at_start` found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtStart {
    /// None was watched.
    Clear,
    /// The watched one had ended: let go now (`ANSWERING_AGAIN`).
    Ended,
    /// The watched one still runs and no engine is held: it was the last engine's, left to end on
    /// its own (`LEFT_TO_END`), and the new engine reads.
    Left,
    /// The watched one still runs on the engine held (the same game again, or no language tag):
    /// it stays, and reads wait for it.
    Kept,
}

/// A recognition past its limit, left running and watched to its real end. It isn't cancelled:
/// a cancelled one reports itself ended at once while its engine may still be busy. No read
/// starts while it runs, so a stuck engine can't pile up work; one is watched at a time.
pub struct StuckRead<Op> {
    slot: RefCell<Option<(Op, Instant)>>,
    /// One was given up since the game's start.
    gave_up: Cell<bool>,
    /// `Off` was said since the game's start.
    off_said: Cell<bool>,
}

impl<Op> Default for StuckRead<Op> {
    fn default() -> Self {
        StuckRead { slot: RefCell::new(None), gave_up: Cell::new(false), off_said: Cell::new(false) }
    }
}

impl<Op> StuckRead<Op> {
    /// Whether the watched one still runs (`running`) at `now`: one that has ended is let go, and
    /// one that ran `GIVE_UP` is given up, once a game.
    pub fn check(&self, now: Instant, running: impl FnOnce(&Op) -> bool) -> StuckCheck {
        let mut slot = self.slot.borrow_mut();
        let Some((op, parked)) = slot.as_ref() else { return StuckCheck::Clear };
        if !running(op) {
            *slot = None;
            return StuckCheck::Ended;
        }
        if now.saturating_duration_since(*parked) >= GIVE_UP {
            if !self.gave_up.get() {
                *slot = None;
                self.gave_up.set(true);
                return StuckCheck::GaveUp;
            }
            if !self.off_said.replace(true) {
                return StuckCheck::Off;
            }
        }
        StuckCheck::Running
    }

    /// Watch `op` from `now`, past its limit, unless one is watched already (that one keeps reads
    /// waiting either way): whether `op` is watched now.
    pub fn park(&self, op: Op, now: Instant) -> bool {
        let mut slot = self.slot.borrow_mut();
        if slot.is_some() {
            return false;
        }
        *slot = Some((op, now));
        true
    }

    /// A game's start, before its engine is made: one that has ended is let go; one still running
    /// with no engine held is the old engine's, let go of to end on its own (its engine lives until
    /// it does), so the new engine reads; with one held it stays. Never given up here, and this
    /// start may give one up again.
    pub fn at_start<E>(&self, engine: &RefCell<Option<E>>, running: impl FnOnce(&Op) -> bool) -> AtStart {
        self.gave_up.set(false);
        self.off_said.set(false);
        let mut slot = self.slot.borrow_mut();
        let Some((op, _)) = slot.as_ref() else { return AtStart::Clear };
        if !running(op) {
            *slot = None;
            return AtStart::Ended;
        }
        if engine.borrow().is_none() {
            *slot = None;
            return AtStart::Left;
        }
        AtStart::Kept
    }
}

/// Said when a watched recognition has ended.
pub const ANSWERING_AGAIN: &str = "Windows OCR is answering again";
/// Said when a game's start leaves the last engine's stuck read to end on its own.
pub const LEFT_TO_END: &str = "Windows OCR's read stuck from the last game is left to end on its own";

/// Said when a read (or a new engine's warm-up) passes its `limit` and is watched.
pub fn over_line(warm_up: bool, limit: Duration) -> String {
    let what = if warm_up { "Windows OCR's warm-up" } else { "Windows OCR" };
    format!("{what} took over {} s; card reading waits until it answers", limit.as_secs())
}

/// Said once when a second watched recognition in a game runs `GIVE_UP`.
pub fn off_line() -> String {
    format!(
        "Windows OCR's read didn't answer for {} s again: card reading stays off until the next game",
        GIVE_UP.as_secs()
    )
}

/// Said when a watched recognition is given up.
pub fn gave_up_line() -> String {
    format!(
        "Windows OCR's read didn't answer for {} s: it is left to end on its own, and card reading goes on",
        GIVE_UP.as_secs()
    )
}

/// Whether a read at `now` has an engine in `current`: the one made, else one `make` makes now, at
/// most one try a `RETRY` after the last (`tried`). No warm-up: the read is the first use.
pub fn engine_for_read<E>(
    current: &RefCell<Option<E>>,
    tried: &Cell<Option<Instant>>,
    now: Instant,
    make: impl FnOnce() -> Option<E>,
) -> bool {
    if current.borrow().is_some() {
        return true;
    }
    if tried.get().is_some_and(|at| now.saturating_duration_since(at) < RETRY) {
        return false;
    }
    tried.set(Some(now));
    match make() {
        Some(new) => {
            *current.borrow_mut() = Some(new);
            true
        }
        None => false,
    }
}

#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    /// Every line read, as fractions of the capture.
    pub lines: Vec<Line>,
    /// The offered augments found, left to right (2 or 3 means the cards are up).
    pub cards: Vec<Card>,
    /// Three cards, or four with the Maestro Headliner (from where the names sit).
    pub layout: Layout,
    /// The augment in each card slot, left to right (`layout.cards()` of them). Two names in one
    /// slot fill it once.
    pub slots: Vec<Option<i64>>,
    /// The engine failed on every image it was given.
    pub engine_failed: bool,
    /// The cards came from the title band alone.
    pub from_band: bool,
}

impl Reading {
    /// At least two slots matched an augment name, each in its own slot: the cards are up.
    pub fn cards_up(&self) -> bool {
        self.slots.iter().flatten().count() >= 2
    }
}

/// The lines that lie within the cards' columns. No card title lies outside them: a line there
/// (the combo tracker's at the left edge, say) is not a card, however `slot_of` would clamp it.
/// They are left out before the matcher looks, so such a line can't take part in its choices
/// either: the best reading of each name, one name per column, the row, the four it keeps, the
/// third card.
/// Every card it finds then lies in the span too, since a card's place is a line's, or halfway
/// between two (a title on two lines).
fn in_span(lines: &[Line], w: u32, h: u32) -> Vec<Line> {
    let (x0, x1) = card_span(w, h);
    let range = x0 as f32..=x1 as f32;
    lines.iter().filter(|l| range.contains(&(l.x * w as f32))).cloned().collect()
}

/// The layout the names fit, and each card in the slot whose center is nearest; of two cards in
/// one slot, the nearer one wins.
fn fill_slots(cards: &[Card], w: u32, h: u32) -> (Layout, Vec<Option<i64>>) {
    let xs: Vec<f32> = cards.iter().map(|c| c.x).collect();
    let layout = layout_of(&xs, w, h);
    let mut best: Vec<Option<(f32, i64)>> = vec![None; layout.cards()];
    for c in cards {
        let slot = slot_of(layout, c.x, w, h);
        let off = (c.x - slot_center(layout, slot, w, h)).abs();
        if best[slot].is_none_or(|(o, _)| off < o) {
            best[slot] = Some((off, c.id));
        }
    }
    (layout, best.into_iter().map(|b| b.map(|(_, id)| id)).collect())
}

/// The band's reading with the slots it left empty filled from the whole capture's (same layout),
/// each from a name on the title row: within one title height of a card the band read. A slot the
/// band read stays as it read it, so the whole capture can't turn it into another card; a card the
/// band read already fills no second slot; a name off the row (a tooltip, a line of the chat) fills
/// none. Unchanged when the whole capture fills none.
fn fill_from(band: Reading, whole_lines: Vec<Line>, whole: &[Card], whole_slots: &[Option<i64>]) -> Reading {
    let mut slots = band.slots.clone();
    let mut taken = Vec::new();
    for (slot, read) in slots.iter_mut().zip(whole_slots) {
        if let (None, Some(id)) = (*slot, *read)
            && !band.slots.contains(&Some(id))
            && whole
                .iter()
                .any(|c| c.id == id && band.cards.iter().any(|b| (c.y - b.y).abs() <= c.h.max(b.h)))
        {
            *slot = Some(id);
            taken.push(id);
        }
    }
    if taken.is_empty() {
        return band;
    }
    let mut cards = band.cards;
    cards.extend(whole.iter().filter(|c| taken.contains(&c.id)).copied());
    cards.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut lines = band.lines;
    lines.extend(whole_lines);
    Reading { lines, cards, layout: band.layout, slots, engine_failed: false, from_band: false }
}

/// Read the offered augments in a capture (BGRA, made by `geometry::capture_rect`). Windows OCR
/// sometimes finds no lines on a whole capture with clear cards; the band alone reads well and is
/// faster, so it goes first. The whole capture is read too when the band finds fewer than two cards
/// or leaves a slot empty; then it fills only the slots the band left empty.
pub fn read_cards(ocr: &dyn Ocr, matcher: &Matcher, bgra: &[u8], w: u32, h: u32) -> Reading {
    let band_lines = title_band(bgra, w, h, ocr.max_side()).and_then(|b| {
        ocr.recognize(&b.bgra, b.w, b.h)
            .map(|lines| lines.into_iter().map(|l| band_to_capture(l, b.top, b.rows, h)).collect::<Vec<_>>())
    });
    let band_failed = band_lines.is_none();
    let band_lines = band_lines.unwrap_or_default();
    let pitch = pitch(w, h);
    let band = matcher.find_in(&in_span(&band_lines, w, h), pitch);
    if band.len() >= 2 {
        let (layout, slots) = fill_slots(&band, w, h);
        let band_reading =
            Reading { lines: band_lines, cards: band, layout, slots, engine_failed: false, from_band: true };
        if band_reading.slots.iter().all(Option::is_some) {
            return band_reading;
        }
        // A card the band missed (a hover, a title still fading in): the whole capture may read it.
        let Some(whole_lines) = ocr.recognize(bgra, w, h) else { return band_reading };
        let whole = matcher.find_in(&in_span(&whole_lines, w, h), pitch);
        let (whole_layout, whole_slots) = fill_slots(&whole, w, h);
        let filled = |s: &[Option<i64>]| s.iter().flatten().count();
        // The band's slots stand, and the whole capture fills the empty ones, when each band card
        // holds its own slot and the whole capture reads none of them in another slot. Else (a band
        // card on another card's slot, or another layout) the reading that fills more slots.
        let agree = whole_slots.iter().zip(&band_reading.slots).all(|(whole, band)| {
            whole.is_none_or(|id| *band == Some(id) || !band_reading.slots.contains(&Some(id)))
        });
        if whole_layout == band_reading.layout
            && filled(&band_reading.slots) == band_reading.cards.len()
            && agree
        {
            return fill_from(band_reading, whole_lines, &whole, &whole_slots);
        }
        if filled(&whole_slots) <= filled(&band_reading.slots) {
            return band_reading;
        }
        return Reading {
            lines: whole_lines,
            cards: whole,
            layout: whole_layout,
            slots: whole_slots,
            engine_failed: false,
            from_band: false,
        };
    }
    let whole_lines = ocr.recognize(bgra, w, h);
    let whole_failed = whole_lines.is_none();
    let whole_lines = whole_lines.unwrap_or_default();
    let whole = matcher.find_in(&in_span(&whole_lines, w, h), pitch);
    if whole.len() >= band.len() && !whole_failed {
        let (layout, slots) = fill_slots(&whole, w, h);
        Reading { lines: whole_lines, cards: whole, layout, slots, engine_failed: false, from_band: false }
    } else {
        let (layout, slots) = fill_slots(&band, w, h);
        Reading {
            lines: band_lines,
            cards: band,
            layout,
            slots,
            engine_failed: band_failed && whole_failed,
            from_band: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// An engine that counts how many of its kind were dropped.
    struct Probe(u32, Rc<Cell<u32>>);

    impl Drop for Probe {
        fn drop(&mut self) {
            self.1.set(self.1.get() + 1);
        }
    }

    #[test]
    fn the_warm_up_image_is_seven_black_letters_on_white() {
        let (w, h) = WARM_SIZE;
        let image = warm_up_image();
        assert_eq!(image.len(), (w * h * 4) as usize);
        let black = |x: u32, y: u32| {
            let at = ((y * w + x) * 4) as usize;
            match &image[at..at + 4] {
                [0, 0, 0, 255] => true,
                [255, 255, 255, 255] => false,
                other => panic!("({x}, {y}) is {other:?}"),
            }
        };
        // Seven letters 25 px wide and 35 high with 5 between, in the middle: 25 px of white on the
        // left, 26 on the right, 14 above and 15 below. Each letter has ink; the gaps and margins
        // have none.
        let ink = |xs: std::ops::Range<u32>, ys: std::ops::Range<u32>| {
            xs.flat_map(|x| ys.clone().map(move |y| (x, y))).filter(|&(x, y)| black(x, y)).count()
        };
        assert_eq!(ink(0..25, 0..h) + ink(230..w, 0..h) + ink(0..w, 0..14) + ink(0..w, 49..h), 0);
        for k in 0..7 {
            let left = 25 + 30 * k;
            assert!(ink(left..left + 25, 14..49) > 0, "letter {k}");
            if k < 6 {
                assert_eq!(ink(left + 25..left + 30, 0..h), 0, "the gap after letter {k}");
            }
        }
        // A's top row is .###. : its corners are white and its middle black.
        assert!(!black(25, 14) && black(25 + 5, 14) && !black(25 + 20, 14));
    }

    #[test]
    fn an_engine_made_already_is_kept_and_none_is_made() {
        let dropped = Rc::new(Cell::new(0));
        let current = RefCell::new(Some(Probe(1, dropped.clone())));
        let (tried, made) = (Cell::new(None), Cell::new(false));
        let ready = ready_with(
            &current,
            &tried,
            Instant::now(),
            || {
                made.set(true);
                Some(Probe(2, dropped.clone()))
            },
            |_| Warm::Done(Duration::ZERO),
        );
        assert_eq!(ready, Ready::Already);
        assert!(!made.get());
        assert_eq!((current.borrow().as_ref().map(|p| p.0), dropped.get(), tried.get()), (Some(1), 0, None));
    }

    #[test]
    fn an_engine_that_cant_be_made_leaves_none_and_marks_the_try() {
        let current: RefCell<Option<Probe>> = RefCell::new(None);
        let (tried, now) = (Cell::new(None), Instant::now());
        let ready = ready_with(&current, &tried, now, || None, |_: &Probe| Warm::Done(Duration::ZERO));
        assert_eq!(ready, Ready::Failed);
        assert!(current.borrow().is_none());
        assert_eq!(tried.get(), Some(now), "a read waits `RETRY` from here");
    }

    #[test]
    fn a_new_engine_is_warmed_then_kept() {
        let dropped = Rc::new(Cell::new(0));
        let current = RefCell::new(None);
        let tried = Cell::new(None);
        let warmed = WARM_LIMIT - Duration::from_millis(1);
        let ready = ready_with(
            &current,
            &tried,
            Instant::now(),
            || Some(Probe(2, dropped.clone())),
            |e| {
                assert_eq!(e.0, 2, "the new one is warmed");
                Warm::Done(warmed)
            },
        );
        let Ready::Made { made, warm } = ready else { panic!("{ready:?}") };
        assert!(made < Duration::from_secs(1), "{made:?}");
        assert_eq!(warm, Warm::Done(warmed));
        assert_eq!((current.borrow().as_ref().map(|p| p.0), dropped.get(), tried.get()), (Some(2), 0, None));
    }

    #[test]
    fn an_engine_whose_warm_up_fails_or_runs_long_is_kept_anyway() {
        let answers =
            [Warm::Done(Duration::from_millis(11)), Warm::Failed, Warm::Slow(Duration::from_millis(1_002))];
        for want in answers {
            let dropped = Rc::new(Cell::new(0));
            let current = RefCell::new(None);
            let ready = ready_with(
                &current,
                &Cell::new(None),
                Instant::now(),
                || Some(Probe(2, dropped.clone())),
                |_| want,
            );
            assert!(matches!(ready, Ready::Made { warm, .. } if warm == want), "{ready:?}");
            // No other engine to fall back on: this one stays, however its warm-up went.
            assert_eq!((current.borrow().as_ref().map(|p| p.0), dropped.get()), (Some(2), 0), "{want:?}");
        }
    }

    #[test]
    fn a_read_without_an_engine_makes_one_at_most_once_a_retry() {
        let current: RefCell<Option<Probe>> = RefCell::new(None);
        let (tried, t0) = (Cell::new(None), Instant::now());
        let dropped = Rc::new(Cell::new(0));
        let tries = Cell::new(0);
        let fail = || {
            tries.set(tries.get() + 1);
            None
        };
        // The first read tries; the next ones wait out `RETRY` from it.
        assert!(!engine_for_read(&current, &tried, t0, fail));
        assert!(!engine_for_read(&current, &tried, t0 + RETRY - Duration::from_millis(1), fail));
        assert_eq!(tries.get(), 1);
        assert!(engine_for_read(&current, &tried, t0 + RETRY, || Some(Probe(3, dropped.clone()))));
        assert_eq!(current.borrow().as_ref().map(|p| p.0), Some(3));
        // With an engine, a read makes none.
        assert!(engine_for_read(&current, &tried, t0 + RETRY, || -> Option<Probe> { panic!("made again") }));
        assert_eq!(RETRY, Duration::from_secs(5), "the line's 5 s");
    }

    /// Answers the band image (about 308 rows high) with `band` and anything else with `whole`.
    struct FakeOcr {
        band: Option<Vec<Line>>,
        whole: Option<Vec<Line>>,
        sizes: RefCell<Vec<(u32, u32)>>,
    }

    impl Ocr for FakeOcr {
        fn recognize(&self, _bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>> {
            self.sizes.borrow_mut().push((w, h));
            if h < 400 { self.band.clone() } else { self.whole.clone() }
        }
        fn max_side(&self) -> u32 {
            2600
        }
    }

    fn line(text: &str, x: f32, y: f32) -> Line {
        Line { text: text.into(), x, y, h: 0.1 }
    }

    fn matcher() -> Matcher {
        Matcher::new(
            [(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Symphony of War"), (4, "Titan's Resolve")]
                .into_iter(),
        )
    }

    fn capture() -> Vec<u8> {
        vec![30u8; 1536 * 712 * 4]
    }

    #[test]
    fn the_band_alone_is_enough_when_it_reads_every_card() {
        let ocr = FakeOcr {
            band: Some(vec![
                line("Mystic Punch", 0.2, 0.5),
                line("Sneakerhead", 0.5, 0.5),
                line("Symphony of War", 0.8, 0.5),
            ]),
            whole: None,
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.cards_up() && r.from_band);
        assert_eq!(r.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert_eq!(ocr.sizes.borrow().len(), 1, "no whole-capture read");
        // Band lines come back as fractions of the whole capture: inside the band rows.
        let (top, rows) = crate::geometry::band_rows(712);
        let y = r.cards[0].y * 712.0;
        assert!(y > top as f32 && y < (top + rows) as f32, "{y}");
    }

    #[test]
    fn a_band_that_misses_a_card_tries_the_whole_capture() {
        let two = || vec![line("Mystic Punch", 0.2, 0.5), line("Sneakerhead", 0.5, 0.5)];
        let three = vec![
            line("Mystic Punch", 0.2, 0.42),
            line("Sneakerhead", 0.5, 0.42),
            line("Symphony of War", 0.8, 0.42),
        ];
        let ocr = FakeOcr { band: Some(two()), whole: Some(three), sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(!r.from_band && r.slots.iter().all(Option::is_some), "{:?}", r.slots);
        assert_eq!(ocr.sizes.borrow().len(), 2);
        // The whole capture filling no more slots keeps the band's reading.
        let ocr = FakeOcr { band: Some(two()), whole: Some(two()), sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.from_band && r.cards.len() == 2);
        // A failed whole capture is no engine failure.
        let ocr = FakeOcr { band: Some(two()), whole: None, sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.from_band && !r.engine_failed && r.cards.len() == 2);
    }

    #[test]
    fn the_whole_capture_is_read_when_the_band_finds_too_little() {
        let ocr = FakeOcr {
            band: Some(vec![line("Mystic Punch", 0.2, 0.5)]),
            whole: Some(vec![
                line("Mystic Punch", 0.2, 0.42),
                line("Sneakerhead", 0.5, 0.42),
                line("Symphony of War", 0.8, 0.42),
            ]),
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.cards_up() && !r.from_band);
        assert_eq!(r.cards.len(), 3);
        assert_eq!(*ocr.sizes.borrow().last().unwrap(), (1536, 712));
    }

    /// Every card in `r` lies in the cards' columns of a 1536 x 712 capture.
    fn in_columns(r: &Reading) -> bool {
        let (x0, x1) = crate::geometry::card_span(1536, 712);
        r.cards.iter().all(|c| (x0 as f32..=x1 as f32).contains(&(c.x * 1536.0)))
    }

    fn band_reading(lines: Vec<Line>) -> Reading {
        let ocr = FakeOcr { band: Some(lines), whole: Some(vec![]), sizes: RefCell::new(vec![]) };
        read_cards(&ocr, &matcher(), &capture(), 1536, 712)
    }

    #[test]
    fn a_name_outside_the_cards_columns_fills_no_slot() {
        // A line at the capture's left edge (the combo tracker's place) names an augment: it
        // isn't a card, so with one real card the cards aren't up.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let r = band_reading(vec![line("Mystic Punch", left, 0.5), line("Sneakerhead", 0.5, 0.5)]);
        assert_eq!(r.slots, vec![None, Some(2), None], "the tracker's line is dropped, the card read");
        assert!(!r.cards_up());
        assert!(in_columns(&r), "{:?}", r.cards);
        // Just inside the span, a name still counts.
        let inside = (x0 as f32 + 20.0) / 1536.0;
        let r = band_reading(vec![line("Mystic Punch", inside, 0.5), line("Sneakerhead", 0.5, 0.5)]);
        assert!(r.cards_up(), "{:?}", r.slots);
    }

    #[test]
    fn a_tracker_line_in_the_band_does_not_keep_the_whole_capture_from_being_read() {
        // The band holds a far-left line naming an augment (the tracker) and one real card; the
        // whole capture holds all three cards. The tracker's line isn't a card, so the band
        // doesn't count as two and the whole capture is read.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let ocr = FakeOcr {
            band: Some(vec![line("Mystic Punch", left, 0.5), line("Sneakerhead", 0.5, 0.5)]),
            whole: Some(vec![
                line("Mystic Punch", 0.26, 0.5),
                line("Sneakerhead", 0.5, 0.5),
                line("Symphony of War", 0.74, 0.5),
            ]),
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(!r.from_band, "the whole capture's reading");
        assert!(r.cards_up(), "{:?}", r.slots);
        assert_eq!(r.slots.iter().flatten().count(), 3);
        assert_eq!(r.cards.len(), 3);
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn a_tracker_line_in_the_whole_capture_fills_no_slot() {
        // The band reads one card; the whole capture holds the tracker's far-left line and two
        // real cards. There too the tracker's line is no card.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let ocr = FakeOcr {
            band: Some(vec![line("Sneakerhead", 0.5, 0.5)]),
            whole: Some(vec![
                line("Mystic Punch", left, 0.5),
                line("Sneakerhead", 0.5, 0.5),
                line("Symphony of War", 0.74, 0.5),
            ]),
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(!r.from_band, "the whole capture's reading");
        assert_eq!(r.slots, vec![None, Some(2), Some(3)], "the tracker's line is dropped");
        assert_eq!(r.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![2, 3]);
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn a_tracker_line_on_the_cards_row_does_not_push_the_fourth_card_out() {
        // A Maestro screen's four titles and, level with them at the left edge, the tracker's
        // chain line naming another augment. At most four names are kept, so the tracker's line
        // must not take one of their places.
        let m = Matcher::new(
            [(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Symphony of War"), (4, "Titan's Resolve")]
                .into_iter()
                .chain([(5, "Tank Engine")]),
        );
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let p = crate::geometry::pitch(1536, 712);
        let at = |k: f32| 0.5 + k * p;
        let lines = vec![
            line("Tank Engine", left, 0.5),
            line("Mystic Punch", at(-1.5), 0.5),
            line("Sneakerhead", at(-0.5), 0.5),
            line("Symphony of War", at(0.5), 0.5),
            line("Titan's Resolve", at(1.5), 0.5),
        ];
        let ocr = FakeOcr { band: Some(lines), whole: Some(vec![]), sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &m, &capture(), 1536, 712);
        assert!(r.from_band);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3), Some(4)], "all four cards");
        assert_eq!(r.lines.len(), 5, "every line read is kept in the reading");
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn a_tracker_line_naming_a_card_does_not_win_that_name_over_the_card() {
        // The tracker names an augment that is on offer, read cleanly at the left edge, while the
        // card's own title is read a little wrong. The card's reading still counts.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let ocr = FakeOcr {
            band: Some(vec![line("Sneakerhead", 0.5, 0.5)]),
            whole: Some(vec![
                line("Mystic Punch", left, 0.5),
                line("Mystic Punc", 0.26, 0.5),
                line("Sneakerhead", 0.5, 0.5),
                line("Symphony of War", 0.74, 0.5),
            ]),
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(!r.from_band, "the whole capture's reading");
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3)], "the card keeps its name");
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn a_tracker_line_on_the_cards_row_does_not_hide_the_third_card() {
        // Two titles read cleanly, the third a little wrong (only the third-card search reads it),
        // and level with them at the left edge the tracker's line naming another augment.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let r = band_reading(vec![
            line("Titan's Resolve", left, 0.5),
            line("Mystic Punch", 0.26, 0.5),
            line("Sneakerhead", 0.5, 0.5),
            line("Symphny o Wr", 0.74, 0.5),
        ]);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3)], "the third card is found");
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn a_tracker_line_does_not_count_as_a_card_to_open_the_third_card_search() {
        // One title read cleanly, one a little wrong, and the tracker's line at the left edge
        // naming another augment. The third-card search needs two real cards, so the hard-to-read
        // title stays unread: one card, not a guess helped by the tracker.
        let (x0, _) = crate::geometry::card_span(1536, 712);
        let left = (x0 as f32 - 20.0) / 1536.0;
        let r = band_reading(vec![
            line("Titan's Resolve", left, 0.5),
            line("Sneakerhead", 0.5, 0.5),
            line("Symphny o Wr", 0.74, 0.5),
        ]);
        assert_eq!(r.slots, vec![None, Some(2), None], "only the clean card");
        assert_eq!(r.cards.len(), 1);
        assert!(!r.cards_up());
        assert!(in_columns(&r), "{:?}", r.cards);
    }

    #[test]
    fn two_names_in_one_slot_are_not_two_cards() {
        let r = band_reading(vec![line("Mystic Punch", 0.44, 0.5), line("Sneakerhead", 0.56, 0.5)]);
        assert_eq!(r.cards.len(), 2);
        assert_eq!(r.slots.iter().flatten().count(), 1);
        assert_eq!(r.slots[1], Some(1), "the name nearer the middle center keeps the slot");
        assert!(!r.cards_up());
    }

    #[test]
    fn left_and_right_cards_are_up_and_three_fill_all_slots() {
        let r = band_reading(vec![line("Mystic Punch", 0.26, 0.5), line("Symphony of War", 0.74, 0.5)]);
        assert_eq!(r.slots, vec![Some(1), None, Some(3)]);
        assert!(r.cards_up());
        let r = band_reading(vec![
            line("Mystic Punch", 0.26, 0.5),
            line("Sneakerhead", 0.5, 0.5),
            line("Symphony of War", 0.74, 0.5),
        ]);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3)]);
        assert_eq!(r.layout, Layout::Three);
    }

    #[test]
    fn four_cards_fill_four_slots() {
        let r = band_reading(vec![
            line("Mystic Punch", 0.14, 0.5),
            line("Sneakerhead", 0.38, 0.5),
            line("Symphony of War", 0.62, 0.5),
            line("Titan's Resolve", 0.86, 0.5),
        ]);
        assert_eq!(r.layout, Layout::Four);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3), Some(4)]);
        // Two of four read still sit in their own slots.
        let r = band_reading(vec![line("Sneakerhead", 0.38, 0.5), line("Titan's Resolve", 0.86, 0.5)]);
        assert_eq!(r.slots, vec![None, Some(2), None, Some(4)]);
        assert!(r.cards_up());
    }

    /// A four-card offer whose second title wraps to two lines.
    fn four_names() -> Matcher {
        Matcher::new(
            [
                (1, "Mystic Punch"),
                (2, "Take'em Down Down Down"),
                (3, "Symphony of War"),
                (4, "Titan's Resolve"),
            ]
            .into_iter(),
        )
    }

    #[test]
    fn a_four_card_screen_reads_a_title_wrapped_onto_the_row() {
        // Card 2's title on two lines, its last line level with the other titles (a game,
        // 2026-12-22): the band alone reads all four.
        let band = vec![
            line("Mystic Punch", 0.14, 0.5),
            line("Take'em Down Down", 0.38, 0.38),
            line("Down", 0.38, 0.5),
            line("Symphony of War", 0.62, 0.5),
            line("Titan's Resolve", 0.86, 0.5),
        ];
        let ocr = FakeOcr { band: Some(band), whole: None, sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &four_names(), &capture(), 1536, 712);
        assert_eq!(r.layout, Layout::Four);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3), Some(4)]);
        assert!(r.from_band && ocr.sizes.borrow().len() == 1, "no whole-capture read");
    }

    #[test]
    fn the_whole_capture_fills_a_slot_with_a_title_wrapped_onto_the_row() {
        // The band misses card 2; the whole capture reads it on two lines. It fills the slot only
        // from the band cards' row, which the title's last line is on.
        let band = vec![
            line("Mystic Punch", 0.14, 0.5),
            line("Symphony of War", 0.62, 0.5),
            line("Titan's Resolve", 0.86, 0.5),
        ];
        let (top, rows) = crate::geometry::band_rows(712);
        let row = (top as f32 + 0.5 * rows as f32) / 712.0;
        // The band's lines are 0.1 of the band high: about 0.03 of the capture.
        let whole_line = |text: &str, x: f32, y: f32| Line { h: 0.03, ..line(text, x, y) };
        let whole = vec![
            whole_line("Mystic Punch", 0.14, row),
            whole_line("Take'em Down Down", 0.38, row - 0.04),
            whole_line("Down", 0.38, row),
            whole_line("Symphony of War", 0.62, row),
            whole_line("Titan's Resolve", 0.86, row),
        ];
        let ocr = FakeOcr { band: Some(band), whole: Some(whole), sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &four_names(), &capture(), 1536, 712);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3), Some(4)]);
    }

    fn read(band: Option<Vec<Line>>, whole: Option<Vec<Line>>) -> Reading {
        let ocr = FakeOcr { band, whole, sizes: RefCell::new(vec![]) };
        read_cards(&ocr, &matcher(), &capture(), 1536, 712)
    }

    #[test]
    fn the_band_wins_when_the_whole_capture_finds_less() {
        let r = read(Some(vec![line("Mystic Punch", 0.26, 0.5)]), Some(vec![line("Shop", 0.5, 0.5)]));
        assert!(r.from_band && !r.engine_failed);
        assert_eq!(r.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1]);
        assert_eq!(r.lines.len(), 1, "the band's lines are kept");
    }

    #[test]
    fn the_band_wins_when_the_whole_capture_fails_and_that_is_no_engine_failure() {
        let r = read(Some(vec![line("Mystic Punch", 0.26, 0.5)]), None);
        assert!(r.from_band && !r.engine_failed);
        assert_eq!(r.cards.len(), 1);
    }

    #[test]
    fn the_whole_capture_wins_a_tie_and_when_the_band_fails() {
        let one = |x| Some(vec![line("Sneakerhead", x, 0.42)]);
        let r = read(Some(vec![line("Mystic Punch", 0.26, 0.5)]), one(0.5));
        assert!(!r.from_band, "the same count: the whole capture's reading");
        assert_eq!(r.cards[0].id, 2);
        let r = read(None, one(0.5));
        assert!(!r.from_band && !r.engine_failed);
    }

    #[test]
    fn a_32_by_9_capture_reads_three_cards_a_narrow_pitch_apart() {
        let (w, h) = (3072, 712);
        let ocr = FakeOcr {
            band: Some(vec![
                line("Mystic Punch", 0.385, 0.5),
                line("Sneakerhead", 0.5, 0.5),
                line("Titan Rsv", 0.615, 0.5), // only the third-card path reads this as Titan's Resolve
            ]),
            whole: None,
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &vec![30u8; (w * h * 4) as usize], w, h);
        assert_eq!(r.layout, Layout::Three);
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(4)]);
    }

    #[test]
    fn an_engine_that_fails_everywhere_is_reported() {
        let ocr = FakeOcr { band: None, whole: None, sizes: RefCell::new(vec![]) };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.engine_failed && !r.cards_up());
    }

    #[test]
    fn no_cards_anywhere_is_not_an_engine_failure() {
        let ocr = FakeOcr {
            band: Some(vec![]),
            whole: Some(vec![line("Shop", 0.5, 0.5)]),
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(!r.engine_failed && !r.cards_up());
    }

    /// Timing, not a check: `read_cards` with the built-in names on a 1080p capture, the band
    /// reading every card and the band missing one (the whole capture read too). Run in release,
    /// one test at a time:
    /// `cargo test -p augur-core --release -- --ignored --nocapture --test-threads=1 timing_`.
    #[test]
    #[ignore]
    fn timing_read_cards() {
        let pack = crate::pack::DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let m = Matcher::from_pack(&pack);
        let three = vec![
            line("Mystic Punch", 0.2, 0.5),
            line("Sneakerhead", 0.5, 0.5),
            line("Symphony of War", 0.8, 0.5),
        ];
        let bgra = capture();
        for (name, band) in [("band reads all", three.clone()), ("band misses one", three[..2].to_vec())] {
            let ocr = FakeOcr { band: Some(band), whole: Some(three.clone()), sizes: RefCell::new(vec![]) };
            let t = crate::matcher::tests::per_call(50, || {
                std::hint::black_box(read_cards(&ocr, &m, &bgra, 1536, 712));
            });
            eprintln!("read_cards, {name}: {:.1} us", t.as_secs_f64() * 1e6);
        }
    }

    #[test]
    fn the_whole_capture_fills_only_the_slots_the_band_left_empty() {
        let two = || Some(vec![line("Mystic Punch", 0.2, 0.5), line("Sneakerhead", 0.5, 0.5)]);
        // The whole capture reads another name in the middle slot (a tooltip, a misread): the
        // band's reading of that slot stands, so the cards don't look rerolled.
        let r = read(
            two(),
            Some(vec![
                line("Mystic Punch", 0.2, 0.42),
                line("Titan's Resolve", 0.5, 0.42),
                line("Symphony of War", 0.8, 0.42),
            ]),
        );
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3)]);
        assert_eq!(r.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2, 3]);
        assert!(!r.from_band);
        // The whole capture reads only the card the band missed.
        let r = read(two(), Some(vec![line("Symphony of War", 0.8, 0.42)]));
        assert_eq!(r.slots, vec![Some(1), Some(2), Some(3)]);
        // A card the band read already doesn't fill a second slot.
        let r = read(two(), Some(vec![line("Mystic Punch", 0.8, 0.42)]));
        assert_eq!(r.slots, vec![Some(1), Some(2), None]);
        assert!(r.from_band);
        // A name far below the cards' title row (a tooltip, a line of the chat) fills no slot.
        let r = read(two(), Some(vec![line("Symphony of War", 0.8, 0.9)]));
        assert_eq!(r.slots, vec![Some(1), Some(2), None]);
        // The band read two names in one slot, so one of them sits on another card: its slots
        // can't be trusted, and the whole capture's reading stands.
        let band = vec![line("Mystic Punch", 0.44, 0.5), line("Sneakerhead", 0.56, 0.5)];
        assert_eq!(read(Some(band.clone()), None).slots, vec![None, Some(1), None]);
        let whole = || {
            Some(vec![
                line("Mystic Punch", 0.26, 0.42),
                line("Sneakerhead", 0.5, 0.42),
                line("Symphony of War", 0.74, 0.42),
            ])
        };
        assert_eq!(read(Some(band.clone()), whole()).slots, vec![Some(1), Some(2), Some(3)]);
        // Nor does a whole capture that reads only the third card make them look up.
        let third = Some(vec![line("Symphony of War", 0.74, 0.42)]);
        assert_eq!(read(Some(band), third).slots, vec![None, Some(1), None]);
        // A band card alone on another card's slot (a tooltip over the middle title, say), which
        // the whole capture reads in its own: the whole capture's reading stands.
        let band = vec![line("Mystic Punch", 0.44, 0.5), line("Symphony of War", 0.8, 0.5)];
        assert_eq!(read(Some(band.clone()), None).slots, vec![None, Some(1), Some(3)]);
        assert_eq!(read(Some(band), whole()).slots, vec![Some(1), Some(2), Some(3)]);
    }

    /// A recognition in the test: running until the test says it ended.
    struct Op(Rc<Cell<bool>>);

    #[test]
    fn a_stuck_read_keeps_reads_waiting_until_it_really_ends() {
        let (stuck, t0) = (StuckRead::default(), Instant::now());
        assert_eq!(stuck.check(t0, |_: &Op| true), StuckCheck::Clear);
        let running = Rc::new(Cell::new(true));
        assert!(stuck.park(Op(running.clone()), t0));
        assert_eq!(stuck.check(t0, |op| op.0.get()), StuckCheck::Running);
        assert_eq!(stuck.check(t0 + Duration::from_secs(5), |op| op.0.get()), StuckCheck::Running);
        running.set(false);
        assert_eq!(stuck.check(t0 + Duration::from_secs(6), |op| op.0.get()), StuckCheck::Ended, "said once");
        assert_eq!(stuck.check(t0 + Duration::from_secs(6), |op| op.0.get()), StuckCheck::Clear);
    }

    #[test]
    fn a_read_that_never_ends_is_given_up_once_a_game() {
        let (stuck, t0) = (StuckRead::default(), Instant::now());
        assert!(stuck.park(Op(Rc::new(Cell::new(true))), t0));
        let just_before = t0 + GIVE_UP - Duration::from_millis(1);
        assert_eq!(stuck.check(just_before, |op| op.0.get()), StuckCheck::Running);
        assert_eq!(stuck.check(t0 + GIVE_UP, |op| op.0.get()), StuckCheck::GaveUp);
        assert_eq!(stuck.check(t0 + GIVE_UP, |op| op.0.get()), StuckCheck::Clear, "let go of");
        // A second one that game isn't given up: reading stays off until the next game's start,
        // said once when it passes `GIVE_UP`.
        let t1 = t0 + GIVE_UP;
        assert!(stuck.park(Op(Rc::new(Cell::new(true))), t1));
        assert_eq!(
            stuck.check(t1 + GIVE_UP - Duration::from_millis(1), |op| op.0.get()),
            StuckCheck::Running
        );
        assert_eq!(stuck.check(t1 + GIVE_UP, |op| op.0.get()), StuckCheck::Off, "said once");
        assert_eq!(stuck.check(t1 + GIVE_UP * 3, |op| op.0.get()), StuckCheck::Running);
        // The next start may give one up again (an engine held, so the read is kept).
        let held = RefCell::new(Some(1));
        assert_eq!(stuck.at_start(&held, |op| op.0.get()), AtStart::Kept);
        assert_eq!(stuck.check(t1 + GIVE_UP * 3, |op| op.0.get()), StuckCheck::GaveUp);
        // The start reset the said-once off state too: another read past its limit says it again.
        let t2 = t1 + GIVE_UP * 3;
        assert!(stuck.park(Op(Rc::new(Cell::new(true))), t2));
        assert_eq!(stuck.check(t2 + GIVE_UP, |op| op.0.get()), StuckCheck::Off);
        assert_eq!(stuck.check(t2 + GIVE_UP, |op| op.0.get()), StuckCheck::Running);
    }

    #[test]
    fn one_stuck_read_is_watched_at_a_time() {
        let (stuck, t0) = (StuckRead::default(), Instant::now());
        let (first, second) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(true)));
        assert!(stuck.park(Op(first.clone()), t0));
        assert!(!stuck.park(Op(second), t0), "the first keeps reads waiting");
        first.set(false);
        assert_eq!(stuck.check(t0, |op| op.0.get()), StuckCheck::Ended);
    }

    #[test]
    fn a_game_s_start_leaves_the_last_engine_s_stuck_read_and_a_held_one_keeps_its_own() {
        let (stuck, t0) = (StuckRead::default(), Instant::now());
        let (held, none) = (RefCell::new(Some(1)), RefCell::new(None::<i32>));
        assert_eq!(stuck.at_start(&none, |_: &Op| true), AtStart::Clear);
        // Running 20 s and more from the last game: still left, never given up at a start.
        assert!(stuck.park(Op(Rc::new(Cell::new(true))), t0));
        // The engine is held (the same game again): the stuck read is its own, so it stays.
        assert_eq!(stuck.at_start(&held, |op| op.0.get()), AtStart::Kept);
        assert_eq!(stuck.check(t0, |op| op.0.get()), StuckCheck::Running);
        // None held: a new engine comes, so the old one's stuck read is left to end on its own.
        assert_eq!(stuck.at_start(&none, |op| op.0.get()), AtStart::Left);
        assert_eq!(stuck.check(t0, |op| op.0.get()), StuckCheck::Clear);
        // One that has ended is let go and said, held engine or not.
        let ended = Rc::new(Cell::new(true));
        assert!(stuck.park(Op(ended.clone()), t0));
        ended.set(false);
        assert_eq!(stuck.at_start(&held, |op| op.0.get()), AtStart::Ended);
        assert_eq!(stuck.at_start(&held, |op| op.0.get()), AtStart::Clear);
    }

    #[test]
    fn the_stuck_lines_say_what_waits() {
        assert_eq!(
            over_line(false, Duration::from_secs(3)),
            "Windows OCR took over 3 s; card reading waits until it answers"
        );
        assert_eq!(
            over_line(true, Duration::from_secs(1)),
            "Windows OCR's warm-up took over 1 s; card reading waits until it answers"
        );
        assert_eq!(ANSWERING_AGAIN, "Windows OCR is answering again");
        assert_eq!(LEFT_TO_END, "Windows OCR's read stuck from the last game is left to end on its own");
        assert_eq!(
            gave_up_line(),
            "Windows OCR's read didn't answer for 20 s: it is left to end on its own, and card reading goes on"
        );
        assert_eq!(
            off_line(),
            "Windows OCR's read didn't answer for 20 s again: card reading stays off until the next game"
        );
    }
}
