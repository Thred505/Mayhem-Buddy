//! Where the pick screen puts things. Every number is in pixels of a 1080-high game, and the cards
//! scale with the game height. The measurements are Hexsight's, taken from real games, except the
//! cards' edges, measured on a full-frame still of the pick screen.
//! `capture_rect` and `band_rows` are Hexsight's `crop_of` and `band_rows`. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).
//!
//! A pick screen shows three cards, or four with the Maestro Headliner. Four cards keep the
//! three-card size and spacing, centered: the slots sit at -1, 0, 1 or -1.5, -0.5, 0.5, 1.5 card
//! pitches from the middle. That is the community's measurement; a four-card screen in a game
//! (2026-12-22) read at those places.

/// A rectangle in screen pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// Its width and height in pixels, when both are positive; `None` for a rect with no pixels.
    pub fn pixel_size(self) -> Option<(u32, u32)> {
        let side = |n: i32| u32::try_from(n).ok().filter(|n| *n > 0);
        Some((side(self.w)?, side(self.h)?))
    }
}

/// Where the pick block goes, decided once for a pick when it fits beside the cards
/// (`augur_ui::place::pick_fits`): the tracker's spot and the plan's column, and the rect the card
/// reader blanks for it. All in client pixels; the painter divides by its pixels per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickAt {
    /// The tracker column's left edge.
    pub left: f32,
    /// The tracker column's top edge.
    pub top: f32,
    /// The plan's column width: the tracker's, or wider toward the cards.
    pub col: f32,
    /// The largest pick block's ink and shade with the painter's margin, in client pixels: the same
    /// for the whole pick, so the captures don't change.
    pub mask: Rect,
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

/// The top and bottom of the frame the overlay's marks sit in, as fractions of the game height:
/// inside the card, where the marks were designed. The pixel check's rim rows (0.30 to 0.60) cross
/// it. Clicks take the whole card (`click_areas`).
pub const CARD_TOP: f32 = 0.21;
pub const CARD_BOTTOM: f32 = 0.64;
/// The cards' top edge as drawn, as a fraction of the game height: 180 px at 1080p, from a
/// full-frame still of the pick screen (a player's reroll clicks put their cards up to 10 px lower).
/// Measured, unlike `CARD_TOP`, the top of the marks' frame. The overlay's card lines stay above it,
/// and the click area starts at it.
pub const CARD_TOP_EDGE: f32 = 180.0 / 1080.0;
/// The cards' outer edge from their center, and their bottom edge as a fraction of the game height:
/// 160 px and 707 px at 1080p, from the same still (cards 320 px wide). The reroll button starts
/// 23 px under the bottom edge, and a player's reroll clicks 34 px under it, so a click area that
/// stops at it leaves the reroll out.
pub const CARD_HALF: f32 = 160.0;
pub const CARD_BOTTOM_EDGE: f32 = 707.0 / 1080.0;

/// How many cards the pick screen shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Three,
    /// The Maestro Headliner.
    Four,
}

impl Layout {
    pub fn cards(self) -> usize {
        match self {
            Layout::Three => 3,
            Layout::Four => 4,
        }
    }

    /// The center of slot `slot` (0 is the left card), in card pitches from the middle.
    pub fn offset(self, slot: usize) -> f32 {
        slot as f32 - (self.cards() as f32 - 1.0) / 2.0
    }

    /// The slots' centers, left to right, in card pitches from the middle.
    pub fn offsets(self) -> Vec<f32> {
        (0..self.cards()).map(|k| self.offset(k)).collect()
    }
}

/// Where the overlay puts each card's marks, left to right, in a game window at `game`: a frame
/// inside the card (`CARD_TOP` to `CARD_BOTTOM`, `CARD_RIM` either side of its center).
pub fn card_frames(game: Rect, layout: Layout) -> Vec<Rect> {
    frames_at(game, layout, (CARD_TOP, CARD_BOTTOM), CARD_RIM)
}

/// Where a click chooses a card, left to right, in a game window at `game`: the whole card, from
/// `CARD_TOP_EDGE` to `CARD_BOTTOM_EDGE` and `CARD_HALF` either side of its center.
pub fn click_areas(game: Rect, layout: Layout) -> Vec<Rect> {
    frames_at(game, layout, (CARD_TOP_EDGE, CARD_BOTTOM_EDGE), CARD_HALF)
}

