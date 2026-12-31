//! The overlay previews, after the design mocks: the three reference pick screens (gold, prismatic,
//! and the stress screen with long notes over bright card art), the lines above the cards, a
//! four-card screen at 1440p, and the combo tracker fighting and dead. Every letter carries a
//! sample win rate. Also the spells window, as it shows in champion select, and the bench's win rates
//! over a stand-in client.

use crate::raster;
use crate::stand_in::{self, GOLD, PRISMATIC, StandIn};
use augur_core::bench::{self, Label};
use augur_core::builds::{PathRow, RowItem};
use augur_core::combo::{Combo, Lead, Progress, Track};
use augur_core::geometry::{self, Layout, card_frames};
use augur_core::icons::Icons;
use augur_core::lobby::{LobbySpells, SpellPair};
use augur_core::notes::DestinyChoice;
use augur_core::overlay::{Card, Grade, Item, Look, Overlay};
use augur_ui::fonts::UiFaces;
use augur_ui::lobby;
use augur_ui::overlay::{self, ItemIcons};
use augur_ui::place::Scale;
use egui::Color32;
use std::path::{Path, PathBuf};

/// The item and summoner-spell icons that ship with the play-style list.
pub(crate) const ICONS: &[u8] = include_bytes!("../../../data/icons.bin");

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
/// above them.
pub(crate) fn on_cards(
    w: i32,
    h: i32,
    layout: Layout,
    marks: &[(Grade, Option<&str>)],
    under: &[&str],
) -> Overlay {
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
            destiny: vec![],
        })
        .collect();
    let under = under.iter().map(|l| l.to_string()).collect();
    Overlay {
        client,
        cards,
        row: Some(row),
        under,
        combo: None,
        bench: Vec::new(),
        look: Look::default(),
        pick: None,
    }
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
        (FewGames, Some("Archmage loop")),
    ];
    let three =
        |marks: &[(Grade, Option<&str>)], under: &[&str]| on_cards(1920, 1080, Layout::Three, marks, under);
    // Weapon of Destiny in the middle, its candidates in its note's place: Annie's Stormsurge and
    // Rabadon's Deathcap; one item where both lists agree; on a few-games card.
    let destiny = [
        card("Infinite Recursion", "Gain 20 Ability Haste, plus 2 Ability Haste per takedown."),
        card("Weapon of Destiny", "Your first Legendary item grows stronger with each takedown."),
        card("Hand of Baron", "Gain 15% Adaptive Force. Nearby allied minions are greatly empowered."),
    ];
    let choice =
        |id, name: &str, rate| DestinyChoice { item: Item { id, name: name.into() }, rate: Some(rate) };
    let destined = |(w, h), grade, choices: Vec<DestinyChoice>| {
        let first = augur_core::notes::first_item_line(&choices[0].item.name);
        let marks = [
            (Letter('A'), Some("Snowballs off your takedowns")),
            (grade, Some(&first[..])),
            (Letter('B'), None),
        ];
        let mut o = on_cards(w, h, Layout::Three, &marks, &[]);
        o.cards[1].destiny = choices;
        o
    };
    let two = || vec![choice(4646, "Stormsurge", 5290), choice(3089, "Rabadon's Deathcap", 5140)];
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
            name: "overlay-destiny",
            size: (1920, 1080),
            frame: PRISMATIC,
            art: false,
            cards: &destiny,
            overlay: destined((1920, 1080), Letter('S'), two()),
        },
        Pick {
            name: "overlay-destiny-576p",
            size: (1024, 576),
            frame: PRISMATIC,
            art: false,
            cards: &destiny,
            overlay: destined((1024, 576), Letter('S'), two()),
        },
        Pick {
            name: "overlay-destiny-one",
            size: (1920, 1080),
            frame: PRISMATIC,
            art: false,
            cards: &destiny,
            overlay: destined((1920, 1080), Letter('S'), vec![choice(4645, "Shadowflame", 5360)]),
        },
        Pick {
            name: "overlay-destiny-few",
            size: (1920, 1080),
            frame: PRISMATIC,
            art: false,
            cards: &destiny,
            overlay: destined((1920, 1080), FewGames, two()),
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
    picks.len()
}

