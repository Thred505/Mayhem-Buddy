//! One read of a capture: the title band first, the whole capture when the band gives fewer than
//! two cards. The OCR engine sits behind a trait, so this runs (with a fake) on Linux. Adapted from
//! Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use crate::band::{band_to_capture, title_band};
use crate::geometry::{slot_center, slot_of};
use crate::matcher::{Card, Line, Matcher};

pub trait Ocr {
    /// Text lines in a BGRA image, with places as fractions of the image. `None` when the engine
    /// failed.
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<Line>>;
    /// The largest side the engine accepts.
    fn max_side(&self) -> u32;
}

#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    /// Every line read, as fractions of the capture.
    pub lines: Vec<Line>,
    /// The offered augments found, left to right (2 or 3 means the cards are up).
    pub cards: Vec<Card>,
    /// The augment in each of the three card slots, left to right. Two names in one slot fill it
    /// once.
    pub slots: [Option<i64>; 3],
    /// The engine failed on every image it was given.
    pub engine_failed: bool,
    /// The cards came from the title band alone.
    pub from_band: bool,
}

impl Reading {
    /// At least 2 of the 3 slots matched an augment name, each in its own slot: the cards are up.
    pub fn cards_up(&self) -> bool {
        self.slots.iter().flatten().count() >= 2
    }
}

/// Give each card to the slot whose center is nearest; of two cards in one slot, the nearer one wins.
fn fill_slots(cards: &[Card], w: u32, h: u32) -> [Option<i64>; 3] {
    let mut best: [Option<(f32, i64)>; 3] = [None; 3];
    for c in cards {
        let slot = slot_of(c.x, w, h);
        let off = (c.x - slot_center(slot, w, h)).abs();
        if best[slot].is_none_or(|(o, _)| off < o) {
            best[slot] = Some((off, c.id));
        }
    }
    best.map(|b| b.map(|(_, id)| id))
}

/// Read the offered augments in a capture (BGRA, made by `geometry::capture_rect`). Windows OCR
/// sometimes finds no lines on a whole capture with clear cards; the band alone reads well and is
/// faster, so it goes first.
pub fn read_cards(ocr: &dyn Ocr, matcher: &Matcher, bgra: &[u8], w: u32, h: u32) -> Reading {
    let band_lines = title_band(bgra, w, h, ocr.max_side()).and_then(|b| {
        ocr.recognize(&b.bgra, b.w, b.h)
            .map(|lines| lines.into_iter().map(|l| band_to_capture(l, b.top, b.rows, h)).collect::<Vec<_>>())
    });
    let band_failed = band_lines.is_none();
    let band_lines = band_lines.unwrap_or_default();
    let band = matcher.find(&band_lines);
    if band.len() >= 2 {
        let slots = fill_slots(&band, w, h);
        return Reading { lines: band_lines, cards: band, slots, engine_failed: false, from_band: true };
    }
    let whole_lines = ocr.recognize(bgra, w, h);
    let whole_failed = whole_lines.is_none();
    let whole_lines = whole_lines.unwrap_or_default();
    let whole = matcher.find(&whole_lines);
    if whole.len() >= band.len() && !whole_failed {
        let slots = fill_slots(&whole, w, h);
        Reading { lines: whole_lines, cards: whole, slots, engine_failed: false, from_band: false }
    } else {
        let slots = fill_slots(&band, w, h);
        Reading {
            lines: band_lines,
            cards: band,
            slots,
            engine_failed: band_failed && whole_failed,
            from_band: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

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
        Matcher::new([(1, "Mystic Punch"), (2, "Sneakerhead"), (3, "Symphony of War")].into_iter())
    }

    fn capture() -> Vec<u8> {
        vec![30u8; 1536 * 712 * 4]
    }

    #[test]
    fn the_band_alone_is_enough_when_it_finds_two_cards() {
        let ocr = FakeOcr {
            band: Some(vec![line("Mystic Punch", 0.2, 0.5), line("Sneakerhead", 0.5, 0.5)]),
            whole: None,
            sizes: RefCell::new(vec![]),
        };
        let r = read_cards(&ocr, &matcher(), &capture(), 1536, 712);
        assert!(r.cards_up() && r.from_band);
        assert_eq!(r.cards.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(ocr.sizes.borrow().len(), 1, "no whole-capture read");
        // Band lines come back as fractions of the whole capture: inside the band rows.
        let (top, rows) = crate::geometry::band_rows(712);
        let y = r.cards[0].y * 712.0;
        assert!(y > top as f32 && y < (top + rows) as f32, "{y}");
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

    fn band_reading(lines: Vec<Line>) -> Reading {
        let ocr = FakeOcr { band: Some(lines), whole: Some(vec![]), sizes: RefCell::new(vec![]) };
        read_cards(&ocr, &matcher(), &capture(), 1536, 712)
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
        assert_eq!(r.slots, [Some(1), None, Some(3)]);
        assert!(r.cards_up());
        let r = band_reading(vec![
            line("Mystic Punch", 0.26, 0.5),
            line("Sneakerhead", 0.5, 0.5),
            line("Symphony of War", 0.74, 0.5),
        ]);
        assert_eq!(r.slots, [Some(1), Some(2), Some(3)]);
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
}
