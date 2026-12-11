//! Fonts: Caveat Brush for the wordmark and the grades, and Caveat SemiBold for the overlay's
//! handwriting (both bundled, SIL Open Font License; see THIRD-PARTY-NOTICES.md), and the Windows
//! UI faces Segoe UI, Segoe UI Semibold and Segoe UI Semibold Italic for the text, read from the
//! system at startup. A face that can't be read, doesn't parse or is cut short falls back to egui's
//! default (the italic to the semibold, which the tracker then slants).

use egui::{FontData, FontDefinitions, FontFamily, FontId, Id};
use std::sync::{Arc, LazyLock};

static CAVEAT_BRUSH: &[u8] = include_bytes!("../fonts/CaveatBrush-Regular.ttf");
static CAVEAT: &[u8] = include_bytes!("../fonts/Caveat-SemiBold.ttf");

pub const BRUSH: &str = "caveat-brush";
/// Caveat at weight 600: the lines above the cards.
pub const HAND: &str = "caveat";
pub const UI: &str = "ui";
pub const UI_STRONG: &str = "ui-strong";
pub const UI_STRONG_ITALIC: &str = "ui-strong-italic";
/// egui's own monospace face, the last stop for a glyph no other face has (Caveat has no "→").
const LAST: &str = "Hack";

/// Each family made once, so a `FontId` costs a reference count, not a new name.
static HAND_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(HAND.into()));
static BRUSH_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(BRUSH.into()));
static UI_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(UI.into()));
static STRONG_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(UI_STRONG.into()));
static ITALIC_FAMILY: LazyLock<FontFamily> = LazyLock::new(|| FontFamily::Name(UI_STRONG_ITALIC.into()));

/// Where `install` keeps whether the italic face is missing, so `strong_italic` reads it from the
/// context's data under a read lock, not through `ctx.fonts`, which takes the write lock.
fn slant_id() -> Id {
    Id::unique("augur-fonts-slant")
}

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

