//! Where the overlay's marks go. Every length here is measured at 1080 pixels high, from the
//! design mocks, and scales with the game's height; positions come out in the overlay window's
//! points, from the client area's top-left corner. Pure: nothing here draws.
//!
//! The card marks sit in the card's lower strip, measured from the frame's left and bottom edges
//! (the frame's top isn't measured in game; the strip above the reroll button is what counts).
//! The mock cards have a 2 px border, and the marks sit inside it. Two marks differ from the mocks:
//! the notes sit 12 px higher, and the win rate goes at the grade's foot. Both came with the win rates.
//!
//! The card lines sit above the cards, placed from the cards' top edge as measured on a still of the
//! pick screen (`geometry::CARD_TOP_EDGE`), not from the mocks.

use augur_core::bench::LABEL_GAP;
use augur_core::combo::Combo;
use augur_core::geometry;
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The cards' top edge at 1080p (`geometry::CARD_TOP_EDGE`, 180). The card lines sit above it:
/// under the cards, they covered the reroll buttons and the show/hide button.
pub const CARD_TOP_EDGE: f32 = geometry::CARD_TOP_EDGE * 1080.0;
/// The last card line ends this far above `CARD_TOP_EDGE`.
pub const LINES_GAP: f32 = 29.0;
/// The shade behind the card lines: this tall, and this much wider than the card row.
const LINES_SHADE: Vec2 = vec2(86.0, 112.0);
/// The type sizes of the two lines above the cards, at 1080p (Caveat).
pub const LINE_TYPE: [f32; 2] = [26.0, 24.0];
/// Their line boxes: `LINE_TYPE` at line height 1.15.
pub const LINE_ROWS: [f32; 2] = [LINE_TYPE[0] * 1.15, LINE_TYPE[1] * 1.15];
/// A note's line box at 1080p: `NOTE_TYPE` px sans on 21 px rows, two rows.
pub const NOTE_ROW: f32 = 21.0;
/// A note's type size at 1080p: Segoe UI Semibold, the tracker's sans.
pub const NOTE_TYPE: f32 = 16.0;
/// The win rate's line box at 1080p; its number is `RATE_TYPE` px type set in it.
pub const RATE_SIZE: f32 = 24.0;
/// The win rate's type size at 1080p: Segoe UI Semibold, the tracker's sans.
pub const RATE_TYPE: f32 = 21.0;
/// The card marks' line: this far above the card frame's bottom edge. The grade, pen stroke, win
/// rate and note are placed from it and from the frame's left edge.
const MARK_UP: f32 = 100.0;
/// The scrim: `SCRIM_INSET` inside the frame's sides and bottom, up to `SCRIM_TOP` above its bottom
/// (107 px tall), with `SCRIM_CORNER` lower corners.
const SCRIM_INSET: f32 = 4.0;
const SCRIM_TOP: f32 = 111.0;
const SCRIM_CORNER: f32 = 8.0;
/// From the frame's left edge and the marks' line: the grade cell's center, the pen stroke's
/// top-left, the win rate's top-left and the note's top-left. The note ends `NOTE_RIGHT` inside the
/// frame's right edge.
const GRADE_AT: Vec2 = vec2(67.0, 36.0);
const STROKE_AT: Vec2 = vec2(30.0, 70.0);
const RATE_AT: Vec2 = vec2(112.0, 58.0);
const NOTE_AT: Vec2 = vec2(110.0, 6.0);
const NOTE_RIGHT: f32 = 18.0;
/// The grade's cell, about whose center its letter turns: the most the letter covers.
pub const GRADE_CELL: Vec2 = vec2(70.0, 76.0);
/// The grade letter's type size: Caveat Brush.
pub const GRADE_TYPE: f32 = 76.0;
/// The pen stroke's box, from its top-left.
pub const STROKE_BOX: Vec2 = vec2(80.0, 18.0);
/// The win rate's width, from its top-left: the most its number takes.
pub const RATE_WIDTH: f32 = 80.0;
/// A bench label's type at 1080p (Segoe UI Semibold, the note's size) and its line box.
pub const BENCH_TYPE: f32 = 16.0;
pub const BENCH_ROW: f32 = 20.0;
/// The least a bench label's type gets, in pixels: the tracker's floor. A small client's label is
/// grown to it, its line box alike; its outline never thins below its 1080p size.
pub const BENCH_FLOOR: f32 = 12.0;
/// A bench label's line box width at 1080p, centred on its portrait. "52.6%" takes about 45; 60
/// keeps each box inside the 88 px pitch, and inside the pitch at the floor on a 1024x576 client
/// (45 of 46).
pub const BENCH_WIDTH: f32 = 60.0;

/// One bench label's place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BenchMark {
    /// Its line box, centred under the portrait.
    pub line: Rect,
    /// Its type size, in points.
    pub size: f32,
    /// The scale its outline and drop go by: the client's, grown to the floor as the type is, and
    /// never under 1080p's, so small type keeps the full 1 px outline and 2 px drop.
    pub scale: Scale,
}

/// The label under the portrait at `slot` (client pixels): `BENCH_TYPE` on `BENCH_ROW` at 1080p,
/// `bench::LABEL_GAP` under it (tuned with the places), never under `BENCH_FLOOR` pixels.
pub fn bench(slot: geometry::Rect, s: Scale) -> BenchMark {
    let at_1080 = BENCH_TYPE * s.unit;
    let grow = if at_1080 > 0.0 { (BENCH_FLOOR / at_1080).max(1.0) } else { 1.0 };
    let grown = Scale { unit: s.unit * grow, ..s };
    let foot = s.at(slot.x as f32 + slot.w as f32 / 2.0, (slot.y + slot.h) as f32);
    let (w, h) = (grown.len(BENCH_WIDTH), grown.len(BENCH_ROW));
    let top = foot.y + s.len(LABEL_GAP);
    BenchMark {
        line: Rect::from_min_size(pos2(foot.x - w / 2.0, top), vec2(w, h)),
        size: grown.len(BENCH_TYPE),
        scale: Scale { unit: grown.unit.max(1.0), ..s },
    }
}
/// From game pixels to window points: `unit` game pixels per 1080p pixel, and the window's
/// pixels per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub unit: f32,
    pub ppp: f32,
}

