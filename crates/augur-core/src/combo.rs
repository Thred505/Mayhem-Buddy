//! The combo tracker: one block at the left edge, above the chat. While you fight it shows the style
//! you're going for, how far along you are, the rank to hold and the next items as icons; while
//! you're dead, and for `AFTER_RESPAWN` after, it grows to name the items and the other build.
//! Pure: the overlay paints what this returns.

use crate::notes::{CORE_BUILD, Scene, amount, label, shown};
use crate::overlay::Item;
use crate::styles::{Kind, Source};
use std::time::Duration;

/// How long the tracker stays expanded after you respawn.
pub const AFTER_RESPAWN: Duration = Duration::from_secs(15);

/// How far along a goal or a chain is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// Under 60 % of the target, or two picks or more left.
    Far,
    /// From 60 % to just under the target, or one pick left.
    Near,
    /// The target or more.
    Reached,
}

impl Progress {
    /// For `now` of `target`. A target of 0 or less is reached.
    pub fn of(now: f64, target: f64) -> Progress {
        if target <= 0.0 || now >= target {
            Progress::Reached
        } else if now * 5.0 >= target * 3.0 {
            Progress::Near
        } else {
            Progress::Far
        }
    }
}

/// The progress line.
#[derive(Clone, Debug, PartialEq)]
pub enum Track {
    /// "haste 85 / 255": the stat's label, your value now and the target, as the screen writes them.
    Stat { label: String, now: String, target: String, progress: Progress },
    /// "needs Tank Engine": the picks the chain still needs, in list order.
    Needs { picks: Vec<String>, progress: Progress },
}

/// The other build's row: "or AD:" and its items.
#[derive(Clone, Debug, PartialEq)]
pub struct OtherBuild {
    /// "AD", "AP" or "Tank".
    pub name: String,
    pub items: Vec<Item>,
}

/// What the tracker shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    /// The style's name, or "Core build" with none started.
    pub title: String,
    /// A ✦ before the title, a fun style's mark. No style carries it yet.
    pub star: bool,
    /// The progress line; `None` with nothing to track (then only the expanded tracker shows).
    pub track: Option<Track>,
    /// "Keep E at rank 1", when the style's hold shows for your champion.
    pub condition: Option<String>,
    /// The play line of a style written for your champion.
    pub tip: Option<String>,
    /// Up to `notes::ITEMS` items you don't own yet, in order.
    pub items: Vec<Item>,
    /// Another build your champion plays, for the expanded tracker; `None` until the data has
    /// builds.
    pub other: Option<OtherBuild>,
    /// While dead and for `AFTER_RESPAWN` after: the items with their names and the other build.
    pub expanded: bool,
    /// The first item is your Weapon of Destiny item (`Scene::destiny`); the expanded tracker
    /// writes "Destiny" under it.
    pub destiny: bool,
}

impl Combo {
    /// The tracker for `scene`: expanded (while dead and just after), or compact while fighting.
    /// `None` without a fresh answer from the game, while fighting with nothing to track, and when
    /// it would show no style and no items.
    pub fn new(scene: &Scene, expanded: bool) -> Option<Combo> {
        scene.build?;
        let style = scene.active();
        let track = track(scene);
        if !expanded && track.is_none() {
            return None;
        }
        let items: Vec<Item> = scene
            .items_left()
            .into_iter()
            // `items_left` only gives named ids, so the lookup reads the name.
            .filter_map(|id| Some(Item { id, name: scene.styles.items.get(&id)?.clone() }))
            .collect();
        if style.is_none() && items.is_empty() {
            return None;
        }
        // Only when it's shown first: an owned item the list has no gold for is left out instead.
        let destiny = scene.destiny().is_some_and(|d| items.first().is_some_and(|i| i.id == d));
        let tip = style
            .filter(|s| s.source == Source::Hand && s.kind == Kind::Champion)
            .map(|s| s.play.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|play| !play.is_empty());
        Some(Combo {
            title: style.map_or_else(|| CORE_BUILD.to_string(), |s| s.name.clone()),
            star: false,
            track,
            condition: style.and_then(|s| scene.hold_line(s)),
            tip,
            items,
            other: None,
            expanded,
            destiny,
        })
    }
}

