//! The brand: the brush "Augur" wordmark with its pen stroke, the same tapered stroke the overlay
//! draws under a grade (DESIGN.md, "Shapes").

use crate::fonts;
use crate::theme::{BG, INK, OUTLINE};
use egui::epaint::{Mesh, TextShape};
use egui::{Color32, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};

/// Points along a cubic Bézier, `n` segments.
pub fn bezier(p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            pos2(
                w[0] * p0.x + w[1] * c1.x + w[2] * c2.x + w[3] * p3.x,
                w[0] * p0.y + w[1] * c1.y + w[2] * c2.y + w[3] * p3.y,
            )
        })
        .collect()
}

/// A triangle strip along `points` whose width falls linearly from `w0` to `w1`.
pub fn ribbon(points: &[Pos2], w0: f32, w1: f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    let n = points.len().saturating_sub(1).max(1);
    for (i, p) in points.iter().enumerate() {
        let a = points[i.saturating_sub(1)];
        let b = points[(i + 1).min(points.len() - 1)];
        let d = (b - a).normalized();
        let normal = vec2(-d.y, d.x);
        let half = (w0 + (w1 - w0) * i as f32 / n as f32) / 2.0;
        mesh.colored_vertex(*p + normal * half, color);
        mesh.colored_vertex(*p - normal * half, color);
        if i > 0 {
            let k = (i as u32) * 2;
            mesh.add_triangle(k - 2, k - 1, k);
            mesh.add_triangle(k - 1, k + 1, k);
        }
    }
    mesh
}

/// The pen stroke in its own 80 × 18 box at `scale`, its box's top-left at `origin`: the outline
/// underlay first (2 px wider each side), then the red ink.
pub fn pen_stroke(painter: &Painter, origin: Pos2, scale: f32) {
    pen_stroke_in(painter, origin, scale, INK);
}

/// The pen stroke as `pen_stroke` draws it, in `ink`: a card's grade underlines its letter in the
/// letter's own color.
pub fn pen_stroke_in(painter: &Painter, origin: Pos2, scale: f32, ink: Color32) {
    let at = |x: f32, y: f32| origin + vec2(x, y) * scale;
    let curve = bezier(at(3.0, 12.0), at(20.0, 6.0), at(45.0, 4.0), at(77.0, 9.0), 24);
    painter.add(Shape::mesh(ribbon(&curve, 9.2 * scale, 5.2 * scale, OUTLINE)));
    painter.add(Shape::mesh(ribbon(&curve, 5.2 * scale, 1.2 * scale, ink)));
}

/// Wordmark height for a given font size: the letters and the stroke under them.
pub fn wordmark_height(size: f32) -> f32 {
    size * (62.0 / 44.0)
}

/// Paint the brush "Augur" at `size` (44 in the main window), tilted −3°, with its pen stroke
/// under it; `pos` is the top-left of its box. Returns the box size.
pub fn wordmark(painter: &Painter, pos: Pos2, size: f32) -> Vec2 {
    let galley = painter.layout_no_wrap("Augur".to_string(), fonts::brush(size), INK);
    let width = galley.size().x;
    let angle = -3f32.to_radians();
    let drop = Color32::from_black_alpha(115);
    painter.add(Shape::Text(
        TextShape::new(pos + vec2(0.0, size * 3.0 / 44.0), galley.clone(), drop)
            .with_override_text_color(drop)
            .with_angle(angle),
    ));
    painter.add(Shape::Text(TextShape::new(pos, galley, INK).with_angle(angle)));
    // In the mock the stroke's box sits 46 px below the wordmark's top at size 44.
    pen_stroke(painter, pos + vec2(0.0, size * 46.0 / 44.0), size / 44.0);
    vec2(width, wordmark_height(size))
}

/// The app icon in `rect` (square): the brush A at −3° with its pen stroke, in ink on a dark
/// tile with 22 % corners (the design mocks' logo, concept 1). Drawn on a 100-unit grid.
pub fn app_icon(painter: &Painter, rect: Rect) {
    let s = rect.width() / 100.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * s;
    painter.rect_filled(rect, 22.0 * s, BG);
    let galley = painter.layout_no_wrap("A".to_string(), fonts::brush(74.0 * s), INK);
    let baseline =
        galley.rows.first().and_then(|r| r.glyphs.first()).map_or(galley.size().y * 0.8, |g| g.pos.y);
    // Centered on x = 51 with its baseline on y = 70, then turned −3° about the grid's center.
    let angle = -3f32.to_radians();
    let center = at(50.0, 50.0);
    let unturned = at(51.0, 70.0) - vec2(galley.size().x / 2.0, baseline);
    let pos = center + egui::emath::Rot2::from_angle(angle) * (unturned - center);
    painter.add(Shape::Text(TextShape::new(pos, galley, INK).with_angle(angle)));
    let curve = bezier(at(24.0, 80.0), at(40.0, 75.0), at(60.0, 73.0), at(80.0, 77.0), 40);
    painter.add(Shape::mesh(ribbon(&curve, 7.0 * s, 1.6 * s, INK)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ribbon_tapers_from_w0_to_w1() {
        let line: Vec<Pos2> = (0..=4).map(|i| pos2(i as f32 * 10.0, 0.0)).collect();
        let m = ribbon(&line, 8.0, 2.0, INK);
        assert_eq!(m.vertices.len(), 10);
        assert_eq!(m.indices.len(), 4 * 6);
        let first = (m.vertices[0].pos.y - m.vertices[1].pos.y).abs();
        let last = (m.vertices[8].pos.y - m.vertices[9].pos.y).abs();
        assert!((first - 8.0).abs() < 1e-4 && (last - 2.0).abs() < 1e-4);
    }

    #[test]
    fn bezier_ends_on_its_end_points() {
        let pts = bezier(pos2(3.0, 12.0), pos2(20.0, 6.0), pos2(45.0, 4.0), pos2(77.0, 9.0), 24);
        assert_eq!(pts.len(), 25);
        assert_eq!((pts[0], pts[24]), (pos2(3.0, 12.0), pos2(77.0, 9.0)));
    }

    #[test]
    fn the_plain_pen_stroke_stays_in_red_ink() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| pen_stroke(ui.painter(), Pos2::ZERO, 1.0));
        out.textures_delta.clear();
        let inks: Vec<Color32> = out
            .shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Mesh(m) => Some(m.vertices[0].color),
                _ => None,
            })
            .collect();
        assert_eq!(inks, vec![OUTLINE, INK], "the dark underlay, then the red ink");
    }
}
