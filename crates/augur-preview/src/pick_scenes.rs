//! The pick block's previews: while the cards are up, the tracker stays at its spot with the
//! style's plan under it where that fits beside the cards, else the lines above them. Every scene
//! is a moment of a game on the built-in data (your champion, your picks, your build and the cards
//! offered), placed by `place::pick_fits` and filled by `Scene::pick_block`, as the game loop does.

use crate::raster;
use crate::scenes::ICONS;
use crate::stand_in::{self, GOLD, StandIn};
use augur_core::geometry::{self, Layout};
use augur_core::icons::Icons;
use augur_core::notes::{Scene, Why};
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::riot::Build;
use augur_core::styles::StylePack;
use augur_ui::fonts::UiFaces;
use augur_ui::overlay::{self, ItemIcons};
use augur_ui::place::{Scale, pick_fits};
use egui::Color32;
use image::RgbaImage;
use image::imageops::{crop_imm, replace};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

const STARTER: &str = include_str!("../../../data/starter.json");
const STYLES: &str = include_str!("../../../data/styles.json");
const REASONS: &str = include_str!("../../../data/reasons.json");

/// The data the game starts with: the pack, the play styles fitted to it, and the card reasons.
pub(crate) struct Data {
    pack: DataPack,
    styles: StylePack,
    reasons: Reasons,
}

impl Data {
    pub(crate) fn built_in() -> Data {
        let pack = DataPack::from_json(STARTER).expect("the built-in pack");
        let mut styles = StylePack::from_json(STYLES).expect("the built-in styles").0;
        styles.retain_known(&pack);
        let reasons = Reasons::from_json(REASONS).expect("the built-in reasons");
        Data { pack, styles, reasons }
    }

    fn augment(&self, name: &str) -> i64 {
        let a = self.pack.augments.iter().find(|a| a.name == name);
        a.unwrap_or_else(|| panic!("no augment named {name} in the built-in pack")).id
    }

    fn champion(&self, name: &str) -> i64 {
        let c = self.pack.champions.iter().find(|c| c.name == name);
        c.unwrap_or_else(|| panic!("no champion named {name} in the built-in pack")).id
    }
}

/// One moment at a pick: your champion, your picks so far, your build and the cards offered.
struct Moment {
    champion: &'static str,
    /// Your picks so far, in order.
    picks: &'static [&'static str],
    /// Your ability haste, and your Q, W, E and R ranks.
    haste: f64,
    ranks: [u32; 4],
    /// Each card's augment and a stand-in for its description, left to right.
    offers: &'static [(&'static str, &'static str)],
    /// A style's why is due: the first a game, as the game loop picks it.
    why: bool,
    /// The styles whose why has shown already this game, by id: the game loop shows each once.
    shown: &'static [&'static str],
    /// The game answered lately; `false` is the build kept from earlier this game.
    fresh: bool,
}

const RECURSION: (&str, &str) = ("Recursion", "Gain 60 Ability Haste.");
const SHRINK_ENGINE: (&str, &str) =
    ("Shrink Engine", "Gain Ability Haste and Movement Speed per takedown, and shrink a little.");
const BREAD_AND_BUTTER: (&str, &str) = ("Bread And Butter", "Your Q gains 100 Ability Haste.");
const CELESTIAL_BODY: (&str, &str) =
    ("Celestial Body", "Gain a lot of Health, but deal a little less damage.");
const ICE_COLD: (&str, &str) = ("Ice Cold", "Your slows are stronger and Cripple.");
const GROWTH_SPURT: (&str, &str) = ("Growth Spurt", "Grow larger and gain Health over time.");

/// Morgana on the Archmage loop, one of three picked, at 85 haste: its plan, and the loop's
/// cooldowns on the progress row.
const ARCHMAGE: Moment = Moment {
    champion: "Morgana",
    picks: &["Archmage"],
    haste: 85.0,
    ranks: [3, 2, 1, 1],
    offers: &[RECURSION, SHRINK_ENGINE, BREAD_AND_BUTTER],
    why: false,
    shown: &[],
    fresh: true,
};

