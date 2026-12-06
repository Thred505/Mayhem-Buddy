//! The overlay previews, after the design mocks: the three reference pick screens (gold, prismatic,
//! and the stress screen with long notes over bright card art), the lines under the cards, a
//! four-card screen at 1440p, and the panel while dead. Every letter carries a sample win rate.
//! Also the lobby panel, as the window docked beside the League client shows it.

use crate::raster;
use crate::stand_in::{self, GOLD, PRISMATIC, StandIn};
use augur_core::geometry::{self, Layout, card_frames};
use augur_core::icons::Icons;
use augur_core::lobby::{LobbySpells, SpellPair};
use augur_core::overlay::{Card, DeadPanel, Grade, Item, Overlay};
use augur_ui::fonts::UiFaces;
use augur_ui::lobby;
use augur_ui::overlay::{self, ItemIcons};
use egui::Color32;
use std::path::Path;

/// The item and summoner-spell icons that ship with the play-style list.
const ICONS: &[u8] = include_bytes!("../../../data/icons.bin");

/// One pick screen: its stand-in cards and the overlay on them.
struct Pick<'a> {
    name: &'a str,
    size: (i32, i32),
    frame: Color32,
    /// Bright art in the cards' base, under the marks.
    art: bool,
    cards: &'a [StandIn<'a>],
    overlay: Overlay,
}

/// A plausible win rate for a letter, so the previews show the numbers.
fn sample_rate(grade: Grade) -> Option<f32> {
    match grade {
        Grade::Letter('S') => Some(54.2),
        Grade::Letter('A') => Some(52.6),
        Grade::Letter('B') => Some(50.1),
        Grade::Letter('C') => Some(48.3),
        Grade::Letter(_) => Some(46.0),
        Grade::FewGames => None,
    }
}

/// An overlay on a client `w` × `h` with these marks on the cards of `layout`, and these lines
/// under them.
fn on_cards(w: i32, h: i32, layout: Layout, marks: &[(Grade, Option<&str>)], under: &[&str]) -> Overlay {
    let client = geometry::Rect { x: 0, y: 0, w, h };
    let frames = card_frames(client, layout);
    let last = frames[frames.len() - 1];
    let row = geometry::Rect { w: last.x + last.w - frames[0].x, ..frames[0] };
    let cards = frames
        .iter()
        .zip(marks)
        .map(|(f, (grade, note))| Card {
            frame: *f,
            grade: *grade,
            win_rate: sample_rate(*grade),
            note: note.map(String::from),
        })
        .collect();
    let under = under.iter().map(|l| l.to_string()).collect();
    Overlay { client, cards, row: Some(row), under, dead: None }
}