/// The active style's progress: its goal's numbers when it has a goal (and the stats are fresh),
/// else the chain's picks left; `None` once a chain is done.
fn track(scene: &Scene) -> Option<Track> {
    let style = scene.active()?;
    if style.goal.is_some() {
        let (_, stat, now, target) = scene.goal()?;
        return Some(Track::Stat {
            label: label(stat).to_string(),
            now: amount(stat, now),
            target: amount(stat, target),
            progress: Progress::of(shown(stat, now), shown(stat, target)),
        });
    }
    let picks = scene.left(style);
    let progress = if picks.len() == 1 { Progress::Near } else { Progress::Far };
    (!picks.is_empty()).then_some(Track::Needs { picks, progress })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::{DataPack, sample_pack};
    use crate::reasons::Reasons;
    use crate::riot::Build;
    use crate::styles::{Hold, StylePack, WEAPON_OF_DESTINY, sample_styles};
    use std::collections::BTreeMap;
    use std::sync::LazyLock;

    static NO_REASONS: LazyLock<Reasons> = LazyLock::new(Reasons::default);

    // sample_pack: Magic Missile 1001, Blade Waltz 1002, Upgrade Immolate 1003, Shield Bash 1004;
    // Annie (1), Wukong (62). sample_styles: "Missile loop" (generic hand style, core 1001, support
    // 1003, haste goal: Annie's target Q + W 135, AP item Malignance 3118) and "Waltz Wukong"
    // (Wukong's own hand style, core 1002 and 1004, no goal, his item Cosmic Drive 4629). Annie's
    // core build is Malignance.

    fn build(haste: f64, dead: bool) -> Build {
        Build {
            stats: BTreeMap::from([("abilityHaste".to_string(), haste)]),
            ranks: [3, 1, 0, 0],
            dead,
            items: vec![],
        }
    }

    fn scene<'a>(
        pack: &'a DataPack,
        styles: &'a StylePack,
        champion: i64,
        picks: &'a [i64],
        build: Option<&'a Build>,
    ) -> Scene<'a> {
        Scene { pack, styles, champion: Some(champion), picks, build, reasons: &NO_REASONS }
    }

    fn stat(now: &str, target: &str, progress: Progress) -> Option<Track> {
        Some(Track::Stat { label: "haste".into(), now: now.into(), target: target.into(), progress })
    }

    #[test]
    fn progress_is_far_under_60_percent_near_up_to_the_target_then_reached() {
        assert_eq!(Progress::of(59.9, 100.0), Progress::Far);
        assert_eq!(Progress::of(60.0, 100.0), Progress::Near);
        assert_eq!(Progress::of(81.0, 135.0), Progress::Near, "exactly 60 %");
        assert_eq!(Progress::of(99.9, 100.0), Progress::Near);
        assert_eq!(Progress::of(100.0, 100.0), Progress::Reached);
        assert_eq!(Progress::of(260.0, 255.0), Progress::Reached);
        assert_eq!(Progress::of(0.0, 0.0), Progress::Reached, "no target to reach");
    }

    #[test]
    fn while_fighting_a_goal_shows_its_numbers_and_how_far_along_they_are() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let at = |haste| {
            let b = build(haste, false);
            Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false).map(|c| c.track)
        };
        assert_eq!(at(80.0), Some(stat("80", "135", Progress::Far)));
        assert_eq!(at(85.0), Some(stat("85", "135", Progress::Near)));
        assert_eq!(at(134.4), Some(stat("134", "135", Progress::Near)));
        assert_eq!(at(134.6), Some(stat("135", "135", Progress::Reached)), "the colour matches the numbers");
        assert_eq!(at(200.0), Some(stat("200", "135", Progress::Reached)), "a reached goal keeps its line");
        let b = build(85.0, false);
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false).unwrap();
        assert_eq!((c.title.as_str(), c.star, c.expanded), ("Missile loop", false, false));
        assert_eq!(c.items, vec![Item { id: 3118, name: "Malignance".into() }]);
        assert_eq!((c.condition, c.tip, c.other), (None, None, None));
    }

    #[test]
    fn a_hold_is_the_condition_and_its_value_the_target() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        let hold = Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 };
        styles.styles[0].targets.get_mut(&1).unwrap().hold = Some(hold);
        let b = build(85.0, false);
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false).unwrap();
        assert_eq!(c.condition.as_deref(), Some("Keep W at rank 1"));
        assert_eq!(c.track, stat("85", "75", Progress::Reached), "no \"(135 maxed)\", no cooldowns");
    }

    #[test]
    fn a_chain_needs_its_picks_left_and_goes_once_done() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.styles[1].core.push(1003);
        let alive = build(0.0, false);
        let needs = |styles: &StylePack, picks: &[i64]| {
            Combo::new(&scene(&pack, styles, 62, picks, Some(&alive)), false).map(|c| c.track)
        };
        let two = Track::Needs {
            picks: vec!["Shield Bash".into(), "Upgrade Immolate".into()],
            progress: Progress::Far,
        };
        assert_eq!(needs(&styles, &[1002]), Some(Some(two)), "two left: far, in list order");
        let one = Track::Needs { picks: vec!["Upgrade Immolate".into()], progress: Progress::Near };
        assert_eq!(needs(&styles, &[1002, 1004]), Some(Some(one.clone())), "one left: near");
        styles.traps.insert(62, vec![1004]);
        assert_eq!(needs(&styles, &[1002]), Some(Some(one)), "a trap on your champion isn't needed");
        assert_eq!(needs(&styles, &[1002, 1003]), None, "done, nothing to track: no compact");
        let dead = build(0.0, true);
        let c = Combo::new(&scene(&pack, &styles, 62, &[1002, 1003], Some(&dead)), true).unwrap();
        assert_eq!((c.title.as_str(), c.track, c.expanded), ("Waltz Wukong", None, true), "still while dead");
    }

    #[test]
    fn with_no_style_only_the_expanded_tracker_shows_the_core_build() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0, false);
        assert_eq!(Combo::new(&scene(&pack, &styles, 1, &[], Some(&b)), false), None, "nothing to track");
        let c = Combo::new(&scene(&pack, &styles, 1, &[], Some(&b)), true).expect("15 s after respawn");
        assert_eq!((c.title.as_str(), c.track, c.expanded), ("Core build", None, true));
        assert_eq!(c.items, vec![Item { id: 3118, name: "Malignance".into() }]);
        let owns = Build { items: vec![3118], ..build(85.0, true) };
        assert_eq!(Combo::new(&scene(&pack, &styles, 1, &[], Some(&owns)), true), None, "no style, no items");
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&owns)), true).unwrap();
        assert!(c.items.is_empty() && c.title == "Missile loop", "a style shows without items");
    }

    #[test]
    fn without_a_fresh_answer_from_the_game_there_is_no_tracker() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        assert_eq!(Combo::new(&scene(&pack, &styles, 1, &[1001], None), false), None);
        assert_eq!(Combo::new(&scene(&pack, &styles, 1, &[1001], None), true), None);
    }

    #[test]
    fn the_tip_is_the_play_line_of_a_style_written_for_your_champion() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        let b = build(0.0, false);
        let tip = |styles: &StylePack, champion, picks: &[i64]| {
            Combo::new(&scene(&pack, styles, champion, picks, Some(&b)), true).and_then(|c| c.tip)
        };
        assert_eq!(tip(&styles, 62, &[1002]).as_deref(), Some("Dash in, waltz out."));
        assert_eq!(tip(&styles, 1, &[1001]), None, "a generic style's line stays under the cards");
        styles.styles[1].play = "  ".into();
        assert_eq!(tip(&styles, 62, &[1002]), None, "no play line");
        styles.styles[1].play = "Dash in, waltz out.".into();
        styles.styles[1].source = Source::Auto;
        assert_eq!(tip(&styles, 62, &[1002]), None, "an auto chain has no line of its own");
    }

    #[test]
    fn a_tip_is_one_line_of_words_even_with_newlines_in_it() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.styles[1].play = "Grow huge;\nwith AP,\n\n  Q reaches far".into();
        let b = build(0.0, false);
        let c = Combo::new(&scene(&pack, &styles, 62, &[1002], Some(&b)), true).unwrap();
        assert_eq!(c.tip.as_deref(), Some("Grow huge; with AP, Q reaches far"));
    }

    #[test]
    fn a_champions_hand_style_gives_its_tip_only_to_that_champion() {
        let pack = sample_pack();
        let styles = sample_styles(1);
        let b = build(0.0, false);
        let annie = scene(&pack, &styles, 1, &[1002], Some(&b));
        assert_eq!(annie.active(), None, "Wukong's style doesn't start for Annie");
        assert_eq!(Combo::new(&annie, true).and_then(|c| c.tip), None);
        let wukong = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(wukong.active().map(|s| s.name.as_str()), Some("Waltz Wukong"));
        assert_eq!(Combo::new(&wukong, true).and_then(|c| c.tip).as_deref(), Some("Dash in, waltz out."));
    }

    #[test]
    fn at_an_exact_half_the_number_and_the_colour_agree() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(134.5, false);
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false).unwrap();
        assert_eq!(c.track, stat("135", "135", Progress::Reached));
    }

    #[test]
    fn the_tracker_stays_the_same_value_while_nothing_it_shows_changes() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let at = |haste: f64, crit: f64| {
            let mut b = build(haste, false);
            b.stats.insert("critChance".into(), crit);
            Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false)
        };
        let first = at(85.0, 0.0);
        assert!(first.is_some());
        assert_eq!(at(85.3, 0.0), first, "haste jitter under the shown whole number");
        assert_eq!(at(85.0, 0.25), first, "a stat the tracker doesn't show");
        assert_ne!(at(86.0, 0.0), first, "a change on screen is a new value");
    }

    fn ids(items: &[Item]) -> Vec<i64> {
        items.iter().map(|i| i.id).collect()
    }

    #[test]
    fn with_weapon_of_destiny_the_tracker_marks_its_first_item_until_a_finished_item() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.items.extend([(3089, "Rabadon's Deathcap".to_string()), (3157, "Zhonya's Hourglass".into())]);
        styles.item_gold = BTreeMap::from([(3089, 3500), (3118, 2700), (3157, 3250)]);
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.core_items, annie.wod) = (vec![3118, 3157], vec![3089]);
        let wod = [WEAPON_OF_DESTINY];
        let dead = build(0.0, true);
        let c = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&dead)), true).unwrap();
        assert_eq!((c.destiny, ids(&c.items)), (true, vec![3089, 3118, 3157]));
        assert_eq!(c.items[0].name, "Rabadon's Deathcap");
        let zhonyas = Build { items: vec![3157], ..build(0.0, true) };
        let c = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&zhonyas)), true).unwrap();
        assert_eq!((c.destiny, ids(&c.items)), (false, vec![3118]));
        assert!(
            !Combo::new(&scene(&pack, &styles, 1, &[], Some(&dead)), true).unwrap().destiny,
            "not picked"
        );
        // Owned, though the list doesn't know it's finished: it isn't shown, so nothing is marked.
        let mut unpriced = styles.clone();
        unpriced.item_gold.remove(&3089);
        let rabadon = Build { items: vec![3089], ..build(0.0, true) };
        let c = Combo::new(&scene(&pack, &unpriced, 1, &wod, Some(&rabadon)), true).unwrap();
        assert_eq!((c.destiny, ids(&c.items)), (false, vec![3118, 3157]));
        // Fighting on the Missile loop, the compact tracker shows it first too.
        let alive = build(85.0, false);
        let picks = [1001, WEAPON_OF_DESTINY];
        let c = Combo::new(&scene(&pack, &styles, 1, &picks, Some(&alive)), false).unwrap();
        assert_eq!((c.destiny, c.expanded, ids(&c.items)), (true, false, vec![3089, 3118, 3157]));
    }
}