/// Twisted Fate's auto chain, Jeweled Gauntlet picked: no play line, so the tracker's "needs" row
/// says what's left.
const CHAIN: Moment = Moment {
    champion: "Twisted Fate",
    picks: &["Jeweled Gauntlet"],
    haste: 40.0,
    ranks: [3, 1, 1, 1],
    offers: &[("Magic Missile", "Your Abilities fire missiles at a nearby enemy."), CELESTIAL_BODY, ICE_COLD],
    why: false,
    shown: &[],
    fresh: true,
};

/// Anivia's auto chain of five, Eureka picked: no play line and four picks left, so the tracker's
/// "needs" row wraps onto three rows.
const WRAPPED: Moment = Moment {
    champion: "Anivia",
    picks: &["Eureka"],
    haste: 20.0,
    ranks: [3, 1, 2, 1],
    offers: &[("Goliath", "Grow huge: gain Health and Adaptive Force."), CELESTIAL_BODY, ICE_COLD],
    why: false,
    shown: &[],
    fresh: true,
};

/// ✦ Big Tahm, Tahm Kench's own style, two of three picked, with its why.
const TAHM: Moment = Moment {
    champion: "Tahm Kench",
    picks: &["Goliath", "Tank Engine"],
    haste: 20.0,
    ranks: [3, 1, 2, 1],
    offers: &[CELESTIAL_BODY, GROWTH_SPURT, ICE_COLD],
    why: true,
    shown: &[],
    fresh: true,
};

/// Aurelion Sol on the Archmage loop, its why shown already this game, offered the card that
/// starts ✦ Stack forever: that style's why, named.
const OTHER_WHY: Moment = Moment {
    champion: "Aurelion Sol",
    picks: &["Archmage"],
    haste: 85.0,
    ranks: [3, 1, 2, 1],
    offers: &[("Stackosaurus Rex", "Your permanent stacks grow faster."), RECURSION, SHRINK_ENGINE],
    why: true,
    shown: &["archmage-loop"],
    fresh: true,
};

/// Annie before any style, offered the card that starts ✦ Big Tibbers: its why alone, named.
const WHY_ALONE: Moment = Moment {
    champion: "Annie",
    picks: &[],
    haste: 0.0,
    ranks: [1, 0, 0, 0],
    offers: &[("Minionmancer", "Your summons grow bigger, tougher and stronger."), RECURSION, CELESTIAL_BODY],
    why: true,
    shown: &[],
    fresh: true,
};

/// Swain on the Archmage loop holding Q at rank 1: the hold, its target and the max-rank one.
const HOLD: Moment = Moment {
    champion: "Swain",
    picks: &["Archmage"],
    haste: 85.0,
    ranks: [1, 3, 2, 1],
    offers: &[RECURSION, SHRINK_ENGINE, BREAD_AND_BUTTER],
    why: false,
    shown: &[],
    fresh: true,
};

/// ✦ Big Tahm with three of three picked and members still unpicked: no "needs" row.
const FULL: Moment = Moment {
    picks: &["Goliath", "Tank Engine", "Growth Spurt"],
    offers: &[CELESTIAL_BODY, ICE_COLD, BREAD_AND_BUTTER],
    why: false,
    ..TAHM
};

/// Katarina's two-pick chain with both picked: nothing left to track, so the fight drops the
/// tracker; the pick keeps its title and icons.
const NOTHING: Moment = Moment {
    champion: "Katarina",
    picks: &["Jeweled Gauntlet", "Vulnerability"],
    haste: 30.0,
    ranks: [3, 1, 2, 1],
    offers: &[CELESTIAL_BODY, ICE_COLD, BREAD_AND_BUTTER],
    why: false,
    shown: &[],
    fresh: true,
};

/// Fiddlesticks' auto chain of four, one picked, under the longest name such a chain has.
const LONG_NAME: Moment = Moment {
    champion: "Fiddlesticks",
    picks: &["From Beginning To End"],
    haste: 40.0,
    ranks: [1, 3, 2, 1],
    offers: &[("Goliath", "Grow huge: gain Health and Adaptive Force."), CELESTIAL_BODY, ICE_COLD],
    why: false,
    shown: &[],
    fresh: true,
};

/// Morgana on the Archmage loop with Weapon of Destiny picked and no finished item yet: her
/// Weapon of Destiny item first in the icons.
const DESTINY: Moment = Moment { picks: &["Archmage", "Weapon of Destiny"], ..ARCHMAGE };