/// The spells window in champion select, Annie's three pairs: the panel and the strip at rest,
/// then each in its states (under the pointer, being set, set, couldn't set), then each holding
/// Flash + Clarity (its quiet ✓). Returns how many.
pub fn lobby(out: &Path, scale: f32, faces: impl Fn() -> UiFaces) -> usize {
    use lobby::Layout::{Panel, Strip};
    use lobby::RowState::{Failed, Hover, Pressed, Rest, Set};
    let pair =
        |spells, names: [&str; 2], win_rate| SpellPair { spells, names: names.map(String::from), win_rate };
    let mut spells = LobbySpells {
        champion: "Annie".into(),
        pairs: vec![
            pair([4, 6], ["Flash", "Ghost"], 50.88),
            pair([4, 13], ["Flash", "Clarity"], 51.26),
            pair([4, 32], ["Flash", "Mark"], 49.95),
        ],
        current: None,
    };
    let shots: [(&str, lobby::Layout, &[lobby::RowState], bool); 8] = [
        ("lobby-spells", Panel, &[], false),
        ("lobby-spells-hover-setting", Panel, &[Hover, Pressed], false),
        ("lobby-spells-set-failed", Panel, &[Rest, Set, Failed], false),
        ("lobby-strip", Strip, &[], false),
        ("lobby-strip-hover-setting", Strip, &[Hover, Pressed], false),
        ("lobby-strip-set-failed", Strip, &[Rest, Set, Failed], false),
        ("lobby-spells-current", Panel, &[], true),
        ("lobby-strip-current", Strip, &[], true),
    ];
    for (name, layout, states, holds) in shots {
        // `holds`: you hold Flash + Clarity, as Clarity on D.
        spells.current = holds.then_some([13, 4]);
        // One icon cache per render: its textures belong to that render's egui context.
        let mut icons = ItemIcons::new(Icons::decode(ICONS).expect("the built-in icons are valid"));
        // The strip's width comes from its fonts: a window wide enough for it, see-through around it.
        let width = if layout == Panel { lobby::WIDTH } else { 800.0 };
        let img = raster::render_window(width, scale, Color32::TRANSPARENT, faces(), |ui| {
            let size = lobby::size(ui.ctx(), &spells, layout);
            assert!(size.x <= width, "{name}: {} pt drawn in a {width} pt render", size.x);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                lobby::paint(ui, &spells, layout, states, &mut icons);
            });
        });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    shots.len()
}

