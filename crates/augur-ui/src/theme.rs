//! The windows' and the overlay's colors and sizes, from the design mocks.

use egui::text::{LayoutJob, TextWrapping};
use egui::{Color32, FontId, Galley, Ui};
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

/// Window widths in points.
pub const STARTUP_WIDTH: f32 = 340.0;
pub const MAIN_WIDTH: f32 = 400.0;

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
}