/// Big Tahm on a Maestro screen's four cards, where the block can't fit at 16:9.
const FOUR: Moment = Moment { offers: &[CELESTIAL_BODY, GROWTH_SPURT, ICE_COLD, BREAD_AND_BUTTER], ..TAHM };

impl Moment {
    fn build(&self) -> Build {
        Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), self.haste)]),
            ranks: self.ranks,
            dead: false,
            items: Vec::new(),
        }
    }
}

/// One preview: its name, the stand-in cards (each augment's name and a description), the overlay
/// at the pick, and, drawn to its left, the same moment in the fight.
pub(crate) struct Shot {
    pub(crate) name: &'static str,
    pub(crate) cards: Vec<(String, &'static str)>,
    pub(crate) pick: Overlay,
    pub(crate) fight: Option<Overlay>,
}

/// Every pick block preview, in the order they're drawn: Archmage at five sizes, then each case at
/// 1080p, the fight and the pick side by side, and four cards, where the lines above them show.
pub(crate) fn shots(d: &Data) -> Vec<Shot> {
    let shot = |name, m: &Moment, (w, h): (i32, i32), side: bool| Shot {
        name,
        cards: m.offers.iter().map(|(name, about)| (name.to_string(), *about)).collect(),
        pick: at_pick(d, m, w, h),
        fight: side.then(|| fighting(d, m, w, h)),
    };
    let p1080 = (1920, 1080);
    vec![
        shot("pick-archmage-1080p", &ARCHMAGE, p1080, false),
        shot("pick-archmage-1440p", &ARCHMAGE, (2560, 1440), false),
        shot("pick-archmage-1920x1200", &ARCHMAGE, (1920, 1200), false),
        shot("pick-archmage-720p", &ARCHMAGE, (1280, 720), false),
        shot("pick-archmage-576p", &ARCHMAGE, (1024, 576), false),
        shot("pick-chain-no-plan-1080p", &CHAIN, p1080, false),
        shot("pick-needs-wrapped-1080p", &WRAPPED, p1080, false),
        shot("pick-champion-why-1080p", &TAHM, p1080, false),
        shot("pick-why-other-style-1080p", &OTHER_WHY, p1080, false),
        shot("pick-why-alone-1080p", &WHY_ALONE, p1080, false),
        shot("pick-hold-1080p", &HOLD, p1080, false),
        shot("pick-full-chain-1080p", &FULL, p1080, false),
        shot("pick-nothing-to-track-1080p", &NOTHING, p1080, false),
        shot("pick-long-name-1080p", &LONG_NAME, p1080, false),
        shot("pick-stale-1080p", &Moment { fresh: false, ..ARCHMAGE }, p1080, false),
        shot("destiny-1080p", &DESTINY, p1080, false),
        shot("pick-fight-and-pick-champion-1080p", &Moment { why: false, ..TAHM }, p1080, true),
        shot("pick-fight-and-pick-archmage-720p", &ARCHMAGE, (1280, 720), true),
        shot("pick-fight-and-pick-archmage-576p", &ARCHMAGE, (1024, 576), true),
        shot("pick-fallback-four-cards-1080p", &FOUR, p1080, false),
    ]
}

/// `m`'s moment as the game loop sees it, with your build `build`.
fn scene<'a>(d: &'a Data, m: &Moment, picks: &'a [i64], build: Option<&'a Build>) -> Scene<'a> {
    Scene {
        pack: &d.pack,
        styles: &d.styles,
        champion: Some(d.champion(m.champion)),
        picks,
        build,
        reasons: &d.reasons,
    }
}

/// What the overlay shows at `m`'s pick on a `w` × `h` client, as the game loop builds it: the
/// cards' marks from a fresh build (from none once it's stale), and beside them the pick block from
/// the build kept this game where `pick_fits` gives it a place; else the lines above the cards,
/// with the why when they leave it a row.
/// It mirrors the game loop's `Runner::overlay`, `with_pick_scene`, `pick_mode` and `show_why`.
fn at_pick(d: &Data, m: &Moment, w: i32, h: i32) -> Overlay {
    let client = geometry::Rect { x: 0, y: 0, w, h };
    let picks: Vec<i64> = m.picks.iter().map(|p| d.augment(p)).collect();
    let offers: Vec<i64> = m.offers.iter().map(|(name, _)| d.augment(name)).collect();
    let slots: Vec<Option<i64>> = offers.iter().copied().map(Some).collect();
    let build = m.build();
    let now = scene(d, m, &picks, m.fresh.then_some(&build));
    let mut o = Overlay::new(&now, Some(&slots), client, false);
    let layout = if slots.len() == 4 { Layout::Four } else { Layout::Three };
    let at = pick_fits(client, layout, &o.look, Scale::new(h, 1.0));
    let shown: BTreeSet<String> = m.shown.iter().map(|id| id.to_string()).collect();
    let why = m.why.then(|| now.why(&offers, &shown)).flatten();
    match at {
        Some(at) => {
            o.under.clear();
            let kept = scene(d, m, &picks, Some(&build));
            o.pick = Some(kept.pick_block(at, why.as_ref(), m.fresh));
        }
        None => {
            if let Some(why) = why.filter(|_| o.under.len() < 2) {
                with_why(&mut o.under, &why);
            }
        }
    }
    o
}

