//! The windows' and the overlay's colors and sizes, from the design mocks.

use crate::fonts;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, Context, Event, FontId, Galley, Id, Key, Pos2, Rect, Response, RichText, Stroke, StrokeKind, Ui,
    Vec2, vec2,
};
use std::sync::Arc;

/// The red brush ink, the same as the overlay's.
pub const INK: Color32 = Color32::from_rgb(0xff, 0x4a, 0x3d);
/// The ink's dry state: the "?" grade and "few games".
pub const FADED: Color32 = Color32::from_rgb(0xd9, 0xb3, 0xad);
/// Dark outline under the pen stroke and around the overlay's letters.
pub const OUTLINE: Color32 = Color32::from_rgb(0x05, 0x09, 0x0c);
/// The overlay's scrim and shades, always at partial alpha.
pub const SCRIM: Color32 = Color32::from_rgb(0x04, 0x0a, 0x0e);
/// The tracker's words around a value: "haste", "/ 255", "needs", "or AD:".
pub const QUIET: Color32 = Color32::from_rgb(0xc3, 0xcb, 0xd0);
/// The tracker's progress, by how far along it is: far (the ink, lifted to hold AA at the
/// tracker's 12 to 16 px), near (amber, the tracker's accent) and reached (teal).
pub const FAR: Color32 = Color32::from_rgb(0xff, 0x7a, 0x6b);
pub const NEAR: Color32 = Color32::from_rgb(0xff, 0xc1, 0x4f);
pub const REACHED: Color32 = Color32::from_rgb(0x5e, 0xe3, 0xd2);
/// A C or D grade and its pen stroke: a grey a step under the quiet one, so a low letter steps back
/// without reading as a note.
pub const LOW_TIER: Color32 = Color32::from_rgb(0xa9, 0xb3, 0xb9);
/// The tracker's condition, a rule to keep: "Keep E at rank 1".
pub const CONDITION: Color32 = Color32::from_rgb(0xc9, 0xb6, 0xff);
/// Window body.
pub const BG: Color32 = Color32::from_rgb(0x0c, 0x11, 0x16);
/// Status line.
pub const TEXT: Color32 = Color32::from_rgb(0xf2, 0xed, 0xe8);
/// Sub-line and detail line.
pub const SUB: Color32 = Color32::from_rgb(0x9a, 0xa5, 0xab);
/// The data line.
pub const DATA: Color32 = Color32::from_rgb(0x76, 0x82, 0x8a);
/// Quiet button fill, its text, and the empty part of the step bar.
pub const BUTTON: Color32 = Color32::from_rgb(0x18, 0x21, 0x28);
pub const BUTTON_TEXT: Color32 = Color32::from_rgb(0xdf, 0xe4, 0xe7);
/// A spells-window row under the pointer, and pressed or being set: pushed in, darker than under
/// the pointer.
pub const ROW_HOVER: Color32 = Color32::from_rgb(0x2a, 0x36, 0x40);
pub const ROW_PRESSED: Color32 = Color32::from_rgb(0x1f, 0x28, 0x30);
/// A spells-window row for a moment after a click: tinted with "Set"'s teal, or with the red ink
/// for "Couldn't set", at 18 % (premultiplied) over the window's ground.
pub const SET_GROUND: Color32 = Color32::from_rgba_premultiplied(17, 41, 38, 46);
pub const FAILED_GROUND: Color32 = Color32::from_rgba_premultiplied(46, 13, 11, 46);
/// "Set" in the spells window after a click: the tracker's reached teal, done.
pub const SET: Color32 = REACHED;

/// The game's card ground: the Options window's sample card body.
pub const CARD: Color32 = Color32::from_rgb(0x0a, 0x18, 0x22);

/// Window widths in points.
pub const STARTUP_WIDTH: f32 = 340.0;
pub const MAIN_WIDTH: f32 = 400.0;

/// A button: 12 points each side of its label and 4 above and below, its row's 30 points, its
/// corners, and the space between two buttons in a row.
pub const BUTTON_PAD: Vec2 = vec2(12.0, 4.0);
pub const BUTTON_ROW: f32 = 30.0;
pub const BUTTON_CORNER: f32 = 6.0;
pub const BUTTON_GAP: f32 = 6.0;
/// The keyboard's focus ring: its width, and how far outside its control it sits.
pub const FOCUS_WIDTH: f32 = 1.5;
pub const FOCUS_GAP: f32 = 3.0;

