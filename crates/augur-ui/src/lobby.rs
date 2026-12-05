//! The lobby panel: in champion select, the summoner spells that do best on your champion. The
//! same function draws it docked beside the League client and, when there's no room there, inside
//! Augur's main window. It paints its own dark ground over the `Ui`'s whole rect, so it reads on a
//! see-through window too.

use crate::overlay::ItemIcons;
use crate::theme::BG;
use augur_core::lobby::LobbySpells;
use egui::{Ui, Vec2, vec2};

/// The panel's width, in points.
pub const WIDTH: f32 = 280.0;
/// Space around the content, in points.
const PAD: f32 = 12.0;
/// The "Best spells · <champion>" line.
const HEADER: f32 = 26.0;
/// One spell pair: two icons and their names.
const ROW: f32 = 32.0;
/// The ground's corners.
const CORNER: f32 = 8.0;

/// The size `paint` needs for `spells`, in points: give it at least this much.
pub fn panel_size(spells: &LobbySpells) -> Vec2 {
    vec2(WIDTH, 2.0 * PAD + HEADER + ROW * spells.pairs.len() as f32)
}

/// Draw `spells` from the top-left of `ui.max_rect()`. For now it paints the ground only.
pub fn paint(ui: &mut Ui, _spells: &LobbySpells, _icons: &mut ItemIcons) {
    ui.painter().rect_filled(ui.max_rect(), CORNER, BG);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{self, UiFaces};
    use augur_core::icons::Icons;
    use augur_core::lobby::SpellPair;
    use egui::{Context, Pos2, RawInput, Rect, Shape};

    fn spells(pairs: usize) -> LobbySpells {
        let pair = SpellPair { spells: [4, 32], names: ["Flash".into(), "Mark".into()], win_rate: 52.1 };
        LobbySpells { champion: "Annie".into(), pairs: vec![pair; pairs] }
    }

    #[test]
    fn the_panel_grows_a_row_per_pair() {
        let (one, three) = (panel_size(&spells(1)), panel_size(&spells(3)));
        assert_eq!(one.x, WIDTH);
        assert_eq!(three.x, WIDTH);
        assert_eq!(three.y - one.y, 2.0 * ROW);
    }

    #[test]
    fn it_paints_its_own_ground_over_the_whole_rect() {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        let size = panel_size(&spells(3));
        let input =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)), ..Default::default() };
        let mut icons = ItemIcons::new(Icons::default());
        let mut shapes = Vec::new();
        for _ in 0..2 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint(ui, &spells(3), &mut icons));
            out.textures_delta.clear();
            shapes = out.shapes;
        }
        let grounds: Vec<_> = shapes
            .iter()
            .filter_map(|c| match &c.shape {
                Shape::Rect(r) => Some(r.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(grounds.len(), 1, "one ground");
        assert_eq!(grounds[0].fill, BG);
        assert!(
            grounds[0].rect.contains_rect(Rect::from_min_size(Pos2::new(8.0, 8.0), size - vec2(16.0, 16.0)))
        );
    }
}
