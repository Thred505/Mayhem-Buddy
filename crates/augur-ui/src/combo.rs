//! The combo tracker at placement A, the left edge above the chat: the style's name in the brush,
//! then sans lines (how far along you are with the number a size up in the state's color, the rank
//! to hold in violet italic beside a margin rule, a style's tip), then the items as icons, or
//! expanded one per row with its name (a quiet "Destiny" under the Weapon of Destiny item's icon,
//! a quiet "×2" after a starting item to buy twice) and the other build's icons. On an edgeless
//! elliptical shade; every effect is plain egui, with no blur.

use crate::overlay::{HAND_OUTLINE, ItemIcons, SANS_OUTLINE, balance, cut, icon, outlined_at, scrim_color};
use crate::place::{self, ComboPlace, Scale};
use crate::theme::{CONDITION, FAR, INK, NEAR, OUTLINE, QUIET, REACHED, TEXT};
use crate::{brand, fonts};
use augur_core::combo::{Combo, Progress, Track};
use egui::epaint::Mesh;
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, FontId, Galley, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};
use std::f32::consts::{FRAC_PI_4, TAU};
use std::sync::Arc;

/// The title's turn, in degrees.
const TILT: f32 = -2.0;
/// Type sizes at 1080p: the title, the body lines, the progress number and the other build's label.
const TITLE: f32 = 28.0;
const BODY: f32 = 18.0;
const NUMBER: f32 = 23.0;
const LABEL: f32 = 16.0;
/// The shade's alpha from its middle to its rim: (fraction of the radius, alpha), and its segments.
const SHADE_RAMP: [(f32, f32); 4] = [(0.0, 0.82), (0.5, 0.76), (0.8, 0.42), (1.0, 0.0)];
const SHADE_SEGMENTS: usize = 32;
/// The ✦: its size, its center from the column's left edge and the title row's middle, and where
/// the title starts after it.
const STAR: f32 = 17.0;
const STAR_AT: Vec2 = vec2(9.5, -1.0);
const STAR_TEXT: f32 = 25.0;
/// The margin rule's curve in its 12 × 24 box, and its width from top to bottom.
const RULE: [Pos2; 4] = [pos2(5.5, 1.5), pos2(6.2, 8.0), pos2(6.1, 14.0), pos2(5.4, 21.0)];
const RULE_WIDTH: (f32, f32) = (5.2, 2.2);
/// The other build's row: its label, 10 px, then its icons, 6 px apart with 3 px corners.
const OTHER_GAP: f32 = 10.0;
const OTHER_ICON_GAP: f32 = 6.0;
const OTHER_CORNER: f32 = 3.0;
/// The Weapon of Destiny item's label, under its icon while expanded.
const DESTINY: &str = "Destiny";