/// `text` laid out in at most `rows` lines of `width`, cut with "…" after the last. Status and
/// detail lines never grow the window: every state keeps the same height.
pub fn lines(ui: &Ui, text: &str, font: FontId, color: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(text.to_string(), font, color, width);
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// A button's look in `ui`: `ground` and `label` at rest; under the pointer, and pressed, a
/// lighter ground and the bright text colour. No outline and no growth in any state: egui makes
/// room for those, and a button that changes them moves the buttons beside it in their row. Give a
/// button this look in a scope of its own, and leave its fill, stroke and text colour unset.
pub(crate) fn button_look(ui: &mut Ui, ground: Color32, label: Color32) -> &mut Ui {
    let lighter = |c: Color32, by: u8| {
        if c.a() == 0 {
            c
        } else {
            Color32::from_rgb(c.r().saturating_add(by), c.g().saturating_add(by), c.b().saturating_add(by))
        }
    };
    let widgets = &mut ui.visuals_mut().widgets;
    for (state, ground, label) in [
        (&mut widgets.inactive, ground, label),
        (&mut widgets.hovered, lighter(ground, 10), TEXT),
        (&mut widgets.active, lighter(ground, 20), TEXT),
    ] {
        (state.bg_stroke, state.expansion) = (egui::Stroke::NONE, 0.0);
        (state.weak_bg_fill, state.bg_fill, state.fg_stroke.color) = (ground, ground, label);
    }
    ui
}

/// A button's width for `label`: its text in the windows' 13-point face, and its padding.
pub(crate) fn button_width(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.into(), fonts::ui(13.0), SUB).size().x + 2.0 * BUTTON_PAD.x
}

/// A quiet button, text only, like Quit: its label in `SUB`, bright under the pointer, pressed or
/// focused.
pub(crate) fn quiet(ui: &mut Ui, label: &str) -> Response {
    button(ui, label, Color32::TRANSPARENT, SUB)
}

/// A filled button, like Open logs: its label on the button ground.
pub(crate) fn filled(ui: &mut Ui, label: &str) -> Response {
    button(ui, label, BUTTON, BUTTON_TEXT)
}

/// A `BUTTON_ROW`-high button with `BUTTON_PAD` round its label, its look in a scope of its own
/// (`button_look`), and the keyboard's ring when it has the focus (`focus_mark`).
fn button(ui: &mut Ui, label: &str, ground: Color32, text: Color32) -> Response {
    let response = ui
        .scope(|ui| {
            ui.spacing_mut().button_padding = BUTTON_PAD;
            let b = egui::Button::new(RichText::new(label).font(fonts::ui(13.0)))
                .corner_radius(BUTTON_CORNER)
                .min_size(vec2(0.0, BUTTON_ROW));
            button_look(ui, ground, text).add(b)
        })
        .inner;
    focus_mark(ui, &response, Around::Rect(response.rect, BUTTON_CORNER));
    response
}

/// Where in the context's data a window keeps whether the keyboard moved last.
fn keyboard_id(ctx: &Context) -> Id {
    Id::unique("augur-keyboard").with(ctx.viewport_id())
}

/// Note what moved last in this window: the keyboard (Tab, an arrow, Enter or Space) or the
/// pointer (a press). Call it first in each pass of a window that draws `focus_mark`. The windows
/// share one context, so each keeps its own.
pub(crate) fn note_keyboard(ctx: &Context) {
    let last = ctx.input(|i| {
        i.events.iter().fold(None, |last, e| match e {
            Event::Key {
                key:
                    Key::Tab
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::Enter
                    | Key::Space,
                pressed: true,
                ..
            } => Some(true),
            Event::PointerButton { pressed: true, .. } => Some(false),
            _ => last,
        })
    });
    if let Some(keyboard) = last {
        // The id first: the context's lock isn't taken twice.
        let id = keyboard_id(ctx);
        ctx.data_mut(|d| d.insert_temp(id, keyboard));
    }
}

/// What the keyboard's ring goes round.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Around {
    /// A control's hit rect, and its corners.
    Rect(Rect, f32),
    /// A round control's middle and radius: a slider's knob, the gear.
    Circle(Pos2, f32),
}

/// The keyboard's focus on the control `response` is: a `FOCUS_WIDTH` ring in `TEXT`, `FOCUS_GAP`
/// outside `around`, while the keyboard moved last (`note_keyboard`). Never for the pointer. It's
/// the one place the focus is drawn, so another mark (a bar under the control, or the colour
/// alone) is a change here only.
pub(crate) fn focus_mark(ui: &Ui, response: &Response, around: Around) {
    let id = keyboard_id(ui.ctx());
    let keyboard = ui.ctx().data(|d| d.get_temp(id)).unwrap_or(false);
    if !response.has_focus() || !keyboard {
        return;
    }
    let stroke = Stroke::new(FOCUS_WIDTH, TEXT);
    match around {
        Around::Rect(r, corner) => {
            ui.painter().rect_stroke(r.expand(FOCUS_GAP), corner + FOCUS_GAP, stroke, StrokeKind::Middle);
        }
        Around::Circle(c, radius) => {
            ui.painter().circle_stroke(c, radius + FOCUS_GAP, stroke);
        }
    }
}

#[cfg(test)]
mod contrast_tests {
    use super::*;

