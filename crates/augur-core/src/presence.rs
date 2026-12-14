//! The cheap check before any OCR: are the augment cards on screen? It reads 114 pixels of a
//! capture (266 when the three-card places don't find two cards) and takes microseconds. Adapted
//! from Hexsight's `cards_visible` (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use crate::geometry::{CAPTURE_HEIGHT, CAPTURE_TOP, CARD_INNER, CARD_PITCH, CARD_RIM, Layout};

/// Rows that cross the frame of a card between its corner decorations, and the two empty rows of
/// the body under the description text (fractions of the game height).
pub const RIM_ROWS: [f32; 6] = [0.30, 0.36, 0.42, 0.48, 0.54, 0.60];
const BODY_ROWS: [f32; 2] = [0.585, 0.600];
const BODY_DX: [f32; 7] = [-90.0, -60.0, -30.0, 0.0, 30.0, 60.0, 90.0];
/// A card shows when this many of its 14 body points have the body color, or this many of its 12
/// frame points are lighter than the body next to them.
const BODY_HITS: usize = 8;
const RIM_HITS: usize = 7;
/// Cards that must show: two of three, as a tooltip or a flip can hide one; three of four, so that
/// the four-card places on a three-card screen (they overlap two of its cards) don't count.
const THREE_NEEDED: usize = 2;
const FOUR_NEEDED: usize = 3;

/// The body of a card is a flat dark teal (about r 1, g 15, b 16). The same color, dimmed, shows
/// while the screen fades in.
fn is_card_body(r: i32, g: i32, b: i32) -> bool {
    r <= 12 && (7..=32).contains(&g) && (7..=36).contains(&b) && (g - b).abs() <= 7 && g > r + 4
}