/// Paint `combo` on `painter`, the overlay window's, at the scale of the game under it.
pub fn paint(painter: &Painter, combo: &Combo, s: Scale, icons: &mut ItemIcons) {
    let width = s.len(place::COMBO_WIDTH);
    let body = fonts::strong(s.len(BODY));
    let tip = combo.tip.as_ref().map(|t| balance(t, width, measure(painter, &body)));
    let p = place::combo(combo, tip.as_ref().map_or(0, |t| t.lines().count()), s);
    painter.add(Shape::mesh(shade(p.shade)));
    title(painter, combo, &p, s);
    if let (Some(track), Some(rect)) = (&combo.track, p.track) {
        let line = track_line(painter, track, rect, s);
        outlined_at(painter, &line, rect.min, None, SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(text), Some(rect), Some(rule)) = (&combo.condition, p.condition, p.rule) {
        margin_rule(painter, rule, s);
        let (font, slant) = fonts::strong_italic(painter.ctx(), s.len(BODY));
        let text = cut(text, rect.width(), measure(painter, &font));
        let format = TextFormat { italics: slant, ..sans(font, CONDITION, rect.height()) };
        let line = painter.layout_job(LayoutJob::single_section(text, format));
        outlined_at(painter, &line, rect.min, Some(CONDITION), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(tip), Some(rect)) = (tip, p.tip) {
        let row = s.len(place::COMBO_LINE);
        let lines = painter.layout_job(LayoutJob::single_section(tip, sans(body.clone(), TEXT, row)));
        outlined_at(painter, &lines, rect.min, Some(TEXT), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    for (k, item) in combo.items.iter().enumerate() {
        let (Some(at), texture) = (p.icons.get(k), icons.texture(painter.ctx(), item.id)) else { continue };
        if let Some(texture) = texture {
            icon(painter, *at, texture, 4.0, s);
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
        let font = fonts::strong(s.len(LABEL));
        let label =
            painter.layout_job(LayoutJob::single_section(DESTINY.into(), sans(font, QUIET, rect.height())));
        outlined_at(painter, &label, rect.min, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
    }
    if let (Some(other), Some(row)) = (&combo.other, p.other) {
        let label = format!("or {}:", other.name);
        let label = painter.layout_job(LayoutJob::single_section(
            label,
            sans(fonts::strong(s.len(LABEL)), QUIET, row.height()),
        ));
        let mut x = row.left() + label.size().x + s.len(OTHER_GAP);
        outlined_at(painter, &label, row.min, Some(QUIET), SANS_OUTLINE, (0.0, Align2::LEFT_TOP), s);
        let side = s.len(place::COMBO_ALT_ICON);
        for item in &other.items {
            if x + side > row.right() + 0.01 {
                break;
            }
            if let Some(texture) = icons.texture(painter.ctx(), item.id) {
                icon(
                    painter,
                    Rect::from_min_size(pos2(x, row.top()), Vec2::splat(side)),
                    texture,
                    OTHER_CORNER,
                    s,
                );
            }
            x += side + s.len(OTHER_ICON_GAP);
        }
    }
}

/// A sans section: `font` in `color`, on rows `row` high.
fn sans(font: FontId, color: Color32, row: f32) -> TextFormat {
    TextFormat { font_id: font, color, line_height: Some(row), ..Default::default() }
}

/// How wide `text` is in `font`.
fn measure<'a>(painter: &'a Painter, font: &'a FontId) -> impl Fn(&str) -> f32 + 'a {
    move |text| painter.layout_no_wrap(text.to_string(), font.clone(), TEXT).size().x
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
    let font = fonts::brush(s.len(TITLE));
    let indent = if combo.star { s.len(STAR_TEXT) } else { 0.0 };
    let text = cut(&combo.title, p.title.width() - indent, measure(painter, &font));
    let galley = painter.layout_no_wrap(text, font, INK);
    let at = pos2(p.title.left() + indent, p.title.center().y - galley.size().y / 2.0);
    outlined_at(painter, &galley, at, Some(INK), HAND_OUTLINE, (TILT.to_radians(), Align2::LEFT_CENTER), s);
    if combo.star {
        star(painter, pos2(p.title.left(), p.title.center().y) + STAR_AT * s.len(1.0), s);
    }
}

/// The progress line in `rect`: "haste 85 / 255" or "needs Tank Engine", the words quiet and the
/// number or picks a size up in the state's color. Picks that don't fit are cut after the last
/// whole one, with "…".
fn track_line(painter: &Painter, track: &Track, rect: Rect, s: Scale) -> Arc<Galley> {
    let row = rect.height();
    let quiet = sans(fonts::strong(s.len(BODY)), QUIET, row);
    let big = |p: Progress| sans(fonts::strong(s.len(NUMBER)), progress_color(p), row);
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

/// The ✦ centered on `center`: a four-point star in ink over an outline-ink underlay and a drop.
fn star(painter: &Painter, center: Pos2, s: Scale) {
    let r = s.len(STAR / 2.0);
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
    painter.add(fan(points(s.len(1.5)), vec2(0.0, s.len(3.0)), Color32::from_black_alpha(128)));
    painter.add(fan(points(s.len(1.75)), Vec2::ZERO, OUTLINE));
    painter.add(fan(points(0.0), Vec2::ZERO, INK));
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
    use augur_core::combo::OtherBuild;
    use augur_core::icons::Icons;
    use augur_core::overlay::Item;
    use egui::epaint::{RectShape, TextShape};
    use egui::{Context, RawInput, ViewportId};
    use std::collections::BTreeMap;

    /// A `side` × `side` PNG of one color.
    fn png(side: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(side, side, image::Rgba([200, 120, 40, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// Icons for every item but 4628 (Horizon Focus).
    fn icons() -> ItemIcons {
        let ids = [4629, 3118, 4005, 3032, 3085, 3153, 3031, 3078];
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
            other: Some(OtherBuild {
                name: "AD".into(),
                items: [3032, 3085, 3153, 3031].iter().map(|id| item(*id, "")).collect(),
            }),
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
        assert_eq!(title.galley.job.sections[0].format.font_id, fonts::brush(28.0));
        let p = place::combo(&ashe(false), 0, Scale::new(1080, 1.0));
        let icons: Vec<Rect> = pictures(&shapes).iter().map(|r| r.rect).collect();
        assert_eq!(icons, p.icons[..3].to_vec(), "Horizon Focus has no icon: its place stays empty");
        assert!(pictures(&shapes).iter().all(|r| r.corner_radius.nw == 4));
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
                ("haste ".into(), QUIET, 18.0),
                ("85".into(), color, 23.0),
                (" / 255".into(), QUIET, 18.0),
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
        let expect = vec![("needs ".into(), QUIET, 18.0), ("Tank Engine".into(), NEAR, 23.0)];
        assert_eq!(sections(line(&shapes, "needs Tank Engine")), expect);
        let many = ["Goliath", "Tank Engine", "Upgrade Immolate", "Shield Bash"].map(String::from).to_vec();
        c.track = Some(Track::Needs { picks: many, progress: Progress::Far });
        let shapes = painted(&c, 1.0);
        let cut = lines(&shapes)[1];
        let text = cut.galley.text();
        assert!(text.starts_with("needs Goliath") && !text.ends_with(", …"), "{text:?}");
        assert!(text.ends_with('…') && cut.galley.size().x <= 330.0, "{text:?}");
        assert_eq!(sections(cut).last().map(|s| s.1), Some(QUIET), "the dots are quiet");
        c.track =
            Some(Track::Needs { picks: vec!["Supercalifragilistic".repeat(3)], progress: Progress::Near });
        let shapes = painted(&c, 1.0);
        let one = lines(&shapes)[1];
        assert!(
            one.galley.text().ends_with('…') && one.galley.size().x <= 330.0,
            "one name too long is cut inside"
        );
    }

    #[test]
    fn a_needs_line_without_picks_is_just_the_quiet_word() {
        let mut c = ashe(false);
        c.track = Some(Track::Needs { picks: vec![], progress: Progress::Far });
        let shapes = painted(&c, 1.0);
        assert_eq!(sections(line(&shapes, "needs")), vec![("needs".into(), QUIET, 18.0)]);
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
        assert!(tip.galley.size().x <= 330.0 && tip.override_text_color == Some(TEXT));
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
        assert!(meshes(&unstarred).iter().all(|m| m.vertices.len() != 9), "no star without the mark");
    }

    #[test]
    fn a_long_title_is_cut() {
        let mut c = ashe(false);
        c.title = "Upgrade Sword of Blossoming Dawn and Everything After".into();
        let shapes = painted(&c, 1.0);
        let title = lines(&shapes)[0];
        assert!(
            title.galley.text().ends_with('…') && title.galley.size().x <= 330.0,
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
        assert!((sections(b)[0].2 - 18.0 / 1.5).abs() < 1e-4);
        let (a, b) = (pictures(&px)[0].rect, pictures(&pt)[0].rect);
        assert!(
            (b.min - (a.min.to_vec2() / 1.5).to_pos2()).length() < 0.01
                && (b.width() - 40.0 / 1.5).abs() < 1e-4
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
        assert_eq!(textures, 1 + 7, "the font atlas and each icon shown, decoded once");
        for _ in 0..2000 {
            assert_eq!(frame(), shapes);
        }
        assert_eq!(ctx.tex_manager().read().num_allocated(), textures);
    }

    #[test]
    fn expanded_each_item_has_its_name_then_the_other_build_its_icons() {
        let shapes = painted(&ashe(true), 1.0);
        let p = place::combo(&ashe(true), 0, Scale::new(1080, 1.0));
        for (k, name) in ["Cosmic Drive", "Malignance", "Imperial Mandate"].iter().enumerate() {
            let t = line(&shapes, name);
            assert_eq!((t.pos.x, t.override_text_color), (p.names[k].left(), Some(TEXT)));
        }
        let alone = line(&shapes, "Horizon Focus");
        assert_eq!(alone.pos.x, p.icons[3].left(), "no icon: the name alone at its place");
        let label = line(&shapes, "or AD:");
        assert_eq!((label.override_text_color, sections(label)[0].2), (Some(QUIET), 16.0));
        let other = p.other.unwrap();
        let row: Vec<&RectShape> =
            pictures(&shapes).into_iter().filter(|r| r.rect.top() == other.top()).collect();
        assert_eq!(row.len(), 4, "the other build's four icons");
        assert!(row.iter().all(|r| r.rect.width() == 32.0 && r.corner_radius.nw == 3));
        assert!((row[0].rect.left() - (other.left() + label.galley.size().x + 10.0)).abs() < 0.01);
        assert!((row[1].rect.left() - row[0].rect.right() - 6.0).abs() < 0.01);
        let mut many = ashe(true);
        many.other.as_mut().unwrap().items = vec![Item { id: 3032, name: String::new() }; 12];
        let shapes = painted(&many, 1.0);
        let row: Vec<&RectShape> =
            pictures(&shapes).into_iter().filter(|r| r.rect.top() == other.top()).collect();
        assert!(
            row.len() < 12 && row.iter().all(|r| r.rect.right() <= other.right() + 0.01),
            "{}",
            row.len()
        );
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
        assert_eq!(label.galley.job.sections[0].format.font_id, fonts::strong(16.0));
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
            other: None,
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
        assert_eq!(sections(two), vec![("Long Sword".into(), TEXT, 18.0), (" ×2".into(), QUIET, 18.0)]);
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
}
