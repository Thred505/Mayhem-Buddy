//! A stand-in for the game under the overlay, after the design mocks: a dark screen with soft
//! colored glows, the pick screen's cards and reroll buttons, or the HUD while dead. Not game art;
//! it only gives the marks something to sit on, so the previews compare with the mocks.

use augur_core::geometry::{self, Layout, card_frames};
use augur_ui::fonts;
use egui::epaint::Mesh;
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

pub const GOLD: Color32 = Color32::from_rgb(0xc8, 0xa8, 0x5a);
pub const PRISMATIC: Color32 = Color32::from_rgb(0xc6, 0xa6, 0xff);

/// A soft round glow: a fan of vertex colors from `color` in the middle to clear at the rim.
fn glow(painter: &Painter, center: Pos2, radius: egui::Vec2, color: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    let n = 48;
    for i in 0..=n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(center + vec2(a.cos() * radius.x, a.sin() * radius.y), Color32::TRANSPARENT);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    painter.add(Shape::mesh(mesh));
}

/// The mocks' background art, scaled to a screen `w` × `h`; grey while dead.
pub fn backdrop(painter: &Painter, w: f32, h: f32, grey: bool) {
    let u = h / 1080.0;
    let x0 = (w - 1920.0 * u) / 2.0;
    let at = |x: f32, y: f32| pos2(x0 + x * u, y * u);
    painter.rect_filled(
        Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
        0.0,
        Color32::from_rgb(0x2d, 0x38, 0x33),
    );
    let tint = |r, g, b, a: f32| {
        if grey {
            let v = ((r as f32 * 0.3 + g as f32 * 0.59 + b as f32 * 0.11) * 0.55) as u8;
            Color32::from_rgba_unmultiplied(v, v, v, (a * 255.0) as u8)
        } else {
            Color32::from_rgba_unmultiplied(r, g, b, (a * 255.0) as u8)
        }
    };
    for (c, r, col) in [
        (at(300.0, 820.0), vec2(420.0, 260.0), tint(80, 220, 255, 0.6)),
        (at(1500.0, 760.0), vec2(520.0, 300.0), tint(255, 150, 40, 0.65)),
        (at(960.0, 980.0), vec2(300.0, 300.0), tint(255, 240, 180, 0.55)),
        (at(1250.0, 240.0), vec2(600.0, 420.0), tint(120, 255, 140, 0.35)),
        (at(500.0, 200.0), vec2(700.0, 500.0), tint(180, 90, 255, 0.35)),
    ] {
        glow(painter, c, r * u, col);
    }
    glow(painter, at(960.0, 470.0), vec2(1100.0, 620.0) * u, Color32::from_rgba_unmultiplied(4, 8, 12, 140));
}

/// A stand-in League client in champion select, `w` × `h` points: a dark ground with a warm glow
/// across the row under the bench, and the bench's portraits as plain grey squares at `slots`
/// (client pixels, `ppp` pixels per point). Not Riot's art: somewhere for the labels to sit.
pub fn client(painter: &Painter, w: f32, h: f32, slots: &[geometry::Rect], ppp: f32) {
    painter.rect_filled(
        Rect::from_min_size(Pos2::ZERO, vec2(w, h)),
        0.0,
        Color32::from_rgb(0x0b, 0x13, 0x19),
    );
    let row = slots.first().map_or(0.0, |s| (s.y + s.h) as f32 / ppp);
    let warm = Color32::from_rgba_unmultiplied(255, 200, 120, 120);
    glow(painter, pos2(w / 2.0, row + h * 0.02), vec2(w * 0.3, h * 0.06), warm);
    for (k, s) in slots.iter().enumerate() {
        let r = Rect::from_min_size(pos2(s.x as f32, s.y as f32) / ppp, vec2(s.w as f32, s.h as f32) / ppp);
        let v = 0x3a + (k as u8 % 3) * 0x14;
        painter.rect_filled(r, 0.0, Color32::from_rgb(v, v + 0x08, v + 0x10));
    }
}

/// One stand-in card: its frame, title and description, and a reroll button under it.
pub struct StandIn<'a> {
    pub title: &'a str,
    pub description: &'a str,
}

