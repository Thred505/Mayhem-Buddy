//! Fonts: Caveat Brush for the wordmark and the grades, and Caveat SemiBold for the overlay's
//! handwriting (both bundled, SIL Open Font License; see THIRD-PARTY-NOTICES.md), and the Windows
//! UI faces Segoe UI, Segoe UI Semibold and Segoe UI Semibold Italic for the text, read from the
//! system at startup. A face that can't be read falls back to egui's default (the italic to the
//! semibold, which the tracker then slants).

use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

static CAVEAT_BRUSH: &[u8] = include_bytes!("../fonts/CaveatBrush-Regular.ttf");
static CAVEAT: &[u8] = include_bytes!("../fonts/Caveat-SemiBold.ttf");

pub const BRUSH: &str = "caveat-brush";
/// Caveat at weight 600: the lines under the cards.
pub const HAND: &str = "caveat";
pub const UI: &str = "ui";
pub const UI_STRONG: &str = "ui-strong";
pub const UI_STRONG_ITALIC: &str = "ui-strong-italic";
/// egui's own monospace face, the last stop for a glyph no other face has (Caveat has no "→").
const LAST: &str = "Hack";

/// The UI faces' bytes, when the system has them.
#[derive(Default)]
pub struct UiFaces {
    pub regular: Option<Vec<u8>>,
    pub semibold: Option<Vec<u8>>,
    pub semibold_italic: Option<Vec<u8>>,
}

impl UiFaces {
    /// Segoe UI, Segoe UI Semibold and Segoe UI Semibold Italic from a Windows fonts folder
    /// (`C:\Windows\Fonts`).
    pub fn segoe(fonts_dir: &std::path::Path) -> UiFaces {
        UiFaces {
            regular: std::fs::read(fonts_dir.join("segoeui.ttf")).ok(),
            semibold: std::fs::read(fonts_dir.join("seguisb.ttf")).ok(),
            semibold_italic: std::fs::read(fonts_dir.join("seguisbi.ttf")).ok(),
        }
    }
}

/// Install Augur's font families on `ctx`.
pub fn install(ctx: &egui::Context, faces: UiFaces) {
    let mut defs = FontDefinitions::default();
    let fallback = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    defs.font_data.insert(BRUSH.into(), Arc::new(FontData::from_static(CAVEAT_BRUSH)));
    // A glyph the brush lacks falls back to egui's own font rather than a box.
    let brush = std::iter::once(BRUSH.to_string()).chain(fallback.iter().cloned()).collect();
    defs.families.insert(FontFamily::Name(BRUSH.into()), brush);
    for (name, bytes) in [(UI, faces.regular), (UI_STRONG, faces.semibold)] {
        let mut family = fallback.clone();
        if let Some(bytes) = bytes {
            defs.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            family.insert(0, name.to_string());
        }
        // The semibold also ends in the last stop, so a note's arrow draws without Segoe UI.
        if name == UI_STRONG {
            family.extend(defs.font_data.contains_key(LAST).then(|| LAST.to_string()));
        }
        defs.families.insert(FontFamily::Name(name.into()), family);
    }
    // The italic, else the semibold (slanted where it's used), else egui's own.
    let mut italic = defs.families[&FontFamily::Name(UI_STRONG.into())].clone();
    if let Some(bytes) = faces.semibold_italic {
        defs.font_data.insert(UI_STRONG_ITALIC.into(), Arc::new(FontData::from_owned(bytes)));
        italic.insert(0, UI_STRONG_ITALIC.to_string());
    }
    defs.families.insert(FontFamily::Name(UI_STRONG_ITALIC.into()), italic);
    // Caveat, then a face with the arrows and dots Caveat lacks: Segoe UI Semibold when there.
    defs.font_data.insert(HAND.into(), Arc::new(FontData::from_static(CAVEAT)));
    let mut hand = vec![HAND.to_string()];
    hand.extend(defs.font_data.contains_key(UI_STRONG).then(|| UI_STRONG.to_string()));
    hand.extend(fallback.iter().cloned());
    hand.extend(defs.font_data.contains_key(LAST).then(|| LAST.to_string()));
    defs.families.insert(FontFamily::Name(HAND.into()), hand);
    ctx.set_fonts(defs);
}

/// Caveat SemiBold at `size` points: the overlay's handwriting, the lines under the cards. A glyph
/// Caveat lacks (an arrow, a dot) comes from Segoe UI Semibold when the system has it, then from
/// egui's proportional faces, and last from its monospace Hack.
pub fn hand(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(HAND.into()))
}

