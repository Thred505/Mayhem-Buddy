//! Where the pick screen puts things. Every number is in pixels of a 1080-high game, and the cards
//! scale with the game height. The measurements are Hexsight's, taken from real games.
//! `capture_rect` and `band_rows` are Hexsight's `crop_of` and `band_rows`. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

/// A rectangle in screen pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Distance between the centers of two cards.
pub const CARD_PITCH: f32 = 368.0;
/// From the center of a card to the middle of its light frame, and to a point just inside the dark
/// body next to the frame.
pub const CARD_RIM: f32 = 149.0;
pub const CARD_INNER: f32 = 118.0;
/// The card titles sit in this band, as fractions of the game height (41 % at 1080p).
pub const TITLE_BAND: (f32, f32) = (0.33, 0.52);
/// The capture starts at this fraction of the game height and holds this much of it.
pub const CAPTURE_TOP: f32 = 0.12;
pub const CAPTURE_HEIGHT: f32 = 0.66;
/// The title band is scaled to about this many rows before OCR: 1.5 times at 1080p. Windows OCR
/// reads the game's title font far better a little larger.
pub const BAND_HEIGHT: f32 = 308.0;

/// The part of the game area Augur captures: x 10–90 %, y 12–78 %. The cards sit inside it.
pub fn capture_rect(game: Rect) -> Rect {
    Rect { x: game.x + game.w / 10, y: game.y + game.h * 12 / 100, w: game.w * 8 / 10, h: game.h * 66 / 100 }
}

/// The rows of a capture `crop_h` high that hold the title band: the first row and the number of
/// rows.
pub fn band_rows(crop_h: u32) -> (u32, u32) {
    let at = |f: f32| {
        ((f - CAPTURE_TOP) / CAPTURE_HEIGHT * crop_h as f32).round().clamp(0.0, crop_h as f32) as u32
    };
    let (top, bottom) = (at(TITLE_BAND.0), at(TITLE_BAND.1));
    (top, bottom.saturating_sub(top))
}

/// Which of the three card slots (0 left, 1 middle, 2 right) has its center nearest `x`, a place
/// as a fraction of a capture `w` by `h` pixels.
pub fn slot_of(x: f32, w: u32, h: u32) -> usize {
    let unit = (h as f32 / CAPTURE_HEIGHT) / 1080.0;
    let step = CARD_PITCH * unit / w.max(1) as f32;
    let nearest = ((x - 0.5) / step).round().clamp(-1.0, 1.0);
    (nearest + 1.0) as usize
}

/// The center of slot `slot` as a fraction of the capture width (see `slot_of`).
pub fn slot_center(slot: usize, w: u32, h: u32) -> f32 {
    let unit = (h as f32 / CAPTURE_HEIGHT) / 1080.0;
    0.5 + (slot as f32 - 1.0) * CARD_PITCH * unit / w.max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_belongs_to_the_nearest_card_slot() {
        for (x, slot) in [(0.26, 0), (0.50, 1), (0.74, 2), (0.05, 0), (0.95, 2), (0.38, 0), (0.39, 1)] {
            assert_eq!(slot_of(x, 1536, 712), slot, "{x}");
        }
        assert!((slot_center(0, 1536, 712) - 0.2607).abs() < 0.001);
    }

    #[test]
    fn the_capture_is_the_middle_of_the_game() {
        let r = capture_rect(Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(r, Rect { x: 192, y: 129, w: 1536, h: 712 });
        // A windowed game keeps its own origin.
        let r = capture_rect(Rect { x: 100, y: 50, w: 1280, h: 720 });
        assert_eq!((r.x, r.y), (228, 136));
    }

    #[test]
    fn the_title_band_holds_the_titles() {
        // 1080p: the capture is 712 rows from row 129, and the titles sit at row 444 (41 %).
        let (top, rows) = band_rows(712);
        assert!(top < 444 - 129 && 444 - 129 < top + rows, "{top} {rows}");
        // A 1417x843 screenshot: 556 rows from row 101, titles at row 388 (46 %).
        let (top, rows) = band_rows(556);
        assert!(top < 388 - 101 && 388 - 101 < top + rows, "{top} {rows}");
        assert_eq!(band_rows(0), (0, 0));
    }
}