/// The strip under a card's click area `area` that holds its reroll button: the same columns, from its
/// bottom edge down a fifth of its height (707 to 812 px at 1080p). Players' reroll clicks land at 0.679 to
/// 0.730 of the game's height, the hide button's at 0.777 and below.
pub fn reroll_zone(area: Rect) -> Rect {
    Rect { x: area.x, y: area.y + area.h, w: area.w, h: area.h / 5 }
}

/// A rectangle around each card's center, from `rows` (fractions of the game height) and `half`
/// pixels at 1080p either side.
fn frames_at(game: Rect, layout: Layout, rows: (f32, f32), half: f32) -> Vec<Rect> {
    let unit = game.h as f32 / 1080.0;
    let top = game.y + (rows.0 * game.h as f32).round() as i32;
    let bottom = game.y + (rows.1 * game.h as f32).round() as i32;
    let half = (half * unit).round() as i32;
    let middle = game.x as f32 + game.w as f32 / 2.0;
    layout
        .offsets()
        .into_iter()
        .map(|k| {
            let center = (middle + k * CARD_PITCH * unit).round() as i32;
            Rect { x: center - half, y: top, w: 2 * half, h: bottom - top }
        })
        .collect()
}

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

/// One card pitch as a fraction of a capture `w` by `h` pixels: 0.24 on a 16:9 screen, 0.12 on 32:9.
pub fn pitch(w: u32, h: u32) -> f32 {
    let unit = (h as f32 / CAPTURE_HEIGHT) / 1080.0;
    CARD_PITCH * unit / w.max(1) as f32
}

/// The columns of a capture `w` by `h` that a card's frame can cover, three cards or four: from
/// the left edge of the leftmost Maestro frame (`card_frames`) to the right edge of the rightmost,
/// as a pixel range.
/// The titles sit well inside it; outside it is the screen's background art and, on a four-card
/// screen, the last few pixels of the outer cards.
pub fn card_span(w: u32, h: u32) -> (u32, u32) {
    let unit = (h as f32 / CAPTURE_HEIGHT) / 1080.0;
    // A few pixels of margin for the rounding in `capture_rect` and `card_frames`.
    let half = (Layout::Four.offset(0).abs() * CARD_PITCH + CARD_RIM + 6.0) * unit;
    let middle = w as f32 / 2.0;
    let x0 = (middle - half).floor().clamp(0.0, w as f32) as u32;
    let x1 = (middle + half).ceil().clamp(0.0, w as f32) as u32;
    (x0, x1)
}

/// Which card slot (0 is the left card) has its center nearest `x`, a place as a fraction of a
/// capture `w` by `h` pixels.
pub fn slot_of(layout: Layout, x: f32, w: u32, h: u32) -> usize {
    let last = layout.cards() as f32 - 1.0;
    ((x - 0.5) / pitch(w, h) + last / 2.0).round().clamp(0.0, last) as usize
}

/// The center of slot `slot` as a fraction of the capture width (see `slot_of`).
pub fn slot_center(layout: Layout, slot: usize, w: u32, h: u32) -> f32 {
    0.5 + layout.offset(slot) * pitch(w, h)
}

