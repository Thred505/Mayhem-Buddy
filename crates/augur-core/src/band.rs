//! Pixel work on a capture: the title band, its signature, and shrinking for the OCR engine.
//! Adapted from Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use crate::geometry::{BAND_HEIGHT, band_rows, card_span};
use crate::matcher::Line;

/// Grid the signature averages the band to, and the low bits each cell mean drops. A slow glow
/// does not change the signature; a changed title does (light text moves cells by tens of levels).
const SIG_COLS: usize = 128;
const SIG_ROWS: usize = 24;
const SIG_SHIFT: u32 = 3;

/// A short hash of a small copy of the title band, over the columns the cards can cover
/// (`card_span`). Two captures of the same pick screen give the same signature, so the reader can
/// skip OCR; a reroll or a pick changes it. Art moving beside the cards doesn't. `None` for a
/// capture too small to judge.
pub fn band_signature(bgra: &[u8], w: u32, h: u32) -> Option<u64> {
    let (top, rows) = band_rows(h);
    let (x0, x1) = card_span(w, h);
    let (w, top, rows, x0, span) = (w as usize, top as usize, rows as usize, x0 as usize, (x1 - x0) as usize);
    if span < SIG_COLS * 2 || rows < SIG_ROWS * 2 || bgra.len() < (top + rows) * w * 4 {
        return None;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for gy in 0..SIG_ROWS {
        let (y0, y1) = (top + rows * gy / SIG_ROWS, top + rows * (gy + 1) / SIG_ROWS);
        for gx in 0..SIG_COLS {
            let (x0, x1) = (x0 + span * gx / SIG_COLS, x0 + span * (gx + 1) / SIG_COLS);
            let (mut sum, mut n) = (0u32, 0u32);
            for y in (y0..y1).step_by(2) {
                for px in bgra[(y * w + x0) * 4..(y * w + x1) * 4].as_chunks::<4>().0.iter().step_by(2) {
                    sum += px[0] as u32 + px[1] as u32 + px[2] as u32;
                    n += 3;
                }
            }
            let mean = sum.checked_div(n).unwrap_or(0);
            hash ^= (mean >> SIG_SHIFT) as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    Some(hash)
}

/// The title band of a capture, scaled to about `BAND_HEIGHT` rows (at most `max_side` wide), as
/// BGRA with its width and height, plus the band's first row and row count in the capture.
pub struct Band {
    pub bgra: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub top: u32,
    pub rows: u32,
}

/// An OCR engine that says its images can be no wider than this is not believed: a band that
/// small reads nothing.
pub const MIN_MAX_SIDE: u32 = 64;

/// The widest band to ask OCR to read: what the engine says (`reported`), unless it's missing or
/// under `MIN_MAX_SIDE`, then `fallback`.
pub fn max_side(reported: Option<u32>, fallback: u32) -> u32 {
    reported.filter(|&m| m >= MIN_MAX_SIDE).unwrap_or(fallback)
}

pub fn title_band(bgra: &[u8], w: u32, h: u32, max_side: u32) -> Option<Band> {
    let (top, rows) = band_rows(h);
    if rows < 8 || w < 8 {
        return None;
    }
    let start = top as usize * w as usize * 4;
    let band = bgra.get(start..start + rows as usize * w as usize * 4)?;
    let scale = (BAND_HEIGHT / rows as f32).clamp(0.75, 2.0).min(max_side as f32 / w as f32);
    let (nw, nh) = ((w as f32 * scale).round() as u32, (rows as f32 * scale).round() as u32);
    let img = image::RgbaImage::from_raw(w, rows, band.to_vec())?;
    let big = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    Some(Band { bgra: big.into_raw(), w: nw, h: nh, top, rows })
}

/// A line read in the band, placed as a fraction of the whole capture (`h` rows).
pub fn band_to_capture(l: Line, top: u32, rows: u32, h: u32) -> Line {
    let (t, r) = (top as f32 / h as f32, rows as f32 / h as f32);
    Line { y: t + l.y * r, h: l.h * r, ..l }
}

/// Halve a BGRA image: each new pixel averages a 2x2 block; an odd last row or column is dropped.
fn downsample2(src: &[u8], w: usize, h: usize) -> (Vec<u8>, usize, usize) {
    let (nw, nh) = (w / 2, h / 2);
    let mut out = vec![0u8; nw * nh * 4];
    for y in 0..nh {
        let (top, bottom) = (2 * y * w * 4, (2 * y + 1) * w * 4);
        for x in 0..nw {
            let (a, b) = (top + 8 * x, bottom + 8 * x);
            let o = (y * nw + x) * 4;
            for c in 0..4 {
                let sum =
                    src[a + c] as u32 + src[a + 4 + c] as u32 + src[b + c] as u32 + src[b + 4 + c] as u32;
                out[o + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    (out, nw, nh)
}

/// Halve the image until both sides are at most `max` (the OCR engine refuses larger bitmaps on 4K
/// and ultrawide screens). `None` when it already fits, so the caller keeps its own buffer.
pub fn shrink_to_fit(bgra: &[u8], w: u32, h: u32, max: u32) -> Option<(Vec<u8>, u32, u32)> {
    if (w <= max && h <= max) || w < 2 || h < 2 || bgra.len() < w as usize * h as usize * 4 {
        return None;
    }
    let (mut px, mut w, mut h) = downsample2(bgra, w as usize, h as usize);
    while (w > max as usize || h > max as usize) && w >= 2 && h >= 2 {
        (px, w, h) = downsample2(&px, w, h);
    }
    Some((px, w as u32, h as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ocr_side_under_64_is_not_believed() {
        assert_eq!(max_side(Some(10_000), 2600), 10_000);
        assert_eq!(max_side(Some(64), 2600), 64);
        assert_eq!(max_side(Some(63), 2600), 2600);
        assert_eq!(max_side(Some(0), 2600), 2600);
        assert_eq!(max_side(None, 2600), 2600);
    }

    /// A 1080p capture (1536x712): dark, with light "title" blocks in the band when `title` is set.
    fn capture(title: Option<usize>) -> Vec<u8> {
        capture_at(1536, title, None)
    }

    /// A capture `w` wide and 712 high, with a light title block at `title` and a bright patch of
    /// "art" at `art`, both in the band rows.
    fn capture_at(w: usize, title: Option<usize>, art: Option<(usize, usize)>) -> Vec<u8> {
        let h = 712usize;
        let mut px = vec![[20u8, 30, 30, 255]; w * h];
        if let Some(x0) = title {
            for y in 305..325 {
                for x in x0..x0 + 220 {
                    px[y * w + x] = [230, 230, 230, 255];
                }
            }
        }
        if let Some((a0, a1)) = art {
            for y in 250..380 {
                for x in a0..a1 {
                    px[y * w + x] = [200, 120, 250, 255];
                }
            }
        }
        px.concat()
    }

    #[test]
    fn art_beside_the_cards_leaves_the_signature_alone() {
        let still = band_signature(&capture_at(1536, Some(600), None), 1536, 712).unwrap();
        assert_eq!(Some(still), band_signature(&capture_at(1536, Some(600), Some((0, 60))), 1536, 712));
        assert_eq!(Some(still), band_signature(&capture_at(1536, Some(600), Some((1475, 1536))), 1536, 712));
        assert_ne!(Some(still), band_signature(&capture_at(1536, Some(600), Some((700, 760))), 1536, 712));
        // 32:9: the capture is twice as wide, and the sides are all art.
        let wide = band_signature(&capture_at(3072, Some(1430), None), 3072, 712).unwrap();
        assert_eq!(Some(wide), band_signature(&capture_at(3072, Some(1430), Some((100, 700))), 3072, 712));
        assert_ne!(Some(wide), band_signature(&capture_at(3072, Some(1200), None), 3072, 712));
    }

    #[test]
    fn the_same_band_gives_the_same_signature_and_a_new_title_another() {
        let a = band_signature(&capture(Some(100)), 1536, 712).unwrap();
        assert_eq!(Some(a), band_signature(&capture(Some(100)), 1536, 712));
        assert_ne!(Some(a), band_signature(&capture(Some(600)), 1536, 712));
        assert_ne!(Some(a), band_signature(&capture(None), 1536, 712));
        assert_eq!(band_signature(&[0; 16], 2, 2), None);
    }

    #[test]
    fn the_band_is_scaled_to_about_308_rows() {
        let b = title_band(&capture(Some(100)), 1536, 712, 4096).unwrap();
        assert_eq!((b.top, b.rows), band_rows(712));
        assert!((300..=316).contains(&b.h), "{}", b.h);
        assert_eq!(b.bgra.len(), (b.w * b.h * 4) as usize);
        // The engine limit wins over the scale.
        let small = title_band(&capture(None), 1536, 712, 1536).unwrap();
        assert!(small.w <= 1536);
    }

    #[test]
    fn band_lines_move_into_capture_fractions() {
        let (top, rows) = band_rows(712);
        let l = band_to_capture(Line { text: "x".into(), x: 0.26, y: 0.5, h: 0.03 }, top, rows, 712);
        assert!((l.y - (top as f32 + rows as f32 / 2.0) / 712.0).abs() < 1e-4);
        assert_eq!(l.x, 0.26);
        assert!((l.h - 0.03 * rows as f32 / 712.0).abs() < 1e-6);
    }

    #[test]
    fn shrinks_by_halves_until_it_fits() {
        let px = vec![10u8; 5000 * 100 * 4];
        let (out, w, h) = shrink_to_fit(&px, 5000, 100, 2600).unwrap();
        assert_eq!((w, h), (2500, 50));
        assert_eq!(out.len(), 2500 * 50 * 4);
        assert!(shrink_to_fit(&px, 2000, 100, 2600).is_none());
    }
}