/// `bytes` as a face egui can use: one that epaint's font reader (skrifa) reads, with every table
/// inside the file and a nonzero `units_per_em`. egui panics on a face it can't read, the first
/// time it lays text out in its family; in a face cut short, every table past the cut counts as
/// missing, nearly always its outlines among them, so it draws nothing; and epaint divides by
/// `units_per_em`. Such a file counts as missing. epaint's shaper (harfrust) reads every face
/// skrifa does: both start from the same table directory, and the shaper also takes some faces
/// skrifa doesn't.
fn usable(bytes: Vec<u8>) -> Option<Arc<FontData>> {
    use skrifa::raw::TableProvider as _;
    let whole = skrifa::FontRef::from_index(&bytes, 0).is_ok_and(|f| {
        let len = bytes.len() as u64;
        let inside =
            f.table_directory().table_records().iter().all(|r| r.offset() as u64 + r.length() as u64 <= len);
        inside && f.head().is_ok_and(|h| h.units_per_em() > 0)
    });
    whole.then(|| Arc::new(FontData::from_owned(bytes)))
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
        if let Some(data) = bytes.and_then(usable) {
            defs.font_data.insert(name.into(), data);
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
    if let Some(data) = faces.semibold_italic.and_then(usable) {
        defs.font_data.insert(UI_STRONG_ITALIC.into(), data);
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
    let slant = !defs.font_data.contains_key(UI_STRONG_ITALIC);
    ctx.set_fonts(defs);
    ctx.data_mut(|d| d.insert_temp(slant_id(), slant));
}

/// Caveat SemiBold at `size` points: the overlay's handwriting, the lines above the cards. A glyph
/// Caveat lacks (an arrow, a dot) comes from Segoe UI Semibold when the system has it, then from
/// egui's proportional faces, and last from its monospace Hack.
pub fn hand(size: f32) -> FontId {
    FontId::new(size, HAND_FAMILY.clone())
}

/// Caveat Brush at `size` points: the wordmark, the status line, the grades and the tracker's title.
pub fn brush(size: f32) -> FontId {
    FontId::new(size, BRUSH_FAMILY.clone())
}

/// Segoe UI at `size` points.
pub fn ui(size: f32) -> FontId {
    FontId::new(size, UI_FAMILY.clone())
}

/// Segoe UI Semibold at `size` points.
pub fn strong(size: f32) -> FontId {
    FontId::new(size, STRONG_FAMILY.clone())
}

/// Segoe UI Semibold Italic at `size` points, and whether that face is missing, so the text has to
/// be slanted by hand (egui's `TextFormat::italics`), as `install` found it.
pub fn strong_italic(ctx: &egui::Context, size: f32) -> (FontId, bool) {
    let slant = ctx.data(|d| d.get_temp(slant_id())).unwrap_or(true);
    (FontId::new(size, ITALIC_FAMILY.clone()), slant)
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
    fn the_hand_family_is_caveat_first_and_has_every_glyph_the_lines_above_the_cards_use() {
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

    #[test]
    fn a_face_that_does_not_read_or_is_cut_short_counts_as_missing() {
        // Half a font keeps its table directory, but `glyf` runs past the end: no outlines. 300
        // bytes lose `head` too. A whole file with a zero `units_per_em` would divide by zero, and
        // one whose `glyf` record claims 4 GB would overflow a 32-bit sum. Each counts as missing,
        // and nothing panics either way.
        let half = CAVEAT[..CAVEAT.len() / 2].to_vec();
        let records = skrifa::FontRef::new(CAVEAT).unwrap().table_directory().table_records().to_vec();
        let at = |tag: &[u8; 4]| records.iter().position(|r| r.tag() == skrifa::Tag::new(tag)).unwrap();
        let mut no_em = CAVEAT.to_vec();
        let head = records[at(b"head")].offset() as usize;
        no_em[head + 18..head + 20].fill(0);
        // A table record is 16 bytes after the 12-byte header: tag, checksum, offset, length.
        let mut huge = CAVEAT.to_vec();
        let glyf = 12 + 16 * at(b"glyf");
        huge[glyf + 12..glyf + 16].fill(0xff);
        let cases = [
            (vec![], true),
            (b"not a font".to_vec(), true),
            (CAVEAT[..20].to_vec(), true),
            (CAVEAT[..300].to_vec(), true),
            (half, true),
            (no_em, true),
            (huge, true),
            (CAVEAT.to_vec(), false),
        ];
        for (bad, missing) in cases {
            let ctx = egui::Context::default();
            let faces = || Some(bad.clone());
            install(&ctx, UiFaces { regular: faces(), semibold: faces(), semibold_italic: faces() });
            // egui builds each family the first time it lays text out in it.
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let italic = strong_italic(ui.ctx(), 16.0).0;
                for font in [super::ui(16.0), strong(16.0), italic, hand(16.0), brush(16.0)] {
                    let _ = ui.painter().layout_no_wrap("Augur → 25%".into(), font, egui::Color32::WHITE);
                }
            });
            out.textures_delta.clear();
            let installed = ctx.fonts(|f| f.definitions().font_data.keys().cloned().collect::<Vec<_>>());
            for name in [UI, UI_STRONG, UI_STRONG_ITALIC] {
                assert_eq!(!installed.iter().any(|k| k == name), missing, "{name} from {} bytes", bad.len());
            }
            assert_eq!(strong_italic(&ctx, 16.0).1, missing, "slanted when the italic is missing");
        }
    }

    #[test]
    fn a_face_damaged_past_its_table_directory_still_draws_without_a_panic() {
        // Its table directory and every record are whole, so it's used. Two kinds of junk, every
        // 7th byte: from the first table on (`head`, `cmap`, `loca` and the rest), and from the
        // outlines (`glyf`) on, where the face still maps each character to a glyph of its own.
        // Every printable character, the arrow, the dot, the ✦ and the "…", small and large, lays
        // out and rasterizes.
        let records = skrifa::FontRef::new(CAVEAT).unwrap().table_directory().table_records().to_vec();
        let glyf = records.iter().find(|r| r.tag() == skrifa::Tag::new(b"glyf")).unwrap().offset() as usize;
        let text: String = (' '..='~').chain(['→', '·', '✦', '…']).collect();
        for from in [12 + 16 * records.len(), glyf] {
            let mut damaged = CAVEAT.to_vec();
            for b in damaged.iter_mut().skip(from).step_by(7) {
                *b = 0xff;
            }
            let ctx = egui::Context::default();
            let faces = || Some(damaged.clone());
            install(&ctx, UiFaces { regular: faces(), semibold: faces(), semibold_italic: faces() });
            let mut own = false;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                for size in [10.0, 40.0] {
                    let italic = strong_italic(ui.ctx(), size).0;
                    for font in [super::ui(size), strong(size), italic] {
                        let galley = ui.painter().layout_no_wrap(text.clone(), font, egui::Color32::WHITE);
                        assert!(
                            galley.size().x.is_finite() && galley.size().y.is_finite(),
                            "from byte {from}"
                        );
                    }
                }
                let width =
                    |font| ui.painter().layout_no_wrap("Augur".into(), font, egui::Color32::WHITE).size().x;
                own = width(super::ui(16.0)) != width(FontId::proportional(16.0));
            });
            out.textures_delta.clear();
            assert!(ctx.fonts(|f| f.definitions().font_data.contains_key(UI)), "used, from byte {from}");
            if from == glyf {
                assert!(own, "with only the outlines damaged, its own glyphs are laid out");
            }
        }
    }
}