/// Caveat Brush at `size` points: the wordmark, the status line, the grades and the tracker's title.
pub fn brush(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BRUSH.into()))
}

/// Segoe UI at `size` points.
pub fn ui(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}

/// Segoe UI Semibold at `size` points.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_STRONG.into()))
}

/// Segoe UI Semibold Italic at `size` points, and whether that face is missing, so the text has to
/// be slanted by hand (egui's `TextFormat::italics`).
pub fn strong_italic(ctx: &egui::Context, size: f32) -> (FontId, bool) {
    let has = ctx.fonts(|f| f.definitions().font_data.contains_key(UI_STRONG_ITALIC));
    (FontId::new(size, FontFamily::Name(UI_STRONG_ITALIC.into())), !has)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TrueType table's bytes, by tag.
    fn table<'a>(ttf: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
        let count = u16::from_be_bytes([ttf[4], ttf[5]]) as usize;
        (0..count).find_map(|i| {
            let rec = &ttf[12 + 16 * i..28 + 16 * i];
            let at = |k: usize| u32::from_be_bytes(rec[k..k + 4].try_into().unwrap()) as usize;
            (&rec[..4] == tag).then(|| &ttf[at(8)..at(8) + at(12)])
        })
    }

    #[test]
    fn the_bundled_caveat_is_the_static_semibold() {
        let os2 = table(CAVEAT, b"OS/2").expect("an OS/2 table");
        assert_eq!(u16::from_be_bytes([os2[4], os2[5]]), 600, "usWeightClass");
        assert!(table(CAVEAT, b"fvar").is_none(), "not a variable font");
    }

    #[test]
    fn the_strong_family_ends_in_the_last_stop_and_has_every_glyph_the_notes_use() {
        for faces in
            [UiFaces::default(), UiFaces { semibold: Some(CAVEAT_BRUSH.to_vec()), ..UiFaces::default() }]
        {
            let ctx = egui::Context::default();
            install(&ctx, faces);
            ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
            let family = ctx.fonts(|f| f.definitions().families[&FontFamily::Name(UI_STRONG.into())].clone());
            assert_eq!(family.last().map(String::as_str), Some(LAST), "{family:?}");
            let text = "+60 haste → 145 / 220 · Luden's Echo… 25% ?";
            assert!(ctx.fonts_mut(|f| f.has_glyphs(&strong(16.0), text)), "{family:?}");
        }
    }

    #[test]
    fn the_hand_family_is_caveat_first_and_has_every_glyph_the_lines_under_the_cards_use() {
        for faces in
            [UiFaces::default(), UiFaces { semibold: Some(CAVEAT_BRUSH.to_vec()), ..UiFaces::default() }]
        {
            let strong = faces.semibold.is_some();
            let ctx = egui::Context::default();
            install(&ctx, faces);
            ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
            let family = ctx.fonts(|f| f.definitions().families[&FontFamily::Name(HAND.into())].clone());
            assert_eq!(family[0], HAND);
            assert_eq!(family.get(1).map(String::as_str) == Some(UI_STRONG), strong, "{family:?}");
            assert_eq!(family.last().map(String::as_str), Some(LAST));
            let text = "+60 haste → 145 / 220 · E 4.9 s, Luden's Echo… 25% ?";
            assert!(ctx.fonts_mut(|f| f.has_glyphs(&hand(23.0), text)), "{family:?}");
        }
    }

    #[test]
    fn the_italic_is_its_own_face_when_there_else_the_semibold_slanted() {
        let installed = |faces| {
            let ctx = egui::Context::default();
            install(&ctx, faces);
            ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
            let family =
                ctx.fonts(|f| f.definitions().families[&FontFamily::Name(UI_STRONG_ITALIC.into())].clone());
            (family, strong_italic(&ctx, 18.0).1)
        };
        let both = UiFaces {
            semibold: Some(CAVEAT_BRUSH.to_vec()),
            semibold_italic: Some(CAVEAT.to_vec()),
            ..UiFaces::default()
        };
        let (family, slant) = installed(both);
        assert_eq!(
            (&family[..2], slant),
            (&[UI_STRONG_ITALIC.to_string(), UI_STRONG.to_string()][..], false)
        );
        let (family, slant) =
            installed(UiFaces { semibold: Some(CAVEAT_BRUSH.to_vec()), ..UiFaces::default() });
        assert_eq!((family[0].as_str(), slant), (UI_STRONG, true), "no italic: the semibold, slanted");
        let (_, slant) = installed(UiFaces::default());
        assert!(slant);
    }
}
