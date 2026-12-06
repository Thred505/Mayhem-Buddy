//! Where the overlay's marks go. Every length here is measured at 1080 pixels high, from the
//! design mocks, and scales with the game's height; positions come out in the overlay window's
//! points, from the client area's top-left corner. Pure: nothing here draws.
//!
//! The card marks sit in the card's lower strip, measured from the frame's left and bottom edges
//! (the frame's top isn't measured in game; the strip above the reroll button is what counts).
//! The mock cards have a 2 px border, and the marks sit inside it. Two marks differ from the mocks:
//! the notes sit 12 px higher, and the win rate goes at the grade's foot. Both came with the win rates.

use augur_core::combo::Combo;
use augur_core::geometry;
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// The bottom of the reroll buttons under the cards, at 1080p. From the mocks: confirm in game.
pub const REROLL_BOTTOM: f32 = 741.0;
/// The first line under the cards starts this far below the reroll buttons.
pub const UNDER_GAP: f32 = 29.0;
/// The line boxes of the two lines under the cards: 26 and 24 px type at line height 1.15.
pub const UNDER_ROWS: [f32; 2] = [26.0 * 1.15, 24.0 * 1.15];
/// A note's line box: 23 px type at line height 1.05.
pub const NOTE_ROW: f32 = 23.0 * 1.05;
/// The win rate's type size and line box, at 1080p: about 40 % of the 76 px grade.
pub const RATE_SIZE: f32 = 28.0;
/// The panel while dead: its left edge and its title's top.
pub const DEAD_LEFT: f32 = 34.0;
pub const DEAD_TOP: f32 = 300.0;
/// The panel's line boxes: the title (26 px) and the goal (23 px) at line height 1.1, and an item
/// name (23 px) at line height 1.
pub const DEAD_ROWS: [f32; 2] = [26.0 * 1.1, 23.0 * 1.1];
pub const ITEM_ROW: f32 = 23.0;
pub const ICON: f32 = 48.0;
/// The widest any of the panel's lines gets before it's cut with "…".
pub const DEAD_WIDTH: f32 = 320.0;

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
    /// The center of the grade's 70 × 76 cell. The letter turns −3° about it.
    pub grade: Pos2,
    /// The top-left of the pen stroke's 80 × 18 box.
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
    let mark = bottom - 100.0 * u;
    CardMarks {
        scrim: Rect::from_min_max(
            s.at(left + 4.0 * u, bottom - 111.0 * u),
            s.at(right - 4.0 * u, bottom - 4.0 * u),
        ),
        corner: s.len(8.0),
        grade: s.at(left + 67.0 * u, mark + 36.0 * u),
        stroke: s.at(left + 30.0 * u, mark + 70.0 * u),
        rate: s.at(left + 112.0 * u, mark + 60.0 * u),
        note: Rect::from_min_max(
            s.at(left + 110.0 * u, mark + 6.0 * u),
            s.at(right - 18.0 * u, mark + (6.0 + 2.0 * NOTE_ROW) * u),
        ),
    }
}

/// The lines under the cards.
#[derive(Clone, Debug, PartialEq)]
pub struct UnderLines {
    /// The middle of the card row.
    pub center: f32,
    /// From the first card's left edge to the last card's right edge.
    pub width: f32,
    /// Each line's box top and height.
    pub rows: Vec<(f32, f32)>,
    /// The edgeless shade behind them.
    pub shade: Rect,
}

/// `lines` lines (one or two) under the card row `row` (client pixels).
pub fn under(row: geometry::Rect, lines: usize, s: Scale) -> UnderLines {
    let (left, right) = (row.x as f32, (row.x + row.w) as f32);
    let mut top = s.len(REROLL_BOTTOM + UNDER_GAP);
    let rows: Vec<(f32, f32)> = UNDER_ROWS[..lines.clamp(1, 2)]
        .iter()
        .map(|h| {
            let row = (top, s.len(*h));
            top += row.1;
            row
        })
        .collect();
    let first = rows[0].0;
    let center = (left + right) / 2.0 / s.ppp;
    let width = (right - left) / s.ppp;
    let shade =
        Rect::from_center_size(pos2(center, (first + top) / 2.0), vec2(width + s.len(86.0), s.len(112.0)));
    UnderLines { center, width, rows, shade }
}

/// One item row of the panel while dead.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemRow {
    pub icon: Rect,
    /// The name's line box, centered on the icon.
    pub name: Rect,
}

/// The panel while dead, in a column at the left edge.
#[derive(Clone, Debug, PartialEq)]
pub struct DeadColumn {
    pub title: Rect,
    /// One line box per goal row, top to bottom; none without a goal.
    pub goal: Vec<Rect>,
    pub items: Vec<ItemRow>,
    pub shade: Rect,
}