    /// WCAG relative luminance of an sRGB color.
    fn luminance(c: Color32) -> f64 {
        let lin = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f64 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn the_window_texts_are_readable_on_the_window_ground() {
        for (name, color) in
            [("TEXT", TEXT), ("SUB", SUB), ("DATA", DATA), ("INK (the reading-off notice)", INK)]
        {
            let ratio = contrast(color, BG);
            assert!(ratio >= 4.5, "{name} is {ratio:.2}:1 on the window ground");
        }
    }

    #[test]
    fn the_bench_label_reads_on_its_outline() {
        for (name, color) in [("TEXT", TEXT), ("QUIET", QUIET)] {
            let ratio = contrast(color, OUTLINE);
            assert!(ratio >= 7.0, "{name} is {ratio:.2}:1 on the outline ink");
        }
    }

    #[test]
    fn the_spells_rows_read_in_every_state() {
        // A tint drawn over the window's ground (premultiplied alpha).
        let over = |tint: Color32| {
            let keep = 1.0 - f64::from(tint.a()) / 255.0;
            let mix = |t: u8, g: u8| (f64::from(t) + f64::from(g) * keep).round() as u8;
            Color32::from_rgb(mix(tint.r(), BG.r()), mix(tint.g(), BG.g()), mix(tint.b(), BG.b()))
        };
        for (name, color, ground) in [
            ("TEXT on a hovered row", TEXT, ROW_HOVER),
            ("BUTTON_TEXT (the rate) on a hovered row", BUTTON_TEXT, ROW_HOVER),
            ("TEXT on a pressed row", TEXT, ROW_PRESSED),
            ("SUB (Setting…, your pair's ✓) on a pressed row", SUB, ROW_PRESSED),
            ("TEXT on a set row", TEXT, over(SET_GROUND)),
            ("SET on a set row", SET, over(SET_GROUND)),
            ("TEXT on a failed row", TEXT, over(FAILED_GROUND)),
            ("INK on a failed row", INK, over(FAILED_GROUND)),
            ("SUB (your pair's ✓) at rest", SUB, BG),
            ("SUB (your pair's ✓) on a hovered row", SUB, ROW_HOVER),
        ] {
            let ratio = contrast(color, ground);
            assert!(ratio >= 4.5, "{name} is {ratio:.2}:1");
        }
        assert!(
            contrast(ROW_HOVER, BG) > contrast(ROW_PRESSED, BG),
            "pressed is pushed in: darker than hover"
        );
        assert!(contrast(ROW_PRESSED, BG) > 1.2, "and still visible");
    }

    #[test]
    fn the_options_controls_show_on_the_window_ground() {
        // Marks that aren't text need 3:1: the rail, its fill, the knob and the keyboard's ring.
        for (name, color) in
            [("the rail (DATA)", DATA), ("its fill (INK)", INK), ("the knob and the ring (TEXT)", TEXT)]
        {
            let ratio = contrast(color, BG);
            assert!(ratio >= 3.0, "{name} is {ratio:.2}:1 on the window ground");
        }
        assert!(contrast(TEXT, BUTTON) >= 3.0, "the ring beside a filled button");
    }
}

#[cfg(test)]
mod focus_tests {
    use super::*;
    use egui::{Modifiers, PointerButton, RawInput, Shape};

    /// One pass of two quiet buttons side by side with `events`: the keyboard's ring, if one is
    /// drawn. (In a column the rings, 3 points out, would overlap across egui's 4-point row gap.)
    fn ring(ctx: &Context, events: Vec<Event>) -> Option<Rect> {
        let mut out = ctx.run_ui(RawInput { events, ..Default::default() }, |ui| {
            note_keyboard(ui.ctx());
            ui.horizontal(|ui| {
                quiet(ui, "One");
                quiet(ui, "Two");
            });
        });
        out.textures_delta.clear();
        out.shapes.iter().find_map(|c| match &c.shape {
            Shape::Rect(r) if r.stroke.width == FOCUS_WIDTH => Some(r.rect),
            _ => None,
        })
    }

    #[test]
    fn the_focus_ring_shows_for_the_keyboard_only() {
        let ctx = Context::default();
        fonts::install(&ctx, fonts::UiFaces::default());
        let tab = Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(ring(&ctx, Vec::new()), None, "nothing has the focus");
        ring(&ctx, vec![tab.clone()]);
        let first = ring(&ctx, Vec::new()).expect("Tab gave the first the focus, and it shows");
        // A press on the focused button keeps its focus, but the ring goes.
        let press = |pressed| Event::PointerButton {
            pos: first.center(),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        ring(&ctx, vec![Event::PointerMoved(first.center()), press(true)]);
        assert_eq!(ring(&ctx, vec![press(false)]), None);
        assert!(ctx.memory(|m| m.focused().is_some()), "it kept the focus");
        // The keyboard again: the ring is back, on the next one, to the right.
        ring(&ctx, vec![tab]);
        let second = ring(&ctx, Vec::new()).expect("on the second");
        assert!(second.left() > first.right(), "{first:?} then {second:?}");
    }
}