/// The pick screen's cards in `layout` on a screen `w` × `h`, framed in `frame`. With `art`, bright
/// art fills each card's base, under where the marks go (the stress mock).
pub fn cards(
    painter: &Painter,
    w: i32,
    h: i32,
    layout: Layout,
    frame: Color32,
    art: bool,
    cards: &[StandIn],
) {
    let u = h as f32 / 1080.0;
    let client = geometry::Rect { x: 0, y: 0, w, h };
    for (f, card) in card_frames(client, layout).iter().zip(cards) {
        let rect = Rect::from_min_size(pos2(f.x as f32, f.y as f32), vec2(f.w as f32, f.h as f32));
        painter.rect_filled(rect, 10.0 * u, Color32::from_rgb(0x0a, 0x18, 0x22));
        if art {
            let base = painter.with_clip_rect(rect.shrink(2.0 * u));
            let (x, y) = (rect.left() + 2.0 * u, rect.bottom() - 152.0 * u);
            let span = rect.width() - 4.0 * u;
            let warm = Color32::from_rgba_unmultiplied(255, 190, 90, 230);
            let cool = Color32::from_rgba_unmultiplied(120, 230, 255, 220);
            glow(&base, pos2(x + 0.7 * span, y + 112.0 * u), vec2(150.0, 90.0) * u * 0.75, warm);
            glow(&base, pos2(x + 0.2 * span, y + 128.0 * u), vec2(120.0, 80.0) * u * 0.75, cool);
        }
        painter.rect_stroke(rect, 10.0 * u, Stroke::new(2.0 * u, frame), StrokeKind::Inside);
        let cx = rect.center().x;
        glow(painter, pos2(cx, rect.top() + 102.0 * u), vec2(56.0, 56.0) * u, frame.gamma_multiply(0.8));
        // A title wider than the card shrinks to fit, as the game's does.
        let cream = Color32::from_rgb(0xf3, 0xea, 0xd2);
        let room = rect.width() - 24.0 * u;
        let wide = painter.layout_no_wrap(card.title.to_string(), fonts::strong(25.0 * u), cream).size().x;
        let size = if wide > room { 25.0 * u * room / wide } else { 25.0 * u };
        painter.text(
            pos2(cx, rect.top() + 202.0 * u),
            Align2::CENTER_TOP,
            card.title,
            fonts::strong(size),
            cream,
        );
        let desc = painter.layout(
            card.description.to_string(),
            fonts::ui(14.5 * u),
            Color32::from_rgb(0xc9, 0xd3, 0xd6),
            rect.width() - 52.0 * u,
        );
        let at = pos2(cx - desc.size().x / 2.0, rect.top() + 268.0 * u);
        painter.galley(at, desc, Color32::WHITE);
        let reroll = Rect::from_center_size(pos2(cx, 724.0 * u), vec2(44.0, 34.0) * u);
        painter.rect_filled(reroll, 5.0 * u, Color32::from_rgb(0x16, 0x24, 0x2c));
        painter.rect_stroke(
            reroll,
            5.0 * u,
            Stroke::new(u, Color32::from_rgb(0x5a, 0x6b, 0x70)),
            StrokeKind::Inside,
        );
    }
}

/// The HUD while dead, after the mocks: the chat, the bottom bar, the minimap and the kill feed.
pub fn hud(painter: &Painter, h: f32) {
    let u = h / 1080.0;
    for (x, y, w, hh, label) in [
        (20.0, 820.0, 420.0, 150.0, "chat"),
        (680.0, 960.0, 560.0, 110.0, "stand-in HUD"),
        (1650.0, 810.0, 250.0, 250.0, "minimap"),
        (1600.0, 60.0, 300.0, 170.0, "kill feed"),
    ] {
        let rect = Rect::from_min_size(pos2(x, y) * u, vec2(w, hh) * u);
        painter.rect_filled(rect, 6.0 * u, Color32::from_rgba_unmultiplied(10, 14, 18, 224));
        painter.rect_stroke(
            rect,
            6.0 * u,
            Stroke::new(u, Color32::from_rgb(0x3c, 0x46, 0x4c)),
            StrokeKind::Inside,
        );
        painter.text(
            rect.min + vec2(10.0, 8.0) * u,
            Align2::LEFT_TOP,
            label,
            fonts::ui(12.0 * u),
            Color32::from_white_alpha(115),
        );
    }
}

/// The shop as the mocks draw it while dead, at x 380 (the tracker must fade out before it).
pub fn shop(painter: &Painter, h: f32) {
    let u = h / 1080.0;
    let rect = Rect::from_min_size(pos2(380.0, 110.0) * u, vec2(1160.0, 790.0) * u);
    painter.rect_filled(rect, 4.0 * u, Color32::from_rgb(0x0c, 0x12, 0x16));
    painter.rect_stroke(
        rect,
        4.0 * u,
        Stroke::new(2.0 * u, Color32::from_rgb(0x4a, 0x56, 0x5c)),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        Rect::from_min_max(
            rect.min + vec2(20.0, 70.0) * u,
            pos2(rect.left() + 190.0 * u, rect.bottom() - 20.0 * u),
        ),
        0.0,
        Color32::from_rgb(0x12, 0x1a, 0x1f),
    );
    let cell = (1160.0 - 260.0 - 7.0 * 18.0) / 8.0;
    for k in 0..48 {
        let (i, j) = ((k % 8) as f32, (k / 8) as f32);
        let at = rect.min + vec2(220.0 + i * (cell + 18.0), 70.0 + j * (cell + 18.0)) * u;
        let r = Rect::from_min_size(at, vec2(cell, cell) * u);
        painter.rect_filled(r, 3.0 * u, Color32::from_rgb(0x1d, 0x27, 0x2c));
    }
    painter.text(
        rect.min + vec2(20.0, 22.0) * u,
        Align2::LEFT_TOP,
        "stand-in shop",
        fonts::ui(15.0 * u),
        Color32::from_white_alpha(128),
    );
}

/// The respawn timer in the middle of the screen while dead with the shop closed.
pub fn timer(painter: &Painter, w: f32, h: f32, seconds: u32) {
    let u = h / 1080.0;
    painter.text(
        pos2(w / 2.0, 420.0 * u),
        Align2::CENTER_TOP,
        seconds.to_string(),
        fonts::strong(56.0 * u),
        Color32::from_white_alpha(178),
    );
}