/// Render every overlay preview into `out`; `faces` gives the UI fonts. Returns how many.
pub fn overlays(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    use Grade::{FewGames, Letter};
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    let card = |title, description| StandIn { title, description };
    let gold = [
        card(
            "BEES!!!",
            "Periodically, your next Ability hit on an enemy champion launches a hive of Bees that \
             explodes, Slowing and dealing magic damage over time.",
        ),
        card("Critical Healing", "Critical Strikes heal you for a portion of the damage they deal."),
        card(
            "Overextender",
            "Recall to enter your Cannon Launcher. It has greatly increased range, travel speed and damage.",
        ),
    ];
    let prismatic = [
        card("Infinite Recursion", "Gain 20 Ability Haste, plus 2 Ability Haste per takedown."),
        card(
            "Titan's Resolve",
            "Gain stacks when taking or dealing damage. At full stacks, gain Adaptive Force, Armor, Magic \
             Resist, Size and Tenacity.",
        ),
        card(
            "RISE",
            "If your Ultimate kills an enemy champion, you may Recast it. Each Recast deals additional damage.",
        ),
    ];
    let stress = [
        card(
            "Ominous Pact",
            "Gain Ability Power, Movement Speed and Omnivamp based on missing Health, taking damage each \
             time you cast.",
        ),
        card(
            "Back To Basics",
            "Your Ultimate is sealed. Gain bonus Ability Power, Attack Damage, Health and Ability Haste.",
        ),
        card("Hand of Baron", "Gain 15% Adaptive Force. Nearby allied minions are greatly empowered."),
    ];
    let haste = [
        card("Recursion", "Gain 60 Ability Haste."),
        card("Shrink Engine", "Gain Ability Haste and Movement Speed per takedown, and shrink a little."),
        card("Bread And Butter", "Your Q gains 100 Ability Haste."),
        card("Archmage", "Your Ability damage refunds part of your cooldowns."),
    ];
    let sword = Some("Upgrades your Sword of Blossoming Dawn");
    let under = [
        "Archmage loop: Alternate your two loop spells; keep the others ready so every refund lands on the loop.",
        "haste 85 / 220 · E 4.9 s, Q 5.4 s",
    ];
    // Swain holds Q at rank 1: 7 s and E's 10 s, at 85 haste.
    let held_under = [under[0], "Keep Q at rank 1 · haste 85 / 255 (510 maxed) · Q 3.8 s, E 5.4 s"];
    let held_marks = [
        (Letter('B'), Some("+60 haste → 145 / 255")),
        (Letter('A'), Some("Builds Archmage loop (2 of 3)")),
        (Letter('C'), None),
    ];
    let haste_marks = [
        (Letter('B'), Some("+60 haste → 145 / 220")),
        (Letter('A'), Some("Builds Archmage loop (2 of 3)")),
        (Letter('C'), None),
        (FewGames, Some("Unlocks Archmage loop")),
    ];
    let three =
        |marks: &[(Grade, Option<&str>)], under: &[&str]| on_cards(1920, 1080, Layout::Three, marks, under);
    let picks = [
        Pick {
            name: "overlay-gold",
            size: (1920, 1080),
            frame: GOLD,
            art: false,
            cards: &gold,
            overlay: three(
                &[(Letter('S'), None), (Letter('C'), Some("Strong with Back To Basics")), (FewGames, None)],
                &[],
            ),
        },
        Pick {
            name: "overlay-prismatic",
            size: (1920, 1080),
            frame: PRISMATIC,
            art: false,
            cards: &prismatic,
            overlay: three(
                &[
                    (Letter('A'), Some("Snowballs off your takedowns")),
                    (Letter('B'), Some("Feeds Heavy Hitter: healing")),
                    (Letter('D'), None),
                ],
                &[],
            ),
        },
        Pick {
            name: "overlay-stress",
            size: (1920, 1080),
            frame: PRISMATIC,
            art: true,
            cards: &stress,
            overlay: three(&[(Letter('B'), sword), (FewGames, sword), (Letter('S'), None)], &[]),
        },
        Pick {
            name: "overlay-under",
            size: (1920, 1080),
            frame: GOLD,
            art: false,
            cards: &haste[..3],
            overlay: three(&haste_marks[..3], &under),
        },
        Pick {
            name: "overlay-under-held",
            size: (1920, 1080),
            frame: GOLD,
            art: false,
            cards: &haste[..3],
            overlay: three(&held_marks, &held_under),
        },
        Pick {
            name: "overlay-four-1440",
            size: (2560, 1440),
            frame: GOLD,
            art: false,
            cards: &haste,
            overlay: on_cards(2560, 1440, Layout::Four, &haste_marks, &under),
        },
    ];
    for pick in &picks {
        let (w, h) = pick.size;
        let layout = if pick.cards.len() == 4 { Layout::Four } else { Layout::Three };
        let mut icons = ItemIcons::new(icons.clone());
        let img = raster::render_screen(w as u32, h as u32, Color32::BLACK, faces(), |ui| {
            stand_in::backdrop(ui.painter(), w as f32, h as f32, false);
            stand_in::cards(ui.painter(), w, h, layout, pick.frame, pick.art, pick.cards);
            overlay::paint(ui.painter(), &pick.overlay, &mut icons);
        });
        img.save(out.join(format!("{}.png", pick.name))).expect("save the PNG");
    }
    let item = |id, name: &str| Item { id, name: name.into() };
    let dead_titled = |title: &str, goal: Option<&str>, items: Vec<Item>| Overlay {
        client: geometry::Rect { x: 0, y: 0, w: 1920, h: 1080 },
        dead: Some(DeadPanel { title: title.into(), goal: goal.map(String::from), items }),
        ..Overlay::default()
    };
    let dead = |goal: Option<&str>, items: Vec<Item>| dead_titled("Archmage loop", goal, items);
    let panels = [
        (
            "overlay-dead",
            dead(
                Some("haste 85 / 220"),
                vec![item(4629, "Cosmic Drive"), item(3118, "Malignance"), item(6655, "Luden's Echo")],
            ),
        ),
        // Held ranks: the hold and the numbers on a row each.
        (
            "overlay-dead-held",
            dead(
                Some("Keep Q at rank 1 · haste 85 / 255 (510 maxed)"),
                vec![item(4629, "Cosmic Drive"), item(3118, "Malignance"), item(6655, "Luden's Echo")],
            ),
        ),
        // No goal line, and an item without an icon: its name shows alone.
        ("overlay-dead-plain", dead(None, vec![item(4629, "Cosmic Drive"), item(1, "Item without an icon")])),
        // No style started: the core build, with no goal line.
        (
            "overlay-dead-core-build",
            dead_titled(
                "Core build",
                None,
                vec![item(4629, "Cosmic Drive"), item(3118, "Malignance"), item(6655, "Luden's Echo")],
            ),
        ),
    ];
    for (name, o) in &panels {
        let mut icons = ItemIcons::new(icons.clone());
        let img = raster::render_screen(1920, 1080, Color32::BLACK, faces(), |ui| {
            stand_in::backdrop(ui.painter(), 1920.0, 1080.0, true);
            stand_in::hud(ui.painter(), 1080.0);
            overlay::paint(ui.painter(), o, &mut icons);
        });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    picks.len() + panels.len()
}

/// The lobby panel for Annie on patch 16.23 (her three best pairs with their icons and win
/// rates) at `scale` pixels per point, on a see-through background so its rounded ground shows.
pub fn lobby(out: &Path, scale: f32, faces: UiFaces) {
    let pair =
        |spells, names: [&str; 2], win_rate| SpellPair { spells, names: names.map(String::from), win_rate };
    let spells = LobbySpells {
        champion: "Annie".into(),
        pairs: vec![
            pair([4, 6], ["Flash", "Ghost"], 50.88),
            pair([4, 13], ["Flash", "Clarity"], 51.26),
            pair([4, 32], ["Flash", "Mark"], 49.95),
        ],
    };
    let mut icons = ItemIcons::new(Icons::decode(ICONS).expect("the built-in icons are valid"));
    let size = lobby::panel_size(&spells);
    let img = raster::render_window(lobby::WIDTH, scale, Color32::TRANSPARENT, faces, |ui| {
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            lobby::paint(ui, &spells, lobby::Layout::Panel, &[], &mut icons);
        });
    });
    img.save(out.join("lobby-spells.png")).expect("save the PNG");
}