impl Scale {
    /// For a game `client_h` pixels high in a window of `ppp` pixels per point.
    pub fn new(client_h: i32, ppp: f32) -> Scale {
        Scale { unit: client_h as f32 / 1080.0, ppp: ppp.max(0.1) }
    }

    /// A 1080p length, in points.
    pub fn len(self, px: f32) -> f32 {
        px * self.unit / self.ppp
    }

    /// A game pixel, in points.
    pub fn at(self, x: f32, y: f32) -> Pos2 {
        pos2(x, y) / self.ppp
    }
}

/// One card's marks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CardMarks {
    /// The scrim: the strip's bottom 107 px, 2 px inside the card's border.
    pub scrim: Rect,
    /// The scrim's two lower corners.
    pub corner: f32,
    /// The center of the grade's `GRADE_CELL`. The letter turns −3° about it.
    pub grade: Pos2,
    /// The top-left of the pen stroke's `STROKE_BOX`.
    pub stroke: Pos2,
    /// The top-left of the win rate's line box: at the grade's foot, right of the pen stroke.
    pub rate: Pos2,
    /// The note's box, two rows high.
    pub note: Rect,
}

/// The marks on the card whose frame is `frame` (client pixels).
pub fn card(frame: geometry::Rect, s: Scale) -> CardMarks {
    let (left, right, bottom) = (frame.x as f32, (frame.x + frame.w) as f32, (frame.y + frame.h) as f32);
    let u = s.unit;
    let mark = bottom - MARK_UP * u;
    let from = |at: Vec2| s.at(left + at.x * u, mark + at.y * u);
    CardMarks {
        scrim: Rect::from_min_max(
            s.at(left + SCRIM_INSET * u, bottom - SCRIM_TOP * u),
            s.at(right - SCRIM_INSET * u, bottom - SCRIM_INSET * u),
        ),
        corner: s.len(SCRIM_CORNER),
        grade: from(GRADE_AT),
        stroke: from(STROKE_AT),
        rate: from(RATE_AT),
        note: Rect::from_min_max(
            from(NOTE_AT),
            s.at(right - NOTE_RIGHT * u, mark + (NOTE_AT.y + 2.0 * NOTE_ROW) * u),
        ),
    }
}

/// The lines above the cards.
#[derive(Clone, Debug, PartialEq)]
pub struct CardLines {
    /// The middle of the card row.
    pub center: f32,
    /// From the first card's left edge to the last card's right edge.
    pub width: f32,
    /// Each line's box top and height, top to bottom.
    pub rows: Vec<(f32, f32)>,
    /// The edgeless shade behind them, its bottom on the cards' top edge.
    pub shade: Rect,
}

/// `lines` lines (one or two) above the card row `row` (client pixels): the last one ends
/// `LINES_GAP` above `CARD_TOP_EDGE`, and the shade stops at that edge, so neither touches a card.
pub fn lines(row: geometry::Rect, lines: usize, s: Scale) -> CardLines {
    let (left, right) = (row.x as f32, (row.x + row.w) as f32);
    let heights = &LINE_ROWS[..lines.clamp(1, 2)];
    let mut top = s.len(CARD_TOP_EDGE - LINES_GAP - heights.iter().sum::<f32>());
    let rows: Vec<(f32, f32)> = heights
        .iter()
        .map(|h| {
            let row = (top, s.len(*h));
            top += row.1;
            row
        })
        .collect();
    let center = (left + right) / 2.0 / s.ppp;
    let width = (right - left) / s.ppp;
    let edge = s.len(CARD_TOP_EDGE);
    let shade = Rect::from_min_max(
        pos2(center - (width + s.len(LINES_SHADE.x)) / 2.0, edge - s.len(LINES_SHADE.y)),
        pos2(center + (width + s.len(LINES_SHADE.x)) / 2.0, edge),
    );
    CardLines { center, width, rows, shade }
}

/// The tracker's text column at placement A: its left edge, its top and its width. The tracker is
/// 70 % of its earlier size (a 330 px column, 40 px icons), so it takes less of the screen, and
/// starts 60 px lower than it did (300), at the same left edge. Every length below is the earlier
/// one at 70 %, rounded, except where a note says otherwise. The column is 240, not 231: the body
/// type rounds up to 13 px (72 %), and every line that fit in 330 must still fit.
pub const COMBO_LEFT: f32 = 34.0;
pub const COMBO_TOP: f32 = 360.0;
pub const COMBO_WIDTH: f32 = 240.0;
/// The tracker's rows: the title (Caveat Brush 20 px), the progress line (its number 16 px) and a
/// body line (13 px: the condition, each line of the tip).
pub const COMBO_TITLE: f32 = 25.0;
pub const COMBO_TRACK: f32 = 20.0;
pub const COMBO_LINE: f32 = 17.0;
/// The tracker's item icons, in both sizes.
pub const COMBO_ICON: f32 = 28.0;
/// Space above the condition, the compact icon row and each expanded item row.
const COMBO_GAPS: [f32; 3] = [1.0, 7.0, 6.0];
/// The icons sit 2 px inside the column (their 2 px outline, which doesn't scale, reaches its
/// edge); icons 6 px apart in the compact row; a name 8 px after its icon.
const COMBO_INSET: f32 = 2.0;
const COMBO_ICON_GAP: f32 = 6.0;
const COMBO_NAME_GAP: f32 = 8.0;
/// The "Destiny" label under the first expanded icon, as (gap, row): 3 px below it, on a 15 px row
/// (its 12 px type is the floor, so the row keeps the earlier 1.25 to its type).
const COMBO_DESTINY: (f32, f32) = (3.0, 15.0);
/// Path rows: the first 1 px under where the first item row would be, 7 px apart; icons 4 px apart,
/// the 4th 10 px after the 3rd.
const COMBO_ROW_GAP: f32 = 7.0;
const COMBO_ROW_FIRST: f32 = 1.0;
const COMBO_ROW_ICON_GAP: f32 = 4.0;
const COMBO_ROW_FOURTH_GAP: f32 = 10.0;
/// A path row's ± starts 8 px after its last icon, on an 18 px line box centred on the icons; row
/// 2's "or" sits in an 18 px wide box ending 6 px left of the icons (`COMBO_OR` is (gap, width)).
/// Their 12 px type is the floor, so both boxes keep the earlier 1.5 to their type.
const COMBO_LIFT_GAP: f32 = 8.0;
const COMBO_LIFT_LINE: f32 = 18.0;
const COMBO_OR: (f32, f32) = (6.0, 18.0);
/// The condition's margin rule: an 8 × 17 box, 12 px left of the column.
const COMBO_RULE: (f32, f32, f32) = (12.0, 8.0, 17.0);
/// The shade: an ellipse centered 77 px into the column and on the block, 364 px across, and
/// 63 px taller than the block on each side.
const COMBO_SHADE: (f32, f32, f32) = (77.0, 182.0, 63.0);
/// The outlines reach this far past a mark: the drop's 3 px under the brush, plus its outline. The
/// outlines don't scale with the tracker, so neither does this.
const COMBO_INK_MARGIN: f32 = 5.0;

