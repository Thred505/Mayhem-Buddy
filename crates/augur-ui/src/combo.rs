//! The combo tracker at placement A, the left edge above the chat: the style's name in the brush,
//! then sans lines (how far along you are with the number a size up in the state's color, the rank
//! to hold in violet italic beside a margin rule, a style's tip), then the items as icons, or
//! expanded one per row with its name (a quiet "×2" after a starting item to buy twice), or as item
//! path rows (four icons, an owned one dimmed with a ✓, and the path's ± after them, a quiet "popular"
//! after the Start's most-played row). On the death screen the Weapon of Destiny item's icon (the
//! first, or row 1's first) glows red, with "Destiny" under it in red; on the Start, quiet.
//! On an edgeless elliptical shade; every effect is plain egui, with no blur.
//!
//! At a card pick, where it fits beside the cards, the tracker stays as the pick block
//! (`paint_pick`): its title louder with the chain's picks as pips after it, and the plan and the
//! why in regular sans under its icons, all on one shade.

use crate::overlay::{
    HAND_OUTLINE, ItemIcons, SANS_OUTLINE, balance, baseline, cut, icon, measure, outlined_at, scrim_color,
};
use crate::place::{self, ComboPlace, Scale};
use crate::theme::{CONDITION, FAR, INK, NEAR, OUTLINE, QUIET, REACHED, TEXT};
use crate::{brand, fonts};
use augur_core::builds::{PathRow, lift_number};
use augur_core::combo::{ChainCount, Combo, Lead, Progress, Track};
use augur_core::overlay::PickBlock;
use augur_core::pack::percent;
use egui::emath::GuiRounding;
use egui::epaint::{Mesh, RectShape};
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, FontFamily, FontId, Galley, Id, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2,
    pos2, vec2,
};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_4, TAU};
use std::sync::Arc;

/// The title's turn, in degrees.
const TILT: f32 = -2.0;
/// Type sizes at 1080p: the title, the body lines, the progress number and the smallest labels
/// (the ±, the "or", "Destiny"). 70 % of the earlier 28, 18, 23 and 16, rounded; the labels stop
/// at 12 px, the smallest tracker text at 1080p (70 % would be 11.2).
pub(crate) const TITLE: f32 = 20.0;
pub(crate) const BODY: f32 = 13.0;
pub(crate) const NUMBER: f32 = 16.0;
pub(crate) const LABEL: f32 = 12.0;
/// The shade's alpha from its middle to its rim: (fraction of the radius, alpha), and its segments.
const SHADE_RAMP: [(f32, f32); 4] = [(0.0, 0.82), (0.5, 0.76), (0.8, 0.42), (1.0, 0.0)];
const SHADE_SEGMENTS: usize = 32;
/// The ✦: its size, its center from the column's left edge and the title row's middle, and where
/// the title starts after it.
const STAR: f32 = 12.0;
const STAR_AT: Vec2 = vec2(6.7, -0.7);
const STAR_TEXT: f32 = 18.0;
/// The margin rule's curve in its 8 × 17 box, and its width from top to bottom.
const RULE: [Pos2; 4] = [pos2(3.9, 1.1), pos2(4.3, 5.6), pos2(4.3, 9.8), pos2(3.8, 14.7)];
const RULE_WIDTH: (f32, f32) = (3.6, 1.5);
/// The Weapon of Destiny item's label, under its icon while expanded: red on the death screen, quiet
/// on the Start.
const DESTINY: &str = "Destiny";
/// On the Start with Weapon of Destiny's items: the title's tag, quiet, `TAG_GAP` after "Start" and
/// `TAG_DROP` below its row's middle; each item's win rate `LEAD_RATE_GAP` after its name.
const TAG: &str = "Destiny weapon";
const TAG_GAP: f32 = 10.0;
const TAG_DROP: f32 = 1.0;
const LEAD_RATE_GAP: f32 = 6.0;
/// The Weapon of Destiny item's glow on the death screen, in the title's red, as alphas from the
/// icon out: a ring one step wide hard against it, then two fading steps (`glow`).
const GLOW: [u8; 3] = [255, 82, 43];
/// A path row's ± is teal from +1.0, red from −1.0 and quiet between, in tenths of a point.
const NEAR_ZERO: i16 = 10;
/// An owned item on a path row: the icon under black at 150 / 255, and a ✓ 12 px across, 2 px inside
/// its lower-right corner, drawn as a 4 px outline-ink stroke under a 2 px teal one.
const DONE_DIM: u8 = 150;
const CHECK: f32 = 12.0;
const CHECK_IN: f32 = 2.0;
const CHECK_POINTS: [Vec2; 3] = [vec2(0.0, 0.55), vec2(0.38, 0.92), vec2(1.0, 0.12)];
const CHECK_WIDTH: (f32, f32) = (4.0, 2.0);
/// The word before row 2.
const OR: &str = "or";
/// A pip's underlay reaches this far past it all round (1080p px, kept at its size as outlines are).
const PIP_UNDER: f32 = 1.5;
/// A pip's drop sits this far below it (1080p px, kept at its size as outlines are).
const PIP_DROP: f32 = 2.0;
/// A needed pip's ring is this thick (1080p px, scaled as the marks are: `place::pip_scale`).
const PIP_RING: f32 = 2.2;
/// After the Start's most-played row's ±, beside a better-winning row.
const POPULAR: &str = " popular";
/// The item icons' corners, an owned item's dimming under them, and the glow's (each step out, one
/// more: exact at 1 pixel per point, as egui rounds corners to whole points).
const CORNER: f32 = 3.0;

/// Paint `combo` on `painter`, the overlay window's, at the scale of the game under it, at today's
/// spot.
pub fn paint(painter: &Painter, combo: &Combo, s: Scale, icons: &mut ItemIcons) {
    paint_at(painter, combo, s, None, icons);
}

/// Paint `combo` with its column's top-left at `at` (client pixels; `None` is today's spot), at the
/// tracker's size `s` carries (`place::combo_at`). Type never goes under `place::TYPE_FLOOR`; the
/// outlines, drops and the icons' ring keep their size.
pub fn paint_at(painter: &Painter, combo: &Combo, s: Scale, at: Option<(i32, i32)>, icons: &mut ItemIcons) {
    let width = s.len(place::COMBO_WIDTH);
    let body = fonts::strong(s.text(BODY));
    let tip = combo.tip.as_ref().map(|t| balance(t, width, measure(painter, &body)));
    let p = place::combo_at(combo, tip.as_ref().map_or(0, |t| t.lines().count()), s, at);
    painter.add(Shape::mesh(shade(p.shade)));
    paint_body_at(painter, combo, &p, Body::Fight { tip }, s, icons);
}

/// How the tracker's body is drawn: as in the fight, or in the pick block.
pub(crate) enum Body<'a> {
    /// The fight's: the title cut to the column, and the tip as `paint_at` balanced it.
    Fight { tip: Option<String> },
    /// The pick block's: the louder title across `head` (the plan's column wide) with the chain's
    /// `count` after it (`pick_head`), `suffix` after a stat's target on the progress row, and a
    /// chain's `needs` as `paint_pick` filled them (`needs_line`), drawn in place of the row.
    Pick { head: Rect, count: Option<ChainCount>, suffix: Option<&'a str>, needs: Option<Arc<Galley>> },
}