/// The panel with its title, `goal_rows` goal rows, and `items` item rows (three at most).
pub fn dead(goal_rows: usize, items: usize, s: Scale) -> DeadColumn {
    let left = s.len(DEAD_LEFT);
    let line = |top: f32, h: f32, inset: f32| {
        Rect::from_min_size(pos2(left + inset, top), vec2(s.len(DEAD_WIDTH) - inset, h))
    };
    let title = line(s.len(DEAD_TOP), s.len(DEAD_ROWS[0]), 0.0);
    let mut y = title.bottom();
    if goal_rows > 0 {
        y += s.len(2.0);
    }
    let goal: Vec<Rect> = (0..goal_rows)
        .map(|_| {
            let r = line(y, s.len(DEAD_ROWS[1]), 0.0);
            y = r.bottom();
            r
        })
        .collect();
    let items: Vec<ItemRow> = (0..items.min(3))
        .map(|_| {
            let icon = Rect::from_min_size(pos2(left, y + s.len(14.0)), Vec2::splat(s.len(ICON)));
            let name_top = icon.center().y - s.len(ITEM_ROW) / 2.0;
            y = icon.bottom();
            ItemRow { icon, name: line(name_top, s.len(ITEM_ROW), s.len(ICON + 14.0)) }
        })
        .collect();
    let shade =
        Rect::from_center_size(pos2(s.len(174.0), (title.top() + y) / 2.0), vec2(s.len(400.0), s.len(330.0)));
    DeadColumn { title, goal, items, shade }
}

/// The tracker's text column at placement A: its left edge, its top and its width.
pub const COMBO_LEFT: f32 = 34.0;
pub const COMBO_TOP: f32 = 300.0;
pub const COMBO_WIDTH: f32 = 330.0;
/// The tracker's rows: the title (Caveat Brush 28 px), the progress line (its number 23 px) and a
/// body line (18 px: the condition, each line of the tip).
pub const COMBO_TITLE: f32 = 36.0;
pub const COMBO_TRACK: f32 = 28.0;
pub const COMBO_LINE: f32 = 24.0;
/// The tracker's item icons in both sizes, and the other build's.
pub const COMBO_ICON: f32 = 40.0;
pub const COMBO_ALT_ICON: f32 = 32.0;
/// Space above the condition, the compact icon row, each expanded item row and the other row.
const COMBO_GAPS: [f32; 4] = [2.0, 10.0, 8.0, 16.0];
/// The icons and the other row sit 2 px inside the column; icons 8 px apart in the compact row; a
/// name 12 px after its icon.
const COMBO_INSET: f32 = 2.0;
const COMBO_ICON_GAP: f32 = 8.0;
const COMBO_NAME_GAP: f32 = 12.0;
/// The condition's margin rule: a 12 × 24 box, 17 px left of the column.
const COMBO_RULE: (f32, f32, f32) = (17.0, 12.0, 24.0);
/// The shade: an ellipse centered 110 px into the column and on the block, 260 px across, and
/// 90 px taller than the block on each side.
const COMBO_SHADE: (f32, f32, f32) = (110.0, 260.0, 90.0);
/// The outlines reach this far past a mark: the drop's 3 px under the brush, plus its outline.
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
    /// Expanded with another build: its row, the "or AD:" label at its left, then the icons.
    pub other: Option<Rect>,
    /// The ellipse the shade fills.
    pub shade: Rect,
    /// Everything inked, outlines and drops included (not the shade).
    pub ink: Rect,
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
    let (mut icons, mut names, mut other) = (Vec::new(), Vec::new(), None);
    if c.expanded {
        for _ in &c.items {
            let r = next(COMBO_ICON, COMBO_GAPS[2]);
            let icon = Rect::from_min_size(pos2(inset, r.top()), Vec2::splat(s.len(COMBO_ICON)));
            names.push(Rect::from_min_max(pos2(icon.right() + s.len(COMBO_NAME_GAP), r.top()), r.max));
            icons.push(icon);
        }
        other = c.other.is_some().then(|| {
            let r = next(COMBO_ALT_ICON, COMBO_GAPS[3]);
            Rect::from_min_max(pos2(inset, r.top()), r.max)
        });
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
    ComboPlace {
        title,
        track,
        condition,
        rule,
        tip,
        icons,
        names,
        other,
        shade,
        ink: ink.expand(s.len(COMBO_INK_MARGIN)),
    }
}