/// The combo tracker after the step 5 v3 mocks: Ashe's Archmage loop far, near and reached, fighting
/// and dead with the shop open; ✦ Big Tahm one pick from done, fighting and dead with the timer;
/// a chain with two picks left (far, red); Ezreal's build after respawn, at the shop; Urgot dead with
/// Weapon of Destiny, its item first and marked; Hecarim's starting items at the shop after his first
/// pick, one of them twice. Returns how many.
pub fn combos(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    let item = |id, name: &str| Item { id, name: name.into() };
    let ashe = |now: &str, progress, expanded| Combo {
        title: "Archmage loop".into(),
        star: false,
        track: Some(Track::Stat { label: "haste".into(), now: now.into(), target: "255".into(), progress }),
        condition: Some("Keep E at rank 1".into()),
        tip: None,
        items: vec![
            item(4629, "Cosmic Drive"),
            item(3118, "Malignance"),
            item(4005, "Imperial Mandate"),
            item(4628, "Horizon Focus"),
        ],
        rows: vec![],
        expanded,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    let tahm = |expanded| Combo {
        title: "Big Tahm".into(),
        star: true,
        track: Some(Track::Needs { picks: vec!["Tank Engine".into()], progress: Progress::Near }),
        condition: None,
        tip: Some("Grow huge; with AP, Q reaches from far".into()),
        items: vec![
            item(4633, "Riftmaker"),
            item(6653, "Liandry's Torment"),
            item(3116, "Rylai's Crystal Scepter"),
            item(3065, "Spirit Visage"),
        ],
        rows: vec![],
        expanded,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    let ezreal = Combo {
        title: "AP build".into(),
        star: false,
        track: None,
        condition: None,
        tip: None,
        items: vec![
            item(3118, "Malignance"),
            item(4645, "Shadowflame"),
            item(3089, "Rabadon's Deathcap"),
            item(3135, "Void Staff"),
        ],
        rows: vec![],
        expanded: true,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    // Urgot dead after picking Weapon of Destiny, no style started: its item first, with its label,
    // then his core build.
    let urgot = Combo {
        title: "Core build".into(),
        star: false,
        track: None,
        condition: None,
        tip: None,
        items: vec![
            item(2517, "Endless Hunger"),
            item(3084, "Heartsteel"),
            item(3748, "Titanic Hydra"),
            item(2501, "Overlord's Bloodmail"),
        ],
        rows: vec![],
        expanded: true,
        destiny: true,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    // Hecarim after his first pick: his main build's starting items, two Long Swords.
    let start = Combo {
        title: "Start".into(),
        star: false,
        track: None,
        condition: None,
        tip: None,
        items: vec![item(1001, "Boots"), item(1036, "Long Sword"), item(3070, "Tear of the Goddess")],
        rows: vec![],
        expanded: true,
        destiny: false,
        counts: vec![1, 2, 1],
        leads: vec![],
        destiny_ids: vec![],
    };
    // Corki after his first pick: the better-winning start, then the most played, popular.
    let start_rows = {
        let row = |items: &[(i64, &str)], lift: i16, popular: bool| PathRow {
            items: items.iter().map(|(id, n)| RowItem { item: item(*id, n), fourth: false }).collect(),
            lift: Some(lift),
            popular,
        };
        Combo {
            rows: vec![
                row(&[(1036, "Long Sword"), (3177, "Guardian's Blade")], 39, false),
                row(&[(1036, "Long Sword"), (1037, "Pickaxe")], 14, true),
            ],
            items: vec![],
            counts: vec![],
            ..start.clone()
        }
    };
    // Annie with Weapon of Destiny: two items, each from its part; two sharing one part; long names.
    let destiny_start = |leads: [(i64, &str, u16); 2], parts: &[(i64, &str)], of: [usize; 2]| Combo {
        items: parts.iter().map(|(id, n)| item(*id, n)).collect(),
        counts: vec![1; parts.len()],
        destiny: true,
        leads: leads
            .iter()
            .zip(of)
            .map(|((id, n, rate), part)| Lead { item: item(*id, n), rate: Some(*rate), part })
            .collect(),
        ..start.clone()
    };
    let destiny_two = destiny_start(
        [(4646, "Stormsurge", 5290), (3089, "Rabadon's Deathcap", 5140)],
        &[(3145, "Hextech Alternator"), (1058, "Needlessly Large Rod")],
        [0, 1],
    );
    let destiny_shared = destiny_start(
        [(4645, "Shadowflame", 5360), (3089, "Rabadon's Deathcap", 5220)],
        &[(1058, "Needlessly Large Rod")],
        [0, 0],
    );
    let destiny_long = destiny_start(
        [(3153, "Blade of The Ruined King", 5310), (6672, "Kraken Slayer", 5240)],
        &[(1053, "Vampiric Scepter"), (3051, "Hearthbound Axe")],
        [0, 1],
    );
    let mut tahm_two_left = tahm(false);
    tahm_two_left.track =
        Some(Track::Needs { picks: vec!["Tank Engine".into(), "Goliath".into()], progress: Progress::Far });
    // name, combo, the HUD while dead (grey), the shop, the timer
    let shots = [
        ("combo-ashe-far-compact", ashe("85", Progress::Far, false), false, false, false),
        ("combo-ashe-near-compact", ashe("210", Progress::Near, false), false, false, false),
        ("combo-ashe-reached-compact", ashe("260", Progress::Reached, false), false, false, false),
        ("combo-ashe-far-expanded", ashe("85", Progress::Far, true), true, true, false),
        ("combo-ashe-near-expanded", ashe("210", Progress::Near, true), true, true, false),
        ("combo-ashe-reached-expanded", ashe("260", Progress::Reached, true), true, true, false),
        ("combo-tahm-compact", tahm(false), false, false, false),
        ("combo-tahm-two-left-compact", tahm_two_left, false, false, false),
        ("combo-tahm-expanded", tahm(true), true, false, true),
        ("combo-ezreal-expanded", ezreal, false, true, false),
        ("combo-destiny-expanded", urgot, true, true, false),
        ("combo-start", start, false, true, false),
        ("combo-start-two-rows", start_rows, false, true, false),
        ("combo-start-destiny-two", destiny_two, false, true, false),
        ("combo-start-destiny-shared", destiny_shared, false, true, false),
        ("combo-start-destiny-long", destiny_long, false, true, false),
    ];
    for (name, combo, grey, shop, timer) in &shots {
        let mut icons = ItemIcons::new(icons.clone());
        let img = raster::render_screen(1920, 1080, Color32::BLACK, faces(), |ui| {
            stand_in::backdrop(ui.painter(), 1920.0, 1080.0, *grey);
            if *shop {
                stand_in::shop(ui.painter(), 1080.0);
            }
            if *timer {
                stand_in::timer(ui.painter(), 1920.0, 1080.0, 11);
            }
            stand_in::hud(ui.painter(), 1080.0);
            augur_ui::combo::paint(ui.painter(), combo, Scale::new(1080, 1.0), &mut icons);
        });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    // Weapon of Destiny's two-item Start at the other sizes: 150 %, 1440p and 1024x576, the floor.
    let sizes =
        [("-1080p-150", 1920u32, 1080u32, 1.5f32), ("-1440p", 2560, 1440, 1.0), ("-576p", 1024, 576, 1.0)];
    let destiny = &shots.iter().find(|s| s.0 == "combo-start-destiny-two").expect("the Destiny start").1;
    for (size, w, h, ppp) in sizes {
        let mut icons = ItemIcons::new(icons.clone());
        let (pw, ph) = (w as f32 / ppp, h as f32 / ppp);
        let img = raster::render_screen_at(w, h, ppp, Color32::BLACK, faces(), |ui| {
            stand_in::backdrop(ui.painter(), pw, ph, false);
            stand_in::hud(ui.painter(), ph);
            augur_ui::combo::paint(ui.painter(), destiny, Scale::new(h as i32, ppp), &mut icons);
        });
        img.save(out.join(format!("combo-start-destiny-two{size}.png"))).expect("save the PNG");
    }
    shots.len() + sizes.len()
}

/// The expanded tracker with item path rows, dead at the shop: a style's items then a path; two
/// paths; one path; the rows after a buy, the 4th still set apart; a lift near zero and a negative
/// one; and Weapon of Destiny's item glowing, with its label, on a "+10.0%" row; its two items, the
/// second glowing where it leads row 2. Every case at 1080p, and the two-path, bought and Destiny
/// cases at 150 % and at 1440p too; Destiny's also at 1024x576, the floor, where only its ring fits.
/// Returns how many.
pub fn paths(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    // Each item `n(id)`, or `f(id)` for the one built 4th; a row without an `f` built its 4th in 4th
    // place.
    let row = |items: &[(i64, bool)], lift: Option<i16>| {
        let marked = items.iter().any(|(_, f)| *f);
        PathRow {
            items: (items.iter().enumerate())
                .map(|(k, &(id, f))| RowItem {
                    item: Item { id, name: String::new() },
                    fourth: f || (k == 3 && !marked),
                })
                .collect(),
            lift,
            popular: false,
        }
    };
    let (n, f) = (|id| (id, false), |id| (id, true));
    let block = |title: &str, rows: Vec<PathRow>| Combo {
        title: title.into(),
        star: false,
        track: None,
        condition: None,
        tip: None,
        // The first row's items, as the model gives them.
        items: rows[0].items.iter().map(|i| i.item.clone()).collect(),
        rows,
        expanded: true,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    let mut ashe = block(
        "Archmage loop",
        vec![
            row(&[n(4629), n(3118), n(4005), n(4628)], None),
            row(&[n(3032), n(3085), n(3031), n(2523)], Some(21)),
        ],
    );
    ashe.track = Some(Track::Stat {
        label: "haste".into(),
        now: "85".into(),
        target: "255".into(),
        progress: Progress::Far,
    });
    ashe.condition = Some("Keep E at rank 1".into());
    let mut destiny = block(
        "Core build",
        vec![
            row(&[n(2517), n(3083), n(2501), n(3084)], Some(100)),
            row(&[n(3084), n(3748), n(3071), n(6665)], Some(30)),
        ],
    );
    destiny.destiny = true;
    // Annie's two Weapon of Destiny items: Stormsurge leads row 1, Rabadon's Deathcap row 2.
    let mut destiny_two = block(
        "Core build",
        vec![
            row(&[n(4646), n(3157), n(3089), n(3135)], Some(31)),
            row(&[n(3089), n(4646), n(3157), n(3135)], Some(18)),
        ],
    );
    (destiny_two.destiny, destiny_two.destiny_ids) = (true, vec![4646, 3089]);
    let cases = [
        ("style-then-path", ashe),
        (
            "two",
            block(
                "Core build",
                vec![
                    row(&[n(3032), n(3085), n(3031), n(2523)], Some(34)),
                    row(&[n(6676), n(3085), n(3031), n(2523)], Some(25)),
                ],
            ),
        ),
        ("one", block("Core build", vec![row(&[n(2503), n(4645), n(3089), n(3135)], Some(20))])),
        (
            "bought",
            block(
                "Core build",
                vec![row(&[n(2501), f(6665)], Some(59)), row(&[n(3748), n(3071), f(3053)], Some(30))],
            ),
        ),
        (
            "near-zero-and-negative",
            block(
                "Core build",
                vec![
                    row(&[n(3085), n(3031), f(2523)], Some(6)),
                    row(&[n(3031), n(3036), f(2523)], Some(-14)),
                ],
            ),
        ),
        ("destiny", destiny),
        ("destiny-two", destiny_two),
    ];
    let sizes = [
        ("", 1920u32, 1080u32, 1.0f32),
        ("-1080p-150", 1920, 1080, 1.5),
        ("-1440p", 2560, 1440, 1.0),
        ("-1440p-150", 2560, 1440, 1.5),
        ("-576p", 1024, 576, 1.0),
    ];
    let mut shown = 0;
    for (name, combo) in &cases {
        for (size, w, h, ppp) in sizes {
            if !size.is_empty() && !matches!(*name, "two" | "bought" | "destiny" | "destiny-two") {
                continue;
            }
            if size == "-576p" && !matches!(*name, "destiny" | "destiny-two") {
                continue;
            }
            let mut items = ItemIcons::new(icons.clone());
            let (pw, ph) = (w as f32 / ppp, h as f32 / ppp);
            let img = raster::render_screen_at(w, h, ppp, Color32::BLACK, faces(), |ui| {
                stand_in::backdrop(ui.painter(), pw, ph, true);
                stand_in::shop(ui.painter(), ph);
                stand_in::hud(ui.painter(), ph);
                augur_ui::combo::paint(ui.painter(), combo, Scale::new(h as i32, ppp), &mut items);
            });
            img.save(out.join(format!("combo-paths-{name}{size}.png"))).expect("save the PNG");
            shown += 1;
        }
    }
    shown
}

/// The unique styles' marks: "✦ Unlocks Kamikaze" and "✦ Builds Bloodlust medic (2 of 3)" on D
/// cards, and on few-games cards their shorter form, "✦ Long-arm melee" and "✦ Durand shield
/// (2 of 3)" (on two rows where one won't hold it); the widest why line (Durand shield's) on row 2
/// under the style's name, and under its play line once it's started; and the tracker with ✦.
/// Each at 1080p and 1440p, 100 % and 150 %. Returns how many.
pub fn stars(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    use Grade::{FewGames, Letter};
    const WHY: &str = "Shield of Durand charges in place like a channel, so Don't Change the Channel adds \
                       shields; Bread And Jam brings W back.";
    const PLAY: &str =
        "Durand shield: Hold W in the middle of fights: it shields you while charging, then taunts.";
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    let card = |title, description| StandIn { title, description };
    let marked = [
        card("Dive Bomber", "When you die, explode, damaging and slowing nearby enemies."),
        card(
            "Back To Basics",
            "Your Ultimate is sealed. Gain bonus Ability Power, Attack Damage, Health and Ability Haste.",
        ),
        card("Scopiest Weapons", "Gain a lot of Attack Range."),
    ];
    // Galio's cards for Durand shield, their effects in short words.
    let recursion = || card("Infinite Recursion", "Gain Ability Haste, plus more for each takedown.");
    let bomber = || card("Dive Bomber", "When you die, explode, damaging and slowing nearby enemies.");
    let durand = [card("Don't Change the Channel", "Channeling shields you."), recursion(), bomber()];
    let durand_on = [recursion(), card("Bread And Jam", "Your W comes back sooner."), bomber()];
    let star_marks = [
        (Letter('D'), Some("✦ Unlocks Kamikaze")),
        (Letter('D'), Some("✦ Builds Bloodlust medic (2 of 3)")),
        (FewGames, Some("✦ Long-arm melee")),
    ];
    let why_marks =
        [(Letter('C'), Some("✦ Unlocks Durand shield")), (Letter('B'), None), (Letter('A'), None)];
    let on_marks = [
        (Letter('A'), Some("✦ Builds Durand shield (2 of 3)")),
        (FewGames, Some("✦ Durand shield (2 of 3)")),
        (Letter('C'), None),
    ];
    /// One screen: its name, the stand-in cards, their marks and the lines above them.
    struct Shot<'a> {
        name: &'a str,
        cards: &'a [StandIn<'a>],
        marks: &'a [(Grade, Option<&'a str>)],
        under: &'a [&'a str],
    }
    let shots = [
        Shot { name: "overlay-star-notes", cards: &marked, marks: &star_marks, under: &[] },
        Shot {
            name: "overlay-why-two-rows",
            cards: &durand,
            marks: &why_marks,
            under: &["Durand shield", WHY],
        },
        Shot { name: "overlay-why-row-two", cards: &durand_on, marks: &on_marks, under: &[PLAY, WHY] },
    ];
    let tracker = Combo {
        title: "Bloodlust medic".into(),
        star: true,
        track: Some(Track::Needs { picks: vec!["ADAPt".into()], progress: Progress::Near }),
        condition: None,
        tip: None,
        items: vec![],
        rows: vec![],
        expanded: false,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    };
    let sizes = [
        ("", 1920u32, 1080u32, 1.0f32),
        ("-1080p-150", 1920, 1080, 1.5),
        ("-1440p", 2560, 1440, 1.0),
        ("-1440p-150", 2560, 1440, 1.5),
    ];
    let mut shown = 0;
    for (size, w, h, ppp) in sizes {
        let (pw, ph) = (w as f32 / ppp, h as f32 / ppp);
        for shot in &shots {
            let overlay = on_cards(w as i32, h as i32, Layout::Three, shot.marks, shot.under);
            let mut items = ItemIcons::new(icons.clone());
            let img = raster::render_screen_at(w, h, ppp, Color32::BLACK, faces(), |ui| {
                stand_in::backdrop(ui.painter(), pw, ph, false);
                // The stand-in cards are drawn in points, the overlay's frames are in pixels.
                stand_in::cards(ui.painter(), pw as i32, ph as i32, Layout::Three, GOLD, false, shot.cards);
                overlay::paint(ui.painter(), &overlay, &mut items);
            });
            img.save(out.join(format!("{}{size}.png", shot.name))).expect("save the PNG");
            shown += 1;
        }
        let mut items = ItemIcons::new(icons.clone());
        let img = raster::render_screen_at(w, h, ppp, Color32::BLACK, faces(), |ui| {
            stand_in::backdrop(ui.painter(), pw, ph, false);
            stand_in::hud(ui.painter(), ph);
            augur_ui::combo::paint(ui.painter(), &tracker, Scale::new(h as i32, ppp), &mut items);
        });
        img.save(out.join(format!("combo-star{size}.png"))).expect("save the PNG");
        shown += 1;
    }
    shown
}

/// The bench's win rates over a stand-in League client in champion select: at 1024x576 (the
/// client's smallest size), 1280x720, 1920x1080, and 2560x1440 at 150 %. Eight of the ten portraits
/// have a number; the 3rd and the 8th have none and get no label. With `AUGUR_PREVIEW_CLIENT`
/// naming a full-screen PNG of a champion select, taken at 100 % scaling, and
/// `AUGUR_PREVIEW_CLIENT_AREA` its client area ("x,y,w,h" in the PNG's pixels, from augur.log's
/// "Client area WxH at X,Y" line: "Client area 1024x576 at 448,232" is `448,232,1024,576`), one more:
/// the labels over that client area. Returns how many.
pub fn bench_rates(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    const RATES: [Option<f32>; 10] = [
        Some(52.6),
        Some(49.8),
        None,
        Some(55.1),
        Some(50.0),
        Some(47.3),
        Some(51.9),
        None,
        Some(53.4),
        Some(48.6),
    ];
    let labels = |client: geometry::Rect| -> Vec<Label> {
        let slots = bench::slots(geometry::Rect { x: 0, y: 0, ..client });
        slots.into_iter().zip(RATES).filter_map(|(slot, rate)| Some(Label { slot, rate: rate? })).collect()
    };
    let sizes = [
        ("bench-576p", 1024, 576, 1.0),
        ("bench-720p", 1280, 720, 1.0),
        ("bench-1080p", 1920, 1080, 1.0),
        ("bench-1440p", 2560, 1440, 1.5),
    ];
    for (name, w, h, ppp) in sizes {
        let client = geometry::Rect { x: 0, y: 0, w, h };
        let o = Overlay { client, bench: labels(client), ..Overlay::default() };
        let slots = bench::slots(client);
        let img = raster::render_screen_at(w as u32, h as u32, ppp, Color32::BLACK, faces(), |ui| {
            stand_in::client(ui.painter(), w as f32 / ppp, h as f32 / ppp, &slots, ppp);
            overlay::paint(ui.painter(), &o, &mut ItemIcons::default());
        });
        img.save(out.join(format!("{name}.png"))).expect("save the PNG");
    }
    let Some(path) = std::env::var_os("AUGUR_PREVIEW_CLIENT").map(PathBuf::from) else { return sizes.len() };
    let area = std::env::var("AUGUR_PREVIEW_CLIENT_AREA")
        .expect("AUGUR_PREVIEW_CLIENT_AREA: x,y,w,h, from augur.log's \"Client area WxH at X,Y\" line");
    let screen = image::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).to_rgba8();
    let (x, y, w, h) =
        client_area(&area, (screen.width(), screen.height())).unwrap_or_else(|e| panic!("{e}"));
    let crop = image::imageops::crop_imm(&screen, x, y, w, h).to_image();
    let client = geometry::Rect { x: 0, y: 0, w: w as i32, h: h as i32 };
    let o = Overlay { client, bench: labels(client), ..Overlay::default() };
    let mut ground: Option<egui::TextureHandle> = None;
    let img = raster::render_screen_at(w, h, 1.0, Color32::BLACK, faces(), |ui| {
        let tex = ground.get_or_insert_with(|| {
            let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], crop.as_raw());
            ui.ctx().load_texture("client", image, egui::TextureOptions::NEAREST)
        });
        let whole = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        let at = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32));
        ui.painter().image(tex.id(), at, whole, Color32::WHITE);
        overlay::paint(ui.painter(), &o, &mut ItemIcons::default());
    });
    img.save(out.join("bench-shot.png")).expect("save the PNG");
    sizes.len() + 1
}

