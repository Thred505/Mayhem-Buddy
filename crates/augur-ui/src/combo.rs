//! The combo tracker at placement A, the left edge above the chat: the style's name in the brush,
//! then sans lines (how far along you are with the number a size up in the state's color, the rank
//! to hold in violet italic beside a margin rule, a style's tip), then the items as icons, or
//! expanded one per row with its name (a quiet "Destiny" under the Weapon of Destiny item's icon,
//! a quiet "×2" after a starting item to buy twice), or as item path rows (four icons, an owned one
//! dimmed with a ✓, and the path's ± after them, a quiet "popular" after the Start's most-played row).
//! On an edgeless elliptical shade; every effect is plain egui, with no blur.

use crate::overlay::{
    HAND_OUTLINE, ItemIcons, SANS_OUTLINE, balance, cut, icon, measure, outlined_at, scrim_color,
};
use crate::place::{self, ComboPlace, Scale};
use crate::theme::{CONDITION, FAR, INK, NEAR, OUTLINE, QUIET, REACHED, TEXT};
use crate::{brand, fonts};
use augur_core::builds::{PathRow, lift_number};
use augur_core::combo::{Combo, Progress, Track};
use egui::epaint::{Mesh, RectShape};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};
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
/// The Weapon of Destiny item's label, under its icon while expanded.
const DESTINY: &str = "Destiny";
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
/// After the Start's most-played row's ±, beside a better-winning row.
const POPULAR: &str = " popular";
/// The item icons' corners, and an owned item's dimming under them.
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
    title(painter, combo, &p, s);
    if let (Some(track), Some(rect)) = (&combo.track, p.track) {
        let line = track_line(painter, track, rect, s);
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
    // With path rows, the rows stand in for the items and their names.
    let items = if p.rows.is_empty() { &combo.items[..] } else { &[] };
    for (k, item) in items.iter().enumerate() {
        let (Some(at), texture) = (p.icons.get(k), icons.texture(painter.ctx(), item.id)) else { continue };
        if let Some(texture) = texture {
            icon(painter, *at, texture, CORNER, s);
        }
        // Expanded, the name: beside its icon, or alone at the icon's place without one.
        if let Some(rect) = p.names.get(k) {
            let rect = if texture.is_some() { *rect } else { Rect::from_min_max(at.min, rect.max) };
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
    if let Some(rect) = p.destiny {
        let font = fonts::strong(s.text(LABEL));
        let label =
            painter.layout_job(LayoutJob::single_section(DESTINY.into(), sans(font, QUIET, rect.height())));
        outlined_at(painter, &label, rect.min, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    for (row, at) in combo.rows.iter().zip(&p.rows) {
        path_row(painter, row, at, s, icons);
    }
}

/// A path row: its icons (an owned one done), its ± ("+3.4%", the "%" quiet, then a quiet "popular"
/// on the Start's most-played row) and, on row 2, a quiet
/// "or" against its box's right edge. No plate, box or keyline.
fn path_row(painter: &Painter, row: &PathRow, at: &place::RowPlace, s: Scale, icons: &mut ItemIcons) {
    for (item, rect) in row.items.iter().zip(&at.icons) {
        // An item without an icon leaves its slot blank, owned or not.
        if let Some(texture) = icons.texture(painter.ctx(), item.item.id) {
            icon(painter, *rect, texture, CORNER, s);
            if item.owned {
                done(painter, *rect, s);
            }
        }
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

/// The progress line in `rect`: "haste 85 / 255" or "needs Tank Engine", the words quiet and the
/// number or picks a size up in the state's color. Picks that don't fit are cut after the last
/// whole one, with "…".
fn track_line(painter: &Painter, track: &Track, rect: Rect, s: Scale) -> Arc<Galley> {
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
    match track {
        Track::Stat { label, now, target, progress } => {
            job(&[(&format!("{label} "), &quiet), (now, &big(*progress)), (&format!(" / {target}"), &quiet)])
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
                // Not even the first pick fits: it's cut inside.
                None => match picks.first() {
                    Some(first) => {
                        let width = rect.width() - measure(painter, &quiet.font_id)("needs ");
                        let first = cut(first, width, measure(painter, &big.font_id));
                        job(&[("needs ", &quiet), (&first, &big)])
                    }
                    None => job(&[("needs", &quiet)]),
                },
            }
        }
    }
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
fn shade(rect: Rect) -> Mesh {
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

    #[test]
    fn expanded_the_destiny_item_has_a_quiet_one_word_label_under_its_icon_and_nothing_else() {
        let mut c = ashe(true);
        c.destiny = true;
        let shapes = painted(&c, 1.0);
        let p = place::combo(&c, 0, Scale::new(1080, 1.0));
        let label = line(&shapes, "Destiny");
        assert_eq!(
            (label.pos, label.override_text_color, label.angle),
            (p.destiny.unwrap().min, Some(QUIET), 0.0)
        );
        assert_eq!(label.galley.job.sections[0].format.font_id, fonts::strong(LABEL));
        let plain = painted(&ashe(true), 1.0);
        assert_eq!(
            shapes.len(),
            plain.len() + 10,
            "its drop, 8 outline copies and the ink: no box, no keyline"
        );
        assert_eq!(pictures(&shapes)[1].rect, p.icons[1], "the next icon moves down under it");
        c.expanded = false;
        let compact = painted(&c, 1.0);
        assert!(lines(&compact).iter().all(|t| t.galley.text() != "Destiny"), "the compact has no label");
        assert_eq!(compact.len(), painted(&ashe(false), 1.0).len());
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