/// `combo` at its place `p`, all but its shade: the title's row, the progress row, the rank to
/// hold, the tip, the items (or their path rows), each as `body` says.
pub(crate) fn paint_body_at(
    painter: &Painter,
    combo: &Combo,
    p: &ComboPlace,
    body: Body<'_>,
    s: Scale,
    icons: &mut ItemIcons,
) {
    let (tip, suffix, needs) = match body {
        Body::Fight { tip } => {
            title(painter, combo, p, s);
            if !combo.leads.is_empty() {
                destiny_tag(painter, combo, p, s);
            }
            (tip, None, None)
        }
        Body::Pick { head, count, suffix, needs } => {
            pick_head(painter, combo, head, count, s);
            (None, suffix, needs)
        }
    };
    let body = fonts::strong(s.text(BODY));
    // A blank row (a kept build's goal) keeps its place and draws nothing; a chain's needs at a
    // pick come filled.
    if let (Some(track), Some(rect)) = (&combo.track, p.track)
        && let Some(line) = needs.or_else(|| track_line(painter, track, rect, s, suffix))
    {
        outlined_at(painter, &line, rect.min, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(text), Some(rect), Some(rule)) = (&combo.condition, p.condition, p.rule) {
        margin_rule(painter, rule, s);
        let (font, slant) = fonts::strong_italic(painter.ctx(), s.text(BODY));
        let text = cut(text, rect.width(), measure(painter, &font));
        let format = TextFormat { italics: slant, ..sans(font, CONDITION, rect.height()) };
        let line = painter.layout_job(LayoutJob::single_section(text, format));
        outlined_at(painter, &line, rect.min, Some(CONDITION), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(tip), Some(rect)) = (tip, p.tip) {
        let row = s.row(place::COMBO_LINE, BODY);
        let lines = painter.layout_job(LayoutJob::single_section(tip, sans(body.clone(), TEXT, row)));
        outlined_at(painter, &lines, rect.min, Some(TEXT), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    // On the death screen, the Weapon of Destiny item glows; the Start keeps today's quiet label.
    let glows = combo.destiny && combo.expanded && !combo.is_start();
    // With path rows, the rows stand in for the items and their names.
    let items = if p.rows.is_empty() { &combo.items[..] } else { &[] };
    for (k, item) in items.iter().enumerate() {
        let (Some(at), texture) = (p.icons.get(k), icons.texture(painter.ctx(), item.id)) else { continue };
        if let Some(texture) = texture {
            icon(painter, *at, texture, CORNER, s);
            if k == 0 && glows {
                let (step, n) = glow_steps(*at, None, s);
                glow(painter, *at, step, 0..n, s);
            }
        }
        // Expanded, the name: beside its icon, or alone from the icon's left without one, on its row.
        if let Some(rect) = p.names.get(k) {
            let rect = if texture.is_some() {
                *rect
            } else {
                Rect::from_min_max(pos2(at.left(), rect.top()), rect.max)
            };
            // More than one to buy: " ×2" after the name, quiet, and the name is cut to leave it room.
            let count = (combo.count(k) > 1).then(|| format!(" ×{}", combo.count(k)));
            let room = rect.width() - count.as_deref().map_or(0.0, measure(painter, &body));
            let name = cut(&item.name, room, measure(painter, &body));
            let mut job = LayoutJob::single_section(name, sans(body.clone(), TEXT, rect.height()));
            if let Some(count) = &count {
                job.append(count, 0.0, sans(body.clone(), QUIET, rect.height()));
            }
            let line = painter.layout_job(job);
            // A name alone in its one color; with a count, each part keeps its own.
            let ink = count.is_none().then_some(TEXT);
            outlined_at(painter, &line, rect.min, ink, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        }
    }
    for (lead, at) in combo.leads.iter().zip(&p.leads) {
        let texture = icons.texture(painter.ctx(), lead.item.id);
        if let Some(texture) = texture {
            icon(painter, at.icon, texture, CORNER, s);
        }
        // Without its icon, the name in the icon's place.
        let rect = if texture.is_some() { at.name } else { Rect::from_min_max(at.icon.min, at.name.max) };
        lead_line(painter, lead, rect, s);
    }
    if let Some(rect) = p.destiny {
        let font = fonts::strong(s.text(LABEL));
        let ink = if glows { INK } else { QUIET };
        let label =
            painter.layout_job(LayoutJob::single_section(DESTINY.into(), sans(font, ink, rect.height())));
        outlined_at(painter, &label, rect.min, Some(ink), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    // Row 1 leads with the Weapon of Destiny item; a later row glows where it leads with the other
    // one (`Combo::destiny_ids`), never with row 1's again.
    let lead = |row: &PathRow| row.items.first().map(|i| i.item.id);
    let first = combo.rows.first().and_then(lead);
    for (k, (row, at)) in combo.rows.iter().zip(&p.rows).enumerate() {
        let other = lead(row).is_some_and(|id| Some(id) != first && combo.destiny_ids.contains(&id));
        path_row(painter, row, at, s, icons, glows && (k == 0 || other));
    }
}

/// How wide a glow step is round `icon` (a whole screen pixel per 1080p pixel, never under one) and
/// how many steps fit: they stop a step before the next icon in its row (`next`). Path rows draw the
/// ring even where it doesn't fit; the next icon is drawn over it.
fn glow_steps(icon: Rect, next: Option<Rect>, s: Scale) -> (f32, usize) {
    let step = s.unit.round().max(1.0) / s.ppp;
    // In whole screen pixels, as the pictures are drawn.
    let (icon, next) = (icon.round_to_pixels(s.ppp), next.map(|n| n.round_to_pixels(s.ppp)));
    let room = next.map_or(f32::INFINITY, |n| n.left() - icon.right() - step);
    // A cast from a negative float is 0: no room, no step.
    (step, ((room / step + 1e-3).floor() as usize).min(GLOW.len()))
}

/// Steps `ks` of the glow round `icon`, each `step` wide: no blur, only strokes inside each other,
/// out from the picture's whole screen pixels (as it's drawn), so each step is its own pixel.
fn glow(painter: &Painter, icon: Rect, step: f32, ks: std::ops::Range<usize>, s: Scale) {
    let icon = icon.round_to_pixels(s.ppp);
    for k in ks {
        let out = step * (k + 1) as f32;
        let ink = Color32::from_rgba_unmultiplied(INK.r(), INK.g(), INK.b(), GLOW[k]);
        let ring = RectShape::stroke(
            icon.expand(out),
            s.len(CORNER) + out,
            Stroke::new(step, ink),
            StrokeKind::Inside,
        );
        painter.add(ring);
    }
}

/// A path row: its icons (an owned one done; with `glow_first`, the first glowing: its ring drawn
/// before the next icon, its halo after the row's icons, short of the next icon's picture), its ±
/// ("+3.4%", the "%" quiet, then a quiet "popular"
/// on the Start's most-played row) and, on row 2, a quiet
/// "or" against its box's right edge. No plate, box or keyline.
fn path_row(
    painter: &Painter,
    row: &PathRow,
    at: &place::RowPlace,
    s: Scale,
    icons: &mut ItemIcons,
    glow_first: bool,
) {
    let mut halo = None;
    for (k, (item, rect)) in row.items.iter().zip(&at.icons).enumerate() {
        // An item without an icon leaves its slot blank, owned or not.
        if let Some(texture) = icons.texture(painter.ctx(), item.item.id) {
            icon(painter, *rect, texture, CORNER, s);
            if k == 0 && glow_first && !item.owned {
                let (step, n) = glow_steps(*rect, at.icons.get(1).copied(), s);
                glow(painter, *rect, step, 0..1, s);
                halo = Some((*rect, step, n));
            }
            if item.owned {
                done(painter, *rect, s);
            }
        }
    }
    if let Some((rect, step, n)) = halo {
        glow(painter, rect, step, 1..n, s);
    }
    let font = fonts::strong(s.text(LABEL));
    if let Some(lift) = row.lift {
        let mut job = LayoutJob::default();
        job.append(&lift_number(lift), 0.0, sans(font.clone(), lift_color(lift), at.lift.height()));
        job.append("%", 0.0, sans(font.clone(), QUIET, at.lift.height()));
        if row.popular {
            job.append(POPULAR, 0.0, sans(font.clone(), QUIET, at.lift.height()));
        }
        let number = painter.layout_job(job);
        outlined_at(painter, &number, at.lift.min, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let Some(or) = at.or {
        let word = painter.layout_job(LayoutJob::single_section(OR.into(), sans(font, QUIET, or.height())));
        let pos = pos2(or.right() - word.size().x, or.top());
        outlined_at(painter, &word, pos, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
}

/// A lift's colour: `REACHED` from +1.0, `FAR` from −1.0, `QUIET` between.
fn lift_color(tenths: i16) -> Color32 {
    if tenths >= NEAR_ZERO {
        REACHED
    } else if tenths <= -NEAR_ZERO {
        FAR
    } else {
        QUIET
    }
}

/// An owned item's mark over its icon in `rect`: the icon dimmed, and a ✓ inside its lower-right
/// corner.
fn done(painter: &Painter, rect: Rect, s: Scale) {
    painter.add(RectShape::filled(rect, s.len(CORNER), Color32::from_black_alpha(DONE_DIM)));
    let side = s.len(CHECK);
    let at = rect.right_bottom() - Vec2::splat(side + s.len(CHECK_IN));
    let points: Vec<Pos2> = CHECK_POINTS.iter().map(|p| at + *p * side).collect();
    let (under, over) = CHECK_WIDTH;
    painter.add(Shape::line(points.clone(), Stroke::new(s.len(under), OUTLINE)));
    painter.add(Shape::line(points, Stroke::new(s.len(over), REACHED)));
}

/// A sans section: `font` in `color`, on rows `row` high.
fn sans(font: FontId, color: Color32, row: f32) -> TextFormat {
    TextFormat { font_id: font, color, line_height: Some(row), ..Default::default() }
}

fn progress_color(p: Progress) -> Color32 {
    match p {
        Progress::Far => FAR,
        Progress::Near => NEAR,
        Progress::Reached => REACHED,
    }
}

/// The title in the brush, turned −2° about its left middle, with the ✦ before it when there is one.
fn title(painter: &Painter, combo: &Combo, p: &ComboPlace, s: Scale) {
    let font = fonts::brush(s.text(TITLE));
    let indent = if combo.star { s.len(STAR_TEXT) } else { 0.0 };
    let text = cut(&combo.title, p.title.width() - indent, measure(painter, &font));
    let galley = painter.layout_no_wrap(text, font, INK);
    let at = pos2(p.title.left() + indent, p.title.center().y - galley.size().y / 2.0);
    outlined_at(painter, &galley, at, Some(INK), HAND_OUTLINE, (TILT.to_radians(), Align2::LEFT_CENTER), s);
    if combo.star {
        let center = pos2(p.title.left(), p.title.center().y) + STAR_AT * s.len(1.0);
        star(painter, center, STAR, INK, TITLE_STAR, s);
    }
}

/// The Start's tag after its title, quiet: it starts from Weapon of Destiny's items (`Combo::leads`).
fn destiny_tag(painter: &Painter, combo: &Combo, p: &ComboPlace, s: Scale) {
    let font = fonts::brush(s.text(TITLE));
    let start = measure(painter, &font)(&combo.title);
    let tag = painter.layout_job(LayoutJob::single_section(
        TAG.into(),
        sans(fonts::strong(s.text(LABEL)), QUIET, s.row(place::COMBO_DESTINY_ROW, LABEL)),
    ));
    let at = pos2(
        p.title.left() + start + s.len(TAG_GAP),
        p.title.center().y + s.len(TAG_DROP) - tag.size().y / 2.0,
    );
    outlined_at(painter, &tag, at, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
}

/// A Weapon of Destiny item's line in `rect`: its name, then its win rate quiet, the name cut to
/// leave the rate whole.
fn lead_line(painter: &Painter, lead: &Lead, rect: Rect, s: Scale) {
    let body = fonts::strong(s.text(BODY));
    let width = measure(painter, &body);
    let rate = lead.rate.map(|r| percent(f32::from(r) / 100.0));
    let room = rect.width() - rate.as_deref().map_or(0.0, |r| width(r) + s.len(LEAD_RATE_GAP));
    let mut job = LayoutJob::single_section(
        cut(&lead.item.name, room, &width),
        sans(body.clone(), TEXT, rect.height()),
    );
    if let Some(rate) = &rate {
        job.append(rate, s.len(LEAD_RATE_GAP), sans(body.clone(), QUIET, rect.height()));
    }
    let line = painter.layout_job(job);
    let ink = rate.is_none().then_some(TEXT);
    outlined_at(painter, &line, rect.min, ink, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
}

/// The progress line in `rect`: "haste 85 / 255" or "needs Tank Engine", the words quiet and the
/// number or picks a size up in the state's color. Picks that don't fit are cut after the last
/// whole one, with "…"; a first pick that fits only without the "…" is cut inside, as
/// `needs_line` cuts it, so none goes unseen. A stat's line goes on with `suffix` after its
/// target, quiet (the pick block's " (510 maxed)" and " · " cooldowns; the fight passes none).
/// `None` for a blank row (`Track::is_blank`): nothing is drawn on it.
fn track_line(
    painter: &Painter,
    track: &Track,
    rect: Rect,
    s: Scale,
    suffix: Option<&str>,
) -> Option<Arc<Galley>> {
    if track.is_blank() {
        return None;
    }
    let row = rect.height();
    let quiet = sans(fonts::strong(s.text(BODY)), QUIET, row);
    let big = |p: Progress| sans(fonts::strong(s.text(NUMBER)), progress_color(p), row);
    let job = |parts: &[(&str, &TextFormat)]| {
        let mut job = LayoutJob::default();
        for (text, format) in parts {
            job.append(text, 0.0, (*format).clone());
        }
        painter.layout_job(job)
    };
    let line = match track {
        Track::Stat { label, now, target, progress } => {
            let target = format!(" / {target}{}", suffix.unwrap_or_default());
            job(&[(&format!("{label} "), &quiet), (now, &big(*progress)), (&target, &quiet)])
        }
        Track::Needs { picks, progress } => {
            let big = big(*progress);
            let line = |k: usize| {
                let mut parts: Vec<(String, &TextFormat)> = vec![("needs ".into(), &quiet)];
                for (i, pick) in picks[..k].iter().enumerate() {
                    if i > 0 {
                        parts.push((", ".into(), &quiet));
                    }
                    parts.push((pick.clone(), &big));
                }
                if k < picks.len() {
                    parts.push(("…".into(), &quiet));
                }
                job(&parts.iter().map(|(t, f)| (t.as_str(), *f)).collect::<Vec<_>>())
            };
            match (1..=picks.len()).rev().map(line).find(|g| g.size().x <= rect.width()) {
                Some(fits) => fits,
                None => match picks.first() {
                    Some(first) => {
                        let width = rect.width() - measure(painter, &quiet.font_id)("needs ");
                        let shown = cut(first, width, measure(painter, &big.font_id));
                        if picks.len() > 1 && shown == *first {
                            // The first pick fits alone, not with the "…" that says more follow:
                            // cut as the pick block cuts it on one row, so no pick goes unseen.
                            needs_line(painter, picks, &quiet, &big, rect.width(), 1).0
                        } else {
                            // Not even the first pick fits: it's cut inside. Or it's the only one.
                            job(&[("needs ", &quiet), (&shown, &big)])
                        }
                    }
                    None => job(&[("needs", &quiet)]),
                },
            }
        }
    };
    Some(line)
}

/// A chain's picks left after "needs " in at most `rows` rows `width` wide, for the pick block:
/// each row as many whole picks as fit, ", " between them and "," at a row's end; past the last
/// row, "…" after the last that fits with it. A pick that doesn't fit its row with its mark is cut
/// inside and ends the list, with "…" whenever picks are left after it. The exception, when a row
/// is to spare: a first pick too long after "needs " that fits a full row alone (with the mark it'd
/// have there) leaves "needs" standing alone, and the picks start on the next row. On one row,
/// whole, it's `track_line`'s row. The galley and the rows it takes.
fn needs_line(
    painter: &Painter,
    picks: &[String],
    quiet: &TextFormat,
    big: &TextFormat,
    width: f32,
    rows: usize,
) -> (Arc<Galley>, usize) {
    let rows = rows.max(1);
    // One row: "needs " first on the first, its picks, then `end`.
    let row_job = |job: &mut LayoutJob, first: bool, line: &[String], end: &str| {
        if first {
            job.append("needs ", 0.0, quiet.clone());
        }
        for (i, pick) in line.iter().enumerate() {
            if i > 0 {
                job.append(", ", 0.0, quiet.clone());
            }
            job.append(pick, 0.0, big.clone());
        }
        if !end.is_empty() {
            job.append(end, 0.0, quiet.clone());
        }
    };
    let fits = |first: bool, line: &[String], end: &str| {
        let mut job = LayoutJob::default();
        row_job(&mut job, first, line, end);
        painter.layout_job(job).size().x <= width
    };
    let mut job = LayoutJob::default();
    let (mut from, mut taken) = (0, 0);
    while taken < rows && from < picks.len() {
        let (first, last) = (taken == 0, taken + 1 == rows);
        let end = |k: usize| match (from + k < picks.len(), last) {
            (false, _) => "",
            (true, true) => "…",
            (true, false) => ",",
        };
        let k = (1..=picks.len() - from).rev().find(|&k| fits(first, &picks[from..from + k], end(k)));
        if !first {
            job.append("\n", 0.0, quiet.clone());
        }
        // The mark a lone pick would have on the next row.
        let next = match (from + 1 < picks.len(), taken + 2 == rows) {
            (false, _) => "",
            (true, true) => "…",
            (true, false) => ",",
        };
        match k {
            Some(k) => {
                row_job(&mut job, first, &picks[from..from + k], end(k));
                from += k;
            }
            None if first && rows > 1 && fits(false, &picks[from..=from], next) => {
                job.append("needs", 0.0, quiet.clone());
            }
            // Not even one pick fits this row with its mark: it's cut inside, and nothing follows
            // it. With picks left after it, "…" says so: `cut` keeps a pick that fits whole, so
            // the room leaves the "…" its width first.
            None => {
                let small = measure(painter, &quiet.font_id);
                let more = from + 1 < picks.len();
                let room = width - if first { small("needs ") } else { 0.0 };
                let pick = &picks[from];
                let shown =
                    cut(pick, room - if more { small("…") } else { 0.0 }, measure(painter, &big.font_id));
                let end = if more && shown == *pick { "…" } else { "" };
                row_job(&mut job, first, &[shown], end);
                from = picks.len();
            }
        }
        taken += 1;
    }
    if picks.is_empty() {
        job.append("needs", 0.0, quiet.clone());
        taken = 1;
    }
    (painter.layout_job(job), taken)
}

/// The condition's margin rule in its box: a short pen stroke, thick to thin, over its underlay.
fn margin_rule(painter: &Painter, rect: Rect, s: Scale) {
    let u = s.len(1.0);
    let [a, b, c, d] = RULE.map(|p| rect.min + p.to_vec2() * u);
    let curve = brand::bezier(a, b, c, d, 24);
    let (w0, w1) = RULE_WIDTH;
    painter.add(Shape::mesh(brand::ribbon(&curve, (w0 + 3.0) * u, (w1 + 3.0) * u, OUTLINE)));
    painter.add(Shape::mesh(brand::ribbon(&curve, w0 * u, w1 * u, CONDITION)));
}

/// How a ✦ stands off what's under it: an underlay `grow` px wider all round in outline ink, and a
/// drop `drop` px below, `drop_grow` px wider, at 50 % (1080p px, scaled).
#[derive(Clone, Copy)]
pub(crate) struct StarOutline {
    pub(crate) grow: f32,
    pub(crate) drop: f32,
    pub(crate) drop_grow: f32,
}

/// The tracker title's ✦: a 1.75 px underlay and a 3 px drop, 1.5 px wider.
const TITLE_STAR: StarOutline = StarOutline { grow: 1.75, drop: 3.0, drop_grow: 1.5 };

/// A ✦ `size` px across (at 1080p) centered on `center`: a four-point star in `color` over an
/// outline-ink underlay and a drop, as `outline` sets them.
pub(crate) fn star(
    painter: &Painter,
    center: Pos2,
    size: f32,
    color: Color32,
    outline: StarOutline,
    s: Scale,
) {
    let r = s.len(size / 2.0);
    let points = |grow: f32| -> Vec<Pos2> {
        (0..8)
            .map(|j| {
                let radius = if j % 2 == 0 { r } else { r * 0.32 } + grow;
                let a = j as f32 * FRAC_PI_4 - TAU / 4.0;
                center + vec2(a.cos(), a.sin()) * radius
            })
            .collect()
    };
    let fan = |pts: Vec<Pos2>, offset: Vec2, color: Color32| {
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center + offset, color);
        for p in &pts {
            mesh.colored_vertex(*p + offset, color);
        }
        for k in 1..=pts.len() as u32 {
            mesh.add_triangle(0, k, k % pts.len() as u32 + 1);
        }
        Shape::mesh(mesh)
    };
    // The underlay and the drop are outlines: they keep their size whatever the part's.
    let drop = vec2(0.0, s.fixed(outline.drop));
    painter.add(fan(points(s.fixed(outline.drop_grow)), drop, Color32::from_black_alpha(128)));
    painter.add(fan(points(s.fixed(outline.grow)), Vec2::ZERO, OUTLINE));
    painter.add(fan(points(0.0), Vec2::ZERO, color));
}

/// The shade: an elliptical fan of vertex colors filling `rect`, darkest in the middle and clear at
/// the rim, so it has no edge.
pub(crate) fn shade(rect: Rect) -> Mesh {
    let (center, radius) = (rect.center(), rect.size() / 2.0);
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, scrim_color(SHADE_RAMP[0].1));
    for (f, alpha) in &SHADE_RAMP[1..] {
        for i in 0..SHADE_SEGMENTS {
            let a = i as f32 / SHADE_SEGMENTS as f32 * TAU;
            mesh.colored_vertex(
                center + vec2(a.cos() * radius.x, a.sin() * radius.y) * *f,
                scrim_color(*alpha),
            );
        }
    }
    let n = SHADE_SEGMENTS as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    for ring in 0..(SHADE_RAMP.len() as u32 - 2) {
        let (inner, outer) = (1 + ring * n, 1 + (ring + 1) * n);
        for i in 0..n {
            let j = (i + 1) % n;
            mesh.add_triangle(inner + i, outer + i, outer + j);
            mesh.add_triangle(inner + i, outer + j, inner + j);
        }
    }
    mesh
}

/// The pick title's row `head` (the plan's column wide): the title in the brush at
/// `place::pick_title`, turned −2° about its left middle as the fight's, the ✦ before it, both
/// grown with it; and the chain's `count` after it: pips, or past `place::PIPS` its words. The
/// title is cut at a word to leave the count its room; the count is never cut.
fn pick_head(painter: &Painter, combo: &Combo, head: Rect, count: Option<ChainCount>, s: Scale) {
    let size = place::pick_title(s);
    let font = fonts::brush(size);
    let grow = size / s.len(TITLE);
    let indent = if combo.star { s.len(STAR_TEXT) * grow } else { 0.0 };
    // The count's room after the title: the pips' run, or the words and their gap.
    let words = count.filter(|c| c.full > place::PIPS).map(|c| count_words(painter, c, s));
    let run = match (&count, &words) {
        (_, Some(words)) => s.len(place::COUNT_GAP) + words.size().x,
        (Some(c), None) => place::pick_marks(c.full, size, s).unwrap_or_default(),
        (None, None) => 0.0,
    };
    let room = head.width() - indent - run;
    let width = measure(painter, &font);
    let text = cut(&combo.title, room, &width);
    // Not even the dots fit: no title, so the count keeps to the column.
    let text = if width(&text) <= room { text } else { String::new() };
    let galley = painter.layout_no_wrap(text, font.clone(), INK);
    let at = pos2(head.left() + indent, head.center().y - galley.size().y / 2.0);
    if !galley.is_empty() {
        outlined_at(
            painter,
            &galley,
            at,
            Some(INK),
            HAND_OUTLINE,
            (TILT.to_radians(), Align2::LEFT_CENTER),
            s,
        );
    }
    if combo.star {
        let center = pos2(head.left(), head.center().y) + STAR_AT * s.len(1.0) * grow;
        star(painter, center, STAR * grow, INK, TITLE_STAR, s);
    }
    // The title's end, and its baseline there: the turn lifts it.
    let w = galley.size().x;
    let (end, base) = (at.x + w, at.y + baseline(&galley) - w * (-TILT).to_radians().sin());
    match (count, words) {
        (_, Some(words)) => {
            let pos = pos2(end + s.len(place::COUNT_GAP), base - baseline(&words));
            outlined_at(painter, &words, pos, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        }
        (Some(c), None) => pips(painter, c, end, base, size, s),
        (None, None) => {}
    }
}

/// The chain's count as pips after a pick title `size` points high that ends at `end`, its
/// baseline there at `base`: each on the title's −2° line, a held one a disc in the chain's state
/// colour, a needed one an open quiet ring with a dark centre, every one over an outline-ink
/// underlay and a drop. No plate, frame or motion.
fn pips(painter: &Painter, count: ChainCount, end: f32, base: f32, size: f32, s: Scale) {
    let u = place::pip_scale(size, s);
    let r = place::PIP * u / 2.0;
    let slope = (-TILT).to_radians().tan();
    let (under, drop) = (r + s.fixed(PIP_UNDER), vec2(0.0, s.fixed(PIP_DROP)));
    let held = progress_color(count.progress());
    for k in 0..count.full {
        let x = end + (place::PIP_GAP + k as f32 * place::PIP_STEP) * u + r;
        let center = pos2(x, base - (x - end) * slope - place::PIP_UP * u);
        painter.circle_filled(center + drop, under, Color32::from_black_alpha(128));
        painter.circle_filled(center, under, OUTLINE);
        if k < count.picked {
            painter.circle_filled(center, r, held);
        } else {
            painter.circle_filled(center, r, QUIET);
            painter.circle_filled(center, r - PIP_RING * u, OUTLINE);
        }
    }
}

/// A chain past `place::PIPS` picks in words, "2 of 6": the number a size up in the chain's state
/// colour, " of 6" quiet, on the progress row's line box.
fn count_words(painter: &Painter, count: ChainCount, s: Scale) -> Arc<Galley> {
    let row = s.row(place::COMBO_TRACK, NUMBER);
    let mut job = LayoutJob::default();
    job.append(
        &count.picked.to_string(),
        0.0,
        sans(fonts::strong(s.text(NUMBER)), progress_color(count.progress()), row),
    );
    job.append(&format!(" of {}", count.full), 0.0, sans(fonts::strong(s.text(BODY)), QUIET, row));
    painter.layout_job(job)
}

/// The pick block (`Overlay.pick`) at the tracker's size `s` (the overlay's scale at
/// `Look::tracker`, unglanced: the block's rows keep to the glance floor too): one shade over what's
/// drawn, the tracker on it without its own (its louder title and the chain's count first), the
/// goal's cooldowns, the plan in window text and the why quiet, as `place::pick_rows` stacks them.
pub(crate) fn paint_pick(painter: &Painter, block: &PickBlock, s: Scale, icons: &mut ItemIcons) {
    let g = s.glanced();
    let col = block.at.col / g.ppp;
    let (suffix, cooldown_row) = goal_suffix(painter, block, col, g);
    let (plan_font, why_font) = (fonts::ui(g.text(place::PLAN_TYPE)), fonts::ui(g.text(BODY)));
    let plan = block.plan.as_deref().map(|t| wrap(painter, None, t, &plan_font, col, place::PLAN_ROWS));
    let why = block
        .why
        .as_ref()
        .map(|w| wrap(painter, w.named.as_deref(), &w.text, &why_font, col, place::WHY_ROWS));
    let rows = |w: &Option<Wrap>| w.as_ref().map_or(0, |w| w.rows);
    // A chain with no play line wraps its picks left into the plan's room: filled once, here, so
    // the block knows their rows before it's stacked.
    let needs = match block.combo.as_ref().and_then(|c| c.track.as_ref()) {
        Some(Track::Needs { picks, progress }) if rows(&plan) == 0 => {
            let row = g.row(place::COMBO_TRACK, NUMBER);
            let quiet = sans(fonts::strong(g.text(BODY)), QUIET, row);
            let big = sans(fonts::strong(g.text(NUMBER)), progress_color(*progress), row);
            Some(needs_line(painter, picks, &quiet, &big, col, place::NEEDS_ROWS))
        }
        _ => None,
    };
    let needs_rows = needs.as_ref().map_or(1, |n| n.1);
    let p = place::pick_rows(
        block.at,
        block.combo.as_ref(),
        needs_rows,
        rows(&plan),
        cooldown_row,
        rows(&why),
        g,
    );
    // Nothing to draw (no style started and no why): nothing, not even the shade.
    if p.shade.is_positive() {
        painter.add(Shape::mesh(shade(p.shade)));
    }
    if let (Some(combo), Some(at), Some(head)) = (&block.combo, &p.combo, p.head) {
        let body =
            Body::Pick { head, count: block.count, suffix: suffix.as_deref(), needs: needs.map(|n| n.0) };
        paint_body_at(painter, combo, at, body, g, icons);
    }
    if let Some(rect) = p.cooldowns {
        let line = cooldowns_line(painter, &block.cooldowns, rect, g);
        outlined_at(painter, &line, rect.min, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), g);
    }
    if let (Some(plan), Some(rect)) = (plan, p.plan) {
        let row = g.row(place::PLAN_ROW, place::PLAN_TYPE);
        let job = sentence(None, &plan.text, &plan_font, TEXT, Some(row), plan.width);
        outlined_at(
            painter,
            &painter.layout_job(job),
            rect.min,
            Some(TEXT),
            SANS_OUTLINE,
            (0.0, Align2::LEFT_TOP),
            g,
        );
    }
    if let (Some(why), Some(text), Some(rect)) = (why, &block.why, p.why) {
        let row = g.row(place::COMBO_LINE, BODY);
        let named = text.named.as_deref();
        let job = sentence(named, &why.text, &why_font, QUIET, Some(row), why.width);
        // Named, each part keeps its colour: the style's in window text.
        let ink = named.is_none().then_some(QUIET);
        outlined_at(
            painter,
            &painter.layout_job(job),
            rect.min,
            ink,
            SANS_OUTLINE,
            (0.0, Align2::LEFT_TOP),
            g,
        );
    }
}

/// What a fresh goal's progress row carries after its target at a pick, and whether the cooldowns
/// take their own row: " (510 maxed)", then " · " and the cooldowns while the row still fits the
/// tracker's column; else the cooldowns go on their own row under it. The numbers never run past
/// the plan's column `col`: "(… maxed)" goes first.
fn goal_suffix(painter: &Painter, block: &PickBlock, col: f32, s: Scale) -> (Option<String>, bool) {
    let cooldowns = (!block.cooldowns.is_empty()).then(|| block.cooldowns.join(", "));
    let track = block.combo.as_ref().and_then(|c| c.track.as_ref());
    let Some(track) = track.filter(|t| matches!(t, Track::Stat { .. }) && !t.is_blank()) else {
        return (None, cooldowns.is_some());
    };
    let tc = s.len(place::COMBO_WIDTH);
    let row = Rect::from_min_size(Pos2::ZERO, vec2(tc, s.row(place::COMBO_TRACK, NUMBER)));
    let width = |suffix: &str| track_line(painter, track, row, s, Some(suffix)).map_or(0.0, |l| l.size().x);
    let maxed = block.maxed.as_ref().map(|m| format!(" {m}")).filter(|m| width(m) <= col).unwrap_or_default();
    let joined = cooldowns.map(|c| format!("{maxed} · {c}"));
    match joined {
        Some(joined) if width(&joined) <= tc => (Some(joined), false),
        joined => ((!maxed.is_empty()).then_some(maxed), joined.is_some()),
    }
}

/// The cooldowns on their own quiet row in `rect`, each whole: as many as fit, then "…".
fn cooldowns_line(painter: &Painter, cooldowns: &[String], rect: Rect, s: Scale) -> Arc<Galley> {
    let font = fonts::strong(s.text(BODY));
    let width = measure(painter, &font);
    let shown = |k: usize| {
        let more = if k < cooldowns.len() { "…" } else { "" };
        format!("{}{more}", cooldowns[..k].join(", "))
    };
    let text = (1..=cooldowns.len()).rev().map(shown).find(|t| width(t) <= rect.width());
    // Not even the first fits: it's cut inside.
    let text =
        text.unwrap_or_else(|| cooldowns.first().map_or_else(String::new, |c| cut(c, rect.width(), &width)));
    painter.layout_job(LayoutJob::single_section(text, sans(font.clone(), QUIET, rect.height())))
}

/// A sentence as the pick block draws it (`wrap`): its words, cut at a word with "…" past its
/// rows; the width they wrap to, the narrowest that keeps their rows (balanced); how many rows
/// they take; and whether every word is there.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Wrap {
    pub(crate) text: String,
    pub(crate) width: f32,
    pub(crate) rows: usize,
    pub(crate) whole: bool,
}

/// A wrap's key: the style's name before the sentence ("" without), the sentence, the width and
/// the type's size (their bits), the type's face, and the most rows.
type WrapKey = (String, String, u32, u32, FontFamily, usize);

/// The wraps laid out so far, kept in egui's memory: a sentence is measured once, not every pass.
#[derive(Clone, Default)]
struct Wraps(HashMap<WrapKey, Wrap>);

/// The most wraps kept; one more clears them all.
const WRAPS: usize = 64;
/// The halvings that find a sentence's narrowest wrap: to 1/4096 of its column (0.07 points at
/// 1080p's 300).
const BALANCE_STEPS: usize = 12;

/// Where `Wraps` is kept.
fn wraps_id() -> Id {
    Id::unique("augur-pick-wraps")
}

/// `text` (after "<name>: " in semibold window text, when named) in `font`, `width` wide, in at
/// most `rows` rows: whole if it fits them, else cut after the most words that fit with "…";
/// then wrapped as narrow as keeps its rows, so they come out even. Kept in egui's memory by the
/// sentence, the width, the type and the rows, cleared whole past `WRAPS`.
pub(crate) fn wrap(
    painter: &Painter,
    name: Option<&str>,
    text: &str,
    font: &FontId,
    width: f32,
    rows: usize,
) -> Wrap {
    let key: WrapKey = (
        name.unwrap_or_default().to_owned(),
        text.to_owned(),
        width.to_bits(),
        font.size.to_bits(),
        font.family.clone(),
        rows,
    );
    let ctx = painter.ctx();
    if let Some(kept) = ctx.data_mut(|d| d.get_temp_mut_or_default::<Wraps>(wraps_id()).0.get(&key).cloned())
    {
        return kept;
    }
    // Laid out outside the memory's lock: the fonts take the context's.
    let laid = wrap_now(painter, name, text, font, width, rows);
    ctx.data_mut(|d| {
        let kept = &mut d.get_temp_mut_or_default::<Wraps>(wraps_id()).0;
        if kept.len() >= WRAPS {
            kept.clear();
        }
        kept.insert(key, laid.clone());
    });
    laid
}

/// `wrap`, measured now.
fn wrap_now(
    painter: &Painter,
    name: Option<&str>,
    text: &str,
    font: &FontId,
    width: f32,
    rows: usize,
) -> Wrap {
    let count = |body: &str, w: f32| painter.layout_job(sentence(name, body, font, TEXT, None, w)).rows.len();
    let words: Vec<&str> = text.split_whitespace().collect();
    let all = words.join(" ");
    let whole = count(&all, width) <= rows;
    let text = if whole {
        all
    } else {
        // The most words that fit with "…" after them: none always does, all never does.
        let fits = |k: usize| count(&format!("{}…", words[..k].join(" ")), width) <= rows;
        let (mut lo, mut hi) = (0, words.len());
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if fits(mid) { lo = mid } else { hi = mid }
        }
        format!("{}…", words[..lo].join(" "))
    };
    let n = count(&text, width);
    // The narrowest width that keeps its rows: wider never adds one.
    let (mut lo, mut narrow) = (0.0, width);
    if n > 1 {
        for _ in 0..BALANCE_STEPS {
            let mid = (lo + narrow) / 2.0;
            if count(&text, mid) <= n { narrow = mid } else { lo = mid }
        }
    }
    Wrap { text, width: narrow, rows: n, whole }
}

/// A sentence's layout: "<style>: " in semibold window text when `name` is there, then `text` in
/// `font` and `color`, on rows `row` high (the font's own without), wrapped at `width`.
fn sentence(
    name: Option<&str>,
    text: &str,
    font: &FontId,
    color: Color32,
    row: Option<f32>,
    width: f32,
) -> LayoutJob {
    let format =
        |font: FontId, color| TextFormat { font_id: font, color, line_height: row, ..Default::default() };
    let mut job = LayoutJob::default();
    if let Some(name) = name {
        job.append(&format!("{name}: "), 0.0, format(fonts::strong(font.size), TEXT));
    }
    job.append(text, 0.0, format(font.clone(), color));
    job.wrap = TextWrapping { max_width: width, ..Default::default() };
    job
}

#[cfg(test)]
#[path = "combo_today.rs"]
mod today;

#[cfg(test)]
#[path = "combo_pick.rs"]
mod pick;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::UiFaces;
    use augur_core::icons::Icons;
    use augur_core::overlay::Item;
    use egui::epaint::{RectShape, TextShape};
    use egui::{Context, RawInput, ViewportId};
    use std::collections::{BTreeMap, BTreeSet};

    /// A `side` × `side` PNG of one color.
    fn png(side: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 120, 40, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Icons for every item but 4628 (Horizon Focus).
    fn icons() -> ItemIcons {
        let ids = [4629, 3118, 4005, 3032, 3085, 3153, 3031, 3078, 6676, 2523];
        ItemIcons::new(Icons {
            version: 1,
            png: ids.iter().map(|id| (*id, png(48))).collect::<BTreeMap<_, _>>(),
        })
    }

    fn ashe(expanded: bool) -> Combo {
        let item = |id, name: &str| Item { id, name: name.into() };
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
            items: vec![
                item(4629, "Cosmic Drive"),
                item(3118, "Malignance"),
                item(4005, "Imperial Mandate"),
                item(4628, "Horizon Focus"),
            ],
            rows: vec![],
            expanded,
            destiny: false,
            counts: vec![],
            leads: vec![],
            destiny_ids: vec![],
        }
    }

    /// What `paint` adds at `ppp` pixels per point on a 1080p client, after a second frame (the
    /// first lays the fonts out).
    fn painted(combo: &Combo, ppp: f32) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0) / ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut icons = icons();
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out =
                ctx.run_ui(input.clone(), |ui| paint(ui.painter(), combo, Scale::new(1080, ppp), &mut icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    /// Each outlined line once, by its text: the ink copy, the last of the copies that share its
    /// galley.
    fn lines(shapes: &[Shape]) -> Vec<&TextShape> {
        let texts: Vec<&TextShape> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect();
        texts
            .iter()
            .enumerate()
            .filter(|(i, t)| texts.get(i + 1).is_none_or(|n| !Arc::ptr_eq(&n.galley, &t.galley)))
            .map(|(_, t)| *t)
            .collect()
    }

    fn line<'a>(shapes: &'a [Shape], text: &str) -> &'a TextShape {
        let all = lines(shapes);
        all.iter().copied().find(|t| t.galley.text() == text).unwrap_or_else(|| {
            panic!("no line {text:?} in {:?}", all.iter().map(|t| t.galley.text()).collect::<Vec<_>>())
        })
    }

    /// Each section's text, color and size.
    fn sections(t: &TextShape) -> Vec<(String, Color32, f32)> {
        let job = &t.galley.job;
        job.sections
            .iter()
            .map(|s| {
                let range = usize::from(s.byte_range.start)..usize::from(s.byte_range.end);
                (job.text[range].to_string(), s.format.color, s.format.font_id.size)
            })
            .collect()
    }

    /// Each run of one colour and size: `sections` with neighbours that share both joined, whether
    /// or not egui joined them itself.
    fn runs(sections: Vec<(String, Color32, f32)>) -> Vec<(String, Color32, f32)> {
        let mut out: Vec<(String, Color32, f32)> = Vec::new();
        for (text, color, size) in sections {
            match out.last_mut() {
                Some(last) if (last.1, last.2) == (color, size) => last.0.push_str(&text),
                _ => out.push((text, color, size)),
            }
        }
        out
    }

    fn pictures(shapes: &[Shape]) -> Vec<&RectShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) if r.brush.is_some() => Some(r),
                _ => None,
            })
            .collect()
    }

    fn meshes(shapes: &[Shape]) -> Vec<&Mesh> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Mesh(m) => Some(&**m),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_compact_tracker_writes_its_lines_and_a_row_of_icons() {
        let shapes = painted(&ashe(false), 1.0);
        assert!(matches!(shapes[0], Shape::Mesh(_)), "the shade first");
        let texts: Vec<&str> = lines(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(
            texts,
            vec!["Archmage loop", "haste 85 / 255", "Keep E at rank 1"],
            "no names while fighting"
        );
        let title = line(&shapes, "Archmage loop");
        assert_eq!(title.override_text_color, Some(INK));
        assert!((title.angle - TILT.to_radians()).abs() < 1e-6);
        assert_eq!(title.galley.job.sections[0].format.font_id, fonts::brush(TITLE));
        let p = place::combo(&ashe(false), 0, Scale::new(1080, 1.0));
        let icons: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        assert_eq!(icons, p.icons[..3].to_vec(), "Horizon Focus has no icon: its place stays empty");
        assert!(pictures(&shapes).iter().all(|r| r.corner_radius.nw == CORNER as u8));
    }

    #[test]
    fn the_progress_number_is_a_size_up_in_its_state_color_and_the_words_stay_quiet() {
        for (progress, color) in [(Progress::Far, FAR), (Progress::Near, NEAR), (Progress::Reached, REACHED)]
        {
            let mut c = ashe(false);
            c.track =
                Some(Track::Stat { label: "haste".into(), now: "85".into(), target: "255".into(), progress });
            let shapes = painted(&c, 1.0);
            let t = line(&shapes, "haste 85 / 255");
            let expect = vec![
                ("haste ".into(), QUIET, BODY),
                ("85".into(), color, NUMBER),
                (" / 255".into(), QUIET, BODY),
            ];
            assert_eq!(sections(t), expect, "{progress:?}");
            assert_eq!(t.override_text_color, None, "the ink keeps each part's color");
            let p = place::combo(&c, 0, Scale::new(1080, 1.0));
            assert_eq!(t.pos, p.track.unwrap().min);
        }
    }

    #[test]
    fn a_chain_lists_its_picks_left_and_cuts_after_the_last_whole_one() {
        let mut c = ashe(false);
        c.track = Some(Track::Needs { picks: vec!["Tank Engine".into()], progress: Progress::Near });
        let shapes = painted(&c, 1.0);
        let expect = vec![("needs ".into(), QUIET, BODY), ("Tank Engine".into(), NEAR, NUMBER)];
        assert_eq!(sections(line(&shapes, "needs Tank Engine")), expect);
        let many = ["Goliath", "Tank Engine", "Upgrade Immolate", "Shield Bash"].map(String::from).to_vec();
        c.track = Some(Track::Needs { picks: many, progress: Progress::Far });
        let shapes = painted(&c, 1.0);
        let cut = lines(&shapes)[1];
        let text = cut.galley.text();
        assert!(text.starts_with("needs Goliath") && !text.ends_with(", …"), "{text:?}");
        assert!(text.ends_with('…') && cut.galley.size().x <= place::COMBO_WIDTH, "{text:?}");
        assert_eq!(sections(cut).last().map(|s| s.1), Some(QUIET), "the dots are quiet");
        c.track =
            Some(Track::Needs { picks: vec!["Supercalifragilistic".repeat(3)], progress: Progress::Near });
        let shapes = painted(&c, 1.0);
        let one = lines(&shapes)[1];
        assert!(
            one.galley.text().ends_with('…') && one.galley.size().x <= place::COMBO_WIDTH,
            "one name too long is cut inside"
        );
    }

    #[test]
    fn a_needs_line_without_picks_is_just_the_quiet_word() {
        let mut c = ashe(false);
        c.track = Some(Track::Needs { picks: vec![], progress: Progress::Far });
        let shapes = painted(&c, 1.0);
        assert_eq!(sections(line(&shapes, "needs")), vec![("needs".into(), QUIET, BODY)]);
    }

    #[test]
    fn the_condition_is_violet_italic_beside_its_margin_rule() {
        let shapes = painted(&ashe(false), 1.0);
        let t = line(&shapes, "Keep E at rank 1");
        let format = &t.galley.job.sections[0].format;
        assert_eq!((t.override_text_color, format.color), (Some(CONDITION), CONDITION));
        assert!(format.italics, "no italic face here: the semibold, slanted");
        let p = place::combo(&ashe(false), 0, Scale::new(1080, 1.0));
        let rule = p.rule.unwrap();
        let strokes: Vec<&Mesh> = meshes(&shapes)
            .into_iter()
            .filter(|m| m.vertices.iter().all(|v| rule.expand(4.5).contains(v.pos)))
            .collect();
        let colors: Vec<Color32> = strokes.iter().map(|m| m.vertices[0].color).collect();
        assert_eq!(colors, vec![OUTLINE, CONDITION], "the underlay, then the violet stroke");
    }

    #[test]
    fn a_tip_balances_onto_two_lines() {
        let mut c = ashe(false);
        c.tip =
            Some("Grow huge first; with AP your Q reaches from far, so throw it from behind the wave".into());
        let shapes = painted(&c, 1.0);
        let tip = lines(&shapes)[3];
        let rows: Vec<&str> = tip.galley.text().lines().collect();
        assert_eq!(rows.len(), 2, "{rows:?}");
        let width = |t: &str| t.chars().count() as f32;
        assert!((width(rows[0]) - width(rows[1])).abs() < 12.0, "broken near the middle: {rows:?}");
        assert!(tip.galley.size().x <= place::COMBO_WIDTH && tip.override_text_color == Some(TEXT));
        let p = place::combo(&c, 2, Scale::new(1080, 1.0));
        assert_eq!(tip.pos, p.tip.unwrap().min);
        assert_eq!(pictures(&shapes)[0].rect, p.icons[0], "the icons move down under its two rows");
        c.tip = Some("Grow huge".into());
        let shapes = painted(&c, 1.0);
        let p = place::combo(&c, 1, Scale::new(1080, 1.0));
        assert_eq!(pictures(&shapes)[0].rect, p.icons[0], "a short tip takes one row");
    }

    #[test]
    fn a_fun_style_gets_its_star_and_the_title_moves_over() {
        let mut c = ashe(false);
        c.star = true;
        let shapes = painted(&c, 1.0);
        let p = place::combo(&c, 0, Scale::new(1080, 1.0));
        let title = line(&shapes, "Archmage loop");
        let unstarred = painted(&ashe(false), 1.0);
        let plain = line(&unstarred, "Archmage loop");
        assert!((title.pos - plain.pos - vec2(STAR_TEXT, 0.0)).length() < 0.01, "the title moves over");
        let center = pos2(p.title.left(), p.title.center().y) + STAR_AT;
        let star: Vec<&Mesh> = meshes(&shapes).into_iter().filter(|m| m.vertices.len() == 9).collect();
        let colors: Vec<Color32> = star.iter().map(|m| m.vertices[0].color).collect();
        assert_eq!(
            colors,
            vec![Color32::from_black_alpha(128), OUTLINE, INK],
            "the drop, the underlay, the ink"
        );
        assert_eq!(star[2].vertices[0].pos, center);
        assert!(star[2].vertices.iter().all(|v| (v.pos - center).length() <= STAR / 2.0 + 1e-3));
        let reach =
            |m: &Mesh| m.vertices.iter().map(|v| (v.pos - m.vertices[0].pos).length()).fold(0.0, f32::max);
        assert!((reach(star[1]) - (STAR / 2.0 + 1.75)).abs() < 1e-3, "a 1.75 px underlay");
        assert_eq!(star[0].vertices[0].pos, center + vec2(0.0, 3.0), "a 3 px drop");
        assert!((reach(star[0]) - (STAR / 2.0 + 1.5)).abs() < 1e-3, "the drop 1.5 px wider");
        assert!(meshes(&unstarred).iter().all(|m| m.vertices.len() != 9), "no star without the mark");
    }

    #[test]
    fn a_long_title_is_cut() {
        let mut c = ashe(false);
        c.title = "Upgrade Sword of Blossoming Dawn and Everything After".into();
        let shapes = painted(&c, 1.0);
        let title = lines(&shapes)[0];
        assert!(
            title.galley.text().ends_with('…') && title.galley.size().x <= place::COMBO_WIDTH,
            "{:?}",
            title.galley.text()
        );
    }

    #[test]
    fn the_shade_fades_from_its_middle_to_a_clear_rim() {
        let rect = Rect::from_center_size(pos2(144.0, 370.0), vec2(520.0, 320.0));
        let m = shade(rect);
        assert!(m.is_valid());
        assert_eq!(m.vertices.len(), 1 + 3 * SHADE_SEGMENTS);
        assert_eq!((m.vertices[0].pos, m.vertices[0].color.a()), (rect.center(), 209));
        let rim = &m.vertices[1 + 2 * SHADE_SEGMENTS..];
        assert!(rim.iter().all(|v| v.color.a() == 0 && rect.expand(1e-3).contains(v.pos)));
        assert!((rim[0].pos - rect.right_center()).length() < 1e-3);
        let shapes = painted(&ashe(false), 1.0);
        let first = meshes(&shapes)[0];
        assert_eq!(
            first.vertices[0].pos,
            place::combo(&ashe(false), 0, Scale::new(1080, 1.0)).shade.center()
        );
    }

    #[test]
    fn at_150_percent_everything_is_two_thirds_the_points() {
        let (px, pt) = (painted(&ashe(true), 1.0), painted(&ashe(true), 1.5));
        let (a, b) = (line(&px, "Malignance"), line(&pt, "Malignance"));
        assert!((b.pos - (a.pos.to_vec2() / 1.5).to_pos2()).length() < 0.01);
        assert!((sections(b)[0].2 - BODY / 1.5).abs() < 1e-4);
        let (a, b) = (pictures(&px)[0].rect, pictures(&pt)[0].rect);
        assert!(
            (b.min - (a.min.to_vec2() / 1.5).to_pos2()).length() < 0.01
                && (b.width() - place::COMBO_ICON / 1.5).abs() < 1e-4
        );
    }

    #[test]
    fn two_thousand_frames_add_no_textures_and_no_shapes() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
            ..Default::default()
        };
        let mut icons = icons();
        let combo = ashe(true);
        let mut frame = || {
            let mut out = ctx
                .run_ui(input.clone(), |ui| paint(ui.painter(), &combo, Scale::new(1080, 1.0), &mut icons));
            out.textures_delta.clear();
            out.shapes.len()
        };
        frame();
        let shapes = frame();
        let textures = ctx.tex_manager().read().num_allocated();
        assert_eq!(textures, 1 + 3, "the font atlas and each icon shown, decoded once");
        for _ in 0..2000 {
            assert_eq!(frame(), shapes);
        }
        assert_eq!(ctx.tex_manager().read().num_allocated(), textures);
    }

    #[test]
    fn expanded_each_item_has_its_name() {
        let shapes = painted(&ashe(true), 1.0);
        let p = place::combo(&ashe(true), 0, Scale::new(1080, 1.0));
        for (k, name) in ["Cosmic Drive", "Malignance", "Imperial Mandate"].iter().enumerate() {
            let t = line(&shapes, name);
            assert_eq!((t.pos.x, t.override_text_color), (p.names[k].left(), Some(TEXT)));
        }
        let alone = line(&shapes, "Horizon Focus");
        assert_eq!(alone.pos.x, p.icons[3].left(), "no icon: the name alone at its place");
    }

    /// The glow's alphas over `INK`, from the icon out: the ring, then two fading halo steps.
    const GLOW_ALPHAS: [u8; 3] = [255, 82, 43];

    fn glow_color(k: usize) -> Color32 {
        Color32::from_rgba_unmultiplied(INK.r(), INK.g(), INK.b(), GLOW_ALPHAS[k])
    }

    /// The glow's strokes with their places in paint order: no fill, a glow-coloured stroke.
    fn glows(shapes: &[Shape]) -> Vec<(usize, &RectShape)> {
        let colors: Vec<Color32> = (0..GLOW_ALPHAS.len()).map(glow_color).collect();
        shapes
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                Shape::Rect(r) if r.fill == Color32::TRANSPARENT && colors.contains(&r.stroke.color) => {
                    Some((i, r))
                }
                _ => None,
            })
            .collect()
    }

    fn near_rect(a: Rect, b: Rect) -> bool {
        (a.min - b.min).length() < 1e-4 && (a.max - b.max).length() < 1e-4
    }

    /// What `paint` adds on `ctx`, a 16:9 client `h` px high at `ppp`, at tracker size `size`, the
    /// second frame's, and the tracker's place there.
    fn painted_on(ctx: &Context, c: &Combo, h: i32, ppp: f32, size: u32) -> (Vec<Shape>, ComboPlace) {
        let w = (h as f32 * 16.0 / 9.0).round();
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w, h as f32) / ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let s = Scale::new(h, ppp).sized(size);
        let mut icons = icons();
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint(ui.painter(), c, s, &mut icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        (shapes, place::combo(c, 0, s))
    }

    #[test]
    fn on_the_death_screen_the_destiny_item_glows_red_and_is_labelled_destiny_in_red() {
        let mut c = ashe(true);
        c.destiny = true;
        let shapes = painted(&c, 1.0);
        let p = place::combo(&c, 0, Scale::new(1080, 1.0));
        let label = line(&shapes, "Destiny");
        assert_eq!(
            (label.pos, label.override_text_color, label.angle),
            (p.destiny.unwrap().min, Some(INK), 0.0)
        );
        assert_eq!(label.galley.job.sections[0].format.font_id, fonts::strong(LABEL));
        assert_eq!(label.galley.job.sections[0].format.color, INK);
        let glow = glows(&shapes);
        assert_eq!(glow.len(), 3, "a ring and two halo steps");
        let first = shapes.iter().position(|s| matches!(s, Shape::Rect(r) if r.brush.is_some())).unwrap();
        assert!(first < glow[0].0, "the glow over its icon's own dark ring, not under it");
        for (k, (_, r)) in glow.iter().enumerate() {
            let out = (k + 1) as f32;
            assert_eq!(
                (r.rect, r.stroke.width, r.stroke.color, r.stroke_kind, r.corner_radius),
                (p.icons[0].expand(out), 1.0, glow_color(k), egui::StrokeKind::Inside, (CORNER + out).into()),
                "step {k}"
            );
        }
        let plain = painted(&ashe(true), 1.0);
        assert_eq!(
            shapes.len(),
            plain.len() + 10 + 3,
            "the label's drop, 8 outline copies and ink, and the glow's 3 strokes: no box, no keyline"
        );
        assert_eq!(pictures(&shapes)[1].rect, p.icons[1], "the next icon moves down under it");
        c.expanded = false;
        let compact = painted(&c, 1.0);
        assert!(lines(&compact).iter().all(|t| t.galley.text() != "Destiny"), "the compact has no label");
        assert!(glows(&compact).is_empty(), "nor a glow");
        assert_eq!(compact.len(), painted(&ashe(false), 1.0).len());
    }

    #[test]
    fn on_path_rows_only_row_one_s_first_icon_glows_its_ring_under_the_next_icon_its_halo_over_it() {
        for ppp in [1.0, 1.5] {
            let mut c = jinx();
            c.destiny = true;
            let shapes = painted(&c, ppp);
            let p = place::combo(&c, 0, Scale::new(1080, ppp));
            let glow = glows(&shapes);
            assert_eq!(glow.len(), 3, "@{ppp}");
            let first = p.rows[0].icons[0];
            for (k, (_, r)) in glow.iter().enumerate() {
                assert!(
                    near_rect(r.rect, first.expand((k + 1) as f32 / ppp)),
                    "@{ppp} step {k}: {:?}",
                    r.rect
                );
            }
            let picture = |rect: Rect| {
                shapes
                    .iter()
                    .position(|s| matches!(s, Shape::Rect(r) if r.brush.is_some() && r.rect == rect))
                    .unwrap()
            };
            // `icon()` draws a drop, a ring and the picture: the next icon starts two before its picture.
            let next = picture(p.rows[0].icons[1]) - 2;
            let last = picture(p.rows[0].icons[3]);
            let lift = shapes
                .iter()
                .position(|s| matches!(s, Shape::Text(t) if t.galley.text() == "+3.4%"))
                .unwrap();
            assert!(picture(first) < glow[0].0, "@{ppp}: the ring over its icon's own dark ring");
            assert!(glow[0].0 < next, "@{ppp}: the ring goes under the next icon");
            assert!(
                glow[1..].iter().all(|(i, _)| last < *i && *i < lift),
                "@{ppp}: the halo over the row, before its ±"
            );
        }
    }

    /// `jinx()` dead with Weapon of Destiny's items `ids` (row 1 leads with 3032, row 2 with 6676) and
    /// row 2 leading with `second`.
    fn destined_rows(ids: &[i64], second: i64) -> Combo {
        let mut c = jinx();
        c.rows[1].items[0].item.id = second;
        (c.destiny, c.destiny_ids) = (true, ids.to_vec());
        c
    }

    /// How many glow strokes go round `icon`.
    fn glows_round(shapes: &[Shape], icon: Rect) -> usize {
        glows(shapes).iter().filter(|(_, r)| r.rect.contains_rect(icon) && r.rect != icon).count()
    }

    #[test]
    fn on_the_death_screen_the_other_destiny_item_glows_where_it_leads_row_two() {
        for ppp in [1.0, 1.5] {
            let c = destined_rows(&[3032, 6676], 6676);
            // Row 1's "Destiny" label moves row 2 down.
            let p = place::combo(&c, 0, Scale::new(1080, ppp));
            let (one, two) = (p.rows[0].icons[0], p.rows[1].icons[0]);
            let shapes = painted(&c, ppp);
            assert_eq!((glows_round(&shapes, one), glows_round(&shapes, two)), (3, 3), "@{ppp}: both");
            assert_eq!(
                lines(&shapes).iter().filter(|t| t.galley.text() == "Destiny").count(),
                1,
                "row 1's label"
            );
            for (ids, second, why) in [
                (&[3032, 6676][..], 3032, "row 2 leading with row 1's item"),
                (&[3032][..], 6676, "one item"),
                (&[3032, 4005][..], 6676, "row 2 leads with something else"),
            ] {
                let shapes = painted(&destined_rows(ids, second), ppp);
                assert_eq!((glows_round(&shapes, one), glows_round(&shapes, two)), (3, 0), "@{ppp}: {why}");
            }
            // An item inside a row never glows, nor does the row it's in.
            let shapes = painted(&destined_rows(&[3032, 3085], 6676), ppp);
            let inside = [p.rows[1].icons[0], p.rows[1].icons[1], p.rows[0].icons[1]];
            assert_eq!(inside.map(|icon| glows_round(&shapes, icon)), [0, 0, 0], "@{ppp}");
            // Not the death screen: no glow on any row.
            let mut start = destined_rows(&[3032, 6676], 6676);
            start.title = "Start".into();
            assert!(glows(&painted(&start, ppp)).is_empty(), "@{ppp}: the Start");
        }
    }

    #[test]
    fn row_two_s_glow_never_reaches_its_or_and_stays_inside_the_ink_at_every_size() {
        use augur_core::settings::TRACKER_SIZES;
        let c = destined_rows(&[3032, 6676], 6676);
        for h in [576, 720, 768, 900, 1080, 1440] {
            for size in (TRACKER_SIZES.0..=TRACKER_SIZES.1).step_by(5) {
                for ppp in [1.0, 1.5] {
                    let s = Scale::new(h, ppp).sized(size);
                    let p = place::combo(&c, 0, s);
                    let (two, or) = (p.rows[1].icons[0], p.rows[1].or.expect("row 2's or"));
                    let shapes = painted_scaled(&c, s, &mut icons());
                    let round: Vec<Rect> = glows(&shapes)
                        .iter()
                        .filter(|(_, r)| r.rect.contains_rect(two) && r.rect != two)
                        .map(|(_, r)| r.rect)
                        .collect();
                    let at = format!("{h}p {size} % @{ppp}");
                    assert!(!round.is_empty(), "{at}: the ring at least");
                    for r in round {
                        assert!(r.left() >= or.right(), "{at}: {r:?} into {or:?}");
                        assert!(p.ink.contains_rect(r), "{at}: {r:?} outside {:?}", p.ink);
                    }
                }
            }
        }
    }

    #[test]
    fn the_glow_stops_a_pixel_before_the_next_icon_and_inside_the_ink_at_every_size() {
        // (client height, tracker size) → how many steps fit on row 1 at today's spot (the ring
        // always), at both ppp: the whole pixels between the pictures decide, not the 1080p lengths.
        let pinned = [
            ((1080, 75), 2),
            ((1080, 100), 3),
            ((1080, 145), 3),
            ((1440, 75), 3),
            ((1440, 100), 3),
            ((768, 100), 1),
            ((768, 110), 2),
            ((900, 90), 2),
            // 3.33 px as laid out, a whole 4 on screen.
            ((900, 100), 3),
            ((900, 120), 3),
            ((720, 100), 1),
            ((720, 115), 2),
            ((576, 75), 1),
            ((576, 100), 1),
            // 2.99 px between the pictures as laid out, a whole 3 on screen: room for one halo step.
            ((576, 140), 2),
            ((576, 145), 2),
        ];
        let mut paths = jinx();
        paths.destiny = true;
        let mut single = paths.clone();
        single.rows[0].items.truncate(1);
        let mut named = ashe(true);
        named.destiny = true;
        let mut seen = 0;
        for h in [576, 720, 768, 900, 1080, 1440] {
            for ppp in [1.0, 1.5] {
                let ctx = Context::default();
                fonts::install(&ctx, UiFaces::default());
                for size in (75..=145).step_by(5) {
                    for (c, alone) in [(&paths, false), (&single, true), (&named, true)] {
                        let case = format!(
                            "{h}p {size} % @{ppp}, {} row 1 items",
                            c.rows.first().map_or(0, |r| r.items.len())
                        );
                        let (shapes, p) = painted_on(&ctx, c, h, ppp, size);
                        let glow = glows(&shapes);
                        assert!(!glow.is_empty(), "{case}: a glow");
                        let step = glow[0].1.stroke.width;
                        assert!(glow.iter().all(|(_, r)| r.stroke.width == step), "{case}: one step");
                        assert!(step * ppp >= 1.0 - 1e-4, "{case}: a step is a screen pixel at least");
                        assert!(
                            glow.iter().all(|(_, r)| p.ink.contains_rect(r.rect)),
                            "{case}: inside the ink"
                        );
                        // In screen pixels, as the tessellator snaps the picture and each stroke's
                        // outer edge: step k is k + 1 whole pixels out of the picture on every side.
                        let px = |v: f32| (v * ppp).round();
                        let icon = p.rows.first().map_or_else(|| p.icons[0], |r| r.icons[0]);
                        for (k, (_, r)) in glow.iter().enumerate() {
                            let d = (k + 1) as f32;
                            let out = (
                                px(icon.min.x) - px(r.rect.min.x),
                                px(icon.min.y) - px(r.rect.min.y),
                                px(r.rect.max.x) - px(icon.max.x),
                                px(r.rect.max.y) - px(icon.max.y),
                            );
                            assert_eq!(out, (d, d, d, d), "{case}: step {k} in whole pixels");
                        }
                        if alone {
                            assert_eq!(glow.len(), 3, "{case}: nothing beside it");
                            continue;
                        }
                        // The next icon's picture starts at pixel `px(next)`.
                        let next = p.rows[0].icons[1].left();
                        let ring = glow[0].1.rect.right();
                        assert!(px(ring) <= px(next), "{case}: the ring is never on the next icon");
                        if glow.len() > 1 {
                            let outer = glow.last().unwrap().1.rect.right();
                            assert!(px(next) - px(outer) >= 1.0, "{case}: the halo stops a pixel before it");
                        }
                        // As many steps as the pixels between the pictures hold, one left dark.
                        let between = px(next) - px(icon.max.x);
                        assert_eq!(
                            glow.len() as f32,
                            (between - 1.0).clamp(1.0, 3.0),
                            "{case}: {between} px between"
                        );
                        if let Some((_, n)) = pinned.iter().find(|(k, _)| *k == (h, size)) {
                            assert_eq!(glow.len(), *n, "{case}");
                            seen += 1;
                        }
                    }
                }
            }
        }
        assert_eq!(seen, pinned.len() * 2, "every pinned case, at both ppp");
    }

    #[test]
    fn the_start_s_destiny_part_keeps_today_s_quiet_label_and_no_glow() {
        let part = Item { id: 3032, name: "Yun Tal Wildarrows".into() };
        let c = Combo { items: vec![part], counts: vec![1], destiny: true, ..start() };
        let shapes = painted(&c, 1.0);
        assert_eq!(pictures(&shapes).len(), 1, "its part has its icon");
        assert!(glows(&shapes).is_empty(), "no glow on the Start");
        assert_eq!(line(&shapes, "Destiny").override_text_color, Some(QUIET));
    }

    #[test]
    fn a_destiny_item_without_its_icon_has_no_glow_but_its_red_label() {
        let horizon = Item { id: 4628, name: "Horizon Focus".into() };
        let mut paths = jinx();
        paths.destiny = true;
        paths.rows[0].items[0].item = horizon.clone();
        let mut named = ashe(true);
        named.destiny = true;
        named.items[0] = horizon;
        let mut owned = jinx();
        owned.destiny = true;
        owned.rows[0].items[0].owned = true;
        for c in [paths, named, owned] {
            let shapes = painted(&c, 1.0);
            let p = place::combo(&c, 0, Scale::new(1080, 1.0));
            assert!(
                glows(&shapes).is_empty(),
                "{} rows: no glow on a blank slot or an owned item",
                c.rows.len()
            );
            let label = line(&shapes, "Destiny");
            assert_eq!((label.pos, label.override_text_color), (p.destiny.unwrap().min, Some(INK)));
        }
    }

    /// The "Start" tracker: Hecarim's main build on 16.23 starts Boots, two Long Swords and a Tear.
    fn start() -> Combo {
        let item = |id, name: &str| Item { id, name: name.into() };
        Combo {
            title: "Start".into(),
            star: false,
            track: None,
            condition: None,
            tip: None,
            items: vec![item(1001, "Boots"), item(1036, "Long Sword"), item(3070, "Tear of the Goddess")],
            rows: vec![],
            expanded: true,
            destiny: false,
            counts: vec![1, 2, 1],
            leads: vec![],
            destiny_ids: vec![],
        }
    }

    /// The Start with Weapon of Destiny's two items, Stormsurge at 52.9 % and Rabadon's Deathcap at
    /// 51.4 % (on two test icons), each from its part; with `shared`, one part for both.
    fn destiny_start(shared: bool) -> Combo {
        let item = |id, name: &str| Item { id, name: name.into() };
        let lead = |id, name, rate, part| Lead { item: item(id, name), rate, part };
        let parts = if shared {
            vec![item(4005, "Needlessly Large Rod")]
        } else {
            vec![item(4005, "Hextech Alternator"), item(3032, "Needlessly Large Rod")]
        };
        Combo {
            counts: vec![1; parts.len()],
            items: parts,
            destiny: true,
            leads: vec![
                lead(4629, "Stormsurge", Some(5290), 0),
                lead(3118, "Rabadon's Deathcap", Some(5140), usize::from(!shared)),
            ],
            ..start()
        }
    }

    /// What `paint` adds for `combo` at `s` (its size and pixels per point) on a 1920 × 1080 screen.
    fn painted_scaled(combo: &Combo, s: Scale, icons: &mut ItemIcons) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0) / s.ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(s.ppp);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint(ui.painter(), combo, s, icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    #[test]
    fn the_destiny_start_tags_its_title_and_shows_each_item_with_its_rate_and_its_part_under_it() {
        let s = Scale::new(1080, 1.0);
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        let c = destiny_start(false);
        let (shapes, p) = (painted(&c, 1.0), place::combo(&c, 0, s));
        let (title, tag) = (line(&shapes, "Start"), line(&shapes, "Destiny weapon"));
        assert_eq!(tag.override_text_color, Some(QUIET));
        // The tilted title turns about its left middle: its row's left is where it starts.
        assert!(near(tag.pos.x, p.title.left() + title.galley.size().x + s.len(10.0)), "{:?}", tag.pos);
        assert!(
            near(tag.pos.y + tag.galley.size().y / 2.0, p.title.center().y + s.len(1.0)),
            "{:?}",
            tag.pos
        );
        let storm = line(&shapes, "Stormsurge52.9%");
        assert_eq!(sections(storm), vec![("Stormsurge".into(), TEXT, BODY), ("52.9%".into(), QUIET, BODY)]);
        assert_eq!(storm.pos, p.leads[0].name.min);
        assert_eq!(line(&shapes, "Rabadon's Deathcap51.4%").pos, p.leads[1].name.min);
        assert_eq!(line(&shapes, "Hextech Alternator").pos, p.names[0].min);
        assert_eq!(line(&shapes, "Needlessly Large Rod").pos, p.names[1].min);
        let pics: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        let want = [p.leads[0].icon, p.icons[0], p.leads[1].icon, p.icons[1]];
        assert!(pics.len() == 4 && want.iter().all(|w| pics.contains(w)), "{pics:?}");
        assert!(lines(&shapes).iter().all(|t| t.galley.text() != "Destiny"), "the tag says it, no label");
        assert!(glows(&shapes).is_empty(), "no glow on the Start");
        let c = destiny_start(true);
        let (shapes, p) = (painted(&c, 1.0), place::combo(&c, 0, s));
        assert_eq!(line(&shapes, "Needlessly Large Rod").pos, p.names[0].min, "a shared part once");
        assert_eq!(pictures(&shapes).len(), 3);
    }

    #[test]
    fn a_long_destiny_item_name_is_cut_before_its_rate_which_stays_whole() {
        // The longest name on the list, and one too long for the column at any size (the test font is
        // narrower than the game's, so a real name may fit whole here).
        for name in
            ["Blade of The Ruined King", "Blade of The Ruined King, Sword of the Divine and Essence Reaver"]
        {
            let mut c = destiny_start(false);
            c.leads[0].item.name = name.into();
            c.leads[0].rate = Some(5310);
            for size in (75..=145).step_by(5) {
                for ppp in [1.0, 1.5] {
                    let s = Scale::new(1080, ppp).sized(size);
                    let (shapes, p) = (painted_scaled(&c, s, &mut icons()), place::combo(&c, 0, s));
                    let blade =
                        lines(&shapes).into_iter().find(|t| t.pos == p.leads[0].name.min).expect("the name");
                    let parts = sections(blade);
                    let at = format!("{name:?} {size} {ppp}: {parts:?}");
                    assert_eq!(parts.last().map(|p| p.0.as_str()), Some("53.1%"), "{at}: the rate whole");
                    assert!(parts[0].0 == name || parts[0].0.ends_with('…'), "{at}");
                    assert!(name.len() < 30 || parts[0].0.ends_with('…'), "{at}: cut");
                    assert!(blade.pos.x + blade.galley.size().x <= p.leads[0].name.right() + 0.01, "{at}");
                }
            }
        }
    }

    #[test]
    fn a_destiny_item_without_a_rate_is_its_name_alone() {
        let s = Scale::new(1080, 1.0);
        let mut c = destiny_start(false);
        c.leads[1].rate = None;
        let (shapes, p) = (painted(&c, 1.0), place::combo(&c, 0, s));
        let rabadon = lines(&shapes).into_iter().find(|t| t.pos == p.leads[1].name.min).expect("its line");
        assert_eq!(
            sections(rabadon),
            vec![("Rabadon's Deathcap".into(), TEXT, BODY)],
            "no number, never 0.0%"
        );
        assert_eq!(rabadon.override_text_color, Some(TEXT), "the whole line in the name's color");
        assert_eq!(line(&shapes, "Stormsurge52.9%").pos, p.leads[0].name.min, "the other keeps its rate");
    }

    #[test]
    fn a_destiny_item_or_part_without_its_icon_is_named_in_the_icon_s_place_on_its_row() {
        let mut c = destiny_start(false);
        // No icon for Rabadon's Deathcap, nor for its part.
        (c.leads[1].item.id, c.items[1].id) = (9001, 9002);
        for (size, ppp) in [(100, 1.0), (75, 1.0), (145, 1.5)] {
            let s = Scale::new(1080, ppp).sized(size);
            let (shapes, p) = (painted_scaled(&c, s, &mut icons()), place::combo(&c, 0, s));
            assert_eq!(pictures(&shapes).len(), 2, "{size} {ppp}: Stormsurge's and Hextech Alternator's");
            let lead = lines(&shapes).into_iter().find(|t| t.galley.text().starts_with("Rabadon"));
            assert_eq!(lead.expect("the name").pos, p.leads[1].icon.min, "{size} {ppp}");
            let part = lines(&shapes).into_iter().find(|t| t.galley.text() == "Needlessly Large Rod");
            // At the icon's left, on its name's row like the other part's name.
            let want = pos2(p.icons[1].left(), p.names[1].top());
            assert_eq!(part.expect("the part").pos, want, "{size} {ppp}");
            assert_eq!(line(&shapes, "Hextech Alternator").pos, p.names[0].min, "{size} {ppp}");
        }
    }

    #[test]
    fn a_counted_item_reads_its_count_quiet_after_its_name() {
        let shapes = painted(&start(), 1.0);
        let texts: Vec<&str> = lines(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(texts, vec!["Start", "Boots", "Long Sword ×2", "Tear of the Goddess"]);
        let two = line(&shapes, "Long Sword ×2");
        assert_eq!(sections(two), vec![("Long Sword".into(), TEXT, BODY), (" ×2".into(), QUIET, BODY)]);
        assert_eq!(two.override_text_color, None, "each part keeps its color");
        assert_eq!(line(&shapes, "Boots").override_text_color, Some(TEXT), "one of it: no count");
        let mut long = start();
        long.items[1].name = "Long Sword with a name far too long for the tracker's column".into();
        let shapes = painted(&long, 1.0);
        let p = place::combo(&long, 0, Scale::new(1080, 1.0));
        let cut = lines(&shapes)[2];
        let room = p.names[1].right() - p.icons[1].left();
        assert!(
            cut.galley.text().ends_with("… ×2") && cut.galley.size().x <= room,
            "{:?}",
            cut.galley.text()
        );
    }

    /// A path row of `ids` (each with whether you own it) and its lift.
    fn row(items: &[(i64, bool)], lift: Option<i16>) -> PathRow {
        use augur_core::builds::RowItem;
        let items = items
            .iter()
            .map(|(id, owned)| RowItem { item: Item { id: *id, name: String::new() }, owned: *owned });
        PathRow { items: items.collect(), lift, popular: false }
    }

    /// Jinx dead, no style: Yun Tal's path at +3.4, then The Collector's at +2.5.
    fn jinx() -> Combo {
        let mut c = ashe(true);
        (c.title, c.track, c.condition) = ("Core build".into(), None, None);
        let first = [(3032, false), (3085, false), (3031, false), (2523, false)];
        let second = [(6676, false), (3085, false), (3031, false), (2523, false)];
        c.rows = vec![row(&first, Some(34)), row(&second, Some(25))];
        c
    }

    /// A stroke's one colour.
    fn solid(mode: &egui::epaint::ColorMode) -> Color32 {
        match mode {
            egui::epaint::ColorMode::Solid(c) => *c,
            _ => Color32::TRANSPARENT,
        }
    }

    /// The ✓ strokes: the line paths, in paint order.
    fn checks(shapes: &[Shape]) -> Vec<&egui::epaint::PathShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Path(p) if !p.closed => Some(p),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn path_rows_draw_four_icons_each_where_place_puts_them_and_no_names() {
        let shapes = painted(&jinx(), 1.0);
        let p = place::combo(&jinx(), 0, Scale::new(1080, 1.0));
        let drawn: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        let placed: Vec<Rect> = p.rows.iter().flat_map(|r| r.icons.clone()).collect();
        assert_eq!(drawn, placed, "eight icons");
        assert!(pictures(&shapes).iter().all(|r| r.corner_radius.nw == CORNER as u8));
        let texts: Vec<&str> = lines(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(texts, vec!["Core build", "+3.4%", "+2.5%", "or"], "no item names");
        assert!(checks(&shapes).is_empty(), "nothing owned, nothing done");
    }

    #[test]
    fn the_lift_is_signed_with_a_quiet_percent_teal_from_plus_one_red_from_minus_one() {
        let cases = [
            (34, "+3.4", REACHED),
            (10, "+1.0", REACHED),
            (9, "+0.9", QUIET),
            (0, "0.0", QUIET),
            (-9, "\u{2212}0.9", QUIET),
            (-10, "\u{2212}1.0", FAR),
            (-14, "\u{2212}1.4", FAR),
        ];
        for (lift, number, color) in cases {
            let mut c = jinx();
            c.rows[0].lift = Some(lift);
            let shapes = painted(&c, 1.0);
            let t = line(&shapes, &format!("{number}%"));
            // A quiet number and its quiet "%" read as one run.
            let expect = match color {
                QUIET => vec![(format!("{number}%"), QUIET, LABEL)],
                _ => vec![(number.into(), color, LABEL), ("%".into(), QUIET, LABEL)],
            };
            assert_eq!(runs(sections(t)), expect, "{lift}");
            assert_eq!(t.override_text_color, None, "each part keeps its colour");
            let p = place::combo(&c, 0, Scale::new(1080, 1.0));
            assert_eq!(t.pos, p.rows[0].lift.min, "{lift}");
        }
    }

    #[test]
    fn colour_runs_join_neighbours_of_one_colour_and_size_only() {
        let s = |text: &str, color: Color32, size: f32| (text.to_string(), color, size);
        let quiet = vec![s("+0.9", QUIET, 12.0), s("%", QUIET, 12.0)];
        assert_eq!(runs(quiet), vec![s("+0.9%", QUIET, 12.0)]);
        assert_eq!(runs(vec![s("+3.4", REACHED, 12.0), s("%", QUIET, 12.0)]).len(), 2, "two colours");
        assert_eq!(runs(vec![s("+3.4", QUIET, 12.0), s("%", QUIET, 16.0)]).len(), 2, "two sizes");
    }

    #[test]
    fn a_style_row_draws_its_icons_and_no_number() {
        let mut c = jinx();
        c.rows[0] = row(&[(4629, false), (3118, false)], None);
        let shapes = painted(&c, 1.0);
        let texts: Vec<&str> = lines(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(texts, vec!["Core build", "+2.5%", "or"]);
        assert_eq!(pictures(&shapes)[..2].iter().map(|r| r.rect).collect::<Vec<_>>(), {
            let p = place::combo(&c, 0, Scale::new(1080, 1.0));
            p.rows[0].icons.clone()
        });
    }

    #[test]
    fn an_owned_item_is_dimmed_with_a_teal_check_inside_its_lower_right_corner() {
        let mut c = jinx();
        c.rows[0].items[1].owned = true;
        let shapes = painted(&c, 1.0);
        let at = place::combo(&c, 0, Scale::new(1080, 1.0)).rows[0].icons[1];
        let dims: Vec<&RectShape> = shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Rect(r) if r.brush.is_none() && r.fill == Color32::from_black_alpha(150) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(dims.len(), 1);
        assert_eq!((dims[0].rect, dims[0].corner_radius.nw), (at, CORNER as u8));
        let strokes: Vec<(f32, Color32)> =
            checks(&shapes).iter().map(|p| (p.stroke.width, solid(&p.stroke.color))).collect();
        let (under, over) = CHECK_WIDTH;
        assert_eq!(strokes, vec![(under, OUTLINE), (over, REACHED)], "the underlay, then the teal");
        let corner = at.right_bottom() - Vec2::splat(CHECK + CHECK_IN);
        let expect = CHECK_POINTS.map(|v| corner + v * CHECK);
        for (got, want) in checks(&shapes)[1].points.iter().zip(expect) {
            assert!((*got - want).length() < 0.01, "{got:?} {want:?}");
        }
        for check in checks(&shapes) {
            assert!(
                at.expand(0.01).contains_rect(Shape::Path(check.clone()).visual_bounding_rect()),
                "inside"
            );
        }
    }

    #[test]
    fn row_two_has_a_quiet_or_set_against_its_box_left_of_the_icons() {
        for ppp in [1.0, 1.5] {
            let shapes = painted(&jinx(), ppp);
            let or = place::combo(&jinx(), 0, Scale::new(1080, ppp)).rows[1].or.unwrap();
            let t = line(&shapes, "or");
            assert_eq!((t.override_text_color, sections(t)[0].2), (Some(QUIET), LABEL / ppp), "{ppp}");
            assert!((t.pos.x + t.galley.size().x - or.right()).abs() < 0.01 && t.pos.y == or.top(), "{ppp}");
            assert!(t.pos.x >= or.left(), "the \"or\" fits its box at {ppp}");
            assert_eq!(
                lines(&shapes).iter().filter(|t| t.galley.text() == "or").count(),
                1,
                "row 2 only, {ppp}"
            );
        }
    }

    /// The Start's two rows: Long Sword and Guardian's Blade (+2.8), then two Daggers (+0.4), popular.
    fn start_two() -> Combo {
        let mut c = jinx();
        c.title = "Start".into();
        c.rows = vec![
            row(&[(1036, false), (3177, false)], Some(28)),
            row(&[(1042, false), (1042, false)], Some(4)),
        ];
        c.rows[1].popular = true;
        c
    }

    #[test]
    fn the_popular_row_reads_its_lift_then_a_quiet_popular_and_the_best_row_only_its_lift() {
        for ppp in [1.0, 1.5] {
            let shapes = painted(&start_two(), ppp);
            let t = line(&shapes, "+0.4% popular");
            assert_eq!(runs(sections(t)), vec![("+0.4% popular".into(), QUIET, LABEL / ppp)], "{ppp}");
            assert_eq!(t.pos, place::combo(&start_two(), 0, Scale::new(1080, ppp)).rows[1].lift.min);
            let best = line(&shapes, "+2.8%");
            assert_eq!(
                runs(sections(best)),
                vec![("+2.8".into(), REACHED, LABEL / ppp), ("%".into(), QUIET, LABEL / ppp)]
            );
            assert_eq!(lines(&shapes).iter().filter(|t| t.galley.text().contains("popular")).count(), 1);
        }
    }

    #[test]
    fn popular_fits_its_line_box_after_four_icons_at_any_lift() {
        for ppp in [1.0, 1.5] {
            let mut c = start_two();
            c.rows[1] = row(&[(1036, false), (1036, false), (1042, false), (3177, false)], Some(-327));
            c.rows[1].popular = true;
            let shapes = painted(&c, ppp);
            let t = line(&shapes, "\u{2212}32.7% popular");
            let at = place::combo(&c, 0, Scale::new(1080, ppp)).rows[1].lift;
            assert!(
                t.pos.x + t.galley.size().x <= at.right() + 0.01,
                "{ppp}: {} past {}",
                t.galley.size().x,
                at.width()
            );
        }
    }

    #[test]
    fn an_item_without_an_icon_leaves_its_slot_empty_and_the_rest_keep_their_places() {
        // As in the compact row: no name stands in, and nothing moves up to fill the gap.
        let mut c = jinx();
        c.rows[0].items[1].item = Item { id: 4628, name: "Horizon Focus".into() };
        let shapes = painted(&c, 1.0);
        let p = place::combo(&c, 0, Scale::new(1080, 1.0));
        let mut placed: Vec<Rect> = p.rows.iter().flat_map(|r| r.icons.clone()).collect();
        placed.remove(1);
        let drawn: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        assert_eq!(drawn, placed, "seven icons, row 1's second slot empty");
        assert_eq!(
            p.rows,
            place::combo(&jinx(), 0, Scale::new(1080, 1.0)).rows,
            "every place as with its icon"
        );
        assert_eq!(line(&shapes, "+3.4%").pos, p.rows[0].lift.min);
        let texts: Vec<&str> = lines(&shapes).iter().map(|t| t.galley.text()).collect();
        assert_eq!(texts, vec!["Core build", "+3.4%", "+2.5%", "or"], "no name in the slot");
    }

    #[test]
    fn an_owned_item_without_an_icon_gets_no_done_mark_on_its_blank_slot() {
        let mut c = jinx();
        c.rows[0].items[1].item = Item { id: 4628, name: "Horizon Focus".into() };
        c.rows[0].items[1].owned = true;
        let shapes = painted(&c, 1.0);
        assert!(checks(&shapes).is_empty(), "no ✓");
        let dims = shapes.iter().filter(|s| {
            matches!(s, Shape::Rect(r) if r.brush.is_none() && r.fill == Color32::from_black_alpha(DONE_DIM))
        });
        assert_eq!(dims.count(), 0, "no dim square");
        c.rows[0].items[1].item.id = 3085;
        assert_eq!(checks(&painted(&c, 1.0)).len(), 2, "with its icon, the ✓ and its underlay");
    }

    #[test]
    fn the_widest_lift_fits_its_box_and_destiny_sits_under_row_ones_first_icon() {
        for ppp in [1.0, 1.5] {
            let mut c = jinx();
            (c.rows[0].lift, c.destiny) = (Some(100), true);
            let shapes = painted(&c, ppp);
            let p = place::combo(&c, 0, Scale::new(1080, ppp));
            let t = line(&shapes, "+10.0%");
            assert!(p.rows[0].lift.contains_rect(Rect::from_min_size(t.pos, t.galley.size())), "{ppp}");
            assert_eq!(line(&shapes, "Destiny").pos, p.destiny.unwrap().min);
        }
    }

    #[test]
    fn the_type_is_70_percent_and_no_text_is_under_12_px_at_1080p() {
        assert_eq!((TITLE, BODY, NUMBER, LABEL), (20.0, 13.0, 16.0, 12.0), "before: 28, 18, 23, 16");
        assert_eq!((STAR, CHECK, CHECK_IN, CHECK_WIDTH, CORNER), (12.0, 12.0, 2.0, (4.0, 2.0), 3.0));
        let mut paths = jinx();
        (paths.destiny, paths.star, paths.rows[1].lift) = (true, true, Some(-14));
        let mut chain = ashe(false);
        chain.track = Some(Track::Needs { picks: vec!["Tank Engine".into()], progress: Progress::Near });
        chain.tip = Some("Grow huge; with AP, Q reaches from far".into());
        for c in [ashe(false), ashe(true), paths, start(), chain] {
            for t in lines(&painted(&c, 1.0)) {
                assert!(sections(t).iter().all(|s| s.2 >= 12.0), "{:?}", sections(t));
            }
        }
    }

    #[test]
    fn two_thousand_frames_of_path_rows_add_no_textures_and_no_shapes() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
            ..Default::default()
        };
        let mut icons = icons();
        let mut combo = jinx();
        combo.rows[1].items[0].owned = true;
        let mut frame = || {
            let mut out = ctx
                .run_ui(input.clone(), |ui| paint(ui.painter(), &combo, Scale::new(1080, 1.0), &mut icons));
            out.textures_delta.clear();
            out.shapes.len()
        };
        frame();
        let shapes = frame();
        let textures = ctx.tex_manager().read().num_allocated();
        assert_eq!(textures, 1 + 5, "the font atlas and the five items' icons, decoded once");
        for _ in 0..2000 {
            assert_eq!(frame(), shapes);
        }
        assert_eq!(ctx.tex_manager().read().num_allocated(), textures);
    }

    #[test]
    fn every_style_name_in_the_list_fits_the_tracker_title_whole() {
        // The title is in the bundled Caveat Brush, so this measures what Windows draws.
        let (list, _) = augur_core::styles::StylePack::from_json(include_str!("../../../data/styles.json"))
            .expect("the shipped list loads");
        // A chain name too long for the title (measured 2026-12-09), so the check is seen to fail.
        let too_long = "Mystic Punch + The Boom and the Bass chain";
        // The widest drafted unique style, so the room the ✦ leaves is measured before LIVE too.
        let extra = [("Heartsteel Pantheon", true), (too_long, false)];
        let names = list.styles.iter().map(|s| (s.name.as_str(), s.fun)).chain(extra);
        let names: Vec<(&str, bool)> = names.collect();
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let s = Scale::new(1080, 1.0);
        let mut titles = BTreeSet::new();
        // The second frame, once the fonts are laid out.
        for frame in 0..2 {
            let mut out = ctx.run_ui(RawInput::default(), |ui| {
                for (name, star) in names.iter().filter(|_| frame == 1) {
                    let combo = Combo { title: name.to_string(), star: *star, ..ashe(false) };
                    title(ui.painter(), &combo, &place::combo(&combo, 0, s), s);
                }
            });
            out.textures_delta.clear();
            let shapes: Vec<Shape> = out.shapes.into_iter().map(|c| c.shape).collect();
            titles = lines(&shapes).iter().map(|t| t.galley.text().to_string()).collect();
        }
        let cut: Vec<&String> = titles.iter().filter(|t| t.ends_with('…')).collect();
        assert_eq!(cut, ["Mystic Punch + The Boom and…"], "only the long one is cut");
        let unique: BTreeSet<&str> = names.iter().map(|(name, _)| *name).collect();
        assert_eq!(titles.len(), unique.len(), "one title for each name");
    }

    /// What `paint_at` adds on a 1080p client at one pixel per point, with the tracker at `s`'s size
    /// and its column at `at`.
    fn painted_at(combo: &Combo, s: Scale, at: Option<(i32, i32)>) -> Vec<Shape> {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(1.0);
        let mut icons = icons();
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint_at(ui.painter(), combo, s, at, &mut icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    #[test]
    fn at_75_percent_no_text_is_under_10_px_and_the_rest_just_shrinks() {
        let mut paths = jinx();
        (paths.destiny, paths.star, paths.rows[1].lift) = (true, true, Some(-14));
        let mut chain = ashe(false);
        chain.track = Some(Track::Needs { picks: vec!["Tank Engine".into()], progress: Progress::Near });
        chain.tip = Some("Grow huge; with AP, Q reaches from far".into());
        let s = Scale::new(1080, 1.0).sized(75);
        for c in [ashe(false), ashe(true), paths.clone(), start(), chain] {
            for t in lines(&painted_at(&c, s, None)) {
                assert!(sections(t).iter().all(|x| x.2 >= 10.0), "{:?}", sections(t));
            }
        }
        let shapes = painted_at(&ashe(false), s, None);
        let haste =
            vec![("haste ".into(), QUIET, 10.0), ("85".into(), FAR, 12.0), (" / 255".into(), QUIET, 10.0)];
        assert_eq!(
            sections(line(&shapes, "haste 85 / 255")),
            haste,
            "13 × 0.75 floored at 10; 16 × 0.75 is 12"
        );
        assert_eq!(line(&shapes, "Archmage loop").galley.job.sections[0].format.font_id, fonts::brush(15.0));
        let shapes = painted_at(&paths, s, None);
        assert_eq!(sections(line(&shapes, "or"))[0].2, 10.0, "12 × 0.75 is 9: floored");
        let p = place::combo_at(&paths, 0, s, None);
        assert_eq!(line(&shapes, "Destiny").pos, p.destiny.unwrap().min);
    }

    #[test]
    fn the_icons_ring_and_drop_keep_their_size_at_any_tracker_size() {
        for size in [75, 100, 145] {
            let s = Scale::new(1080, 1.0).sized(size);
            let shapes = painted_at(&ashe(true), s, None);
            let p = place::combo_at(&ashe(true), 0, s, None);
            let rects: Vec<&RectShape> = shapes
                .iter()
                .filter_map(|s| match s {
                    Shape::Rect(r) => Some(r),
                    _ => None,
                })
                .collect();
            assert_eq!(rects.len(), 9, "three icons: a drop, a ring and the picture each");
            for (k, icon) in p.icons[..3].iter().enumerate() {
                let (drop, ring, picture) = (rects[3 * k], rects[3 * k + 1], rects[3 * k + 2]);
                assert_eq!(picture.rect, *icon, "{size}");
                assert_eq!(ring.rect, icon.expand(2.0), "{size}: a 2 px ring");
                assert_eq!(drop.rect, icon.expand(2.0).translate(vec2(0.0, 3.0)), "{size}: a 3 px drop");
            }
        }
    }

    #[test]
    fn at_145_percent_at_a_moved_spot_every_mark_is_where_place_puts_it() {
        let (s, at) = (Scale::new(1080, 1.0).sized(145), Some((1610, 300)));
        let shapes = painted_at(&ashe(true), s, at);
        let p = place::combo_at(&ashe(true), 0, s, at);
        let icons: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        assert_eq!(icons, p.icons[..3].to_vec());
        assert_eq!(line(&shapes, "haste 85 / 255").pos, p.track.unwrap().min);
        assert_eq!(line(&shapes, "Malignance").pos.x, p.names[1].left());
        assert_eq!(meshes(&shapes)[0].vertices[0].pos, p.shade.center(), "the shade goes with it");
        let title = line(&shapes, "Archmage loop");
        assert_eq!(title.galley.job.sections[0].format.font_id, fonts::brush(s.text(TITLE)));
        assert_eq!(p.title.min, pos2(1610.0, 300.0), "the column's top-left is the spot");
    }

    /// What `paint` adds on `ctx` at `ppp` pixels per point on a 1080p client, the second frame's.
    fn frame(
        ctx: &Context,
        ppp: f32,
        icons: &mut ItemIcons,
        paint: impl Fn(&Painter, &mut ItemIcons),
    ) -> Vec<Shape> {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0) / ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint(ui.painter(), icons));
            out.textures_delta.clear();
            shapes = out.shapes.into_iter().map(|c| c.shape).collect();
        }
        shapes
    }

    /// Every shape the fight's tracker takes: compact and expanded, a chain cut after its last
    /// whole pick, one whose first pick fits only without its "…", and one with no picks, a ✦
    /// with Destiny, a tip on two rows and on one, a title too long, every colour, the Start (also
    /// Weapon of Destiny's), path rows with an owned item and an empty slot.
    fn fight_combos() -> Vec<Combo> {
        let needs = |picks: &[&str], progress| {
            Some(Track::Needs { picks: picks.iter().map(|p| p.to_string()).collect(), progress })
        };
        let mut chain = ashe(false);
        (chain.track, chain.condition) =
            (needs(&["Goliath", "Tank Engine", "Upgrade Immolate", "Shield Bash"], Progress::Far), None);
        let mut none = ashe(false);
        none.track = needs(&[], Progress::Near);
        let mut inside = ashe(false);
        inside.track = needs(&[&"Supercalifragilistic".repeat(3)], Progress::Near);
        // Today Goliath goes unseen here.
        let mut dropped = ashe(false);
        (dropped.track, dropped.condition) = (needs(&[DROPPED, "Goliath"], Progress::Far), None);
        let mut starred = ashe(true);
        (starred.star, starred.destiny) = (true, true);
        let mut tip = ashe(false);
        tip.tip =
            Some("Grow huge first; with AP your Q reaches from far, so throw it from behind the wave".into());
        let mut short = ashe(false);
        short.tip = Some("Grow huge".into());
        let mut long = ashe(false);
        long.title = "Upgrade Sword of Blossoming Dawn and Everything After".into();
        let mut reached = ashe(false);
        reached.track = Some(Track::Stat {
            label: "haste".into(),
            now: "255".into(),
            target: "255".into(),
            progress: Progress::Reached,
        });
        let mut owned = jinx();
        (owned.rows[0].items[1].owned, owned.destiny, owned.rows[1].lift) = (true, true, Some(-14));
        let mut blank = jinx();
        blank.rows[0].items[1].item = Item { id: 4628, name: "Horizon Focus".into() };
        let part = Item { id: 3032, name: "Yun Tal Wildarrows".into() };
        let destiny_start = Combo { items: vec![part], counts: vec![1], destiny: true, ..start() };
        vec![
            ashe(false),
            ashe(true),
            chain,
            none,
            inside,
            dropped,
            starred,
            tip,
            short,
            long,
            reached,
            start(),
            start_two(),
            destiny_start,
            jinx(),
            owned,
            blank,
        ]
    }

    /// A first pick that fits after "needs " only without the "…" after it, at every point the
    /// fight's pin paints.
    const DROPPED: &str = "Empowered By The Faithful";

    /// Each copy of the needs row: what it says, and the copy with its galley left out (its place,
    /// colours, opacity, angle), to hold the rest of each copy to today's.
    fn needs_rows(shapes: &[Shape]) -> Vec<(String, String)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) if t.galley.text().starts_with("needs") => Some((
                    t.galley.text().to_string(),
                    format!(
                        "{:?} {:?} {:?} {:?} {:?} {:?}",
                        t.pos,
                        t.underline,
                        t.fallback_color,
                        t.override_text_color,
                        t.opacity_factor,
                        t.angle
                    ),
                )),
                _ => None,
            })
            .collect()
    }

    /// How wide the needs row's widest copy is drawn.
    fn needs_width(shapes: &[Shape]) -> f32 {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) if t.galley.text().starts_with("needs") => Some(t.galley.size().x),
                _ => None,
            })
            .fold(0.0, f32::max)
    }

    /// `shapes` without the needs row's copies.
    fn unrowed(shapes: Vec<Shape>) -> Vec<Shape> {
        shapes
            .into_iter()
            .filter(|s| !matches!(s, Shape::Text(t) if t.galley.text().starts_with("needs")))
            .collect()
    }

    /// Where each copy of the "Destiny" label is drawn.
    fn labels_at(shapes: &[Shape]) -> Vec<Pos2> {
        shapes
            .iter()
            .filter_map(|s| match s {
                Shape::Text(t) if t.galley.text() == "Destiny" => Some(t.pos),
                _ => None,
            })
            .collect()
    }

    /// `shapes` without the "Destiny" label's copies.
    fn unlabelled(shapes: Vec<Shape>) -> Vec<Shape> {
        shapes.into_iter().filter(|s| !matches!(s, Shape::Text(t) if t.galley.text() == "Destiny")).collect()
    }

    /// `shapes` without the glow's strokes.
    fn unglowed(shapes: Vec<Shape>) -> Vec<Shape> {
        let glow: Vec<Shape> = glows(&shapes).into_iter().map(|(_, r)| Shape::Rect(r.clone())).collect();
        shapes.into_iter().filter(|s| !glow.contains(s)).collect()
    }

    #[test]
    fn the_fight_s_tracker_paints_today_s_shapes_to_the_bit() {
        let combos = fight_combos();
        for ppp in [1.0, 1.5] {
            let ctx = Context::default();
            fonts::install(&ctx, UiFaces::default());
            let mut icons = icons();
            for (k, c) in combos.iter().enumerate() {
                for size in [75, 100, 145] {
                    for at in [None, Some((1610, 300)), Some((37, 520))] {
                        let s = Scale::new(1080, ppp).sized(size);
                        let today =
                            frame(&ctx, ppp, &mut icons, |p, i| super::today::paint_at(p, c, s, at, i));
                        let now = frame(&ctx, ppp, &mut icons, |p, i| paint_at(p, c, s, at, i));
                        assert!(today.len() > 10, "{k} {size} {at:?} @{ppp}");
                        let case = format!("combo {k} ({}) at {size} % {at:?} @{ppp}", c.title);
                        let dropped = matches!(&c.track, Some(Track::Needs { picks, .. })
                            if picks.first().is_some_and(|p| p == DROPPED));
                        if dropped {
                            // Today's row hid Goliath with no mark. Now the first pick is cut so the
                            // "…" says more follow, as the pick block's one row says it. All the rest
                            // is today's, and the row keeps its place and its copies.
                            let (now_rows, today_rows) = (needs_rows(&now), needs_rows(&today));
                            assert!(!today_rows.is_empty(), "{case}: a needs row");
                            assert!(
                                today_rows.iter().all(|(t, _)| *t == format!("needs {DROPPED}")),
                                "{case}: {today_rows:?}"
                            );
                            assert!(
                                now_rows
                                    .iter()
                                    .all(|(t, _)| t.starts_with("needs Empowered") && t.ends_with('…')),
                                "{case}: {now_rows:?}"
                            );
                            // Today's row fit its rect; the cut one is no wider.
                            assert!(
                                needs_width(&now) <= needs_width(&today) + 0.01,
                                "{case}: wider than today's row"
                            );
                            let rest = |rows: &[(String, String)]| {
                                rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>()
                            };
                            assert_eq!(
                                rest(&now_rows),
                                rest(&today_rows),
                                "{case}: the row's copies, but for their text"
                            );
                            assert_eq!(unrowed(now), unrowed(today), "{case}");
                        } else if c.expanded && c.destiny && !c.is_start() {
                            // The death screen's Destiny label turned red and its glow came: all the
                            // rest is today's, the label in today's place.
                            assert_eq!(labels_at(&now), labels_at(&today), "{case}: the label's place");
                            assert_eq!(unglowed(unlabelled(now)), unlabelled(today), "{case}");
                        } else {
                            assert_eq!(now, today, "{case}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_loop_tip_fits_the_tracker_whole() {
        // The condition is the semibold slanted; Windows' Segoe draws up to 8 % wider, so it keeps
        // that spare.
        use augur_core::settings::TRACKER_SIZES;
        let tip = augur_core::goals::LOOP_TIP;
        let c = Combo { condition: Some(tip.into()), ..ashe(false) };
        for size in [TRACKER_SIZES.0, 100, TRACKER_SIZES.1] {
            let s = Scale::new(1080, 1.0).sized(size);
            let shapes = painted_at(&c, s, None);
            let t = line(&shapes, tip);
            let room = place::combo_at(&c, 0, s, None).condition.unwrap().width() * 0.92;
            assert!(t.galley.size().x <= room, "{size}: {} past {room}", t.galley.size().x);
        }
    }

    #[test]
    fn the_popular_row_s_widest_line_fits_its_box_at_every_tracker_size() {
        // Its type is floored at 10 px below 85 %, so the box shrinks faster than the line: 75 % is
        // the tightest.
        let mut c = start_two();
        c.rows[1] = row(&[(1036, false), (1036, false), (1042, false), (3177, false)], Some(-327));
        c.rows[1].popular = true;
        for size in (75..=145).step_by(5) {
            let s = Scale::new(1080, 1.0).sized(size);
            let shapes = painted_at(&c, s, None);
            let t = line(&shapes, "\u{2212}32.7% popular");
            let at = place::combo_at(&c, 0, s, None).rows[1].lift;
            assert_eq!(t.pos, at.min, "{size}");
            assert!(
                t.pos.x + t.galley.size().x <= at.right() + 0.01,
                "{size}: {} past {}",
                t.galley.size().x,
                at.width()
            );
        }
    }
}