/// Do augment cards stand in the middle of this capture (BGRA, made by `geometry::capture_rect`):
/// two at the three-card places, or three at the four-card places? A card shows by its flat dark
/// body, or by its light frame while the game plays a gold or flip animation over the body. A
/// capture of the wrong size answers `true`: a wrong yes costs one OCR pass, a wrong no costs a pick.
pub fn cards_visible(bgra: &[u8], w: u32, h: u32) -> bool {
    let (w, h) = (w as usize, h as usize);
    if w < 64 || h < 64 || bgra.len() < w * h * 4 {
        return true;
    }
    let game_h = h as f32 / CAPTURE_HEIGHT;
    let unit = game_h / 1080.0;
    let cx = w as f32 / 2.0;
    let rgb = |card: f32, dx: f32, row: f32| -> Option<[i32; 3]> {
        let x = (cx + (card * CARD_PITCH + dx) * unit).round();
        let y = ((row - CAPTURE_TOP) * game_h).round();
        if x < 0.0 || y < 0.0 || x >= w as f32 || y >= h as f32 {
            return None;
        }
        let i = (y as usize * w + x as usize) * 4;
        Some([bgra[i + 2] as i32, bgra[i + 1] as i32, bgra[i] as i32])
    };
    let lum = |p: [i32; 3]| (p[0] * 77 + p[1] * 150 + p[2] * 29) >> 8;
    let shows = |card: f32| {
        let body = BODY_ROWS
            .iter()
            .flat_map(|&row| BODY_DX.iter().map(move |&dx| (dx, row)))
            .filter(|&(dx, row)| rgb(card, dx, row).is_some_and(|p| is_card_body(p[0], p[1], p[2])))
            .count();
        let rim = RIM_ROWS
            .iter()
            .flat_map(|&row| [-1.0, 1.0].map(move |side| (side, row)))
            .filter(|&(side, row)| {
                match (rgb(card, side * CARD_RIM, row), rgb(card, side * CARD_INNER, row)) {
                    (Some(rim), Some(inner)) => lum(rim) - lum(inner) >= 25,
                    _ => false,
                }
            })
            .count();
        body >= BODY_HITS || rim >= RIM_HITS
    };
    let count = |layout: Layout| layout.offsets().into_iter().filter(|&k| shows(k)).count();
    count(Layout::Three) >= THREE_NEEDED || count(Layout::Four) >= FOUR_NEEDED
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Rect, capture_rect};

    fn flat(w: usize, h: usize, bgr: [u8; 3]) -> Vec<u8> {
        vec![[bgr[0], bgr[1], bgr[2], 255]; w * h].concat()
    }

    /// A capture of a game `game_w` x `game_h` with `cards` cards from the left, each with a light
    /// frame and a body of color `body`, over a busy background that is never a card body.
    fn card_capture(game_h: usize, game_w: usize, cards: usize, body: [u8; 3]) -> (Vec<u8>, u32, u32) {
        card_capture_at(game_h, game_w, &[-1.0, 0.0, 1.0][..cards], body)
    }

    /// The same, with cards centered at `offsets` card pitches from the middle.
    fn card_capture_at(game_h: usize, game_w: usize, offsets: &[f32], body: [u8; 3]) -> (Vec<u8>, u32, u32) {
        let crop = capture_rect(Rect { x: 0, y: 0, w: game_w as i32, h: game_h as i32 });
        let (w, h) = (crop.w as usize, crop.h as usize);
        let unit = game_h as f32 / 1080.0;
        let mut bgra = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let n = ((x * 7 + y * 13) % 40) as u8;
                let mut px = [90 + n, 100 + n, 60 + n];
                let (gx, gy) = ((x as i32 + crop.x) as f32, (y as i32 + crop.y) as f32);
                for k in offsets {
                    let dx = (gx - (game_w as f32 / 2.0 + k * CARD_PITCH * unit)).abs();
                    if dx <= 160.0 * unit && (193.0 * unit..=718.0 * unit).contains(&gy) {
                        px = if dx >= 138.0 * unit { [190, 190, 190] } else { body };
                    }
                }
                bgra[(y * w + x) * 4..][..4].copy_from_slice(&[px[2], px[1], px[0], 255]);
            }
        }
        (bgra, w as u32, h as u32)
    }

    const TEAL: [u8; 3] = [1, 15, 16];

    #[test]
    fn three_cards_are_seen_at_any_size_and_shape() {
        for (gw, gh) in [(1920, 1080), (1280, 720), (2560, 1440), (2560, 1080), (1728, 1080)] {
            let (bgra, w, h) = card_capture(gh, gw, 3, TEAL);
            assert!(cards_visible(&bgra, w, h), "{gw}x{gh}");
        }
    }

    #[test]
    fn four_cards_are_seen_and_three_of_them_are_enough() {
        for (gw, gh) in [(1920, 1080), (1280, 720), (2560, 1440)] {
            let (bgra, w, h) = card_capture_at(gh, gw, &[-1.5, -0.5, 0.5, 1.5], TEAL);
            assert!(cards_visible(&bgra, w, h), "{gw}x{gh}");
        }
        let (bgra, w, h) = card_capture_at(1080, 1920, &[-1.5, -0.5, 1.5], TEAL);
        assert!(cards_visible(&bgra, w, h), "a tooltip hides one");
        let (bgra, w, h) = card_capture_at(1080, 1920, &[-1.5], TEAL);
        assert!(!cards_visible(&bgra, w, h), "one card alone");
    }

    #[test]
    fn two_cards_are_enough_and_one_is_not() {
        let (bgra, w, h) = card_capture(1080, 1920, 3, TEAL);
        let crop = capture_rect(Rect { x: 0, y: 0, w: 1920, h: 1080 });
        let mut hidden = bgra.clone();
        for y in 0..h as usize {
            for x in 0..w as usize {
                if ((x as i32 + crop.x) - 960).abs() < 200 {
                    hidden[(y * w as usize + x) * 4..][..4].copy_from_slice(&[120, 100, 80, 255]);
                }
            }
        }
        assert!(cards_visible(&hidden, w, h));
        let (one, w, h) = card_capture(1080, 1920, 1, TEAL);
        assert!(!cards_visible(&one, w, h));
    }

    #[test]
    fn cards_with_a_gold_body_are_seen_by_their_frames() {
        let (bgra, w, h) = card_capture(1080, 1920, 3, [150, 120, 40]);
        assert!(cards_visible(&bgra, w, h));
    }

    #[test]
    fn plain_screens_have_no_cards() {
        for fill in [0u8, 60, 200] {
            assert!(!cards_visible(&flat(1536, 712, [fill, fill, fill]), 1536, 712), "fill {fill}");
        }
        let (bgra, w, h) = card_capture(1080, 1920, 0, TEAL);
        assert!(!cards_visible(&bgra, w, h));
    }

    #[test]
    fn a_capture_of_the_wrong_size_is_not_judged() {
        assert!(cards_visible(&[0; 40], 100, 100));
        assert!(cards_visible(&[], 0, 0));
    }

    /// Hexsight's real card bands (tests/fixtures/card_band, MIT): rows 44–134 and columns 56–328 of
    /// a 384x178 capture, which is a 1920x1080 game cut by the capture rect and shrunk 4 times. The
    /// rest of the capture is a flat grey.
    fn band_capture(png: &[u8]) -> (Vec<u8>, u32, u32) {
        let band = image::load_from_memory(png).unwrap().to_rgba8();
        let (w, h) = (384usize, 178usize);
        let mut bgra = flat(w, h, [128, 128, 128]);
        for (x, y, p) in band.enumerate_pixels() {
            let i = ((y as usize + 44) * w + x as usize + 56) * 4;
            bgra[i..i + 4].copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
        (bgra, w as u32, h as u32)
    }

    #[test]
    fn real_card_bands_show_cards() {
        let bands: [(&str, &[u8]); 4] = [
            ("plain", include_bytes!("../tests/fixtures/card_band/cards_plain.png")),
            ("tooltip", include_bytes!("../tests/fixtures/card_band/cards_tooltip.png")),
            ("gold frame", include_bytes!("../tests/fixtures/card_band/cards_gold_frame.png")),
            ("olive frame", include_bytes!("../tests/fixtures/card_band/cards_olive_frame.png")),
        ];
        for (name, png) in bands {
            let (bgra, w, h) = band_capture(png);
            assert!(cards_visible(&bgra, w, h), "{name}");
        }
    }

    #[test]
    fn real_bands_without_cards_show_none() {
        let bands: [(&str, &[u8]); 4] = [
            ("empty arena", include_bytes!("../tests/fixtures/card_band/no_empty_arena.png")),
            ("fight", include_bytes!("../tests/fixtures/card_band/no_arena_fight.png")),
            ("shop", include_bytes!("../tests/fixtures/card_band/no_shop.png")),
            ("animation", include_bytes!("../tests/fixtures/card_band/no_animation.png")),
        ];
        for (name, png) in bands {
            let (bgra, w, h) = band_capture(png);
            assert!(!cards_visible(&bgra, w, h), "{name}");
        }
    }
}