/// The client area out of `AUGUR_PREVIEW_CLIENT_AREA`'s "x,y,w,h", checked against the shot's size.
fn client_area(area: &str, shot: (u32, u32)) -> Result<(u32, u32, u32, u32), String> {
    let mut n = Vec::new();
    for v in area.split(',') {
        let v = v.trim();
        let Ok(v) = v.parse::<u32>() else {
            return Err(format!(
                "AUGUR_PREVIEW_CLIENT_AREA: {v:?} is not a whole number of pixels (x,y,w,h)"
            ));
        };
        n.push(v);
    }
    let &[x, y, w, h] = n.as_slice() else {
        return Err(format!("AUGUR_PREVIEW_CLIENT_AREA is x,y,w,h, not {area}"));
    };
    if w == 0 || h == 0 {
        return Err(format!("AUGUR_PREVIEW_CLIENT_AREA {area}: the client area has no size"));
    }
    let inside =
        x.checked_add(w).is_some_and(|r| r <= shot.0) && y.checked_add(h).is_some_and(|b| b <= shot.1);
    if !inside {
        return Err(format!("the client area {x},{y} {w}x{h} isn't inside the {}x{} shot", shot.0, shot.1));
    }
    Ok((x, y, w, h))
}

#[cfg(test)]
mod tests {
    use super::client_area;

