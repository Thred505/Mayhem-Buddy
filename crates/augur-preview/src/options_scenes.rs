//! The Options previews: the card notes in each look at 65 % and 100 % on a 1080p and a 1440p pick
//! screen, over bright art in the cards' base, and the Options window in three states.

use crate::raster;
use crate::scenes::{ICONS, on_cards};
use crate::stand_in::{self, PRISMATIC, StandIn};
use augur_core::game::Status;
use augur_core::geometry::Layout;
use augur_core::icons::Icons;
use augur_core::overlay::{Grade, Look};
use augur_core::settings::{CardLook, Choice};
use augur_ui::fonts::UiFaces;
use augur_ui::options::Options;
use augur_ui::overlay::{self, ItemIcons};
use augur_ui::{status, theme};
use egui::Color32;
use std::path::Path;
use std::time::{Duration, Instant};

/// The play line and its why above the cards: the why is the longest kind of line.
const PLAY: &str =
    "Durand shield: Hold W in the middle of fights: it shields you while charging, then taunts.";
const WHY: &str = "Shield of Durand charges in place like a channel, so Don't Change the Channel adds \
                   shields; Bread And Jam brings W back.";

/// Every look at 65 % and 100 %, at 1080p and 1440p: an A with a ✦ note, a few-games card with a ✦
/// note and a bare C, over bright art in the cards' base. Returns how many.
pub fn looks(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    use Grade::{FewGames, Letter};
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    let card = |title, description| StandIn { title, description };
    let cards = [
        card(
            "Titan's Resolve",
            "Gain stacks when taking or dealing damage. At full stacks, gain Adaptive Force, Armor, Magic \
             Resist, Size and Tenacity.",
        ),
        card("Bread And Jam", "Your W comes back sooner."),
        card("Dive Bomber", "When you die, explode, damaging and slowing nearby enemies."),
    ];
    let marks = [
        (Letter('A'), Some("✦ Builds Durand shield (2 of 3)")),
        (FewGames, Some("✦ Durand shield (2 of 3)")),
        (Letter('C'), None),
    ];
    let mut n = 0;
    for card_look in CardLook::ALL {
        for size in [65, 100] {
            for (w, h) in [(1920, 1080), (2560, 1440)] {
                let mut o = on_cards(w, h, Layout::Three, &marks, &[PLAY, WHY]);
                o.look = Look { cards: size, card_look, ..Look::default() };
                let mut icons = ItemIcons::new(icons.clone());
                let img = raster::render_screen(w as u32, h as u32, Color32::BLACK, faces(), |ui| {
                    stand_in::backdrop(ui.painter(), w as f32, h as f32, false);
                    stand_in::cards(ui.painter(), w, h, Layout::Three, PRISMATIC, true, &cards);
                    overlay::paint(ui.painter(), &o, &mut icons);
                });
                img.save(out.join(format!("look-{}-{size}-{h}p.png", card_look.key())))
                    .expect("save the PNG");
                n += 1;
            }
        }
    }
    n
}

/// The Options window at `scale`: at the defaults; with the tracker moved right of the cards and
/// Clean at 85 %; and with the tracker at 75 % low on the left, Minimal at 65 %, "Delete all logs?"
/// asking and a save that failed. Returns how many.
pub fn windows(out: &Path, scale: f32, faces: impl Fn() -> UiFaces) -> usize {
    let view = status::View {
        status: Status::LeagueOpen,
        champion: None,
        data: status::data_line("16.24", Some(255)),
        logs_on: true,
        cleared: 0,
        reading_off: false,
        old_launcher: false,
    };
    let moved = Choice {
        tracker_at: Some([0.854, 0.22]),
        card_size: 85,
        card_look: CardLook::Clean,
        ..Choice::default()
    };
    let small = Choice {
        tracker_size: 75,
        tracker_at: Some([0.02, 0.55]),
        card_size: 65,
        card_look: CardLook::Minimal,
    };
    let states = [
        ("options-defaults", Choice::default(), false),
        ("options-moved-clean-85", moved, false),
        ("options-minimal-65-asking-unsaved", small, true),
    ];
    let t = Instant::now();
    for (name, choice, odd) in states {
        let mut options = Options::new(choice, &view);
        if odd {
            options.logs().ask(t);
        }
        let now = t + Duration::from_secs(1);
        let img = raster::render_window(theme::MAIN_WIDTH, scale, theme::BG, faces(), |ui| {
            options.pass(ui, &view, odd, now);
        });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    states.len()
}