/// The why above the cards, as the game loop adds it: after no line, the style's name and the
/// why; after one, the why.
/// It mirrors the game loop's `with_why`.
fn with_why(under: &mut Vec<String>, why: &Why) {
    match under.len() {
        0 => under.extend([why.name.clone(), why.why.clone()]),
        1 => under.push(why.why.clone()),
        _ => {}
    }
}

/// `m`'s moment in the fight, the cards gone: the tracker at its spot.
fn fighting(d: &Data, m: &Moment, w: i32, h: i32) -> Overlay {
    let picks: Vec<i64> = m.picks.iter().map(|p| d.augment(p)).collect();
    let build = m.build();
    let client = geometry::Rect { x: 0, y: 0, w, h };
    Overlay::new(&scene(d, m, &picks, Some(&build)), None, client, false)
}

/// Render every pick block preview into `out`; `faces` gives the UI fonts. Returns how many.
pub fn picks(out: &Path, faces: impl Fn() -> UiFaces) -> usize {
    let icons = Icons::decode(ICONS).expect("the built-in icons are valid");
    let shots = shots(&Data::built_in());
    for shot in &shots {
        let cards: Vec<StandIn> =
            shot.cards.iter().map(|(title, description)| StandIn { title, description }).collect();
        let pick = screen(&shot.pick, Some(&cards), faces(), &icons);
        let img = match &shot.fight {
            Some(fight) => side_by_side(&screen(fight, None, faces(), &icons), &pick),
            None => pick,
        };
        img.save(out.join(format!("{}.png", shot.name))).expect("save the PNG");
    }
    shots.len()
}

/// `o` over the stand-in game: the pick screen's `cards`, or without them the HUD.
fn screen(o: &Overlay, cards: Option<&[StandIn]>, faces: UiFaces, icons: &Icons) -> RgbaImage {
    let (w, h) = (o.client.w, o.client.h);
    // One icon cache per render: its textures belong to that render's egui context.
    let mut items = ItemIcons::new(icons.clone());
    raster::render_screen(w as u32, h as u32, Color32::BLACK, faces, |ui| {
        let painter = ui.painter();
        stand_in::backdrop(painter, w as f32, h as f32, false);
        match cards {
            Some(cards) => {
                let layout = if cards.len() == 4 { Layout::Four } else { Layout::Three };
                stand_in::cards(painter, w, h, layout, GOLD, false, cards);
            }
            None => stand_in::hud(painter, h as f32),
        }
        overlay::paint(painter, o, &mut items);
    })
}

