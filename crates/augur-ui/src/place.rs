//! Where the overlay's marks go. Every length here is measured at 1080 pixels high, from the
//! design mocks, and scales with the game's height; positions come out in the overlay window's
//! points, from the client area's top-left corner. Pure: nothing here draws.
//!
//! The card marks sit in the card's lower strip, measured from the frame's left and bottom edges
//! (the frame's top isn't measured in game; the strip above the reroll button is what counts).
//! The mock cards have a 2 px border, and the marks sit inside it. Two marks differ from the mocks:
//! the notes sit 12 px higher, and the win rate goes at the grade's foot. Both came with the win rates.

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

    #[test]
    fn points_divide_out_the_windows_scale() {
        let f = frames(1920, 1080, Layout::Three)[1];
        let (px, pt) = (card(f, Scale::new(1080, 1.0)), card(f, Scale::new(1080, 1.5)));
        assert_eq!(pt.grade, px.grade / 1.5);
        assert!(near(pt.note.width(), 170.0 / 1.5) && near(pt.corner, 8.0 / 1.5));
        let d = dead(1, 3, Scale::new(1440, 2.0));
        assert!(near(d.title.left(), 34.0 * 1440.0 / 1080.0 / 2.0));
    }
}