/// Where the tracker's marks go. Every rect is a line box; text sits in it, icons fill it.
#[derive(Clone, Debug, PartialEq)]
pub struct ComboPlace {
    pub title: Rect,
    pub track: Option<Rect>,
    pub condition: Option<Rect>,
    /// The condition's margin rule, left of the column.
    pub rule: Option<Rect>,
    /// The tip, one row per line.
    pub tip: Option<Rect>,
    /// The item icons: one row of them in the compact, one per item row expanded.
    pub icons: Vec<Rect>,
    /// Expanded: each item's name, beside its icon and as tall. Empty in the compact.
    pub names: Vec<Rect>,
    /// Expanded with the Weapon of Destiny item first: the "Destiny" label's row under its icon.
    pub destiny: Option<Rect>,
    /// Expanded with path rows (`Combo::rows`): each row's marks, in place of `icons` and `names`.
    pub rows: Vec<RowPlace>,
    /// The ellipse the shade fills.
    pub shade: Rect,
    /// Everything inked, outlines and drops included (not the shade).
    pub ink: Rect,
}

/// Where one path row's marks go.
#[derive(Clone, Debug, PartialEq)]
pub struct RowPlace {
    /// One icon per item of the row, in order.
    pub icons: Vec<Rect>,
    /// The line box the ± sits in, from 8 px after the last icon to the column's right edge.
    pub lift: Rect,
    /// Row 2's "or": a box left of the icons, the text set against its right edge.
    pub or: Option<Rect>,
}

/// The tracker `combo`, with its tip in `tip_lines` lines (0 without a tip).
pub fn combo(c: &Combo, tip_lines: usize, s: Scale) -> ComboPlace {
    let left = s.len(COMBO_LEFT);
    let width = s.len(COMBO_WIDTH);
    let row = |top: f32, h: f32| Rect::from_min_size(pos2(left, top), vec2(width, s.len(h)));
    let mut y = s.len(COMBO_TOP);
    let mut next = |h: f32, gap: f32| {
        y += s.len(gap);
        let r = row(y, h);
        y = r.bottom();
        r
    };
    let title = next(COMBO_TITLE, 0.0);
    let track = c.track.is_some().then(|| next(COMBO_TRACK, 0.0));
    let condition = c.condition.is_some().then(|| next(COMBO_LINE, COMBO_GAPS[0]));
    let tip = (c.tip.is_some() && tip_lines > 0).then(|| next(COMBO_LINE * tip_lines as f32, 0.0));
    let inset = left + s.len(COMBO_INSET);
    let (mut icons, mut names, mut destiny, mut rows) = (Vec::new(), Vec::new(), None, Vec::new());
    if c.expanded && !c.rows.is_empty() {
        let mut gap = COMBO_GAPS[2] + COMBO_ROW_FIRST;
        for (k, path) in c.rows.iter().enumerate() {
            let r = next(COMBO_ICON, gap);
            gap = COMBO_ROW_GAP;
            let side = s.len(COMBO_ICON);
            let mut x = inset;
            let mut row_icons = Vec::new();
            for (i, _) in path.items.iter().enumerate() {
                x += s.len(match i {
                    0 => 0.0,
                    3 => COMBO_ROW_FOURTH_GAP,
                    _ => COMBO_ROW_ICON_GAP,
                });
                row_icons.push(Rect::from_min_size(pos2(x, r.top()), Vec2::splat(side)));
                x += side;
            }
            let line = s.len(COMBO_LIFT_LINE);
            let top = r.center().y - line / 2.0;
            let lift = Rect::from_min_max(pos2(x + s.len(COMBO_LIFT_GAP), top), pos2(r.right(), top + line));
            let or = (k == 1).then(|| {
                let (gap, w) = COMBO_OR;
                let right = inset - s.len(gap);
                Rect::from_min_max(pos2(right - s.len(w), top), pos2(right, top + line))
            });
            rows.push(RowPlace { icons: row_icons, lift, or });
            if k == 0 && c.destiny {
                let (gap, h) = COMBO_DESTINY;
                let r = next(h, gap);
                destiny = Some(Rect::from_min_max(pos2(inset, r.top()), r.max));
            }
        }
    } else if c.expanded {
        for k in 0..c.items.len() {
            let r = next(COMBO_ICON, COMBO_GAPS[2]);
            let icon = Rect::from_min_size(pos2(inset, r.top()), Vec2::splat(s.len(COMBO_ICON)));
            names.push(Rect::from_min_max(pos2(icon.right() + s.len(COMBO_NAME_GAP), r.top()), r.max));
            icons.push(icon);
            if k == 0 && c.destiny {
                let (gap, h) = COMBO_DESTINY;
                let r = next(h, gap);
                destiny = Some(Rect::from_min_max(pos2(inset, r.top()), r.max));
            }
        }
    } else if !c.items.is_empty() {
        let r = next(COMBO_ICON, COMBO_GAPS[1]);
        let step = s.len(COMBO_ICON + COMBO_ICON_GAP);
        icons = (0..c.items.len())
            .map(|k| {
                Rect::from_min_size(pos2(inset + k as f32 * step, r.top()), Vec2::splat(s.len(COMBO_ICON)))
            })
            .collect();
    }
    let top = title.top();
    let (dx, rx, ry) = COMBO_SHADE;
    let shade = Rect::from_center_size(
        pos2(left + s.len(dx), (top + y) / 2.0),
        vec2(2.0 * s.len(rx), y - top + 2.0 * s.len(ry)),
    );
    let rule = condition.map(|r| {
        let (dx, w, h) = COMBO_RULE;
        Rect::from_min_size(pos2(left - s.len(dx), r.top()), vec2(s.len(w), s.len(h)))
    });
    let mut ink = Rect::from_min_max(pos2(left, top), pos2(left + width, y));
    if let Some(r) = rule {
        ink = ink.union(r);
    }
    for or in rows.iter().filter_map(|r| r.or) {
        ink = ink.union(or);
    }
    ComboPlace {
        title,
        track,
        condition,
        rule,
        tip,
        icons,
        names,
        destiny,
        rows,
        shade,
        ink: ink.expand(s.len(COMBO_INK_MARGIN)),
    }
}

