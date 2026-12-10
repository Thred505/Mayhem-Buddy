//! Whether a card's note shows whole, for the data tool: it names auto chains so that their notes
//! fit before the list ships. A note is laid out as the overlay draws it (`overlay::lettered_note`,
//! in the note's own font and box), on a lettered card of the three-card screen at 1080p, in the
//! sans `UiFaces::default()` installs, as the overlay's fit tests measure it.

use crate::fonts::{self, UiFaces};
use crate::overlay::{lettered_note, measure, note_font};
use crate::place::{self, Scale};
use augur_core::geometry::{self, Layout, card_frames};
use augur_core::notes::Note;
use egui::{Context, Pos2, RawInput, Rect, vec2};
use std::cell::Cell;
use std::marker::PhantomData;

/// The game client the fit is measured on: 1080p, where the notes are drawn at their design size.
const CLIENT: geometry::Rect = geometry::Rect { x: 0, y: 0, w: 1920, h: 1080 };

/// Measures card notes in an egui context of its own (no window), one call at a time.
pub struct NoteFit {
    ctx: Context,
    scale: Scale,
    /// A lettered card's note box width at 1080p, in points.
    width: f32,
    /// Not `Sync`: egui lays a pass out in one root `Ui`, and a second call from another thread
    /// in the middle of one would panic.
    one_at_a_time: PhantomData<Cell<()>>,
}

impl Default for NoteFit {
    fn default() -> Self {
        NoteFit::new()
    }
}

impl NoteFit {
    pub fn new() -> NoteFit {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let scale = Scale::new(CLIENT.h, 1.0);
        let width = place::card(card_frames(CLIENT, Layout::Three)[1], scale).note.width();
        NoteFit { ctx, scale, width, one_at_a_time: PhantomData }
    }

    /// `note` shows whole on a lettered card: on one or two lines, with no "…", in egui's own sans
    /// (Windows draws the notes in Segoe UI Semibold, a little wider).
    pub fn fits(&self, note: &str) -> bool {
        self.all_fit(&[note.to_string()])
    }

    /// Every note a style's name gives on a lettered card shows whole, in egui's own sans:
    /// "Unlocks <name>", and "Builds <name> (n of full)" for n from 2 to full, and past full. `star`
    /// for a unique style's ✦.
    pub fn style_fits(&self, name: &str, full: u32, star: bool) -> bool {
        let unlocks = Note::Unlocks { style: name.to_string(), star };
        let builds = (2..=full + 1).map(|n| Note::Builds { style: name.to_string(), n, full, star });
        let notes: Vec<String> = std::iter::once(unlocks).chain(builds).map(|n| n.text()).collect();
        self.all_fit(&notes)
    }

    /// Whether every one of `notes` shows whole, all measured in one egui pass.
    fn all_fit(&self, notes: &[String]) -> bool {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(CLIENT.w as f32, CLIENT.h as f32));
        let mut whole = true;
        let mut out = self.ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            let font = note_font(self.scale);
            let measure = measure(ui.painter(), &font);
            whole = notes.iter().all(|n| !lettered_note(n, self.width, self.scale, &measure).1.contains('…'));
        });
        // The font atlas's upload: egui's debug build asserts on one dropped unhandled.
        out.textures_delta.clear();
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::notes::STAR;

    #[test]
    fn a_note_fits_when_a_lettered_card_shows_it_whole() {
        let fit = NoteFit::default();
        assert!(fit.fits(""), "nothing to show");
        assert!(fit.fits("Unlocks Zealot chain"));
        assert!(fit.fits(&format!("{STAR}Builds Zealot chain (2 of 3)")), "after a ✦");
        assert!(!fit.fits(&"x".repeat(200)), "one word, far too wide");
        assert!(!fit.fits(&"word ".repeat(40)), "too many words for two lines");
        assert!(!fit.fits(&"é".repeat(200)), "not ASCII");
        assert!(fit.style_fits("Zealot chain", 3, false));
        assert!(!fit.style_fits(&"x".repeat(60), 1, false));
    }
}