/// The fight and the pick side by side: the left two fifths of each screen, where the tracker
/// sits, the fight's first, a dark gap between.
fn side_by_side(fight: &RgbaImage, pick: &RgbaImage) -> RgbaImage {
    let (w, h) = pick.dimensions();
    let (part, gap) = (w * 2 / 5, h / 90);
    let mut img = RgbaImage::from_pixel(part * 2 + gap, h, image::Rgba([0, 0, 0, 255]));
    replace(&mut img, &crop_imm(fight, 0, 0, part, h).to_image(), 0, 0);
    replace(&mut img, &crop_imm(pick, 0, 0, part, h).to_image(), i64::from(part + gap), 0);
    img
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::combo::{ChainCount, Progress, Track};
    use augur_core::overlay::PickBlock;
    use std::sync::LazyLock;

    static SHOTS: LazyLock<Vec<Shot>> = LazyLock::new(|| shots(&Data::built_in()));

    fn shot(name: &str) -> &'static Shot {
        SHOTS.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("no scene named {name}"))
    }

    fn block(name: &str) -> &'static PickBlock {
        let s = shot(name);
        assert!(s.pick.under.is_empty(), "{name}: nothing above the cards beside the block");
        s.pick.pick.as_ref().unwrap_or_else(|| panic!("{name}: the block doesn't fit"))
    }

    fn count(picked: u32, full: u32) -> Option<ChainCount> {
        Some(ChainCount { picked, full })
    }

    #[test]
    fn every_scene_has_its_own_name() {
        let names: Vec<&str> = SHOTS.iter().map(|s| s.name).collect();
        assert_eq!(
            names,
            [
                "pick-archmage-1080p",
                "pick-archmage-1440p",
                "pick-archmage-1920x1200",
                "pick-archmage-720p",
                "pick-archmage-576p",
                "pick-chain-no-plan-1080p",
                "pick-needs-wrapped-1080p",
                "pick-champion-why-1080p",
                "pick-why-other-style-1080p",
                "pick-why-alone-1080p",
                "pick-hold-1080p",
                "pick-full-chain-1080p",
                "pick-nothing-to-track-1080p",
                "pick-long-name-1080p",
                "pick-stale-1080p",
                "destiny-1080p",
                "pick-fight-and-pick-champion-1080p",
                "pick-fight-and-pick-archmage-720p",
                "pick-fight-and-pick-archmage-576p",
                "pick-fallback-four-cards-1080p",
            ]
        );
    }

    #[test]
    fn archmage_shows_its_plan_its_cooldowns_and_one_of_three_at_every_size() {
        let sizes = [
            ("pick-archmage-1080p", 1920, 1080),
            ("pick-archmage-1440p", 2560, 1440),
            ("pick-archmage-1920x1200", 1920, 1200),
            ("pick-archmage-720p", 1280, 720),
            ("pick-archmage-576p", 1024, 576),
        ];
        for (name, w, h) in sizes {
            let o = &shot(name).pick;
            assert_eq!((o.client.w, o.client.h, o.cards.len()), (w, h, 3), "{name}");
            let b = block(name);
            let combo = b.combo.as_ref().expect("the tracker");
            assert_eq!(combo.title, "Archmage loop", "{name}");
            assert!(matches!(combo.track, Some(Track::Stat { .. })) && combo.condition.is_none(), "{name}");
            assert_eq!(b.count, count(1, 3), "{name}");
            assert!(b.plan.is_some() && !b.cooldowns.is_empty() && b.fresh && b.why.is_none(), "{name}");
        }
    }

    #[test]
    fn each_block_scene_shows_the_case_it_is_named_for() {
        let chain = block("pick-chain-no-plan-1080p");
        let combo = chain.combo.as_ref().expect("the tracker");
        assert!(chain.plan.is_none() && chain.why.is_none() && chain.cooldowns.is_empty());
        assert!(matches!(combo.track, Some(Track::Needs { progress: Progress::Far, .. })));
        assert_eq!(chain.count, count(1, 3));

        let wrapped = block("pick-needs-wrapped-1080p");
        let combo = wrapped.combo.as_ref().expect("the tracker");
        assert!(wrapped.plan.is_none() && wrapped.why.is_none());
        assert!(matches!(&combo.track, Some(Track::Needs { picks, .. }) if picks.len() >= 3));

        let tahm = block("pick-champion-why-1080p");
        let combo = tahm.combo.as_ref().expect("the tracker");
        assert!(combo.star && combo.tip.is_none() && tahm.plan.is_some());
        assert_eq!(tahm.count, count(2, 3));
        assert!(matches!(combo.track, Some(Track::Needs { progress: Progress::Near, .. })));
        assert_eq!(tahm.why.as_ref().map(|w| w.named.is_none()), Some(true), "the block's own why");

        let other = block("pick-why-other-style-1080p");
        let list = &Data::built_in().styles;
        assert!(OTHER_WHY.shown.iter().all(|id| list.style(id).is_some()), "a shown id the list lacks");
        let named = other.why.as_ref().and_then(|w| w.named.as_deref()).expect("a named why");
        let title = other.combo.as_ref().map(|c| c.title.as_str());
        assert_eq!((named, title), ("Stack forever", Some("Archmage loop")), "the why for another style");

        let alone = block("pick-why-alone-1080p");
        assert!(alone.combo.is_none() && alone.count.is_none() && alone.plan.is_none());
        assert!(alone.why.as_ref().is_some_and(|w| w.named.is_some()), "named, with no tracker drawn");

        let hold = block("pick-hold-1080p");
        let combo = hold.combo.as_ref().expect("the tracker");
        assert!(combo.condition.is_some() && hold.maxed.is_some() && !hold.cooldowns.is_empty());

        let full = block("pick-full-chain-1080p");
        assert_eq!(full.count, count(3, 3));
        assert_eq!(full.count.map(ChainCount::progress), Some(Progress::Reached));
        assert!(full.combo.as_ref().is_some_and(|c| c.track.is_none()), "no needs row once full");
        let fight = fighting(&Data::built_in(), &FULL, 1920, 1080).combo.expect("the fight's tracker");
        assert!(
            matches!(&fight.track, Some(Track::Needs { picks, .. }) if !picks.is_empty()),
            "members still unpicked: the fight still names them"
        );

        let done = block("pick-nothing-to-track-1080p");
        let combo = done.combo.as_ref().expect("the tracker, kept at the pick");
        assert!(combo.track.is_none() && !combo.items.is_empty());
        assert_eq!(done.count.map(|c| c.picked >= c.full), Some(true));
        let fight = fighting(&Data::built_in(), &NOTHING, 1920, 1080);
        assert!(fight.combo.is_none(), "the fight drops a tracker with nothing to track");

        let long = block("pick-long-name-1080p");
        assert_eq!(long.count, count(1, 4));
        assert!(long.plan.is_none(), "no play line, so the needs row wraps");
        assert!(
            matches!(&long.combo.as_ref().and_then(|c| c.track.as_ref()), Some(Track::Needs { picks, .. }) if picks.len() == 3)
        );
        assert_eq!(long.combo.as_ref().map(|c| c.title.as_str()), Some("From Beginning To End chain"));

        let stale = block("pick-stale-1080p");
        let combo = stale.combo.as_ref().expect("the tracker");
        assert!(!stale.fresh && stale.cooldowns.is_empty() && stale.maxed.is_none());
        assert!(combo.track.as_ref().is_some_and(Track::is_blank), "the progress row, empty");
        assert_eq!(stale.count, count(1, 3));

        let destiny = block("destiny-1080p");
        let combo = destiny.combo.as_ref().expect("the tracker");
        assert!(combo.destiny && !combo.expanded, "the Weapon of Destiny item first, compact");
        assert_eq!((combo.title.as_str(), destiny.count), ("Archmage loop", count(1, 3)));
    }

    #[test]
    fn the_side_by_side_scenes_draw_the_fight_tracker_left_of_the_block() {
        let pairs = [
            "pick-fight-and-pick-champion-1080p",
            "pick-fight-and-pick-archmage-720p",
            "pick-fight-and-pick-archmage-576p",
        ];
        for name in pairs {
            let s = shot(name);
            let fight = s.fight.as_ref().unwrap_or_else(|| panic!("{name}: the fight"));
            assert!(fight.cards.is_empty() && fight.pick.is_none(), "{name}");
            let tracker = fight.combo.as_ref().expect("the fight's tracker");
            let pick = block(name).combo.as_ref().expect("the pick's tracker");
            assert_eq!(tracker.title, pick.title, "{name}: one style, fighting and picking");
            assert_eq!(fight.client, s.pick.client, "{name}");
        }
        let champion = shot("pick-fight-and-pick-champion-1080p").fight.as_ref().expect("the fight");
        assert!(champion.combo.as_ref().is_some_and(|c| c.tip.is_some()), "the fight's tip, the pick's plan");
    }

    #[test]
    fn four_cards_fall_back_to_the_lines_above_them_with_the_why() {
        let o = &shot("pick-fallback-four-cards-1080p").pick;
        assert_eq!(o.cards.len(), 4);
        assert!(o.pick.is_none(), "the block can't fit beside four cards at 16:9");
        assert_eq!(o.under.len(), 2, "the plan, then the why");
        let d = Data::built_in();
        let tahm = d.styles.styles.iter().find(|s| s.name == "Big Tahm").expect("Big Tahm");
        assert_eq!(o.under[1], tahm.why, "Big Tahm's why");
    }
}