/// Everything the tracker `combo` changes on screen, its shade included, for masking it out of
/// captures: the bounds with a two-line tip, never smaller than what's drawn. The -2° title can lift
/// its right end about 1 px above `ink` (measured at 720p); the margin and the shade hold it.
pub fn combo_bounds(c: &Combo, s: Scale) -> Rect {
    let p = combo(c, if c.tip.is_some() { 2 } else { 0 }, s);
    p.ink.union(p.shade)
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::geometry::{Layout, card_frames};

    fn frames(w: i32, h: i32, layout: Layout) -> Vec<geometry::Rect> {
        card_frames(geometry::Rect { x: 0, y: 0, w, h }, layout)
    }

    /// The card row, as the overlay model gives it.
    fn row(f: &[geometry::Rect]) -> geometry::Rect {
        geometry::Rect { w: f[f.len() - 1].x + f[f.len() - 1].w - f[0].x, ..f[0] }
    }

    fn near(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// The sizes the tests run at: 1080p, 1440p, 21:9 and 32:9.
    const SCREENS: [(i32, i32); 5] = [(1920, 1080), (2560, 1440), (2560, 1080), (3440, 1440), (5120, 1440)];

    #[test]
    fn the_card_marks_at_1080p_match_the_mocks() {
        let s = Scale::new(1080, 1.0);
        let middle = frames(1920, 1080, Layout::Three)[1]; // x 811, bottom 691
        let m = card(middle, s);
        assert_eq!(m.scrim, Rect::from_min_max(pos2(815.0, 580.0), pos2(1105.0, 687.0)));
        assert_eq!(m.corner, 8.0);
        assert_eq!(m.grade, pos2(878.0, 627.0));
        assert_eq!(m.stroke, pos2(841.0, 661.0));
        assert_eq!(m.note.min, pos2(921.0, 597.0));
        assert_eq!(m.rate, pos2(923.0, 649.0));
        assert!(near(m.note.width(), 170.0) && near(m.note.height(), 42.0), "{:?}", m.note);
    }

    #[test]
    fn every_mark_s_box_sits_on_the_scrim_so_the_strip_carries_them_all() {
        for (w, h) in SCREENS {
            let s = Scale::new(h, 1.0);
            for f in [Layout::Three, Layout::Four].into_iter().flat_map(|layout| frames(w, h, layout)) {
                let m = card(f, s);
                let boxes = [
                    Rect::from_center_size(m.grade, vec2(s.len(GRADE_CELL.x), s.len(GRADE_CELL.y))),
                    Rect::from_min_size(m.stroke, vec2(s.len(STROKE_BOX.x), s.len(STROKE_BOX.y))),
                    Rect::from_min_size(m.rate, vec2(s.len(RATE_WIDTH), s.len(RATE_SIZE))),
                    m.note,
                ];
                for b in boxes {
                    assert!(m.scrim.expand(0.01).contains_rect(b), "{w}x{h}: {b:?} off {:?}", m.scrim);
                }
            }
        }
    }

    #[test]
    fn the_card_marks_scale_with_the_height_and_stay_in_the_strip() {
        for (w, h) in SCREENS {
            let s = Scale::new(h, 1.0);
            for layout in [Layout::Three, Layout::Four] {
                for f in frames(w, h, layout) {
                    let m = card(f, s);
                    let (left, bottom) = (f.x as f32, (f.y + f.h) as f32);
                    let u = h as f32 / 1080.0;
                    assert!(
                        near(m.grade.x - left, 67.0 * u) && near(bottom - m.grade.y, 64.0 * u),
                        "{w}x{h}"
                    );
                    assert!(near(m.scrim.height(), 107.0 * u) && near(m.corner, 8.0 * u));
                    let frame = Rect::from_min_size(pos2(left, f.y as f32), vec2(f.w as f32, f.h as f32));
                    assert!(
                        frame.contains_rect(m.scrim) && frame.contains_rect(m.note),
                        "{w}x{h} {layout:?}"
                    );
                    let rate = Rect::from_min_size(m.rate, vec2(RATE_WIDTH * u, RATE_SIZE * u));
                    assert!(m.scrim.contains_rect(rate), "{w}x{h} {layout:?}: the number stays in the strip");
                    assert!(
                        rate.top() >= m.note.bottom() && rate.left() >= m.stroke.x + STROKE_BOX.x * u,
                        "clear of the note and the stroke"
                    );
                    // Nothing reaches above the strip: the scrim's top is the highest mark.
                    assert!(
                        m.note.top() > m.scrim.top() && m.grade.y - GRADE_CELL.y / 2.0 * u > m.scrim.top()
                    );
                }
            }
        }
    }

    #[test]
    fn the_lines_sit_above_the_cards_and_their_shade_stops_at_the_card_top() {
        let s = Scale::new(1080, 1.0);
        let l = lines(row(&frames(1920, 1080, Layout::Three)), 2, s);
        assert_eq!((l.center, l.width), (960.0, 1034.0));
        assert!(near(l.rows[0].0, 93.5) && near(l.rows[0].1, 29.9), "{:?}", l.rows);
        assert!(near(l.rows[1].0, 123.4) && near(l.rows[1].1, 27.6), "{:?}", l.rows);
        assert!(near(l.rows[1].0 + l.rows[1].1, 151.0), "the last line ends 29 px above the cards");
        assert!(near(l.shade.width(), 1120.0) && near(l.shade.height(), 112.0));
        assert!(near(l.shade.bottom(), 180.0), "the shade stops at the card top: {:?}", l.shade);
        let one = lines(row(&frames(1920, 1080, Layout::Three)), 1, s);
        assert_eq!(one.rows.len(), 1);
        assert!(near(one.rows[0].0, 121.1) && near(one.rows[0].1, 29.9), "{:?}", one.rows);
        assert!(near(one.shade.bottom(), 180.0), "one line or two: {:?}", one.shade);
        let four = lines(row(&frames(1920, 1080, Layout::Four)), 2, s);
        assert_eq!((four.center, four.width), (960.0, 1402.0));
        assert_eq!(four.rows, l.rows);
    }

    #[test]
    fn the_lines_above_scale_with_the_height_and_center_on_wide_screens() {
        // A 1024x576 client, 16:10 and 4:3 too. At 4:3 with four cards the shade runs past the
        // client's sides, where Windows cuts it.
        for (w, h) in SCREENS.into_iter().chain([(1024, 576), (1920, 1200), (1024, 768)]) {
            let u = h as f32 / 1080.0;
            for ppp in [1.0, 1.5] {
                let s = Scale::new(h, ppp);
                for layout in [Layout::Three, Layout::Four] {
                    let f = frames(w, h, layout);
                    for n in [1, 2] {
                        let l = lines(row(&f), n, s);
                        let last = l.rows[l.rows.len() - 1];
                        assert!(near(last.0 + last.1, 151.0 * u / ppp), "{w}x{h} @{ppp}: {:?}", l.rows);
                        assert!(near(l.shade.bottom(), 180.0 * u / ppp), "{w}x{h} @{ppp}");
                        assert!(
                            l.shade.top() >= 0.0 && l.rows[0].0 >= 0.0,
                            "{w}x{h} @{ppp}: inside the client"
                        );
                        let mid = w as f32 / 2.0 / ppp;
                        assert!((l.center - mid).abs() <= 1.0, "{w}x{h} @{ppp}: {}", l.center);
                        let span = (f[f.len() - 1].x + f[f.len() - 1].w - f[0].x) as f32 / ppp;
                        assert_eq!(l.width, span);
                        // Above every card, the shade included, and clear of the reroll buttons below.
                        assert!(f.iter().all(|c| l.shade.bottom() <= c.y as f32 / ppp), "{w}x{h} @{ppp}");
                    }
                }
            }
        }
    }

    /// Ashe's Archmage loop from the mocks: a goal, a held rank and four items.
    fn ashe(expanded: bool) -> Combo {
        use augur_core::combo::{Progress, Track};
        use augur_core::overlay::Item;
        let item = |id| Item { id, name: format!("item {id}") };
        Combo {
            title: "Archmage loop".into(),
            star: false,
            track: Some(Track::Stat {
                label: "haste".into(),
                now: "85".into(),
                target: "255".into(),
                progress: Progress::Far,
            }),
            condition: Some("Keep E at rank 1".into()),
            tip: None,
            items: vec![item(4629), item(3118), item(4005), item(4628)],
            rows: vec![],
            expanded,
            destiny: false,
            counts: vec![],
        }
    }

    /// A row of the column, `h` high from `top`.
    fn column_row(top: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(COMBO_LEFT, top), vec2(COMBO_WIDTH, h))
    }

    #[test]
    fn the_compact_tracker_stacks_its_rows_down_the_column() {
        let p = combo(&ashe(false), 0, Scale::new(1080, 1.0));
        assert_eq!(p.title, column_row(COMBO_TOP, COMBO_TITLE));
        let track = p.track.unwrap();
        assert_eq!(track, column_row(p.title.bottom(), COMBO_TRACK));
        let condition = p.condition.unwrap();
        assert_eq!(condition, column_row(track.bottom() + COMBO_GAPS[0], COMBO_LINE), "a gap above");
        let (dx, w, h) = COMBO_RULE;
        assert_eq!(p.rule, Some(Rect::from_min_size(pos2(COMBO_LEFT - dx, condition.top()), vec2(w, h))));
        let top = condition.bottom() + COMBO_GAPS[1];
        let at = |k: usize| pos2(COMBO_LEFT + COMBO_INSET + k as f32 * (COMBO_ICON + COMBO_ICON_GAP), top);
        let icons: Vec<Rect> = (0..4).map(|k| Rect::from_min_size(at(k), Vec2::splat(COMBO_ICON))).collect();
        assert_eq!(p.icons, icons, "inset, evenly apart");
        assert!(p.names.is_empty() && p.tip.is_none(), "names: expanded only");
        let bottom = icons[0].bottom();
        let (dx, rx, ry) = COMBO_SHADE;
        let middle = pos2(COMBO_LEFT + dx, (COMBO_TOP + bottom) / 2.0);
        assert_eq!(p.shade, Rect::from_center_size(middle, vec2(2.0 * rx, bottom - COMBO_TOP + 2.0 * ry)));
        let block = Rect::from_min_max(pos2(COMBO_LEFT, COMBO_TOP), pos2(COMBO_LEFT + COMBO_WIDTH, bottom));
        assert_eq!(p.ink, block.union(p.rule.unwrap()).expand(COMBO_INK_MARGIN));
    }

    #[test]
    fn the_expanded_tracker_names_each_item() {
        let p = combo(&ashe(true), 0, Scale::new(1080, 1.0));
        let first = p.condition.unwrap().bottom() + COMBO_GAPS[2];
        let step = COMBO_GAPS[2] + COMBO_ICON;
        let tops: Vec<f32> = p.icons.iter().map(|r| r.top()).collect();
        assert_eq!(tops, (0..4).map(|k| first + k as f32 * step).collect::<Vec<_>>(), "a gap above each row");
        assert!(p.icons.iter().all(|r| r.left() == COMBO_LEFT + COMBO_INSET && r.width() == COMBO_ICON));
        let name = Rect::from_min_max(
            pos2(p.icons[0].right() + COMBO_NAME_GAP, first),
            pos2(COMBO_LEFT + COMBO_WIDTH, first + COMBO_ICON),
        );
        assert_eq!(p.names[0], name, "a gap after the icon, to the column's edge");
        assert_eq!(p.shade.center().y, (COMBO_TOP + p.icons[3].bottom()) / 2.0);
        let mut core = ashe(true);
        (core.track, core.condition) = (None, None);
        let p = combo(&core, 0, Scale::new(1080, 1.0));
        assert_eq!((p.track, p.condition, p.rule), (None, None, None));
        assert_eq!(p.icons[0].top(), p.title.bottom() + COMBO_GAPS[2], "the items move up under the title");
    }

    #[test]
    fn a_tip_takes_a_row_per_line_and_the_largest_tracker_clears_the_chat() {
        let mut big = ashe(true);
        big.tip = Some("Grow huge; with AP, Q reaches from far".into());
        let p = combo(&big, 2, Scale::new(1080, 1.0));
        let tip = p.tip.unwrap();
        assert_eq!(tip, column_row(p.condition.unwrap().bottom(), 2.0 * COMBO_LINE));
        assert_eq!(p.icons[0].top(), tip.bottom() + COMBO_GAPS[2]);
        let largest = p.icons[3].bottom();
        assert_eq!(largest, tip.bottom() + 4.0 * (COMBO_GAPS[2] + COMBO_ICON), "the largest block");
        assert_eq!(combo(&big, 0, Scale::new(1080, 1.0)).tip, None, "no lines, no row");
        for (_, h) in SCREENS {
            let u = h as f32 / 1080.0;
            let p = combo(&big, 2, Scale::new(h, 1.0));
            assert!(p.ink.bottom() < 820.0 * u, "{h}: above the chat");
            assert!(near(p.title.left(), COMBO_LEFT * u) && near(p.icons[3].bottom(), largest * u), "{h}");
        }
    }

    #[test]
    fn the_capture_bounds_cover_the_ink_the_shade_and_a_two_line_tip() {
        let mut c = ashe(false);
        c.tip = Some("Grow huge".into());
        let s = Scale::new(1080, 1.0);
        let b = combo_bounds(&c, s);
        let p = combo(&c, 2, s);
        assert!(b.contains_rect(p.ink) && b.contains_rect(p.shade) && b.contains_rect(p.rule.unwrap()));
        assert!(b.contains_rect(combo(&c, 1, s).ink), "a one-line tip draws less");
        assert!(b.left() < 0.0, "the shade runs off the screen's left edge");
    }

    #[test]
    fn points_divide_out_the_windows_scale() {
        let f = frames(1920, 1080, Layout::Three)[1];
        let (px, pt) = (card(f, Scale::new(1080, 1.0)), card(f, Scale::new(1080, 1.5)));
        assert_eq!(pt.grade, px.grade / 1.5);
        assert!(near(pt.note.width(), 170.0 / 1.5) && near(pt.corner, 8.0 / 1.5));
        let p = combo(&ashe(false), 0, Scale::new(1440, 2.0));
        assert!(
            near(p.title.left(), COMBO_LEFT * 1440.0 / 1080.0 / 2.0)
                && near(p.icons[0].width(), COMBO_ICON * 1440.0 / 1080.0 / 2.0)
        );
    }

    #[test]
    fn the_destiny_label_sits_under_the_first_expanded_icon_and_the_rows_below_move_down() {
        let s = Scale::new(1080, 1.0);
        let mut c = ashe(true);
        c.destiny = true;
        let p = combo(&c, 0, s);
        assert_eq!(
            p.icons[0].top(),
            p.condition.unwrap().bottom() + COMBO_GAPS[2],
            "the first item as without it"
        );
        let label = destiny_under(p.icons[0]);
        assert_eq!(p.destiny, Some(label), "a gap under the icon, from its left edge");
        let step = COMBO_GAPS[2] + COMBO_ICON;
        let tops: Vec<f32> = p.icons[1..].iter().map(|r| r.top()).collect();
        let expect: Vec<f32> = (0..3).map(|k| label.bottom() + COMBO_GAPS[2] + k as f32 * step).collect();
        assert_eq!(tops, expect, "the rows below start a gap under the label");
        assert!(combo_bounds(&c, s).contains_rect(label));
        c.tip = Some("Grow huge; with AP, Q reaches from far".into());
        assert!(combo(&c, 2, s).ink.bottom() < 820.0, "the largest block still clears the chat");
        let mut compact = ashe(false);
        compact.destiny = true;
        assert_eq!(combo(&compact, 0, s), combo(&ashe(false), 0, s), "the compact has no label");
    }

    /// The "Destiny" label's row under `icon`: a gap below it, from its left edge to the column's.
    fn destiny_under(icon: Rect) -> Rect {
        let (gap, h) = COMBO_DESTINY;
        let top = icon.bottom() + gap;
        Rect::from_min_max(pos2(icon.left(), top), pos2(COMBO_LEFT + COMBO_WIDTH, top + h))
    }

    /// A line box `h` high from `left` to `right`, centred on `middle`.
    fn centred(left: f32, right: f32, middle: f32, h: f32) -> Rect {
        Rect::from_min_max(pos2(left, middle - h / 2.0), pos2(right, middle + h / 2.0))
    }

    /// A path row of `ids`, none owned.
    fn path_row(ids: &[i64], lift: Option<i16>) -> augur_core::builds::PathRow {
        use augur_core::builds::{PathRow, RowItem};
        use augur_core::overlay::Item;
        let items =
            ids.iter().map(|id| RowItem { item: Item { id: *id, name: String::new() }, owned: false });
        PathRow { items: items.collect(), lift, popular: false }
    }

    /// Ashe's tracker expanded with two path rows in place of her items.
    fn ashe_paths() -> Combo {
        let mut c = ashe(true);
        c.rows = vec![
            path_row(&[3032, 3085, 3031, 2523], Some(34)),
            path_row(&[6676, 3085, 3031, 2523], Some(25)),
        ];
        c
    }

    #[test]
    fn path_rows_place_their_icons_lift_and_or_by_the_gaps() {
        let p = combo(&ashe_paths(), 0, Scale::new(1080, 1.0));
        assert!(p.icons.is_empty() && p.names.is_empty(), "the rows replace the items and their names");
        let (x0, step) = (COMBO_LEFT + COMBO_INSET, COMBO_ICON + COMBO_ROW_ICON_GAP);
        let fourth = x0 + 3.0 * step - COMBO_ROW_ICON_GAP + COMBO_ROW_FOURTH_GAP;
        let lefts: Vec<f32> = p.rows[0].icons.iter().map(|r| r.left()).collect();
        assert_eq!(lefts, vec![x0, x0 + step, x0 + 2.0 * step, fourth], "evenly apart, the 4th further");
        let top = p.condition.unwrap().bottom() + COMBO_GAPS[2] + COMBO_ROW_FIRST;
        assert!(
            p.rows[0].icons.iter().all(|r| r.top() == top && r.size() == Vec2::splat(COMBO_ICON)),
            "a little lower than an item row"
        );
        let second = top + COMBO_ICON + COMBO_ROW_GAP;
        assert!(p.rows[1].icons.iter().all(|r| r.top() == second), "a gap between the rows");
        let right = COMBO_LEFT + COMBO_WIDTH;
        let lift =
            centred(fourth + COMBO_ICON + COMBO_LIFT_GAP, right, top + COMBO_ICON / 2.0, COMBO_LIFT_LINE);
        assert_eq!(p.rows[0].lift, lift, "a gap after the 4th icon, centred on the icons");
        assert_eq!(p.rows[0].or, None);
        let (gap, w) = COMBO_OR;
        let or = centred(x0 - gap - w, x0 - gap, second + COMBO_ICON / 2.0, COMBO_LIFT_LINE);
        assert_eq!(p.rows[1].or, Some(or), "a gap left of the icons");
        assert_eq!(p.shade.center().y, (COMBO_TOP + second + COMBO_ICON) / 2.0);
        assert_eq!(p.ink.left(), or.left() - COMBO_INK_MARGIN, "the ink holds the hanging \"or\"");
    }

    #[test]
    fn the_tracker_is_70_percent_and_starts_at_360() {
        // Smaller, at 70 % (icons 40 to 28), and a little lower (top 300 to 360).
        let s = Scale::new(1080, 1.0);
        let p = combo(&ashe(false), 0, s);
        assert_eq!(p.title, Rect::from_min_size(pos2(34.0, 360.0), vec2(240.0, 25.0)));
        assert_eq!(p.condition.unwrap().top(), 406.0);
        let lefts: Vec<f32> = p.icons.iter().map(|r| r.left()).collect();
        assert_eq!(lefts, vec![36.0, 70.0, 104.0, 138.0]);
        assert!(p.icons.iter().all(|r| r.top() == 430.0 && r.size() == vec2(28.0, 28.0)));
        let p = combo(&ashe_paths(), 0, s);
        let lefts: Vec<f32> = p.rows[0].icons.iter().map(|r| r.left()).collect();
        assert_eq!(lefts, vec![36.0, 68.0, 100.0, 138.0]);
        assert_eq!(p.rows[0].lift, Rect::from_min_max(pos2(174.0, 435.0), pos2(274.0, 453.0)));
        assert_eq!(p.rows[1].or, Some(Rect::from_min_max(pos2(12.0, 470.0), pos2(30.0, 488.0))));
        let mut big = ashe(true);
        (big.tip, big.destiny) = (Some("Grow huge; with AP, Q reaches from far".into()), true);
        assert_eq!(combo(&big, 2, s).icons[3].bottom(), 611.0, "the largest block, 209 px above the chat");
    }

    #[test]
    fn a_row_of_three_items_puts_its_lift_after_the_third() {
        let mut c = ashe_paths();
        c.rows[1] = path_row(&[6676, 3085, 3031], Some(-14));
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let third = COMBO_LEFT + COMBO_INSET + 3.0 * COMBO_ICON + 2.0 * COMBO_ROW_ICON_GAP;
        assert_eq!((p.rows[1].icons.len(), p.rows[1].icons[2].right()), (3, third));
        assert_eq!(p.rows[1].lift.left(), third + COMBO_LIFT_GAP);
        assert_eq!(p.rows[0].lift.left(), p.rows[0].icons[3].right() + COMBO_LIFT_GAP);
    }

    #[test]
    fn a_row_with_no_items_keeps_its_place_and_its_lift_starts_at_the_icons() {
        let mut c = ashe_paths();
        c.rows[0] = path_row(&[], Some(34));
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let x0 = COMBO_LEFT + COMBO_INSET;
        assert!(p.rows[0].icons.is_empty());
        assert_eq!(p.rows[0].lift.left(), x0 + COMBO_LIFT_GAP);
        let top = p.condition.unwrap().bottom() + COMBO_GAPS[2] + COMBO_ROW_FIRST;
        let second = top + COMBO_ICON + COMBO_ROW_GAP;
        assert!(p.rows[1].icons.iter().all(|r| r.top() == second), "row 2 keeps its place");
    }

    #[test]
    fn a_third_row_stacks_a_row_gap_lower_with_no_or_and_inside_the_ink() {
        let mut c = ashe_paths();
        c.rows.push(path_row(&[6676, 3031, 3036], Some(12)));
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let third = p.rows[1].icons[0].bottom() + COMBO_ROW_GAP;
        assert!(p.rows[2].icons.iter().all(|r| r.top() == third));
        assert_eq!((p.rows[1].or.is_some(), p.rows[2].or), (true, None), "only row 2 hangs an or");
        assert!(p.ink.contains_rect(p.rows[2].lift));
        assert!(p.rows[2].icons.iter().all(|r| p.ink.contains_rect(*r)));
    }

    #[test]
    fn the_destiny_label_sits_under_row_ones_first_icon_and_row_two_moves_down() {
        let mut c = ashe_paths();
        c.destiny = true;
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let label = destiny_under(p.rows[0].icons[0]);
        assert_eq!(p.destiny, Some(label), "a gap under the icon");
        assert!(
            p.rows[1].icons.iter().all(|r| r.top() == label.bottom() + COMBO_ROW_GAP),
            "a row gap under it"
        );
    }

    #[test]
    fn the_capture_bounds_hold_every_path_row_mark_at_every_size() {
        let mut big = ashe_paths();
        (big.tip, big.destiny, big.star) =
            (Some("Grow huge; with AP, Q reaches from far".into()), true, true);
        for (_, h) in SCREENS {
            for ppp in [1.0, 1.5] {
                let s = Scale::new(h, ppp);
                let (p, b) = (combo(&big, 2, s), combo_bounds(&big, s));
                let marks = p.rows.iter().flat_map(|r| r.icons.iter().copied().chain([r.lift]).chain(r.or));
                assert!(
                    marks.chain(p.destiny).all(|m| b.contains_rect(m) && p.ink.contains_rect(m)),
                    "{h} {ppp}"
                );
                assert!(p.ink.bottom() < 820.0 * h as f32 / 1080.0 / ppp, "{h} {ppp}: above the chat");
            }
        }
    }

    #[test]
    fn the_compact_tracker_and_an_empty_rows_list_place_as_before() {
        let s = Scale::new(1080, 1.0);
        let mut compact = ashe_paths();
        compact.expanded = false;
        assert_eq!(combo(&compact, 0, s), combo(&ashe(false), 0, s), "the compact shows no rows");
        let p = combo(&ashe(true), 0, s);
        assert!(p.rows.is_empty() && p.icons.len() == 4, "no rows: the items with their names");
    }

    #[test]
    fn a_bench_label_sits_centred_under_its_portrait_and_keeps_to_the_floor() {
        let slot = geometry::Rect { x: 528, y: 16, w: 72, h: 72 };
        let m = bench(slot, Scale::new(1080, 1.0));
        let line = (m.line.center().x, m.line.top(), m.line.width(), m.line.height());
        assert_eq!((line, m.size), ((564.0, 88.0 + LABEL_GAP, 60.0, 20.0), 16.0));
        assert_eq!(m.scale, Scale::new(1080, 1.0), "at 1080p nothing grows");
        let at_150 = bench(slot, Scale::new(1080, 1.5));
        assert!(
            (at_150.size - 16.0 / 1.5).abs() < 1e-4
                && (at_150.line.top() - (88.0 + LABEL_GAP) / 1.5).abs() < 1e-4
        );
        // A 1280x720 client: 16 px would be 10.7, under the floor, so the label is 12 px on a 15 px line.
        let small = bench(geometry::Rect { x: 352, y: 11, w: 48, h: 48 }, Scale::new(720, 1.0));
        assert!(
            (small.size - BENCH_FLOOR).abs() < 1e-4 && (small.line.height() - 15.0).abs() < 1e-3,
            "{small:?}"
        );
        assert!((small.line.center().x - 376.0).abs() < 1e-4);
        assert!((small.line.top() - (59.0 + LABEL_GAP * 720.0 / 1080.0)).abs() < 1e-4);
        // A 1024x576 client: 12 px too, its outline at its 1080p size (never thinner), and its line
        // box 45 px wide, inside the 46 to 47 px pitch.
        let tiny = bench(geometry::Rect { x: 282, y: 9, w: 38, h: 38 }, Scale::new(576, 1.0));
        assert!((tiny.size - BENCH_FLOOR).abs() < 1e-4 && (tiny.scale.unit - 1.0).abs() < 1e-5, "{tiny:?}");
        assert_eq!(small.scale.unit, 1.0, "a 1280x720 client's outline is 1080p's too");
        assert_eq!(bench(slot, Scale::new(1440, 1.0)).scale.unit, 1440.0 / 1080.0, "a larger one grows");
        assert!((tiny.line.width() - 45.0).abs() < 1e-3 && (tiny.line.center().x - 301.0).abs() < 1e-4);
        assert!((tiny.line.top() - (47.0 + LABEL_GAP * 576.0 / 1080.0)).abs() < 1e-4);
        // Whatever the font, the ten line boxes at 1024x576 don't overlap: 45 px in a 46.5 px pitch.
        let s576 = Scale::new(576, 1.0);
        let boxes: Vec<Rect> = augur_core::bench::slots(geometry::Rect { x: 0, y: 0, w: 1024, h: 576 })
            .into_iter()
            .map(|slot| bench(slot, s576).line)
            .collect();
        assert!(boxes.windows(2).all(|w| w[0].right() <= w[1].left()), "line boxes overlap: {boxes:?}");
    }
}