/// Everything the tracker `combo` changes on screen, its shade included, for masking it out of
/// captures: the bounds with a two-line tip, never smaller than what's drawn.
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
        assert_eq!(m.rate, pos2(923.0, 651.0));
        assert!(near(m.note.width(), 170.0) && near(m.note.height(), 48.3), "{:?}", m.note);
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
                    let rate = Rect::from_min_size(m.rate, vec2(80.0 * u, RATE_SIZE * u));
                    assert!(m.scrim.contains_rect(rate), "{w}x{h} {layout:?}: the number stays in the strip");
                    assert!(
                        rate.top() >= m.note.bottom() && rate.left() >= m.stroke.x + 80.0 * u,
                        "clear of the note and the stroke"
                    );
                    // Nothing reaches above the strip: the scrim's top is the highest mark.
                    assert!(m.note.top() > m.scrim.top() && m.grade.y - 38.0 * u > m.scrim.top());
                }
            }
        }
    }

    #[test]
    fn the_lines_under_span_the_cards_below_the_reroll_buttons() {
        let s = Scale::new(1080, 1.0);
        let u = under(row(&frames(1920, 1080, Layout::Three)), 2, s);
        assert_eq!((u.center, u.width), (960.0, 1034.0));
        assert!(near(u.rows[0].0, 770.0) && near(u.rows[0].1, 29.9) && near(u.rows[1].0, 799.9));
        assert!(near(u.shade.width(), 1120.0) && near(u.shade.height(), 112.0));
        assert!(near(u.shade.center().y, 770.0 + (29.9 + 27.6) / 2.0));
        let one = under(row(&frames(1920, 1080, Layout::Three)), 1, s);
        assert_eq!(one.rows.len(), 1);
        assert!(near(one.shade.center().y, 770.0 + 29.9 / 2.0), "the shade centers on what's there");
        let four = under(row(&frames(1920, 1080, Layout::Four)), 2, s);
        assert_eq!((four.center, four.width), (960.0, 1402.0));
    }

    #[test]
    fn the_lines_under_scale_with_the_height_and_center_on_wide_screens() {
        for (w, h) in SCREENS {
            let s = Scale::new(h, 1.0);
            let u = h as f32 / 1080.0;
            for layout in [Layout::Three, Layout::Four] {
                let f = frames(w, h, layout);
                let lines = under(row(&f), 2, s);
                assert!(near(lines.rows[0].0, 770.0 * u), "{w}x{h}");
                assert!((lines.center - w as f32 / 2.0).abs() <= 1.0, "{w}x{h}: {}", lines.center);
                let span = (f[f.len() - 1].x + f[f.len() - 1].w - f[0].x) as f32;
                assert_eq!(lines.width, span);
                // Below every card, with the reroll buttons' 50 px between.
                assert!(f.iter().all(|c| ((c.y + c.h) as f32) < lines.rows[0].0 - 70.0 * u));
            }
        }
    }

    #[test]
    fn the_dead_panel_sits_at_the_left_edge_above_the_chat() {
        let s = Scale::new(1080, 1.0);
        let d = dead(1, 3, s);
        assert_eq!(d.title.min, pos2(34.0, 300.0));
        assert!(near(d.title.height(), 28.6) && near(d.title.width(), 320.0));
        let goal = d.goal[0];
        assert!(near(goal.top(), 330.6) && near(goal.height(), 25.3));
        let tops: Vec<f32> = d.items.iter().map(|r| r.icon.top()).collect();
        assert!(near(tops[0], 369.9) && near(tops[1], 431.9) && near(tops[2], 493.9), "{tops:?}");
        let first = d.items[0];
        assert_eq!((first.icon.left(), first.icon.width(), first.icon.height()), (34.0, 48.0, 48.0));
        assert_eq!(first.name.left(), 96.0);
        assert!(near(first.name.center().y, first.icon.center().y) && near(first.name.height(), 23.0));
        assert!(near(d.shade.width(), 400.0) && near(d.shade.center().x, 174.0));
        assert!(near(d.shade.center().y, (300.0 + 541.9) / 2.0));
        // The chat starts at 820: the panel ends well above it.
        assert!(d.items[2].icon.bottom() < 560.0);
        let short = dead(0, 1, s);
        assert!(
            short.goal.is_empty() && near(short.items[0].icon.top(), 342.6),
            "no goal line: items move up"
        );
        assert_eq!(dead(1, 7, s).items.len(), 3);
    }

    #[test]
    fn a_second_goal_row_goes_under_the_first_and_moves_the_items_down() {
        let d = dead(2, 3, Scale::new(1080, 1.0));
        assert_eq!(d.goal.len(), 2);
        assert!(
            near(d.goal[0].top(), 330.6) && near(d.goal[1].top(), 355.9) && near(d.goal[1].height(), 25.3)
        );
        assert!(near(d.items[0].icon.top(), 395.2), "{:?}", d.items[0]);
        assert!(d.items[2].icon.bottom() < 820.0, "still above the chat");
    }

    #[test]
    fn the_dead_panel_scales_with_the_height_from_the_left_edge() {
        for (_, h) in SCREENS {
            let u = h as f32 / 1080.0;
            let d = dead(1, 3, Scale::new(h, 1.0));
            assert!(near(d.title.left(), 34.0 * u) && near(d.title.top(), 300.0 * u), "{h}");
            assert!(near(d.items[2].icon.bottom(), 541.9 * u) && near(d.items[0].icon.width(), 48.0 * u));
        }
    }

    /// Ashe's Archmage loop from the mocks: a goal, a held rank and four items.
    fn ashe(expanded: bool) -> Combo {
        use augur_core::combo::{OtherBuild, Progress, Track};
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
            other: Some(OtherBuild { name: "AD".into(), items: vec![item(3032), item(3085)] }),
            expanded,
        }
    }

    #[test]
    fn the_compact_tracker_at_1080p_matches_the_mock() {
        let p = combo(&ashe(false), 0, Scale::new(1080, 1.0));
        assert_eq!(p.title, Rect::from_min_size(pos2(34.0, 300.0), vec2(330.0, 36.0)));
        assert_eq!(p.track, Some(Rect::from_min_size(pos2(34.0, 336.0), vec2(330.0, 28.0))));
        assert_eq!(
            p.condition,
            Some(Rect::from_min_size(pos2(34.0, 366.0), vec2(330.0, 24.0))),
            "2 px above"
        );
        assert_eq!(p.rule, Some(Rect::from_min_size(pos2(17.0, 366.0), vec2(12.0, 24.0))));
        let lefts: Vec<f32> = p.icons.iter().map(|r| r.left()).collect();
        assert_eq!(lefts, vec![36.0, 84.0, 132.0, 180.0], "2 px in, 8 px apart");
        assert!(p.icons.iter().all(|r| r.top() == 400.0 && r.width() == 40.0 && r.height() == 40.0));
        assert!(
            p.names.is_empty() && p.other.is_none() && p.tip.is_none(),
            "names and the other build: expanded only"
        );
        assert_eq!(p.shade, Rect::from_center_size(pos2(144.0, 370.0), vec2(520.0, 320.0)));
        assert_eq!(p.ink, Rect::from_min_max(pos2(12.0, 295.0), pos2(369.0, 445.0)));
    }

    #[test]
    fn the_expanded_tracker_names_each_item_then_the_other_build() {
        let p = combo(&ashe(true), 0, Scale::new(1080, 1.0));
        let tops: Vec<f32> = p.icons.iter().map(|r| r.top()).collect();
        assert_eq!(tops, vec![398.0, 446.0, 494.0, 542.0], "8 px between rows");
        assert!(p.icons.iter().all(|r| r.left() == 36.0 && r.width() == 40.0));
        assert_eq!(
            p.names[0],
            Rect::from_min_max(pos2(88.0, 398.0), pos2(364.0, 438.0)),
            "12 px after the icon"
        );
        assert_eq!(p.other, Some(Rect::from_min_max(pos2(36.0, 598.0), pos2(364.0, 630.0))), "16 px above");
        assert_eq!(p.shade.center().y, (300.0 + 630.0) / 2.0);
        let mut core = ashe(true);
        (core.track, core.condition, core.other) = (None, None, None);
        let p = combo(&core, 0, Scale::new(1080, 1.0));
        assert_eq!((p.track, p.condition, p.rule, p.other), (None, None, None, None));
        assert_eq!(p.icons[0].top(), 344.0, "the items move up under the title");
    }

    #[test]
    fn a_tip_takes_a_row_per_line_and_the_largest_tracker_clears_the_chat() {
        let mut big = ashe(true);
        big.tip = Some("Grow huge; with AP, Q reaches from far".into());
        let p = combo(&big, 2, Scale::new(1080, 1.0));
        assert_eq!(p.tip, Some(Rect::from_min_size(pos2(34.0, 390.0), vec2(330.0, 48.0))));
        assert_eq!(p.icons[0].top(), 446.0);
        assert_eq!(p.other.unwrap().bottom(), 678.0, "the largest block");
        assert_eq!(combo(&big, 0, Scale::new(1080, 1.0)).tip, None, "no lines, no row");
        for (_, h) in SCREENS {
            let u = h as f32 / 1080.0;
            let p = combo(&big, 2, Scale::new(h, 1.0));
            assert!(p.ink.bottom() < 820.0 * u, "{h}: above the chat");
            assert!(near(p.title.left(), 34.0 * u) && near(p.other.unwrap().bottom(), 678.0 * u), "{h}");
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
        let d = dead(1, 3, Scale::new(1440, 2.0));
        assert!(near(d.title.left(), 34.0 * 1440.0 / 1080.0 / 2.0));
        let p = combo(&ashe(false), 0, Scale::new(1440, 2.0));
        assert!(
            near(p.title.left(), 34.0 * 1440.0 / 1080.0 / 2.0)
                && near(p.icons[0].width(), 40.0 * 1440.0 / 1080.0 / 2.0)
        );
    }
}
