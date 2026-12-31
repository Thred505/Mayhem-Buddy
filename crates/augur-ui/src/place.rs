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

use crate::combo::{BODY, LABEL, NUMBER, TITLE};
use augur_core::bench::LABEL_GAP;
use augur_core::combo::{Combo, Track};
use augur_core::geometry::{self, PickAt};
use augur_core::notes::ITEMS;
use augur_core::overlay::Look;
use augur_core::settings::{CARD_SIZES, Choice, STEP, TRACKER_SIZES};
use egui::{Pos2, Rect, Vec2, pos2, vec2};
use std::sync::LazyLock;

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
/// The same lines in the sans looks (Clean, Minimal), in Segoe UI Semibold: line 2 at the largest
/// half pixel where every why in the list fits the three-card row whole with 8 % spare (the egui
/// sans the tests measure is narrower than Segoe UI Semibold); line 1 a step up, as Caveat's 26 is
/// to its 24. A test pins it.
pub const SANS_LINE: [f32; 2] = [17.0 * 26.0 / 24.0, 17.0];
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
/// No overlay text is drawn under this many pixels at 1080p, at any part size.
pub const TYPE_FLOOR: f32 = 10.0;
/// The pick block's rows are never under this many pixels, at any client size (`Scale::glanced`):
/// read at a glance while the cards are up.
pub const GLANCE_FLOOR: f32 = 12.0;

/// From game pixels to window points: `unit` game pixels per 1080p pixel, the window's pixels per
/// point, the part's size (`part`: the card notes' or the tracker's, 1.0 being today's), and
/// whether its type also keeps to `GLANCE_FLOOR` (`glance`, the pick block's).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale {
    pub unit: f32,
    pub ppp: f32,
    pub part: f32,
    pub glance: bool,
}

impl Scale {
    /// For a game `client_h` pixels high in a window of `ppp` pixels per point, at today's size.
    pub fn new(client_h: i32, ppp: f32) -> Scale {
        Scale { unit: client_h as f32 / 1080.0, ppp: ppp.max(0.1), part: 1.0, glance: false }
    }

    /// The same, for a part drawn at `percent` of its size.
    pub fn sized(self, percent: u32) -> Scale {
        Scale { part: percent as f32 / 100.0, ..self }
    }

    /// The same, with its type never under `GLANCE_FLOOR` pixels either: the pick block's rows.
    /// The larger floor wins.
    pub fn glanced(self) -> Scale {
        Scale { glance: true, ..self }
    }

    /// A 1080p length of the part, in points: it follows the part's size. At today's size
    /// (`part` 1.0) it's exactly today's length.
    pub fn len(self, px: f32) -> f32 {
        px * self.part * self.unit / self.ppp
    }

    /// A 1080p length that keeps its size whatever the part's: outlines, drops, the icons' ring,
    /// the ink margins and today's spots.
    pub fn fixed(self, px: f32) -> f32 {
        px * self.unit / self.ppp
    }

    /// A type size of `px` at 1080p, in points: as `len`, but never under `TYPE_FLOOR` (glanced,
    /// nor under `GLANCE_FLOOR`).
    pub fn text(self, px: f32) -> f32 {
        match self.floored(px) {
            Some(floor) => self.fixed(floor),
            None => self.len(px),
        }
    }

    /// A line box `row` px high for type of `px`: as `len`, or for floored type, `row` to `px` as
    /// at today's size, so the box still holds its glyphs.
    pub fn row(self, row: f32, px: f32) -> f32 {
        match self.floored(px) {
            Some(floor) => self.fixed(floor * row / px),
            None => self.len(row),
        }
    }

