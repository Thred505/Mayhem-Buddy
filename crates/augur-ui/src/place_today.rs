//! Test only: `card`, `lines`, `combo` and `combo_bounds` exactly as they were before the part
//! sizes came, so the tests can prove every default place is still bit-for-bit today's.

use super::*;

pub(super) fn card(frame: geometry::Rect, s: Scale) -> CardMarks {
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

pub(super) fn lines(row: geometry::Rect, lines: usize, s: Scale) -> CardLines {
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

pub(super) fn combo(c: &Combo, tip_lines: usize, s: Scale) -> ComboPlace {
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
        leads: vec![],
    }
}

pub(super) fn combo_bounds(c: &Combo, s: Scale) -> Rect {
    let p = combo(c, if c.tip.is_some() { 2 } else { 0 }, s);
    p.ink.union(p.shade)
}