/// Which layout titles at `xs` (fractions of a capture `w` by `h`) fit. In half pitches from the
/// middle, three cards sit at even places (-2, 0, 2) and four at odd ones (-3, -1, 1, 3). A title
/// within 0.3 of a place votes for its layout; one halfway between votes for neither. More votes
/// for four than for three make it four.
pub fn layout_of(xs: &[f32], w: u32, h: u32) -> Layout {
    let half = pitch(w, h) / 2.0;
    let (mut even, mut odd) = (0, 0);
    for &x in xs {
        let place = (x - 0.5) / half;
        if (place - place.round()).abs() < 0.3 {
            if (place.round() as i64).rem_euclid(2) == 1 {
                odd += 1;
            } else {
                even += 1;
            }
        }
    }
    if odd > even { Layout::Four } else { Layout::Three }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rect_has_a_pixel_size_only_when_both_sides_are_positive() {
        assert_eq!(Rect { x: -5, y: 3, w: 1536, h: 712 }.pixel_size(), Some((1536, 712)));
        for (w, h) in [(0, 712), (1536, 0), (-1536, 712), (1536, -1), (i32::MIN, 1)] {
            assert_eq!(Rect { x: 0, y: 0, w, h }.pixel_size(), None, "{w}x{h}");
        }
    }

    #[test]
    fn the_card_span_holds_every_frame_of_both_layouts() {
        // A 1080p capture is 1536 x 712: four cards reach 1.5 pitches plus a frame half from the middle.
        let (x0, x1) = card_span(1536, 712);
        assert!((60..=64).contains(&x0) && (1472..=1476).contains(&x1), "{x0}..{x1}");
        for (gw, gh) in
            [(1920, 1080), (1280, 720), (2560, 1440), (3440, 1440), (5120, 1440), (1366, 768), (2560, 1080)]
        {
            let game = Rect { x: 0, y: 0, w: gw, h: gh };
            let cap = capture_rect(game);
            let (x0, x1) = card_span(cap.w as u32, cap.h as u32);
            for layout in [Layout::Three, Layout::Four] {
                for f in card_frames(game, layout) {
                    let (l, r) =
                        ((f.x - cap.x).max(0) as u32, ((f.x + f.w - cap.x) as u32).min(cap.w as u32));
                    assert!(x0 <= l && r <= x1, "{gw}x{gh} {layout:?} frame {l}..{r} inside {x0}..{x1}");
                }
            }
        }
        // On 32:9 the span is the same width, so most of the much wider capture is left out.
        let (w0, w1) = card_span(3072, 712);
        assert_eq!(w1 - w0, x1 - x0);
        assert!(w0 > 800);
        assert_eq!(card_span(100, 712), (0, 100), "a capture narrower than the cards is all span");
        assert!((pitch(1536, 712) - 0.2393).abs() < 1e-3 && (pitch(3072, 712) - 0.1197).abs() < 1e-3);
    }

    #[test]
    fn a_place_belongs_to_the_nearest_card_slot() {
        for (x, slot) in [(0.26, 0), (0.50, 1), (0.74, 2), (0.05, 0), (0.95, 2), (0.38, 0), (0.39, 1)] {
            assert_eq!(slot_of(Layout::Three, x, 1536, 712), slot, "{x}");
        }
        assert!((slot_center(Layout::Three, 0, 1536, 712) - 0.2607).abs() < 0.001);
        // Four cards: slots at 0.141, 0.380, 0.620 and 0.859 of a 1080p capture.
        for (x, slot) in
            [(0.14, 0), (0.38, 1), (0.62, 2), (0.86, 3), (0.01, 0), (0.99, 3), (0.49, 1), (0.51, 2)]
        {
            assert_eq!(slot_of(Layout::Four, x, 1536, 712), slot, "{x}");
        }
        assert!((slot_center(Layout::Four, 3, 1536, 712) - 0.859).abs() < 0.001);
    }

    #[test]
    fn the_title_places_tell_three_cards_from_four() {
        let (w, h) = (1536, 712);
        assert_eq!(layout_of(&[0.26, 0.5, 0.74], w, h), Layout::Three);
        assert_eq!(layout_of(&[0.14, 0.38, 0.62, 0.86], w, h), Layout::Four);
        assert_eq!(layout_of(&[0.38, 0.86], w, h), Layout::Four, "two of four read");
        assert_eq!(layout_of(&[0.26, 0.74], w, h), Layout::Three, "two of three read");
        assert_eq!(layout_of(&[0.26, 0.5, 0.74, 0.62], w, h), Layout::Three, "a stray fourth name");
        assert_eq!(layout_of(&[0.44, 0.56], w, h), Layout::Three, "halfway: no votes");
        assert_eq!(layout_of(&[], w, h), Layout::Three);
    }

    #[test]
    fn card_frames_sit_around_the_card_centers() {
        let game = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let f = card_frames(game, Layout::Three);
        assert_eq!(f.len(), 3);
        assert_eq!(f[1], Rect { x: 811, y: 227, w: 298, h: 464 });
        assert_eq!((f[0].x + f[0].w / 2, f[2].x + f[2].w / 2), (592, 1328));
        let centers: Vec<i32> = card_frames(game, Layout::Four).iter().map(|f| f.x + f.w / 2).collect();
        assert_eq!(centers, vec![408, 776, 1144, 1512]);
        // A 1280x720 window at 100,50 scales and keeps its origin.
        let f = card_frames(Rect { x: 100, y: 50, w: 1280, h: 720 }, Layout::Three);
        assert_eq!(f[1], Rect { x: 641, y: 201, w: 198, h: 310 });
    }

    #[test]
    fn click_areas_are_the_whole_card() {
        let game = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let a = click_areas(game, Layout::Three);
        assert_eq!(a.len(), 3);
        assert_eq!(a[1], Rect { x: 800, y: 180, w: 320, h: 527 });
        assert_eq!((a[0].x, a[2].x), (432, 1168));
        let xs: Vec<i32> = click_areas(game, Layout::Four).iter().map(|a| a.x).collect();
        assert_eq!(xs, vec![248, 616, 984, 1352]);
        // A 1280x720 window at 100,50 scales and keeps its origin.
        let a = click_areas(Rect { x: 100, y: 50, w: 1280, h: 720 }, Layout::Three);
        assert_eq!(a[1], Rect { x: 633, y: 170, w: 214, h: 351 });
        assert_eq!(a[0].x, 388);
    }

    #[test]
    fn click_areas_hold_the_marks_and_leave_the_reroll_button_out() {
        for (gw, gh) in
            [(1920, 1080), (1280, 720), (2560, 1440), (3440, 1440), (5120, 1440), (1366, 768), (2560, 1080)]
        {
            let game = Rect { x: 7, y: 3, w: gw, h: gh };
            // The reroll button's top: 730 at 1080p on a full-frame still; the player's reroll
            // clicks start at 741.
            let reroll = game.y + (730.0 / 1080.0 * gh as f32).floor() as i32;
            for layout in [Layout::Three, Layout::Four] {
                let areas = click_areas(game, layout);
                for (a, f) in areas.iter().zip(card_frames(game, layout)) {
                    let inside = a.x <= f.x && f.x + f.w <= a.x + a.w && a.y <= f.y && f.y + f.h <= a.y + a.h;
                    assert!(inside, "{gw}x{gh} {layout:?}: marks {f:?} inside {a:?}");
                    assert!(a.y + a.h < reroll, "{gw}x{gh} {layout:?}: {a:?} reaches the reroll at {reroll}");
                }
                for pair in areas.windows(2) {
                    assert!(pair[0].x + pair[0].w <= pair[1].x, "{gw}x{gh} {layout:?}: {pair:?} overlap");
                }
            }
        }
    }

    #[test]
    fn the_reroll_zone_holds_players_reroll_clicks_and_not_the_hide_button() {
        // Players' clicks, as fractions of the game window: rerolls at y 0.679 to 0.730, the hide button's at
        // y 0.777 to 0.804 and x 0.477 to 0.530.
        let inside = |r: Rect, x: i32, y: i32| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;
        for (gw, gh) in
            [(1920, 1080), (1280, 720), (2560, 1440), (3440, 1440), (5120, 1440), (1366, 768), (2560, 1080)]
        {
            let game = Rect { x: 7, y: 3, w: gw, h: gh };
            let at = |f: f32, side: i32| (f * side as f32).round() as i32;
            for layout in [Layout::Three, Layout::Four] {
                for a in click_areas(game, layout) {
                    let zone = reroll_zone(a);
                    let middle = a.x + a.w / 2;
                    for fy in [0.679, 0.730] {
                        for x in [middle - a.w * 2 / 5, middle, middle + a.w * 2 / 5] {
                            let y = game.y + at(fy, gh);
                            assert!(
                                inside(zone, x, y),
                                "{gw}x{gh} {layout:?}: a reroll at {x},{y} outside {zone:?}"
                            );
                        }
                    }
                    assert!(
                        !inside(zone, middle, a.y + a.h - 1),
                        "{gw}x{gh} {layout:?}: the card's last row"
                    );
                    for (fx, fy) in [(0.477, 0.777), (0.530, 0.777), (0.477, 0.804), (0.530, 0.804)] {
                        let (x, y) = (game.x + at(fx, gw), game.y + at(fy, gh));
                        assert!(
                            !inside(zone, x, y),
                            "{gw}x{gh} {layout:?}: the hide button at {x},{y} in {zone:?}"
                        );
                    }
                }
            }
        }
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