    const SHOT: (u32, u32) = (1920, 1080);

    #[test]
    fn the_client_area_line_numbers_are_taken_as_they_are() {
        assert_eq!(client_area("448,232,1024,576", SHOT), Ok((448, 232, 1024, 576)));
    }

    #[test]
    fn an_area_past_the_shot_gives_the_numbers() {
        let e = client_area("1000,600,1024,576", SHOT).unwrap_err();
        assert!(e.contains("the client area 1000,600 1024x576 isn't inside the 1920x1080 shot"), "{e}");
    }

    #[test]
    fn an_area_that_would_overflow_is_outside_not_a_panic() {
        let e = client_area("4294967295,0,2,2", SHOT).unwrap_err();
        assert!(e.contains("isn't inside the 1920x1080 shot"), "{e}");
    }

    #[test]
    fn an_area_with_no_size_is_refused() {
        let e = client_area("0,0,0,576", SHOT).unwrap_err();
        assert!(e.contains("has no size") && e.contains("0,0,0,576"), "{e}");
    }

    #[test]
    fn a_value_that_is_not_a_number_is_named() {
        let e = client_area("448,a,1024,576", SHOT).unwrap_err();
        assert!(e.contains("\"a\" is not a whole number of pixels"), "{e}");
        assert!(e.contains("AUGUR_PREVIEW_CLIENT_AREA"), "{e}");
    }

    #[test]
    fn three_numbers_are_not_an_area() {
        let e = client_area("448,232,1024", SHOT).unwrap_err();
        assert!(e.contains("is x,y,w,h, not 448,232,1024"), "{e}");
    }
}
