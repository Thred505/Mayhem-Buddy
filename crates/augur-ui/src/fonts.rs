//! Fonts: Caveat Brush for the wordmark (bundled, SIL Open Font License; see
//! THIRD-PARTY-NOTICES.md), and the Windows UI faces Segoe UI and Segoe UI Semibold for the text,
//! read from the system at startup. A face that can't be read falls back to egui's default.

use egui::{FontData, FontDefinitions, FontFamily, FontId};
use std::sync::Arc;

static CAVEAT_BRUSH: &[u8] = include_bytes!("../fonts/CaveatBrush-Regular.ttf");

pub const BRUSH: &str = "caveat-brush";
pub const UI: &str = "ui";
pub const UI_STRONG: &str = "ui-strong";

/// The UI faces' bytes, when the system has them.
#[derive(Default)]
pub struct UiFaces {
    pub regular: Option<Vec<u8>>,
    pub semibold: Option<Vec<u8>>,
}

impl UiFaces {
    /// Segoe UI and Segoe UI Semibold from a Windows fonts folder (`C:\Windows\Fonts`).
    pub fn segoe(fonts_dir: &std::path::Path) -> UiFaces {
        UiFaces {
            regular: std::fs::read(fonts_dir.join("segoeui.ttf")).ok(),
            semibold: std::fs::read(fonts_dir.join("seguisb.ttf")).ok(),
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
        defs.families.insert(FontFamily::Name(name.into()), family);
    }
    ctx.set_fonts(defs);
}

pub fn brush(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BRUSH.into()))
}

pub fn ui(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI.into()))
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(UI_STRONG.into()))
}