    /// The floor type of `px` at 1080p is drawn at, as a 1080p size (for `fixed`), or `None` at
    /// its own size: the one place that decides, for `text` and `row` alike. Glanced, the floor
    /// is `GLANCE_FLOOR` pixels where that's more than `TYPE_FLOOR`.
    fn floored(self, px: f32) -> Option<f32> {
        let floor = if self.glance && self.unit > 0.0 {
            TYPE_FLOOR.max(GLANCE_FLOOR / self.unit)
        } else {
            TYPE_FLOOR
        };
        (px * self.part < floor).then_some(floor)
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

/// The marks on the card whose frame is `frame` (client pixels), at the card notes' size `s`
/// carries. They shrink about the frame's bottom-left corner, as on a smaller screen: the right
/// edge the note is measured from moves in with them. The scrim keeps the card's width; only its
/// top comes down.
pub fn card(frame: geometry::Rect, s: Scale) -> CardMarks {
    let (left, right, bottom) = (frame.x as f32, (frame.x + frame.w) as f32, (frame.y + frame.h) as f32);
    let (u, k) = (s.unit, s.part);
    let uk = u * k;
    // Today's right edge exactly at today's size.
    let edge = if k == 1.0 { right } else { left + (right - left) * k };
    let mark = bottom - MARK_UP * uk;
    let from = |at: Vec2| s.at(left + at.x * uk, mark + at.y * uk);
    CardMarks {
        scrim: Rect::from_min_max(
            s.at(left + SCRIM_INSET * u, bottom - SCRIM_TOP * uk),
            s.at(right - SCRIM_INSET * u, bottom - SCRIM_INSET * u),
        ),
        corner: s.len(SCRIM_CORNER),
        grade: from(GRADE_AT),
        stroke: from(STROKE_AT),
        rate: from(RATE_AT),
        note: Rect::from_min_max(
            from(NOTE_AT),
            s.at(edge - NOTE_RIGHT * uk, mark + (NOTE_AT.y + 2.0 * NOTE_ROW) * uk),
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
    // The last line keeps its bottom `LINES_GAP` above the cards at any size: the lines grow up.
    let mut top = s.fixed(CARD_TOP_EDGE - LINES_GAP - heights.iter().sum::<f32>() * s.part);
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
    let edge = s.fixed(CARD_TOP_EDGE);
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
/// The icons sit 2 px inside the column, at 100 % (their 2 px outline reaches its edge; the inset
/// scales with the tracker and the outline doesn't, and the ink margin holds the difference); icons
/// 6 px apart in the compact row; a name 8 px after its icon.
const COMBO_INSET: f32 = 2.0;
const COMBO_ICON_GAP: f32 = 6.0;
const COMBO_NAME_GAP: f32 = 8.0;
/// The "Destiny" label under the first expanded icon, as (gap, row): 3 px below it, on a 15 px row
/// (its 12 px type is the floor, so the row keeps the earlier 1.25 to its type).
const COMBO_DESTINY: (f32, f32) = (3.0, 15.0);
/// The row the Start's "Destiny weapon" tag is set on: the label's.
pub const COMBO_DESTINY_ROW: f32 = COMBO_DESTINY.1;
/// On the Start with Weapon of Destiny's items, each part a size down: a 22 px icon centred on its
/// row at the items' name column, its name 6 px after it.
const PART_ICON: f32 = 22.0;
const PART_NAME_GAP: f32 = 6.0;
/// Path rows: the first 1 px under where the first item row would be, 7 px apart; icons 4 px apart,
/// 10 px before the row's 4th (`RowItem::fourth`), wherever it sits.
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
    /// The Start with Weapon of Destiny's items (`Combo::leads`): each one's icon and name row, in
    /// lead order; `icons` and `names` are then their parts', a size down under them.
    pub leads: Vec<LeadPlace>,
    /// The ellipse the shade fills.
    pub shade: Rect,
    /// Everything inked, outlines and drops included (not the shade).
    pub ink: Rect,
}

/// Where a Weapon of Destiny item on the Start goes: its icon, and the line box its name and win
/// rate share.
#[derive(Clone, Debug, PartialEq)]
pub struct LeadPlace {
    pub icon: Rect,
    pub name: Rect,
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

/// The tracker `combo`, with its tip in `tip_lines` lines (0 without a tip), at today's spot.
pub fn combo(c: &Combo, tip_lines: usize, s: Scale) -> ComboPlace {
    combo_at(c, tip_lines, s, None)
}

/// Where the tracker's column starts, in points: `at` (client pixels) divided by the window's
/// pixels per point, or with `None` today's spot, `COMBO_LEFT` and `COMBO_TOP` scaled by the height.
pub fn spot(s: Scale, at: Option<(i32, i32)>) -> Pos2 {
    match at {
        Some((x, y)) => pos2(x as f32 / s.ppp, y as f32 / s.ppp),
        None => pos2(s.fixed(COMBO_LEFT), s.fixed(COMBO_TOP)),
    }
}

/// The tracker `combo` with its column's top-left at `at` (client pixels; `None` is today's spot,
/// `COMBO_LEFT`, `COMBO_TOP` scaled by the height), at the tracker's size `s` carries. It grows
/// from that corner; only the ink margin keeps its size.
pub fn combo_at(c: &Combo, tip_lines: usize, s: Scale, at: Option<(i32, i32)>) -> ComboPlace {
    stack_combo(c, tip_lines, s, spot(s, at), s.row(COMBO_TITLE, TITLE), 0.0)
}

/// `combo_at` with the column's top-left at `spot` (points), its title on a row `title` points
/// high (the pick block's is taller), and `free` points left empty under the progress row (under
/// the title without one): the pick block's cooldowns row and a wrapped chain's extra needs rows.
/// `title` and `free` come in that order, the title's row first.
fn stack_combo(c: &Combo, tip_lines: usize, s: Scale, spot: Pos2, title: f32, free: f32) -> ComboPlace {
    let (left, mut y) = (spot.x, spot.y);
    let width = s.len(COMBO_WIDTH);
    // `h` in points: each row's height is given already scaled (and floored, `Scale::row`).
    let mut next = |h: f32, gap: f32| {
        y += s.len(gap);
        let r = Rect::from_min_size(pos2(left, y), vec2(width, h));
        y = r.bottom();
        r
    };
    let title = next(title, 0.0);
    let track = c.track.is_some().then(|| next(s.row(COMBO_TRACK, NUMBER), 0.0));
    if free > 0.0 {
        next(free, 0.0);
    }
    let condition = c.condition.is_some().then(|| next(s.row(COMBO_LINE, BODY), COMBO_GAPS[0]));
    let tip =
        (c.tip.is_some() && tip_lines > 0).then(|| next(s.row(COMBO_LINE * tip_lines as f32, BODY), 0.0));
    let inset = left + s.len(COMBO_INSET);
    let (mut icons, mut names, mut destiny, mut rows) = (Vec::new(), Vec::new(), None, Vec::new());
    let mut leads = Vec::new();
    if c.expanded && !c.rows.is_empty() {
        let mut gap = COMBO_GAPS[2] + COMBO_ROW_FIRST;
        for (k, path) in c.rows.iter().enumerate() {
            let r = next(s.len(COMBO_ICON), gap);
            gap = COMBO_ROW_GAP;
            let side = s.len(COMBO_ICON);
            let mut x = inset;
            let mut row_icons = Vec::new();
            for (i, item) in path.items.iter().enumerate() {
                x += s.len(match (i, item.fourth) {
                    (0, _) => 0.0,
                    (_, true) => COMBO_ROW_FOURTH_GAP,
                    _ => COMBO_ROW_ICON_GAP,
                });
                row_icons.push(Rect::from_min_size(pos2(x, r.top()), Vec2::splat(side)));
                x += side;
            }
            let line = s.row(COMBO_LIFT_LINE, LABEL);
            let top = r.center().y - line / 2.0;
            let lift = Rect::from_min_max(pos2(x + s.len(COMBO_LIFT_GAP), top), pos2(r.right(), top + line));
            let or = (k == 1).then(|| {
                let (gap, w) = COMBO_OR;
                let right = inset - s.len(gap);
                Rect::from_min_max(pos2(right - s.row(w, LABEL), top), pos2(right, top + line))
            });
            rows.push(RowPlace { icons: row_icons, lift, or });
            if k == 0 && c.destiny {
                let (gap, h) = COMBO_DESTINY;
                let r = next(s.row(h, LABEL), gap);
                destiny = Some(Rect::from_min_max(pos2(inset, r.top()), r.max));
            }
        }
    } else if c.expanded && !c.leads.is_empty() {
        let side = s.len(COMBO_ICON);
        let column = inset + side + s.len(COMBO_NAME_GAP);
        let mut parts = vec![None; c.items.len()];
        for row in start_rows(c) {
            let r = next(side, COMBO_GAPS[2]);
            match row {
                StartRow::Lead => {
                    let icon = Rect::from_min_size(pos2(inset, r.top()), Vec2::splat(side));
                    leads.push(LeadPlace { icon, name: Rect::from_min_max(pos2(column, r.top()), r.max) });
                }
                StartRow::Part(k) => {
                    let part = s.len(PART_ICON);
                    let icon =
                        Rect::from_min_size(pos2(column, r.center().y - part / 2.0), Vec2::splat(part));
                    let name = Rect::from_min_max(pos2(icon.right() + s.len(PART_NAME_GAP), r.top()), r.max);
                    parts[k] = Some((icon, name));
                }
            }
        }
        (icons, names) = parts.into_iter().flatten().unzip();
    } else if c.expanded {
        for k in 0..c.items.len() {
            let r = next(s.len(COMBO_ICON), COMBO_GAPS[2]);
            let icon = Rect::from_min_size(pos2(inset, r.top()), Vec2::splat(s.len(COMBO_ICON)));
            names.push(Rect::from_min_max(pos2(icon.right() + s.len(COMBO_NAME_GAP), r.top()), r.max));
            icons.push(icon);
            if k == 0 && c.destiny {
                let (gap, h) = COMBO_DESTINY;
                let r = next(s.row(h, LABEL), gap);
                destiny = Some(Rect::from_min_max(pos2(inset, r.top()), r.max));
            }
        }
    } else if !c.items.is_empty() {
        let r = next(s.len(COMBO_ICON), COMBO_GAPS[1]);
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
        leads,
        shade,
        ink: ink.expand(s.fixed(COMBO_INK_MARGIN)),
    }
}

/// One row of the Start with Weapon of Destiny's items: the next item, or the part in `items` at
/// this index.
enum StartRow {
    Lead,
    Part(usize),
}

/// The Start's rows with Weapon of Destiny's items (`Combo::leads`): each item, then its part,
/// unless the next item starts from the same one (a part two share shows once, after both). Every
/// part gets its row: one no item names (no list gives one) goes last.
fn start_rows(c: &Combo) -> Vec<StartRow> {
    let mut rows = Vec::new();
    let mut shown = vec![false; c.items.len()];
    for (k, lead) in c.leads.iter().enumerate() {
        rows.push(StartRow::Lead);
        let next_shares = c.leads.get(k + 1).is_some_and(|n| n.part == lead.part);
        if !next_shares && shown.get(lead.part) == Some(&false) {
            shown[lead.part] = true;
            rows.push(StartRow::Part(lead.part));
        }
    }
    for (k, done) in shown.iter().enumerate() {
        if !done {
            rows.push(StartRow::Part(k));
        }
    }
    rows
}

/// Everything the tracker `combo` changes on screen at today's spot, its shade included.
pub fn combo_bounds(c: &Combo, s: Scale) -> Rect {
    combo_bounds_at(c, s, None)
}

/// Everything the tracker `combo` changes on screen with its column at `at`, its shade included,
/// for masking it out of captures: the bounds with a two-line tip, never smaller than what's
/// drawn. The -2° title can lift its right end above `ink` (at 145 % a full-width title's tail rises
/// several pixels); the margin and the shade hold it, and the masking rect is grown from both.
pub fn combo_bounds_at(c: &Combo, s: Scale, at: Option<(i32, i32)>) -> Rect {
    let p = combo_at(c, if c.tip.is_some() { 2 } else { 0 }, s, at);
    p.ink.union(p.shade)
}

/// Each rect the card reader blanks grows by this much, at 1080p, for the outlines, the drop copies
/// and the rounding between points and pixels. Like the outlines, it keeps its size at any part
/// size.
pub const MARGIN: f32 = 16.0;

/// The rect the card reader blanks for `r` (client pixels, a `Scale` at 1 pixel per point) when
/// Windows can't keep the overlay out of captures: `r` grown by `MARGIN` and out to whole pixels,
/// in screen pixels (`client`'s corner added). `ink::of` blanks exactly this, and `keep_clear`
/// keeps the tracker's off the cards.
pub fn mask_rect(r: Rect, s: Scale, client: geometry::Rect) -> geometry::Rect {
    let r = r.expand(s.fixed(MARGIN));
    let (x0, y0) = (r.min.x.floor() as i32, r.min.y.floor() as i32);
    let (x1, y1) = (r.max.x.ceil() as i32, r.max.y.ceil() as i32);
    geometry::Rect {
        x: client.x.saturating_add(x0),
        y: client.y.saturating_add(y0),
        w: x1.saturating_sub(x0),
        h: y1.saturating_sub(y0),
    }
}

/// The tracker's two largest shapes, which hold every other: expanded with a ✦ title, a goal, the
/// rank to hold, a two-line tip, the Weapon of Destiny's label and four items (the tallest); and
/// the same with two path rows, whose "or" hangs furthest left.
pub(crate) static LARGEST: LazyLock<[Combo; 2]> = LazyLock::new(|| {
    use augur_core::builds::{PathRow, RowItem};
    use augur_core::combo::{Progress, Track};
    use augur_core::overlay::Item;
    let item = |id| Item { id, name: String::new() };
    let items = Combo {
        title: String::new(),
        star: true,
        track: Some(Track::Needs { picks: vec![], progress: Progress::Far }),
        condition: Some(String::new()),
        tip: Some(String::new()),
        items: (0..ITEMS as i64).map(item).collect(),
        rows: vec![],
        expanded: true,
        destiny: true,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    let row = || PathRow {
        items: (0..ITEMS as i64).map(|id| RowItem { item: item(id), fourth: id == 3 }).collect(),
        lift: Some(0),
        popular: false,
    };
    let paths = Combo { rows: vec![row(), row()], ..items.clone() };
    [items, paths]
});

/// The tracker's largest shape at the size `s` carries with its column at `at` (`combo_at`): the
/// union of `LARGEST`'s two. Its ink (outlines in, no shade) and its bounds (`combo_bounds_at`, the
/// shade in). A spot that keeps these clear keeps every state of the tracker clear.
pub fn largest(s: Scale, at: Option<(i32, i32)>) -> (Rect, Rect) {
    let [a, b] = LARGEST.each_ref().map(|c| combo_at(c, 2, s, at));
    (a.ink.union(b.ink), a.ink.union(a.shade).union(b.ink).union(b.shade))
}

/// Where `keep_clear` draws the tracker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clear {
    /// The column's top-left, in client pixels.
    pub at: (i32, i32),
    /// The spot is clear: the largest shape's masking rect (`mask_rect`), worked out at (0, 0), at
    /// least 1 px off every whole card of a three-card screen (drawn at `at`, rounding can take that
    /// pixel, never more, so the mask doesn't overlap a card), and its ink on the screen. `false`: no spot is, and `at`
    /// is the wanted spot kept on the screen.
    pub clear: bool,
}

/// The spot nearest `want` (the column's top-left, client pixels) where the tracker at `size`
/// percent on a `w` × `h` client is clear (`Clear`), by straight-line distance, ties to the lesser
/// x, then y. With none clear, `want` kept on the screen. Whole pixels; never panics, whatever it's
/// given.
///
/// Worked out once on the largest shape at spot (0, 0), then in whole pixels: the free spots are
/// the box that keeps its ink on the screen, less, per card, the rect of spots whose mask would
/// come within 1 px of it. So the nearest is `want`, or on a side of the box or of one of those
/// rects: at most 9 places on each axis to try. Drawn at the chosen spot, the shape's edges differ from those
/// at (0, 0) by float rounding, which can round the mask out by a whole pixel: the 1 px gap can
/// shrink to 0, never to an overlap.
pub fn keep_clear(w: i32, h: i32, size: u32, want: (i32, i32)) -> Clear {
    let client = geometry::Rect { x: 0, y: 0, w, h };
    let s = Scale::new(h, 1.0).sized(size);
    let (ink, bounds) = largest(s, Some((0, 0)));
    let m = mask_rect(bounds, s, client);
    // On each axis, the spots that keep the ink on the screen: `lo` to `hi`, both whole pixels.
    let whole = |v: f32| i64::from(v as i32);
    let lo = (whole((-ink.min.x).ceil()), whole((-ink.min.y).ceil()));
    let hi = (whole((w as f32 - ink.max.x).floor()), whole((h as f32 - ink.max.y).floor()));
    // Into lo..=hi, or `lo` on a screen too small for the ink. No `clamp`: it panics on crossed bounds.
    let fit = |v: i64, lo: i64, hi: i64| v.max(lo).min(hi.max(lo));
    let (wx, wy) = (i64::from(want.0), i64::from(want.1));
    // For each whole card, the spots whose mask comes within 1 px of it, on each axis (inclusive).
    let banned: Vec<[(i64, i64); 2]> = geometry::click_areas(client, geometry::Layout::Three)
        .iter()
        .map(|c| {
            let (cx, cy, cw, ch) = (i64::from(c.x), i64::from(c.y), i64::from(c.w), i64::from(c.h));
            let (mx, my, mw, mh) = (i64::from(m.x), i64::from(m.y), i64::from(m.w), i64::from(m.h));
            [(cx - mx - mw, cx + cw - mx), (cy - my - mh, cy + ch - my)]
        })
        .collect();
    let clear =
        |x: i64, y: i64| banned.iter().all(|[bx, by]| !(bx.0 <= x && x <= bx.1 && by.0 <= y && y <= by.1));
    let places = |axis: usize, v: i64, lo: i64, hi: i64| {
        let mut out = vec![fit(v, lo, hi), lo, hi];
        out.extend(banned.iter().flat_map(|b| [b[axis].0 - 1, b[axis].1 + 1]));
        out.retain(|p| lo <= *p && *p <= hi);
        out
    };
    let (xs, ys) = (places(0, wx, lo.0, hi.0), places(1, wy, lo.1, hi.1));
    let far = |(x, y): (i64, i64)| {
        let (dx, dy) = (i128::from(x - wx), i128::from(y - wy));
        (dx * dx + dy * dy, x, y)
    };
    let spot = xs.iter().flat_map(|x| ys.iter().map(move |y| (*x, *y))).filter(|(x, y)| clear(*x, *y));
    // Every place is in `lo..=hi`, which came from `i32`s; the bounds here are never crossed.
    let pixel = |v: i64| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
    match spot.min_by_key(|p| far(*p)) {
        Some((x, y)) => Clear { at: (pixel(x), pixel(y)), clear: true },
        None => Clear { at: (pixel(fit(wx, lo.0, hi.0)), pixel(fit(wy, lo.1, hi.1))), clear: false },
    }
}

/// The tracker's size as drawn on a `w` × `h` client when the player chose `chosen` percent: the
/// chosen size where some spot keeps it clear (`keep_clear`), else the largest `STEP` under it that
/// has one, never under 100. 100 or less is drawn as chosen; over `TRACKER_SIZES`, as its top.
pub fn fitting_size(w: i32, h: i32, chosen: u32) -> u32 {
    if chosen <= 100 {
        return chosen;
    }
    let mut size = chosen.min(TRACKER_SIZES.1);
    while size > 100 {
        if keep_clear(w, h, size, (0, 0)).clear {
            return size;
        }
        size = ((size - 1) / STEP * STEP).max(100);
    }
    100
}

/// How the overlay is drawn on a `w` × `h` client for the player's `choice`: the card notes as
/// chosen; the tracker at the size that fits (`fitting_size`), its spot kept clear (`keep_clear`)
/// from the chosen one, as fractions of the client. Today's spot (`None`) at 100 % is never moved:
/// it stays `None`, today's overlay to the pixel, whatever the screen.
pub fn look_for(w: i32, h: i32, choice: &Choice) -> Look {
    // A parsed `Choice` is always in range; a hand-made one is brought into it, so every `Look` is.
    let tracker = fitting_size(w, h, choice.tracker_size.max(TRACKER_SIZES.0));
    let tracker_at = match choice.tracker_at {
        None if tracker == 100 => None,
        at => {
            let want = match at {
                Some([x, y]) => ((x * w as f32).round() as i32, (y * h as f32).round() as i32),
                None => {
                    let p = spot(Scale::new(h, 1.0), None);
                    (p.x.round() as i32, p.y.round() as i32)
                }
            };
            Some(keep_clear(w, h, tracker, want).at)
        }
    };
    let cards = choice.card_size.clamp(CARD_SIZES.0, CARD_SIZES.1);
    Look { cards, card_look: choice.card_look, tracker, tracker_at }
}

/// The tracker's column keeps at least this from every whole card at a pick: more than the 48 px
/// between two cards. It follows the screen, as the cards do.
pub const CARD_GAP_CLEAR: f32 = 49.0;
/// The plan's column keeps this from the nearest whole card to its right. It follows the screen.
pub const PLAN_GAP: f32 = 64.0;
/// The plan's column at 1080p, at the tracker's size: wider than the tracker's where it has room.
pub const PLAN_COLUMN: f32 = 300.0;
/// The pick block's shade reaches this far below its last row, at the tracker's size.
pub const PLAN_DROP: f32 = 63.0;
/// The plan's type at 1080p: sans, regular, in window text.
pub const PLAN_TYPE: f32 = 13.0;
/// The plan's line box at 1080p.
pub const PLAN_ROW: f32 = 17.0;
/// The most rows the plan takes; a longer one is cut at a word.
pub const PLAN_ROWS: usize = 4;
/// The most rows a chain's needs row takes at a pick with no plan, in the room the plan would
/// take: the plan's own count.
pub const NEEDS_ROWS: usize = 4;
/// The space between the tracker's icons (its last row without them) and the plan, at 1080p.
const PLAN_ABOVE: f32 = 12.0;
/// The most rows the why takes: the tracker's quiet body (`BODY` on `COMBO_LINE`).
pub const WHY_ROWS: usize = 4;
/// The space between the plan (the tracker without one) and the why, at 1080p.
const WHY_ABOVE: f32 = 8.0;
/// The pick block's title at 1080p: Caveat Brush, louder than the fight's 20 px while the cards
/// are up. Its row keeps the fight's row to type (`COMBO_TITLE` to `TITLE`).
pub const PICK_TITLE: f32 = 26.0;
/// The pick block's title is never under this many pixels, at any client size.
pub const PICK_TITLE_FLOOR: f32 = 16.0;
/// The first mark's left edge after the pick title's end, at 1080p after a `PICK_TITLE` title.
pub const PIP_GAP: f32 = 11.0;
/// A mark across, at 1080p after a `PICK_TITLE` title.
pub const PIP: f32 = 11.0;
/// From one mark's left edge to the next's, at 1080p after a `PICK_TITLE` title.
pub const PIP_STEP: f32 = 15.0;
/// The marks keep the size they have after a title of this many pixels, under it.
pub const PIP_TITLE: f32 = 21.0;
/// A mark's centre sits this far over the title's baseline, at 1080p after a `PICK_TITLE` title.
pub const PIP_UP: f32 = 7.0;
/// The most picks a chain's count is drawn as marks for; past it, the count is written.
pub const PIPS: u32 = 5;
/// A chain past `PIPS` picks writes its count this far after the pick title, at 1080p.
pub const COUNT_GAP: f32 = 9.0;

/// The pick block's title size in points (`PICK_TITLE` at the tracker's size), never under the
/// fight's glanced title nor under `PICK_TITLE_FLOOR` pixels.
pub fn pick_title(s: Scale) -> f32 {
    let g = s.glanced();
    g.text(PICK_TITLE).max(g.text(TITLE)).max(PICK_TITLE_FLOOR / s.ppp)
}

/// How wide the marks after a pick title `size` points high run, in points, for a chain of `full`
/// picks: from the title's end to the last mark's right edge. `None` past `PIPS`: the painter
/// writes the count then, and measures it.
pub fn pick_marks(full: u32, size: f32, s: Scale) -> Option<f32> {
    let f = pip_scale(size, s);
    (full <= PIPS).then(|| (PIP_GAP + full.saturating_sub(1) as f32 * PIP_STEP + PIP) * f)
}

/// Points per 1080p pixel of a mark after a pick title `size` points high: the marks follow the
/// title's pixels, never under `PIP_TITLE`'s. Every mark length is its 1080p length times this.
pub fn pip_scale(size: f32, s: Scale) -> f32 {
    (size * s.ppp).max(PIP_TITLE) / PICK_TITLE / s.ppp
}

/// Where the pick block's marks go, in points (`pick_rows`). Every rect is a line box.
#[derive(Clone, Debug, PartialEq)]
pub struct PickPlace {
    /// The tracker, on the glanced scale, its title on the pick title's row (`pick_title`), so
    /// every row under it sits lower than in the fight; with a cooldowns row, its rows under the
    /// progress row sit that row lower. A chain's needs row is the plan's column wide, and with no
    /// plan its rows (`pick_rows`). `None` with no tracker drawn.
    pub combo: Option<ComboPlace>,
    /// The pick title's row, the plan's column wide: the title, cut to leave room for the marks
    /// after it (`pick_marks`). `None` with no tracker drawn.
    pub head: Option<Rect>,
    /// The cooldowns' own quiet row, right under the progress row, as wide as the plan's column.
    pub cooldowns: Option<Rect>,
    /// The plan's rows, `PLAN_ABOVE` under the tracker's icons (its last row without them), the
    /// plan's column wide.
    pub plan: Option<Rect>,
    /// The why's rows, `WHY_ABOVE` under the plan or the tracker; at the tracker's spot with
    /// neither.
    pub why: Option<Rect>,
    /// The shade to paint: the tracker's own with no row added, else one ellipse over what's drawn.
    pub shade: Rect,
    /// Everything inked, outlines and drops included (not the shade).
    pub ink: Rect,
}

/// Where the pick block goes on `client` (client pixels) with `layout`'s cards up, drawn as `look`
/// says: `Some` when it fits beside the cards, `None` for today's lines above them. `s` is the
/// client's scale (`Scale::new(client.h, 1.0)`); the look's tracker size and spot are applied here,
/// as the tracker's own placement does. Worked out once for the pick, from the largest block, in
/// client pixels at 1 pixel per point: no text is measured.
pub fn pick_fits(client: geometry::Rect, layout: geometry::Layout, look: &Look, s: Scale) -> Option<PickAt> {
    client.pixel_size()?;
    let (w, h) = (client.w as f32, client.h as f32);
    // Client pixels from the client's corner: `ink::of` adds the corner itself.
    let zero = geometry::Rect { x: 0, y: 0, ..client };
    let s = Scale { ppp: 1.0, glance: false, ..s }.sized(look.tracker);
    let at = spot(s, look.tracker_at);
    let tc = s.len(COMBO_WIDTH);
    let whole = geometry::click_areas(zero, layout);
    let cards: Vec<Rect> = whole.iter().map(area).collect();
    // The block's rows run from its top to here, whatever the plan's column.
    let bottom = largest_pick(s, at, tc).why.map_or(at.y, |r| r.bottom());
    let level = |c: &Rect| c.top() < bottom && at.y < c.bottom();
    // 1: the tracker's column keeps `CARD_GAP_CLEAR` from every whole card.
    let gap = s.fixed(CARD_GAP_CLEAR);
    let column = Rect::from_min_max(pos2(at.x - gap, at.y), pos2(at.x + tc + gap, bottom));
    if cards.iter().any(|c| overlaps(*c, column)) {
        return None;
    }
    // The plan's column: wider toward `PLAN_COLUMN` (grown as the glance floor grows its type)
    // while it keeps `PLAN_GAP` to the nearest card to its right, never under the tracker's.
    let g = (GLANCE_FLOOR / s.text(PLAN_TYPE)).max(1.0);
    let edge = cards
        .iter()
        .filter(|c| level(c) && c.left() > at.x)
        .map(|c| c.left() - s.fixed(PLAN_GAP))
        .reduce(f32::min)
        .unwrap_or(w - s.fixed(COMBO_LEFT));
    let col = tc.max((s.len(PLAN_COLUMN) * g).min(edge - at.x));
    // 2: the largest block's mask a pixel off every whole card, at the spot it's drawn; on a right
    // spot its shade grows left toward the cards, so the tracker's column is tried once too.
    let clear = |col: f32| {
        let p = largest_pick(s, at, col);
        let mask = mask_rect(p.ink.union(p.shade), s, zero);
        let m = [mask.x, mask.y, mask.w, mask.h].map(i64::from);
        let off = |c: &geometry::Rect| {
            let c = [c.x, c.y, c.w, c.h].map(i64::from);
            m[0] + m[2] < c[0] || c[0] + c[2] < m[0] || m[1] + m[3] < c[1] || c[1] + c[3] < m[1]
        };
        whole.iter().all(off).then_some((col, p.ink, mask))
    };
    let (col, ink, mask) = clear(col).or_else(|| if col > tc { clear(tc) } else { None })?;
    // 3: its ink on the client.
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(w, h));
    screen.contains_rect(ink).then_some(PickAt { left: at.x, top: at.y, col, mask })
}

/// `a` and `b` share some area: touching edges don't count.
fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// A whole-pixel rect as a float one.
fn area(r: &geometry::Rect) -> Rect {
    Rect::from_min_size(pos2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
}

/// The pick block's rows at `at`, stacked down the tracker's column (`at` is `pick_fits`'s, `s`
/// the tracker's scale at the window's pixels per point, glanced here): the tracker `combo`, a
/// cooldowns row under its progress row when `cooldown_row`, `plan_rows` plan rows and `why_rows`
/// why rows (each at most 4), and the shade; a chain with no plan rows takes `needs_rows` rows for
/// its needs (at most `NEEDS_ROWS`), the rest moving down. It decides nothing: the painter's word
/// cut gives the counts.
pub fn pick_rows(
    at: PickAt,
    combo: Option<&Combo>,
    needs_rows: usize,
    plan_rows: usize,
    cooldown_row: bool,
    why_rows: usize,
    s: Scale,
) -> PickPlace {
    // `at.col` is never under the tracker's column at the size `pick_fits` worked with: a larger
    // scale here would draw the tracker past the block it measured.
    debug_assert!(
        at.col / s.ppp + 1e-3 >= s.len(COMBO_WIDTH),
        "pick_rows: the tracker's column ({} points) is wider than the block's column ({} points): \
         size the scale as `pick_fits` did (`look.tracker`)",
        s.len(COMBO_WIDTH),
        at.col / s.ppp
    );
    let rows = (needs_rows, plan_rows, cooldown_row, why_rows);
    stack_pick(combo, s.at(at.left, at.top), at.col / s.ppp, rows, s)
}

/// The pick block `pick_rows` stacks, its column's top-left at `spot` and the plan's column `col`
/// wide (points).
fn stack_pick(
    c: Option<&Combo>,
    spot: Pos2,
    col: f32,
    rows: (usize, usize, bool, usize),
    s: Scale,
) -> PickPlace {
    let s = s.glanced();
    let (plan_rows, cooldown_row, why_rows) = (rows.1.min(PLAN_ROWS), rows.2, rows.3.min(WHY_ROWS));
    let line = s.row(COMBO_LINE, BODY);
    let title = pick_title(s) * COMBO_TITLE / TITLE;
    let chain = c.is_some_and(|c| matches!(c.track, Some(Track::Needs { .. })));
    // A chain with no plan takes the plan's room for its picks left, at most `NEEDS_ROWS` rows.
    let needs = if chain && plan_rows == 0 { rows.0.clamp(1, NEEDS_ROWS) } else { 1 };
    let more = s.row(COMBO_TRACK, NUMBER) * (needs - 1) as f32;
    let combo = c.map(|c| {
        let mut p = stack_combo(c, 0, s, spot, title, more + if cooldown_row { line } else { 0.0 });
        // A chain's picks left run the plan's column wide, as its plan would, on their rows; a
        // goal's row keeps the tracker's, which its cooldowns are judged against.
        if chain {
            p.track = p.track.map(|r| Rect::from_min_size(r.min, vec2(col, r.height() + more)));
        }
        p
    });
    let head = combo.as_ref().map(|p| Rect::from_min_size(p.title.min, vec2(col, p.title.height())));
    // Right under the progress row (the title without one), where the tracker left it room.
    let cooldowns = cooldown_row.then(|| {
        let top = combo.as_ref().map_or(spot.y, |p| p.track.unwrap_or(p.title).bottom());
        Rect::from_min_size(pos2(spot.x, top), vec2(col, line))
    });
    let mut end =
        combo.as_ref().map(rows_end).into_iter().chain(cooldowns.map(|r| r.bottom())).reduce(f32::max);
    let mut add = |n: usize, row: f32, px: f32, gap: f32| {
        (n > 0).then(|| {
            let top = end.map_or(spot.y, |y| y + s.len(gap));
            let r = Rect::from_min_size(pos2(spot.x, top), vec2(col, s.row(row * n as f32, px)));
            end = Some(r.bottom());
            r
        })
    };
    let plan = add(plan_rows, PLAN_ROW, PLAN_TYPE, PLAN_ABOVE);
    let why = add(why_rows, COMBO_LINE, BODY, WHY_ABOVE);
    let added = needs > 1 || cooldowns.is_some() || plan.is_some() || why.is_some();
    let (dx, rx, ry) = COMBO_SHADE;
    let shade = match (&combo, end) {
        (Some(p), _) if !added => p.shade,
        (_, Some(bottom)) if added => {
            // The tracker's own proportions at the plan's column.
            let top = combo.as_ref().map_or(spot.y - s.len(ry), |p| p.shade.top());
            let (middle, half) = (spot.x + col * dx / COMBO_WIDTH, col * rx / COMBO_WIDTH);
            Rect::from_min_max(pos2(middle - half, top), pos2(middle + half, bottom + s.len(PLAN_DROP)))
        }
        _ => Rect::NOTHING,
    };
    let margin = s.fixed(COMBO_INK_MARGIN);
    // The progress row too: a chain's runs past the tracker's column.
    let track = combo.as_ref().and_then(|p| p.track);
    let ink = [head, track, cooldowns, plan, why]
        .into_iter()
        .flatten()
        .fold(combo.as_ref().map_or(Rect::NOTHING, |p| p.ink), |ink, r| ink.union(r.expand(margin)));
    PickPlace { combo, head, cooldowns, plan, why, shade, ink }
}

/// The bottom of the tracker's last row.
fn rows_end(p: &ComboPlace) -> f32 {
    let rows = [p.track, p.condition, p.tip, p.destiny].into_iter().flatten();
    let rows = rows.chain(p.icons.iter().copied()).chain(p.names.iter().copied());
    rows.chain(p.rows.iter().flat_map(|r| r.icons.iter().copied()))
        .fold(p.title.bottom(), |y, r| y.max(r.bottom()))
}

/// The largest tracker at a pick (`Combo::at_pick`, compact): a ✦ title, a goal, the rank to hold
/// and `ITEMS` items. Its Destiny label isn't drawn in the compact.
static PICK_LARGEST: LazyLock<Combo> = LazyLock::new(|| {
    use augur_core::combo::{Progress, Track};
    use augur_core::overlay::Item;
    Combo {
        title: String::new(),
        star: true,
        track: Some(Track::Needs { picks: vec![], progress: Progress::Far }),
        condition: Some(String::new()),
        tip: None,
        items: (0..ITEMS as i64).map(|id| Item { id, name: String::new() }).collect(),
        rows: vec![],
        expanded: false,
        destiny: true,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    }
});

/// The largest pick block's place: `PICK_LARGEST` with a cooldowns row, four plan rows and four
/// why rows.
fn largest_pick(s: Scale, spot: Pos2, col: f32) -> PickPlace {
    stack_pick(Some(&PICK_LARGEST), spot, col, (1, PLAN_ROWS, true, WHY_ROWS), s)
}

/// The largest pick block at the size `s` carries (glanced here), its column's top-left at `spot`
/// (points) and the plan's column `col` wide: the tracker's title, progress, cooldowns, hold and
/// icons, four plan rows and four why rows. Its ink (outlines in, no shade) and its bounds (the
/// shade in). A block that keeps these clear keeps every pick block clear.
pub fn pick_largest(s: Scale, spot: Pos2, col: f32) -> (Rect, Rect) {
    let p = largest_pick(s, spot, col);
    (p.ink, p.ink.union(p.shade))
}

#[cfg(test)]
#[path = "place_today.rs"]
mod today;

#[cfg(test)]
#[path = "place_pick.rs"]
mod pick;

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
            leads: vec![],
            destiny_ids: vec![],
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

    /// A path row of `ids`, the one in 4th place built 4th.
    fn path_row(ids: &[i64], lift: Option<i16>) -> augur_core::builds::PathRow {
        use augur_core::builds::{PathRow, RowItem};
        use augur_core::overlay::Item;
        let items = (ids.iter().enumerate())
            .map(|(k, id)| RowItem { item: Item { id: *id, name: String::new() }, fourth: k == 3 });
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
    fn the_4th_keeps_its_wider_gap_wherever_it_sits_and_nothing_else_gets_one() {
        let mut c = ashe(true);
        let mut bought = path_row(&[3031, 2523], Some(34));
        bought.items[1].fourth = true;
        c.rows = vec![bought, path_row(&[3085, 3031], Some(25))];
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let gap = |r: &RowPlace| r.icons[1].left() - r.icons[0].right();
        assert!((gap(&p.rows[0]) - COMBO_ROW_FOURTH_GAP).abs() < 1e-3, "the 4th, 2nd now");
        assert!((gap(&p.rows[1]) - COMBO_ROW_ICON_GAP).abs() < 1e-3, "two path items");
    }

    #[test]
    fn an_unmarked_4th_place_keeps_the_narrow_gap() {
        // A Start row with a held copy gone: its built-4th item is 3rd now, and another is 4th.
        let mut c = ashe(true);
        let mut row = path_row(&[1042, 1036, 2022, 1052], Some(34));
        (row.items[2].fourth, row.items[3].fourth) = (true, false);
        c.rows = vec![row];
        let p = combo(&c, 0, Scale::new(1080, 1.0));
        let gap = |k: usize| p.rows[0].icons[k].left() - p.rows[0].icons[k - 1].right();
        assert!((gap(2) - COMBO_ROW_FOURTH_GAP).abs() < 1e-3, "the marked item, 3rd now");
        assert!((gap(3) - COMBO_ROW_ICON_GAP).abs() < 1e-3, "4th in the row, unmarked");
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

    /// Every shape of tracker the tests know: compact, expanded, with a tip, Destiny, path rows.
    fn every_combo() -> Vec<Combo> {
        let mut all = vec![ashe(false), ashe(true), ashe_paths()];
        let mut tip = ashe(true);
        tip.tip = Some("Grow huge; with AP, Q reaches from far".into());
        let mut destiny = tip.clone();
        destiny.destiny = true;
        let mut paths = ashe_paths();
        (paths.tip, paths.destiny) = (Some("A tip".into()), true);
        let mut bare = ashe(false);
        (bare.track, bare.condition, bare.items) = (None, None, vec![]);
        all.extend([tip, destiny, paths, bare]);
        all
    }

    #[test]
    fn at_today_s_sizes_and_spot_every_place_is_today_s_to_the_bit() {
        let screens = SCREENS.into_iter().chain([(1920, 1200), (1440, 1080), (1280, 720), (1366, 768)]);
        for (w, h) in screens {
            for ppp in [1.0, 1.25, 1.5, 2.0] {
                let (s, sized) = (Scale::new(h, ppp), Scale::new(h, ppp).sized(100));
                assert_eq!(sized, s, "sized(100) is today's scale");
                for layout in [Layout::Three, Layout::Four] {
                    let f = frames(w, h, layout);
                    for frame in &f {
                        assert_eq!(card(*frame, sized), today::card(*frame, s), "{w}x{h} @{ppp}");
                    }
                    for n in [1, 2] {
                        assert_eq!(lines(row(&f), n, sized), today::lines(row(&f), n, s), "{w}x{h} @{ppp}");
                    }
                }
                for c in every_combo() {
                    for tip in [0, 1, 2] {
                        assert_eq!(combo(&c, tip, sized), today::combo(&c, tip, s), "{w}x{h} @{ppp}");
                        assert_eq!(combo_at(&c, tip, sized, None), today::combo(&c, tip, s));
                    }
                    assert_eq!(combo_bounds(&c, sized), today::combo_bounds(&c, s));
                }
            }
        }
    }

    #[test]
    fn a_part_s_lengths_follow_its_size_and_its_outlines_don_t() {
        let s = Scale::new(1440, 1.5).sized(65);
        let u = 1440.0 / 1080.0 / 1.5;
        assert!(near(s.len(100.0), 65.0 * u) && near(s.fixed(100.0), 100.0 * u));
        assert_eq!(Scale::new(1080, 1.0).sized(145).part, 1.45);
    }

    #[test]
    fn no_text_goes_under_ten_pixels_and_its_row_keeps_its_ratio() {
        let s = Scale::new(1080, 1.0);
        assert_eq!(s.sized(65).text(16.0), 16.0 * 0.65, "10.4 isn't floored");
        assert_eq!(s.sized(65).text(14.0), 10.0, "9.1 is");
        assert_eq!(s.sized(75).text(13.0), 10.0);
        assert_eq!(s.sized(75).text(12.0), 10.0);
        assert_eq!(s.sized(85).text(12.0), 12.0 * 0.85);
        assert!(near(s.sized(75).row(15.0, 12.0), 12.5), "Destiny's row: 15 to 12, at 10");
        assert!(near(s.sized(75).row(17.0, 13.0), 170.0 / 13.0));
        assert_eq!(s.sized(75).row(20.0, 16.0), 15.0, "12 px isn't floored: its row just scales");
        assert_eq!(Scale::new(2160, 1.0).sized(65).text(14.0), 20.0, "the floor is at 1080p");
    }

    #[test]
    fn the_card_marks_shrink_about_the_frame_s_bottom_left_and_the_scrim_keeps_the_card_width() {
        for (w, h) in SCREENS {
            let u = h as f32 / 1080.0;
            for f in frames(w, h, Layout::Three) {
                let (left, bottom) = (f.x as f32, (f.y + f.h) as f32);
                let today = card(f, Scale::new(h, 1.0));
                let m = card(f, Scale::new(h, 1.0).sized(65));
                let k = 0.65;
                assert!(
                    near(m.grade.x - left, 67.0 * u * k) && near(bottom - m.grade.y, 64.0 * u * k),
                    "{w}x{h}"
                );
                assert!(near(m.rate.x - left, 112.0 * u * k) && near(bottom - m.rate.y, 42.0 * u * k));
                // Today's width (the frame's whole pixels less 128) times k: 110.5 px at 1080p. Not 170 × u × k:
                // the frame is whole pixels (398 at 1440p, not 397.33), so today's note box there is 227.33 px.
                assert!(
                    near(m.note.width(), today.note.width() * k) && near(m.note.height(), 42.0 * u * k),
                    "{:?}",
                    m.note
                );
                assert_eq!(
                    (m.scrim.left(), m.scrim.right(), m.scrim.bottom()),
                    (today.scrim.left(), today.scrim.right(), today.scrim.bottom())
                );
                assert!(near(bottom - m.scrim.top(), 111.0 * u * k), "only the scrim's top moves");
                assert!(near(m.corner, 8.0 * u * k));
                assert!(m.scrim.top() > today.scrim.top(), "nothing climbs toward the description");
            }
        }
    }

    #[test]
    fn the_lines_above_keep_their_bottom_and_shrink_upward() {
        for (w, h) in SCREENS {
            let u = h as f32 / 1080.0;
            let f = frames(w, h, Layout::Three);
            let today = lines(row(&f), 2, Scale::new(h, 1.0));
            let l = lines(row(&f), 2, Scale::new(h, 1.0).sized(65));
            let last = l.rows[1];
            assert!(near(last.0 + last.1, 151.0 * u), "{w}x{h}: 29 px above the cards, at any size");
            assert!(near(l.rows[0].1, LINE_ROWS[0] * u * 0.65) && near(l.rows[1].1, LINE_ROWS[1] * u * 0.65));
            assert!(near(l.shade.bottom(), 180.0 * u) && near(l.shade.height(), 112.0 * u * 0.65));
            assert_eq!((l.center, l.width), (today.center, today.width));
            assert!(l.rows[0].0 > today.rows[0].0, "they never come nearer a card or the title band");
        }
    }

    #[test]
    fn the_tracker_grows_from_its_spot_and_its_ink_margin_keeps_its_size() {
        for (w, h) in SCREENS {
            let u = h as f32 / 1080.0;
            let mut c = ashe(true);
            c.tip = Some("Grow huge; with AP, Q reaches from far".into());
            let today = combo(&c, 2, Scale::new(h, 1.0));
            let at = (1600, 300);
            let p = combo_at(&c, 2, Scale::new(h, 1.0).sized(145), Some(at));
            assert_eq!(p.title.min, pos2(1600.0, 300.0), "{w}x{h}: the column's top-left is the spot");
            assert!(
                near(p.title.width(), today.title.width() * 1.45)
                    && near(p.title.height(), today.title.height() * 1.45)
            );
            assert!(near(
                p.icons[3].bottom() - p.title.top(),
                (today.icons[3].bottom() - today.title.top()) * 1.45
            ));
            let inked = p
                .rule
                .unwrap()
                .union(Rect::from_min_max(p.title.min, pos2(p.title.right(), p.icons[3].bottom())));
            assert!(
                near(p.ink.left(), inked.left() - 5.0 * u) && near(p.ink.bottom(), inked.bottom() + 5.0 * u),
                "{:?}",
                p.ink
            );
            let bounds = combo_bounds_at(&c, Scale::new(h, 1.0).sized(145), Some(at));
            assert_eq!(bounds, p.ink.union(p.shade));
        }
    }

    #[test]
    fn a_moved_tracker_is_drawn_at_its_spot_in_points_at_any_windows_scale() {
        let c = ashe(true);
        for ppp in [1.0, 1.25, 1.5, 2.0] {
            let s = Scale::new(1080, ppp).sized(145);
            let p = combo_at(&c, 2, s, Some((1610, 300)));
            assert_eq!(p.title.min, pos2(1610.0 / ppp, 300.0 / ppp), "ppp {ppp}");
            assert_eq!(p.title.min, spot(s, Some((1610, 300))));
            // Today's spot follows the window's scale the same way.
            let today = combo_at(&c, 2, s, None);
            assert_eq!(today.title.min, pos2(34.0 / ppp, 360.0 / ppp), "ppp {ppp}");
        }
    }

    #[test]
    fn at_75_percent_the_floored_tracker_rows_keep_their_ratio() {
        let s = Scale::new(1080, 1.0).sized(75);
        let mut c = ashe(true);
        (c.tip, c.destiny) = (Some("A tip".into()), true);
        let p = combo(&c, 1, s);
        assert!(near(p.condition.unwrap().height(), 170.0 / 13.0), "a 13 px body line, floored at 10");
        assert!(near(p.tip.unwrap().height(), 170.0 / 13.0));
        assert!(near(p.destiny.unwrap().height(), 12.5));
        assert!(near(p.title.height(), 25.0 * 0.75) && near(p.icons[0].height(), 28.0 * 0.75), "not floored");
    }

    /// The whole cards of a three-card screen `w` × `h`.
    fn whole_cards(w: i32, h: i32) -> Vec<geometry::Rect> {
        geometry::click_areas(geometry::Rect { x: 0, y: 0, w, h }, Layout::Three)
    }

    /// Whether the tracker at `size` with its column at `at` is clear on a `w` × `h` screen, worked
    /// out from the shapes drawn there: the largest shape's masking rect with a pixel between it
    /// and every whole card, and its ink on the screen. Float rounding moves a shape's edge by far
    /// under 0.01 px from one spot to the next, and this allows that much: it checks whole pixels.
    fn clear_at(w: i32, h: i32, size: u32, at: (i32, i32)) -> bool {
        let s = Scale::new(h, 1.0).sized(size);
        let (ink, bounds) = largest(s, Some(at));
        let m = mask_rect(bounds.shrink(0.01), s, geometry::Rect { x: 0, y: 0, w, h });
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)).expand(0.01);
        let on = screen.contains_rect(ink);
        let off =
            |c: &geometry::Rect| m.x + m.w < c.x || c.x + c.w < m.x || m.y + m.h < c.y || c.y + c.h < m.y;
        on && whole_cards(w, h).iter().all(off)
    }

    /// The mask of the largest shape drawn at each spot `keep_clear` answers never overlaps a whole
    /// card: rounding at the drawn spot can take the kept pixel (touching is allowed), no more.
    #[test]
    fn the_mask_at_the_drawn_spot_never_overlaps_a_card() {
        let screens = [(1280, 720), (1920, 1080), (1366, 768), (2560, 1440), (2560, 1080), (3440, 1440)];
        for (w, h) in screens {
            let client = geometry::Rect { x: 0, y: 0, w, h };
            for size in (75..=145).step_by(5) {
                let s = Scale::new(h, 1.0).sized(size);
                for want in [(0, 0), (34, 360), (w / 2, h / 2), (w - 300, 200), (w, h), (w / 3, h - 100)] {
                    let c = keep_clear(w, h, size, want);
                    if !c.clear {
                        continue;
                    }
                    let m = mask_rect(largest(s, Some(c.at)).1, s, client);
                    for card in whole_cards(w, h) {
                        let apart = m.x + m.w <= card.x
                            || card.x + card.w <= m.x
                            || m.y + m.h <= card.y
                            || card.y + card.h <= m.y;
                        assert!(apart, "{w}x{h} at {size} % from {want:?}: {m:?} over {card:?}");
                    }
                }
            }
        }
    }

    /// The runs of whole numbers in `0..=end` that `keep` keeps, as (first, last).
    fn runs(end: i32, keep: impl Fn(i32) -> bool) -> Vec<(i32, i32)> {
        let mut out: Vec<(i32, i32)> = Vec::new();
        for v in (0..=end).filter(|v| keep(*v)) {
            match out.last_mut() {
                Some(run) if run.1 + 1 == v => run.1 = v,
                _ => out.push((v, v)),
            }
        }
        out
    }

    /// 16:9 at 720p, 1080p, 1440p and 4K.
    const WIDE: [(i32, i32); 4] = [(1280, 720), (1920, 1080), (2560, 1440), (3840, 2160)];

    #[test]
    fn the_mask_is_the_rect_grown_by_the_margin_out_to_whole_pixels_at_any_size() {
        let r = Rect::from_min_max(pos2(10.2, 20.7), pos2(30.1, 40.0));
        let at = geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        // 10.2 - 16 to 30.1 + 16 across, out to -6 and 47; 20.7 - 16 to 40 + 16 down, out to 4 and 56.
        let want = geometry::Rect { x: 100 - 6, y: 50 + 4, w: 53, h: 52 };
        for size in [65, 75, 100, 145] {
            assert_eq!(
                mask_rect(r, Scale::new(1080, 1.0).sized(size), at),
                want,
                "{size}: the margin keeps its size"
            );
        }
        // 1440p: the margin is 21.3 px, so -11.1 to 51.4 across, out to -12 and 52.
        let m = mask_rect(r, Scale::new(1440, 1.0), at);
        assert_eq!((m.x, m.w), (100 - 12, 64), "{m:?}");
    }

    /// The Start's shapes: its two starting rows, the second the popular one, four items at most; one
    /// set of three items, counted; Weapon of Destiny's part alone, with its label; its two items, each
    /// with its part; its two items sharing one part.
    fn starts() -> Vec<Combo> {
        let mut start = ashe(true);
        (start.title, start.track, start.condition) = ("Start".into(), None, None);
        let mut two = Combo { items: vec![], ..start.clone() };
        two.rows = vec![path_row(&[1036, 3177], Some(28)), path_row(&[1042, 1042, 1036, 3177], Some(-327))];
        two.rows[1].popular = true;
        let one = Combo { items: start.items[..3].to_vec(), counts: vec![2, 1, 2], ..start.clone() };
        let destiny = Combo { items: start.items[..1].to_vec(), destiny: true, ..start.clone() };
        vec![two, one, destiny, two_leads(&start, [0, 1]), two_leads(&start, [0, 0])]
    }

    /// `start` as Weapon of Destiny's Start: two items (Stormsurge, Rabadon's Deathcap), each from the
    /// part `parts` names, of its first two items.
    fn two_leads(start: &Combo, parts: [usize; 2]) -> Combo {
        use augur_core::combo::Lead;
        use augur_core::overlay::Item;
        let n = parts[1] + 1;
        let lead = |id, name: &str, rate, part| Lead {
            item: Item { id, name: name.into() },
            rate: Some(rate),
            part,
        };
        Combo {
            items: start.items[..n].to_vec(),
            counts: vec![1; n],
            destiny: true,
            leads: vec![
                lead(4646, "Stormsurge", 5290, parts[0]),
                lead(3089, "Rabadon's Deathcap", 5140, parts[1]),
            ],
            ..start.clone()
        }
    }

    #[test]
    fn with_destiny_items_the_start_lays_each_item_then_its_part_a_size_down_at_the_name_column() {
        let mut start = ashe(true);
        (start.title, start.track, start.condition) = ("Start".into(), None, None);
        for (w, h) in SCREENS {
            for (size, ppp) in [(75, 1.0), (100, 1.0), (100, 1.5), (145, 1.0)] {
                let s = Scale::new(h, ppp).sized(size);
                let at = format!("{w}x{h} {size} {ppp}");
                let p = combo(&two_leads(&start, [0, 1]), 0, s);
                let (icon, part, gap) = (s.len(COMBO_ICON), s.len(22.0), s.len(6.0));
                assert_eq!((p.leads.len(), p.icons.len(), p.names.len(), p.destiny), (2, 2, 2, None), "{at}");
                let inset = p.title.left() + s.len(COMBO_INSET);
                for l in &p.leads {
                    assert!(
                        near(l.icon.left(), inset)
                            && near(l.icon.width(), icon)
                            && near(l.icon.height(), icon),
                        "{at}"
                    );
                    assert!(
                        near(l.name.left(), l.icon.right() + s.len(COMBO_NAME_GAP))
                            && near(l.name.top(), l.icon.top()),
                        "{at}"
                    );
                    assert!(near(l.name.right(), p.title.right()) && near(l.name.height(), icon), "{at}");
                }
                for (k, (pic, name)) in p.icons.iter().zip(&p.names).enumerate() {
                    assert!(near(pic.width(), part) && near(pic.height(), part), "{at}");
                    assert!(near(pic.left(), p.leads[k].name.left()), "{at}: at the name column");
                    assert!(
                        near(name.left(), pic.right() + gap) && near(name.right(), p.title.right()),
                        "{at}"
                    );
                    assert!(near(name.center().y, pic.center().y) && near(name.height(), icon), "{at}");
                }
                // Item 1, its part, item 2, its part: rows a row and a gap apart.
                let row = icon + s.len(COMBO_GAPS[2]);
                let tops = [p.leads[0].icon.top(), p.names[0].top(), p.leads[1].icon.top(), p.names[1].top()];
                assert!(tops.windows(2).all(|t| near(t[1] - t[0], row)), "{at}: {tops:?}");
                assert!(near(tops[0], p.title.bottom() + s.len(COMBO_GAPS[2])), "{at}");
                for r in p.leads.iter().flat_map(|l| [l.icon, l.name]).chain(p.icons.iter().copied()) {
                    assert!(p.ink.contains_rect(r), "{at}: {r:?} outside {:?}", p.ink);
                }
                // A part both share: after both items.
                let p = combo(&two_leads(&start, [0, 0]), 0, s);
                assert_eq!((p.leads.len(), p.icons.len()), (2, 1), "{at}");
                assert!(near(p.leads[1].icon.top() - p.leads[0].icon.top(), row), "{at}");
                assert!(near(p.names[0].top() - p.leads[1].icon.top(), row), "{at}");
            }
        }
    }

    #[test]
    fn the_largest_shape_holds_every_tracker_at_every_size_and_spot() {
        for (w, h) in SCREENS {
            // At 1 and at 1.5 window pixels per point (Windows' 150 %).
            for (size, ppp) in (75..=145).step_by(5).flat_map(|z| [(z, 1.0), (z, 1.5)]) {
                let s = Scale::new(h, ppp).sized(size);
                for at in [None, Some((0, 0)), Some((w / 2, h / 3))] {
                    let (ink, bounds) = largest(s, at);
                    for c in every_combo().into_iter().chain(starts()) {
                        for tip in [0, 1, 2] {
                            let p = combo_at(&c, tip, s, at);
                            assert!(
                                ink.expand(0.01).contains_rect(p.ink)
                                    && bounds.expand(0.01).contains_rect(p.ink.union(p.shade)),
                                "{w}x{h} {size}"
                            );
                        }
                        assert!(bounds.expand(0.01).contains_rect(combo_bounds_at(&c, s, at)));
                    }
                }
            }
        }
        // Its left is the "or" box's, 22 px left of the column; its foot the four-item block's, 251 px
        // down; each with the 5 px ink margin, at 1080p.
        let (ink, bounds) = largest(Scale::new(1080, 1.0), Some((100, 100)));
        assert_eq!((ink.left(), ink.top(), ink.right(), ink.bottom()), (100.0 - 27.0, 95.0, 345.0, 356.0));
        assert_eq!(
            (bounds.left(), bounds.top(), bounds.right(), bounds.bottom()),
            (-5.0, 37.0, 359.0, 414.0)
        );
    }

    #[test]
    fn at_16_9_a_spot_clears_the_cards_up_to_145_percent_and_none_at_150() {
        // The cap on the tracker's size. A change to its shape that moves it fails here. With the
        // common laptop clients too (1366 × 768, 1600 × 900).
        for (w, h) in WIDE.into_iter().chain([(1366, 768), (1600, 900), (1024, 576), (1152, 648)]) {
            for size in (75..=145).step_by(5) {
                let c = keep_clear(w, h, size, (0, 0));
                assert!(c.clear && clear_at(w, h, size, c.at), "{w}x{h} at {size} %: {c:?}");
            }
            assert!(!keep_clear(w, h, 150, (0, 0)).clear, "{w}x{h} at 150 %");
        }
    }

    #[test]
    fn at_1080p_the_free_areas_are_left_right_and_below_the_cards_then_left_only() {
        // Left and right of the cards at T 400; below them, over the chat, at L 900.
        type Runs = &'static [(i32, i32)];
        let cases: [(u32, Runs, Runs); 10] = [
            (100, &[(27, 156), (1610, 1675)], &[(787, 824)]),
            (105, &[(29, 143), (1616, 1663)], &[(791, 811)]),
            (110, &[(30, 130), (1621, 1651)], &[(794, 798)]),
            (115, &[(31, 117), (1626, 1639)], &[]),
            (120, &[(32, 104)], &[]),
            (125, &[(33, 91)], &[]),
            (130, &[(34, 78)], &[]),
            (140, &[(36, 52)], &[]),
            (145, &[(37, 39)], &[]),
            (150, &[], &[]),
        ];
        for (size, across, down) in cases {
            assert_eq!(runs(1920, |l| clear_at(1920, 1080, size, (l, 400))), across, "{size} %: across");
            assert_eq!(runs(1080, |t| clear_at(1920, 1080, size, (900, t))), down, "{size} %: down");
        }
    }

    #[test]
    fn a_spot_on_a_card_goes_to_the_nearest_clear_one_and_a_clear_one_stays() {
        let at = |want| keep_clear(1920, 1080, 100, want);
        assert_eq!(at((60, 400)), Clear { at: (60, 400), clear: true }, "clear: it stays");
        assert_eq!(at((157, 400)), Clear { at: (156, 400), clear: true }, "a drag stops at the edge");
        assert_eq!(at((1609, 400)), Clear { at: (1610, 400), clear: true });
        assert_eq!(at((800, 400)), Clear { at: (800, 787), clear: true }, "below is nearer than left");
        assert_eq!(at((300, 300)), Clear { at: (156, 300), clear: true }, "left is nearer than below");
        assert_eq!(at((0, 0)), Clear { at: (27, 5), clear: true }, "the ink comes onto the screen");
        assert_eq!(at((1920, 1080)), Clear { at: (1675, 824), clear: true });
        // 145 %: the left strip is all there is.
        assert_eq!(keep_clear(1920, 1080, 145, (1700, 300)), Clear { at: (39, 300), clear: true });
    }

    #[test]
    fn on_16_10_and_4_3_a_spot_stays_on_the_screen_and_clears_the_cards_up_to_110_percent() {
        for (w, h) in [(1920, 1200), (1440, 1080)] {
            for size in [75, 100, 110, 125, 145] {
                for want in [(0, 0), (34, 400), (w / 2, h / 2), (w, h), (w - 300, 200)] {
                    let c = keep_clear(w, h, size, want);
                    assert_eq!(c.clear, size <= 110, "{w}x{h} at {size} % from {want:?}");
                    assert_eq!(c.clear, clear_at(w, h, size, c.at), "{w}x{h} at {size} %");
                    let (ink, _) = largest(Scale::new(h, 1.0).sized(size), Some(c.at));
                    let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)).expand(0.01);
                    assert!(screen.contains_rect(ink), "{w}x{h} at {size} %: {ink:?} on the screen");
                }
            }
        }
        // 4:3 at 110 %: below the cards only.
        let c = keep_clear(1440, 1080, 110, (34, 400));
        assert!(c.at.1 > 707, "{c:?}");
    }

    #[test]
    fn the_size_drawn_is_the_largest_that_fits_and_never_under_100() {
        for (w, h) in [(1920, 1200), (1440, 1080)] {
            assert_eq!(fitting_size(w, h, 130), 110, "{w}x{h}");
            assert_eq!(fitting_size(w, h, 145), 110, "{w}x{h}");
        }
        for (w, h) in
            WIDE.into_iter().chain([(1366, 768), (1600, 900), (2560, 1080), (3440, 1440), (5120, 1440)])
        {
            assert_eq!(fitting_size(w, h, 145), 145, "{w}x{h}");
            assert_eq!(fitting_size(w, h, 200), 145, "over the range: its top");
        }
        for (w, h) in WIDE.into_iter().chain([(1920, 1200), (1440, 1080), (1024, 1024), (260, 1080)]) {
            for size in [75, 90, 100] {
                assert_eq!(fitting_size(w, h, size), size, "{w}x{h}: 100 % or less is never changed");
            }
        }
        // Below the cards is clear at 100 % wherever the ink fits across: only a sliver of a screen
        // has no clear spot at 100 %. It's drawn at 100 %, as near the screen as it can be.
        assert!(!keep_clear(260, 1080, 100, (0, 0)).clear);
        assert_eq!(fitting_size(260, 1080, 145), 100);
    }

    #[test]
    fn today_s_spot_at_100_percent_is_never_moved_on_any_screen() {
        let screens =
            SCREENS.into_iter().chain(WIDE).chain([(1920, 1200), (1440, 1080), (1366, 768), (260, 1080)]);
        for (w, h) in screens {
            for card_look in augur_core::settings::CardLook::ALL {
                let choice = Choice { card_look, card_size: 70, ..Choice::default() };
                let look = look_for(w, h, &choice);
                assert_eq!((look.tracker, look.tracker_at), (100, None), "{w}x{h}");
                assert_eq!((look.cards, look.card_look), (70, card_look));
            }
            assert_eq!(look_for(w, h, &Choice::default()), Look::default(), "{w}x{h}");
        }
        // On 4:3 it keeps today's overlap with the left card.
        let s = Scale::new(1080, 1.0);
        assert!(!clear_at(1440, 1080, 100, (s.fixed(COMBO_LEFT) as i32, s.fixed(COMBO_TOP) as i32)));
    }

    #[test]
    fn at_16_9_today_s_spot_at_any_other_size_is_clear_and_nudged_on_from_135_percent() {
        for (w, h) in WIDE {
            for size in (75..=145).step_by(5).filter(|s| *s != 100) {
                let look = look_for(w, h, &Choice { tracker_size: size, ..Choice::default() });
                let at = look.tracker_at.expect("kept clear like a moved spot");
                assert!(clear_at(w, h, size, at), "{w}x{h} at {size} %: {at:?}");
            }
        }
        let at = |size| look_for(1920, 1080, &Choice { tracker_size: size, ..Choice::default() }).tracker_at;
        assert_eq!(at(130), Some((34, 360)), "as today's, in whole pixels");
        assert_eq!(at(135), Some((35, 360)), "the \"or\" box's empty end comes onto the screen");
        assert_eq!(at(145), Some((37, 360)), "by 3 px at most");
    }

    #[test]
    fn a_moved_spot_is_its_fractions_of_the_client_kept_clear() {
        let choice = Choice { tracker_at: Some([0.836, 0.22]), ..Choice::default() };
        assert_eq!(
            look_for(1920, 1080, &choice).tracker_at,
            Some((1610, 238)),
            "1605 is too near the right card"
        );
        let choice = Choice { tracker_at: Some([0.02, 0.4]), ..Choice::default() };
        assert_eq!(look_for(2560, 1440, &choice).tracker_at, Some((51, 576)));
        let choice = Choice { tracker_at: Some([0.5, 0.75]), tracker_size: 130, ..Choice::default() };
        let look = look_for(1440, 1080, &choice);
        assert_eq!(look.tracker, 110, "4:3: drawn at the size that fits");
        assert!(clear_at(1440, 1080, 110, look.tracker_at.unwrap()));
    }

    #[test]
    fn a_spot_saved_on_a_bigger_screen_is_drawn_on_a_smaller_one_on_it_and_clear() {
        // Moved to the far bottom-right on a 2560x1440 screen at 145 %, then the game on smaller ones.
        let choice = Choice { tracker_size: 145, tracker_at: Some([0.98, 0.98]), ..Choice::default() };
        for (w, h) in [(1366, 768), (1280, 720), (1024, 768)] {
            let look = look_for(w, h, &choice);
            let at = look.tracker_at.expect("a moved spot");
            assert!(clear_at(w, h, look.tracker, at), "{w}x{h}: {at:?} at {} %", look.tracker);
        }
    }

    #[test]
    fn keep_clear_never_panics_and_answers_on_the_screen() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        for _ in 0..20_000 {
            let (w, h) = (next(8_000) as i32 - 100, next(5_000) as i32 - 100);
            let size = next(320) as u32;
            let want = (next(40_000) as i32 - 20_000, next(40_000) as i32 - 20_000);
            let c = keep_clear(w, h, size, want);
            let s = Scale::new(h, 1.0).sized(size);
            // Some whole-pixel spot keeps the ink on this screen.
            let (ink, _) = largest(s, Some((0, 0)));
            let fits = (-ink.min.x).ceil() <= (w as f32 - ink.max.x).floor()
                && (-ink.min.y).ceil() <= (h as f32 - ink.max.y).floor();
            if fits {
                let (ink, _) = largest(s, Some(c.at));
                let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)).expand(0.01);
                assert!(screen.contains_rect(ink), "{w}x{h} at {size} % from {want:?}: {c:?}");
            }
            if c.clear {
                assert!(clear_at(w, h, size, c.at), "{w}x{h} at {size} %: {c:?}");
            }
        }
        // A hand-made choice out of range still gives a look in range, on any screen.
        for _ in 0..2_000 {
            let (w, h) = (next(8_000) as i32 - 100, next(5_000) as i32 - 100);
            let choice =
                Choice { tracker_size: next(320) as u32, card_size: next(320) as u32, ..Choice::default() };
            let look = look_for(w, h, &choice);
            assert!((CARD_SIZES.0..=CARD_SIZES.1).contains(&look.cards), "{w}x{h} {choice:?}: {look:?}");
            assert!(
                (TRACKER_SIZES.0..=TRACKER_SIZES.1).contains(&look.tracker),
                "{w}x{h} {choice:?}: {look:?}"
            );
        }
        for (w, h) in [(0, 0), (1, 1), (-5, -5), (i32::MAX, i32::MAX), (i32::MIN, 1080)] {
            for want in [(0, 0), (i32::MIN, i32::MAX), (i32::MAX, i32::MIN)] {
                let _ = keep_clear(w, h, 145, want);
                let _ = fitting_size(w, h, 145);
                let _ = look_for(
                    w,
                    h,
                    &Choice { tracker_size: 145, tracker_at: Some([0.5, 0.5]), ..Choice::default() },
                );
            }
        }
    }
}
