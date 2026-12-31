//! The combo tracker: one block at the left edge, above the chat. While you fight it shows the style
//! you're going for, how far along you are, the rank to hold and the next items as icons; while
//! you're dead, and for `AFTER_RESPAWN` after, it grows to name the items, or to show the item paths
//! (`builds::PathRow`).
//! Ten seconds into the game, the "Start" tracker (`start`) names the starting items to buy.
//! Pure: the overlay paints what this returns.

use crate::builds::{PathRow, RowItem};
use crate::notes::{DestinyChoice, ITEMS, Scene, amount, base_item, label, same_to_buy, shown};
use crate::overlay::Item;
use crate::start::{self, POTIONS};
use crate::styles::{Kind, Source, StartSet};
use std::time::Duration;

/// How long the tracker stays expanded after you respawn.
pub const AFTER_RESPAWN: Duration = Duration::from_secs(15);
/// The title of the tracker that shows the starting items.
const START: &str = "Start";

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

/// How far along the tracker's style is in picks (`Scene::chain_count`): the count the card's
/// "Builds X (n of full)" writes, drawn at a pick as marks after the title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainCount {
    /// The style's members you've picked (a member picked twice counts twice), never over `full`.
    pub picked: u32,
    /// How many picked members complete it (`Style::full`).
    pub full: u32,
}

impl ChainCount {
    /// By the picks still needed: none is reached, one is near, two or more far.
    pub fn progress(self) -> Progress {
        match self.full.saturating_sub(self.picked) {
            0 => Progress::Reached,
            1 => Progress::Near,
            _ => Progress::Far,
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

impl Track {
    /// A progress row with nothing on it, its colour kept: a kept build's goal at a pick, whose
    /// numbers aren't fresh. The painter keeps its row's height, so nothing under it moves.
    pub fn blank(progress: Progress) -> Track {
        Track::Stat { label: String::new(), now: String::new(), target: String::new(), progress }
    }

    /// The row `blank` makes: a stat with no label, number or target.
    pub fn is_blank(&self) -> bool {
        matches!(self, Track::Stat { label, now, target, .. }
            if label.is_empty() && now.is_empty() && target.is_empty())
    }
}

/// What the tracker shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Combo {
    /// The style's name; with none started, the build's ("AD build", "AP build", "Tank build") or "Core build".
    pub title: String,
    /// A ✦ before the title: the active style is a unique one (`Style::fun`).
    pub star: bool,
    /// The progress line; `None` with nothing to track (then only the expanded tracker shows).
    pub track: Option<Track>,
    /// "Keep E at rank 1", while the goal's hold shows for your champion, or `LOOP_TIP` with a
    /// fallback target (`Scene::hold_line`).
    pub condition: Option<String>,
    /// The play line of a style written for your champion.
    pub tip: Option<String>,
    /// Up to `notes::ITEMS` items you don't own yet, in order.
    pub items: Vec<Item>,
    /// Expanded, with your champion's item paths in the list: one or two rows to draw in place of
    /// the items' names. Empty otherwise.
    pub rows: Vec<PathRow>,
    /// While dead and for `AFTER_RESPAWN` after: the items with their names, or the rows.
    pub expanded: bool,
    /// The first item is your Weapon of Destiny item (`Scene::destiny`), or on the Start the parts its
    /// candidates start from (`start::scene_sets`). Expanded, the tracker writes "Destiny" under it: on
    /// the death screen in red, its icon glowing red; on the Start quiet (`is_start`), or, with
    /// `leads`, "Destiny weapon" after the title instead.
    pub destiny: bool,
    /// How many of each item to buy, by its place in `items`: the "Start" tracker's, where a
    /// repeated starting item shows once. Empty elsewhere, which means one of each.
    pub counts: Vec<u8>,
    /// On the Start with Weapon of Destiny's candidates from the list (`Scene::destiny_listed`): each
    /// one with a part starting gold buys, the most built first. Empty elsewhere.
    pub leads: Vec<Lead>,
    /// Weapon of Destiny's candidates (`Scene::destiny_items`) while its item shows: on the death
    /// screen, a path row after the first glows where it leads with the other one. Empty elsewhere.
    pub destiny_ids: Vec<i64>,
}

/// A Weapon of Destiny candidate on the Start: the finished item, its win rate with Destiny in basis
/// points, and the place in `Combo::items` of the part it starts from.
#[derive(Clone, Debug, PartialEq)]
pub struct Lead {
    pub item: Item,
    pub rate: Option<u16>,
    pub part: usize,
}

impl Combo {
    /// The tracker for `scene`: expanded (while dead and just after), or compact while fighting.
    /// `None` without a fresh answer from the game, while fighting with nothing to track, and when
    /// it would show no style, no items and no rows.
    pub fn new(scene: &Scene, expanded: bool) -> Option<Combo> {
        scene.build?;
        let style = scene.active();
        let track = track(scene);
        if !expanded && track.is_none() {
            return None;
        }
        let shown = scene.shown_rows();
        let items: Vec<Item> = scene
            .next_items(&shown)
            .into_iter()
            // `next_items` only gives named ids, so the lookup reads the name.
            .filter_map(|id| Some(Item { id, name: scene.styles.items.get(&id)?.clone() }))
            .collect();
        // With rows, an expanded tracker shows; with nothing left on any (`ShownRows::done`), nothing does.
        if style.is_none() && items.is_empty() && shown.rows.is_empty() {
            return None;
        }
        // Only when it's shown first: an owned item the list has no gold for is left out instead.
        let destiny = scene.destiny().is_some_and(|d| items.first().is_some_and(|i| i.id == d));
        let tip = style
            .filter(|s| s.source == Source::Hand && s.kind == Kind::Champion)
            .map(|s| s.play.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|play| !play.is_empty());
        Some(Combo {
            title: style.map_or_else(|| scene.title_for(&shown), |s| s.name.clone()),
            star: style.is_some_and(|s| s.fun),
            track,
            // The goal's hold (or a fallback's tip) goes with the goal's numbers; without them, the
            // active style's, as before.
            condition: scene.goal().map_or(style, |(s, ..)| Some(s)).and_then(|s| scene.hold_line(s)),
            tip,
            items,
            // The compact tracker shows the first row's items alone.
            rows: if expanded { shown.rows } else { vec![] },
            expanded,
            destiny,
            counts: vec![],
            leads: vec![],
            destiny_ids: scene.destiny_items().iter().map(|c| c.item.id).collect(),
        })
    }

    /// The tracker in the pick block (`Scene::pick_block`): the compact one, also while you're dead,
    /// and kept with nothing to track (its title, hold and icons), without the tip (the plan rows
    /// under the icons say it). `fresh`: the build is a fresh answer from the game; on the one kept
    /// from earlier this game the goal's numbers go and its row stays, empty. A chain's picks left
    /// stay: they come from your picks, and take their colour from the picks still needed
    /// (`Scene::chain_count`), as the marks after the title do; with none needed the row goes,
    /// the marks say the chain is done. `None` with no style started, and without any answer from
    /// the game this game.
    pub fn at_pick(scene: &Scene, fresh: bool) -> Option<Combo> {
        let count = scene.chain_count()?;
        // The expanded tracker never drops for nothing to track; at the pick it's drawn compact.
        let c = Combo::new(scene, true)?;
        let track = c.track.and_then(|track| match track {
            Track::Stat { progress, .. } if !fresh => Some(Track::blank(progress)),
            Track::Needs { picks, .. } => {
                (count.picked < count.full).then(|| Track::Needs { picks, progress: count.progress() })
            }
            track => Some(track),
        });
        Some(Combo { track, tip: None, rows: vec![], expanded: false, ..c })
    }

    /// How many of item `k` to buy: one unless `counts` says more.
    pub fn count(&self, k: usize) -> u8 {
        self.counts.get(k).copied().unwrap_or(1)
    }

    /// The "Start" tracker (`start`): the painter keeps its Destiny part's label quiet and unglowed.
    pub fn is_start(&self) -> bool {
        self.title == START
    }
}

/// The "Start" tracker: your champion's starting sets (`start::sets`). With Weapon of Destiny's items
/// to buy and parts of them that starting gold buys, those parts alone, each once, marked, until you
/// hold one of them (`start::scene_sets`).
/// One set: its items you don't hold yet, in buying order, a repeated one once with how many copies
/// are left, at most `ITEMS` at a time. Two: two path rows of the copies you don't hold yet, the
/// better-winning set first with its ±, then the most-played one, "popular"; two rows down to the same
/// items left, in any order (each copy counted), show as the better-winning set alone, and a set with
/// nothing left gives no row: the other shows alone, as one set. Never a potion (`start::POTIONS`);
/// expanded, with nothing to track. `held` is, per id, the most copies held at once since the game's
/// start, one entry per copy; ids match by `notes::base_item`. `None` without a fresh answer from the
/// game, or with no starting item left that the list has a name for.
pub fn start(scene: &Scene, held: &[i64]) -> Option<Combo> {
    start_with_more(scene, held).map(|(c, _)| c)
}

/// `start`, and how many more starting items its one set holds back past `ITEMS` (0 with two rows),
/// for the log's `Start:` line.
pub fn start_with_more(scene: &Scene, held: &[i64]) -> Option<(Combo, usize)> {
    scene.build?;
    let (sets, destiny) = start::scene_sets(scene);
    // Weapon of Destiny's parts are one Start, never two rows to pick from.
    if destiny {
        return destiny_start(scene, &sets, held);
    }
    match sets.as_slice() {
        [] => None,
        [one] => one_start(scene, &one.items, held),
        [popular, best, ..] => {
            match (start_row(scene, best, held, false), start_row(scene, popular, held, true)) {
                // Two rows down to the same items left, in any order (each copy counted), say one set
                // twice: starting gold buys the set at once, so the order adds nothing. The
                // better-winning set shows alone, as one set.
                (Some(b), Some(p)) if same_to_buy(&b, &p) => one_start(scene, &best.items, held),
                (Some(b), Some(p)) => Some((Combo { rows: vec![b, p], ..start_combo() }, 0)),
                // A set with nothing left gives no row: the other shows alone, as one set; both, no Start
                // (holding a set whole ends the window too).
                (Some(_), None) => one_start(scene, &best.items, held),
                _ => one_start(scene, &popular.items, held),
            }
        }
    }
}

/// Weapon of Destiny's Start: each of its parts (`sets`, one part each from `start::scene_sets`)
/// once; with the list's candidates (`Scene::destiny_listed`), each one that has a part, and which.
/// `None` once you've held any of the parts: the Start is done.
fn destiny_start(scene: &Scene, sets: &[StartSet], held: &[i64]) -> Option<(Combo, usize)> {
    let parts: Vec<i64> = sets.iter().filter_map(|s| s.items.first().copied()).collect();
    if parts.iter().any(|p| copies(held, *p) > 0) {
        return None;
    }
    let items: Vec<Item> = parts
        .iter()
        .filter_map(|id| Some(Item { id: *id, name: scene.styles.items.get(id)?.clone() }))
        .collect();
    let leads = if scene.destiny_listed() {
        let lead = |c: DestinyChoice| {
            let part = start::destiny_set(scene.styles, c.item.id)?.items[0];
            let part = items.iter().position(|i| i.id == part)?;
            Some(Lead { item: c.item, rate: c.rate, part })
        };
        scene.destiny_items().into_iter().filter_map(lead).collect()
    } else {
        vec![]
    };
    let counts = vec![1; items.len()];
    (!items.is_empty()).then(|| (Combo { items, counts, leads, destiny: true, ..start_combo() }, 0))
}

/// How many copies of `id` `list` holds, by base id.
fn copies(list: &[i64], id: i64) -> usize {
    list.iter().filter(|i| base_item(**i) == base_item(id)).count()
}

/// The Start with nothing in it yet: its title, expanded.
fn start_combo() -> Combo {
    Combo {
        title: START.to_string(),
        star: false,
        track: None,
        condition: None,
        tip: None,
        items: vec![],
        rows: vec![],
        expanded: true,
        destiny: false,
        counts: vec![],
        leads: vec![],
        destiny_ids: vec![],
    }
}

/// One set's Start: the items you don't hold yet, each once with its count, at most `ITEMS` of them;
/// and how many more it holds back.
fn one_start(scene: &Scene, starters: &[i64], held: &[i64]) -> Option<(Combo, usize)> {
    let (mut items, mut counts) = (Vec::<Item>::new(), Vec::<u8>::new());
    for id in starters.iter().filter(|id| !POTIONS.contains(&base_item(**id))) {
        let left = copies(starters, *id).saturating_sub(copies(held, *id));
        // Each id once, at its first place, so a stack partly held keeps its place in the list.
        let listed = items.iter().any(|i| base_item(i.id) == base_item(*id));
        let Some(name) = scene.styles.items.get(id).filter(|_| left > 0 && !listed) else { continue };
        items.push(Item { id: *id, name: name.clone() });
        counts.push(u8::try_from(left).unwrap_or(u8::MAX));
    }
    // At most `ITEMS` at a time, as the tracker's other lists: buying one brings the next.
    let more = items.len().saturating_sub(ITEMS);
    items.truncate(ITEMS);
    counts.truncate(ITEMS);
    (!items.is_empty()).then(|| (Combo { items, counts, ..start_combo() }, more))
}

/// One set's row: its named items without potions, once per copy, leaving out the copies you've held,
/// at most `notes::ITEMS` of the rest. `None` when none is left (or the list names none of them).
fn start_row(scene: &Scene, set: &StartSet, held: &[i64], popular: bool) -> Option<PathRow> {
    let (mut items, mut built) = (Vec::<RowItem>::new(), Vec::<i64>::new());
    for &id in set.items.iter().filter(|id| !POTIONS.contains(&base_item(**id))) {
        let Some(name) = scene.styles.items.get(&id) else { continue };
        built.push(id);
        let copy = built.iter().filter(|b| base_item(**b) == base_item(id)).count();
        if copies(held, id) < copy {
            items.push(RowItem { item: Item { id, name: name.clone() }, fourth: built.len() == 4 });
        }
    }
    items.truncate(ITEMS);
    (!items.is_empty()).then_some(PathRow { items, lift: Some(set.lift), popular })
}

/// The progress: the goal's numbers whenever a style you've started has a goal (`Scene::goal`, so
/// the loop's while Archmage is held under a chain too), else the active style's picks left,
/// coloured by the picks it still needs; `None` once a chain is done, and for the active style's
/// goal without fresh stats.
fn track(scene: &Scene) -> Option<Track> {
    let style = scene.active()?;
    if let Some((_, stat, now, target)) = scene.goal() {
        return Some(Track::Stat {
            label: label(stat).to_string(),
            now: amount(stat, now),
            target: amount(stat, target),
            progress: Progress::of(shown(stat, now), shown(stat, target)),
        });
    }
    if style.goal.is_some() {
        return None;
    }
    let picks = scene.left(style);
    let progress = scene.chain_count()?.progress();
    (!picks.is_empty()).then_some(Track::Needs { picks, progress })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::goals::{ARCHMAGE, LOOP_TIP, PURIST_CASTER};
    use crate::pack::{Augment, DataPack, Rarity, sample_pack};
    use crate::reasons::Reasons;
    use crate::riot::Build;
    use crate::styles::{
        BuildOption, DestinyItem, Family, Hold, StylePack, WEAPON_OF_DESTINY, sample_styles,
    };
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
        assert_eq!((c.condition, c.tip, c.rows), (None, None, vec![]));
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
        // W at rank 2: the hold has passed, so no condition and the max-rank target.
        let b = Build { ranks: [3, 2, 0, 0], ..build(85.0, false) };
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001], Some(&b)), false).unwrap();
        assert_eq!((c.condition, c.track), (None, stat("85", "135", Progress::Near)));
    }

    #[test]
    fn the_loop_s_goal_tracks_under_a_chain_you_added_to_after_it() {
        let (pack, mut styles) = (sample_pack(), crate::notes::with_chain());
        // Archmage in the loop's core: a loop the fallback covers (Wukong below has no row).
        styles.styles[0].core.push(ARCHMAGE);
        styles.styles[0].targets.get_mut(&1).unwrap().hold =
            Some(Hold { ranks: BTreeMap::from([("W".to_string(), 1)]), value: 75.0 });
        let b = build(85.0, false);
        let tracker = |picks: &[i64]| Combo::new(&scene(&pack, &styles, 1, picks, Some(&b)), false);
        let c = tracker(&[1001, 1002]).unwrap();
        assert_eq!((c.title.as_str(), c.star), ("Waltz chain", false));
        assert_eq!(
            (c.track, c.condition.as_deref()),
            (stat("85", "75", Progress::Reached), Some("Keep W at rank 1"))
        );
        // The chain done, the goal still shows while you fight.
        let c = tracker(&[1001, 1002, 1004]).unwrap();
        assert_eq!((c.title.as_str(), c.track), ("Waltz chain", stat("85", "75", Progress::Reached)));
        // Without the loop, the chain's picks left, as before.
        let c = tracker(&[1002]).unwrap();
        let needs = Track::Needs { picks: vec!["Shield Bash".into()], progress: Progress::Near };
        assert_eq!((c.track, c.condition), (Some(needs), None));
        // No haste from the game: no goal numbers, so no hold under the chain either, as before.
        let no_haste = Build { stats: BTreeMap::new(), ..build(85.0, false) };
        let c = Combo::new(&scene(&pack, &styles, 1, &[1001, 1002], Some(&no_haste)), false).unwrap();
        assert_eq!(c.condition, None);
        // The loop on Wukong, who has no target: the fallback's numbers, and its tip as the condition.
        let c = Combo::new(&scene(&pack, &styles, 62, &[1001], Some(&b)), false).unwrap();
        assert_eq!((c.track, c.condition.as_deref()), (stat("85", "220", Progress::Far), Some(LOOP_TIP)));
        // And under his chain: the loop's goal beats the chain's picks left, as for a champion with
        // a row.
        let c = Combo::new(&scene(&pack, &styles, 62, &[1001, 1002], Some(&b)), false).unwrap();
        assert_eq!(
            (c.title.as_str(), c.track, c.condition.as_deref()),
            ("Waltz Wukong", stat("85", "220", Progress::Far), Some(LOOP_TIP))
        );
    }

    #[test]
    fn a_champion_without_a_loop_target_tracks_the_fallback_while_fighting() {
        let (pack, styles) = (sample_pack(), crate::notes::archmage_styles());
        let b = build(85.0, false);
        let at = |picks: &[i64], build: &Build, expanded| {
            Combo::new(&scene(&pack, &styles, 62, picks, Some(build)), expanded)
                .map(|c| (c.track, c.condition))
        };
        let tip = Some(LOOP_TIP.to_string());
        assert_eq!(at(&[1001], &b, false), Some((stat("85", "220", Progress::Far), tip.clone())));
        assert_eq!(
            at(&[1001, PURIST_CASTER], &b, false),
            Some((stat("85", "160", Progress::Far), tip.clone()))
        );
        // Expanded and alive (the 15 s after respawning): the same.
        assert_eq!(at(&[1001], &b, true), Some((stat("85", "220", Progress::Far), tip.clone())));
        // Dead with no haste from the game: no numbers, the tip still the condition.
        let no_haste = Build { stats: BTreeMap::new(), ..build(0.0, true) };
        assert_eq!(at(&[1001], &no_haste, true), Some((None, tip)));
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
            progress: Progress::Near,
        };
        assert_eq!(
            needs(&styles, &[1002]),
            Some(Some(two)),
            "two members left in list order, but one pick finishes it: near"
        );
        let one = Track::Needs { picks: vec!["Upgrade Immolate".into()], progress: Progress::Reached };
        assert_eq!(
            needs(&styles, &[1002, 1004]),
            Some(Some(one)),
            "two of two picked: the row stays while a member is left, reached"
        );
        let one = Track::Needs { picks: vec!["Upgrade Immolate".into()], progress: Progress::Near };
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
        assert_eq!(tip(&styles, 1, &[1001]), None, "a generic style's line stays above the cards");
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
    fn at_the_pick_the_tracker_is_the_fight_s_compact_one_also_while_dead() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (jinx.paths, jinx.fourth);
        let alive = build(0.0, false);
        let fight = Combo::new(&scene(&pack, &styles, 62, &[1002], Some(&alive)), false).unwrap();
        for b in [build(0.0, false), build(0.0, true)] {
            let c = Combo::at_pick(&scene(&pack, &styles, 62, &[1002], Some(&b)), true).unwrap();
            assert_eq!((c.expanded, c.rows.len(), ids(&c.items)), (false, 0, vec![4629]), "dead {}", b.dead);
            assert_eq!(
                Combo { tip: fight.tip.clone(), ..c },
                fight,
                "dead {}: the fight's, but its tip",
                b.dead
            );
        }
        let b = build(85.0, true);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        let c = Combo::at_pick(&s, true).unwrap();
        assert_eq!((c.expanded, c.track), (false, Combo::new(&s, false).unwrap().track), "the goal too");
    }

    #[test]
    fn at_the_pick_the_tip_goes_for_the_plan_rows_under_the_icons() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(0.0, false);
        let s = scene(&pack, &styles, 62, &[1002], Some(&b));
        assert_eq!(
            Combo::new(&s, false).unwrap().tip.as_deref(),
            Some("Dash in, waltz out."),
            "in the fight"
        );
        assert_eq!(Combo::at_pick(&s, true).unwrap().tip, None);
    }

    #[test]
    fn at_the_pick_a_style_with_nothing_to_track_keeps_its_tracker() {
        let (pack, styles) = (sample_pack(), crate::notes::archmage_styles());
        let b = build(0.0, false);
        let done = scene(&pack, &styles, 62, &[1002, 1004], Some(&b));
        assert_eq!(Combo::new(&done, false), None, "the fight drops it");
        let c = Combo::at_pick(&done, true).unwrap();
        assert_eq!(
            (c.title.as_str(), c.track, c.condition, ids(&c.items)),
            ("Waltz Wukong", None, None, vec![4629])
        );
        // A goal without numbers (the loop on Wukong, who has no target, and no haste from the
        // game): its title, the fallback's tip and its icons.
        let no_haste = Build { stats: BTreeMap::new(), ..build(0.0, false) };
        let c = Combo::at_pick(&scene(&pack, &styles, 62, &[1001], Some(&no_haste)), true).unwrap();
        assert_eq!(
            (c.title.as_str(), c.track, c.condition.as_deref()),
            ("Missile loop", None, Some(LOOP_TIP))
        );
        // No style started, or no answer from the game this game: no tracker.
        assert_eq!(Combo::at_pick(&scene(&pack, &styles, 62, &[], Some(&b)), true), None);
        assert_eq!(Combo::at_pick(&scene(&pack, &styles, 62, &[1002], None), false), None);
    }

    #[test]
    fn at_the_pick_a_kept_build_empties_the_goal_s_numbers_and_keeps_a_chain_s_picks() {
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0, false);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        let (fresh, kept) = (Combo::at_pick(&s, true).unwrap(), Combo::at_pick(&s, false).unwrap());
        assert_eq!(fresh.track, stat("85", "135", Progress::Near));
        let empty = Track::Stat {
            label: String::new(),
            now: String::new(),
            target: String::new(),
            progress: Progress::Near,
        };
        assert_eq!(kept.track, Some(empty), "the row stays, with nothing on it");
        assert_eq!(Combo { track: fresh.track.clone(), ..kept }, fresh);
        // A chain's picks left come from your picks, not from the game: they stay.
        let w = scene(&pack, &styles, 62, &[1002], Some(&b));
        let needs = Track::Needs { picks: vec!["Shield Bash".into()], progress: Progress::Near };
        assert_eq!(Combo::at_pick(&w, false).unwrap().track, Some(needs));
    }

    #[test]
    fn a_blank_progress_row_is_a_stat_with_nothing_on_it_and_a_kept_build_s_goal_is_one() {
        for progress in [Progress::Far, Progress::Near, Progress::Reached] {
            let blank = Track::blank(progress);
            assert!(blank.is_blank(), "{progress:?}");
            let empty =
                Track::Stat { label: String::new(), now: String::new(), target: String::new(), progress };
            assert_eq!(blank, empty, "the same row the painter keeps the height of");
        }
        // Any word on it, or a chain's row, isn't blank; nor is a chain's row with no picks.
        let words = [("haste", "", ""), ("", "85", ""), ("", "", "135")];
        for (label, now, target) in words {
            let t = Track::Stat {
                label: label.into(),
                now: now.into(),
                target: target.into(),
                progress: Progress::Far,
            };
            assert!(!t.is_blank(), "{t:?}");
        }
        assert!(!Track::Needs { picks: vec![], progress: Progress::Far }.is_blank());
        assert!(!stat("85", "135", Progress::Near).unwrap().is_blank());
        // A kept build's goal at the pick is the blank row, its colour kept.
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0, false);
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        assert_eq!(Combo::at_pick(&s, false).unwrap().track, Some(Track::blank(Progress::Near)));
        assert!(Combo::at_pick(&s, false).unwrap().track.is_some_and(|t| t.is_blank()));
        assert!(Combo::at_pick(&s, true).unwrap().track.is_some_and(|t| !t.is_blank()), "fresh: its numbers");
    }

    #[test]
    fn a_chain_s_count_is_reached_with_no_pick_left_near_with_one_and_far_with_more() {
        let at = |picked, full| ChainCount { picked, full }.progress();
        assert_eq!(
            [at(3, 3), at(2, 3), at(1, 3), at(0, 3)],
            [Progress::Reached, Progress::Near, Progress::Far, Progress::Far]
        );
        assert_eq!([at(0, 1), at(4, 5), at(2, 5)], [Progress::Near, Progress::Near, Progress::Far]);
    }

    /// sample_pack with Goliath (1005) and Tank Engine (1006), and sample_styles with Waltz Wukong
    /// a chain of five members that three complete: core Blade Waltz (1002) and Shield Bash (1004),
    /// support Upgrade Immolate (1003), Goliath and Tank Engine.
    fn five_of_three() -> (DataPack, StylePack) {
        let mut pack = sample_pack();
        for (id, name) in [(1005, "Goliath"), (1006, "Tank Engine")] {
            pack.augments.push(Augment { id, name: name.into(), rarity: Rarity::Gold, tags: vec![] });
        }
        let mut styles = sample_styles(1);
        let waltz = &mut styles.styles[1];
        (waltz.support, waltz.full) = (vec![1003, 1005, 1006], 3);
        (pack, styles)
    }

    fn needs(picks: &[&str], progress: Progress) -> Option<Track> {
        Some(Track::Needs { picks: picks.iter().map(|p| p.to_string()).collect(), progress })
    }

    #[test]
    fn at_the_pick_a_chain_s_needs_row_takes_its_colour_from_the_picks_still_needed() {
        let (pack, styles) = five_of_three();
        let b = build(0.0, false);
        // Two of three: one pick finishes it, though three members are left.
        let s = scene(&pack, &styles, 62, &[1002, 1004], Some(&b));
        let left = ["Upgrade Immolate", "Goliath", "Tank Engine"];
        assert_eq!(s.chain_count(), Some(ChainCount { picked: 2, full: 3 }));
        assert_eq!(
            Combo::at_pick(&s, true).unwrap().track,
            needs(&left, Progress::Near),
            "near, as the marks"
        );
        assert_eq!(
            Combo::at_pick(&s, false).unwrap().track,
            needs(&left, Progress::Near),
            "a kept build too"
        );
        // The fight's row counts the same way: one pick left is near, with the same members listed.
        assert_eq!(Combo::new(&s, false).unwrap().track, needs(&left, Progress::Near));
        // One of three: two picks to go, far.
        let s = scene(&pack, &styles, 62, &[1002], Some(&b));
        let left = ["Shield Bash", "Upgrade Immolate", "Goliath", "Tank Engine"];
        assert_eq!(Combo::at_pick(&s, true).unwrap().track, needs(&left, Progress::Far));
        assert_eq!(Combo::new(&s, false).unwrap().track, needs(&left, Progress::Far), "the fight too");
    }

    #[test]
    fn at_the_pick_a_full_chain_drops_its_needs_row_and_a_goal_keeps_its_numbers() {
        let (pack, styles) = five_of_three();
        let b = build(0.0, false);
        // Three of five members complete it: the marks say so, so no "needs" row beside them.
        let s = scene(&pack, &styles, 62, &[1002, 1004, 1003], Some(&b));
        let count = s.chain_count().unwrap();
        assert_eq!((count, count.progress()), (ChainCount { picked: 3, full: 3 }, Progress::Reached));
        let c = Combo::at_pick(&s, true).unwrap();
        assert_eq!((c.title.as_str(), c.track, ids(&c.items)), ("Waltz Wukong", None, vec![4629]));
        assert_eq!(
            Combo::new(&s, false).unwrap().track,
            needs(&["Goliath", "Tank Engine"], Progress::Reached)
        );
        // Past full: the count stays at full, the row stays dropped.
        let s = scene(&pack, &styles, 62, &[1002, 1004, 1003, 1005], Some(&b));
        assert_eq!(s.chain_count(), Some(ChainCount { picked: 3, full: 3 }));
        assert_eq!(Combo::at_pick(&s, true).unwrap().track, None);
        // A goal's numbers stay with its chain full: the loop's two of two.
        let (pack, styles) = (sample_pack(), sample_styles(1));
        let b = build(85.0, false);
        let s = scene(&pack, &styles, 1, &[1001, 1003], Some(&b));
        assert_eq!(s.chain_count(), Some(ChainCount { picked: 2, full: 2 }));
        assert_eq!(Combo::at_pick(&s, true).unwrap().track, stat("85", "135", Progress::Near));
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
    fn the_tracker_names_both_destiny_items_for_the_death_screen_s_rows() {
        let pack = sample_pack();
        let mut styles = sample_styles(1);
        styles.items.extend([(3089, "Rabadon's Deathcap".to_string()), (3157, "Zhonya's Hourglass".into())]);
        styles.item_gold = BTreeMap::from([(3089, 3500), (3118, 2700), (3157, 3250)]);
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.core_items, annie.wod) = (vec![3118, 3157], vec![3089]);
        annie.destiny = vec![
            DestinyItem { id: 3089, rate: Some(5290), built: true, best: false },
            DestinyItem { id: 3157, rate: Some(5000), built: false, best: true },
        ];
        let wod = [WEAPON_OF_DESTINY];
        let (dead, alive) = (build(0.0, true), build(0.0, false));
        let c = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&dead)), true).unwrap();
        assert_eq!((c.destiny, c.destiny_ids.clone()), (true, vec![3089, 3157]));
        let fight =
            Combo::new(&scene(&pack, &styles, 1, &[1001, WEAPON_OF_DESTINY], Some(&alive)), false).unwrap();
        assert_eq!(fight.destiny_ids, vec![3089, 3157], "the fight keeps them; it draws no rows");
        let none = Combo::new(&scene(&pack, &styles, 1, &[], Some(&dead)), true).unwrap();
        assert_eq!(none.destiny_ids, Vec::<i64>::new(), "not picked");
        let owned = Build { items: vec![3118], ..build(0.0, true) };
        let done = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&owned)), true).unwrap();
        assert_eq!(done.destiny_ids, Vec::<i64>::new(), "a finished item owned");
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

    /// sample_styles with two builds for Annie: her main (AP) one starts `starters`, her AD one two
    /// Long Swords; and the starting items' names, Boots among them.
    fn starting(starters: &[i64]) -> StylePack {
        let mut styles = sample_styles(1);
        let names = [
            (1001, "Boots"),
            (1036, "Long Sword"),
            (1042, "Dagger"),
            (1056, "Doran's Ring"),
            (2003, "Health Potion"),
            (2031, "Refillable Potion"),
            (2033, "Corrupting Potion"),
        ];
        styles.items.extend(names.map(|(id, name)| (id, name.to_string())));
        let option = |family, starters: &[i64]| BuildOption {
            family,
            items: vec![3118],
            next: vec![],
            sets: vec![],
            cards: vec![],
            starters: starters.to_vec(),
        };
        let ap_then_ad = vec![option(Family::Ap, starters), option(Family::Ad, &[1036, 1036])];
        styles.champions.get_mut(&1).unwrap().builds = ap_then_ad;
        styles
    }

    /// Each item's name and how many to buy.
    fn counted(c: &Combo) -> Vec<(String, u8)> {
        c.items.iter().enumerate().map(|(k, i)| (i.name.clone(), c.count(k))).collect()
    }

    fn names(list: &[(&str, u8)]) -> Vec<(String, u8)> {
        list.iter().map(|(name, n)| (name.to_string(), *n)).collect()
    }

    /// `starting(&[1042, 1042, 2003])` with two sets for Annie: the most played (her starters, +0.4) and
    /// a better-winning one, Long Sword and Guardian's Blade (+2.8).
    fn two_starts() -> StylePack {
        let mut styles = starting(&[1042, 1042, 2003]);
        styles.items.insert(3177, "Guardian's Blade".into());
        styles.champions.get_mut(&1).unwrap().starts = vec![
            StartSet { items: vec![1042, 1042, 2003], lift: 4 },
            StartSet { items: vec![1036, 3177], lift: 28 },
        ];
        styles
    }

    /// A row as the tests read it: its item ids, its lift and whether it's the popular row.
    type SeenRow = (Vec<i64>, Option<i16>, bool);

    fn start_rows(c: &Combo) -> Vec<SeenRow> {
        c.rows.iter().map(|r| (r.items.iter().map(|i| i.item.id).collect(), r.lift, r.popular)).collect()
    }

    #[test]
    fn two_sets_draw_the_best_row_first_then_the_popular_one_each_copy_its_own_icon() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let styles = two_starts();
        let start_of = |held: &[i64]| start(&scene(&pack, &styles, 1, &[1003], Some(&b)), held).unwrap();
        let c = start_of(&[]);
        assert_eq!(
            (c.title.as_str(), c.expanded, c.items.is_empty(), c.counts.is_empty()),
            ("Start", true, true, true)
        );
        assert_eq!(
            start_rows(&c),
            vec![(vec![1036, 3177], Some(28), false), (vec![1042, 1042], Some(4), true)],
            "the potion is left out; Dagger twice"
        );
        let c = start_of(&[1042, 1036]);
        assert_eq!(
            start_rows(&c),
            vec![(vec![3177], Some(28), false), (vec![1042], Some(4), true)],
            "Long Sword and one Dagger held: gone"
        );
        assert_eq!(start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[1036, 3177, 1042, 1042]), None);
    }

    #[test]
    fn a_start_row_with_nothing_left_goes_and_the_other_set_shows_alone_as_one_set() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let styles = two_starts();
        let s = scene(&pack, &styles, 1, &[1003], Some(&b));
        let c = start(&s, &[1036, 3177]).unwrap();
        assert_eq!(
            (c.rows.is_empty(), counted(&c)),
            (true, names(&[("Dagger", 2)])),
            "the better set held whole"
        );
        assert_eq!(
            start(&s, &[1036, 3177, 1042, 1042]),
            None,
            "both whole: nothing left (the window ends it too)"
        );
    }

    /// `two_starts` with other sets: the most played `popular` (+0.4) and a better-winning `best` (+2.8),
    /// with Glowing Mote and Amplifying Tome named too.
    fn starts_of(popular: &[i64], best: &[i64]) -> StylePack {
        let mut styles = two_starts();
        styles.items.extend([(2022, "Glowing Mote".to_string()), (1052, "Amplifying Tome".to_string())]);
        styles.champions.get_mut(&1).unwrap().starts =
            vec![StartSet { items: popular.to_vec(), lift: 4 }, StartSet { items: best.to_vec(), lift: 28 }];
        styles
    }

    #[test]
    fn two_rows_down_to_the_same_items_left_show_as_one_set_the_better_winning_ones() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        // Long Sword + Dagger, popular; Long Sword + Guardian's Blade, better. Dagger and the Blade
        // held: both are down to Long Sword.
        let styles = starts_of(&[1036, 1042], &[1036, 3177]);
        let start_of =
            |held: &[i64]| start_with_more(&scene(&pack, &styles, 1, &[1003], Some(&b)), held).unwrap();
        let (c, more) = start_of(&[1042, 3177]);
        assert_eq!((counted(&c), c.rows.is_empty(), more), (names(&[("Long Sword", 1)]), true, 0));
        assert_eq!((c.title.as_str(), c.expanded), ("Start", true));
        // Nothing held, or only one of them: two rows, as before.
        assert_eq!(start_of(&[]).0.rows.len(), 2);
        assert_eq!(
            start_of(&[3177]).0.rows.len(),
            2,
            "Long Sword left on one, Long Sword and Dagger on the other"
        );
        // Both whole: nothing left (the window ends the Start too).
        assert_eq!(start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[1036, 1042, 3177]), None);
    }

    #[test]
    fn two_rows_with_the_same_items_left_in_another_order_show_as_one_set_and_other_copies_keep_both() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let start_with = |popular: &[i64], best: &[i64], held: &[i64]| {
            let styles = starts_of(popular, best);
            start(&scene(&pack, &styles, 1, &[1003], Some(&b)), held).unwrap()
        };
        // Long Sword then Dagger left on one, Dagger then Long Sword on the other. Starting gold buys the
        // set at once, so the order adds nothing: one set, the better-winning one.
        let c = start_with(&[1036, 1042, 2022], &[1042, 1036, 3177], &[2022, 3177]);
        assert_eq!((c.rows.is_empty(), counted(&c)), (true, names(&[("Dagger", 1), ("Long Sword", 1)])));
        // Each copy counts: two Daggers and a Long Sword against a Dagger and two Long Swords.
        assert_eq!(start_with(&[1042, 1042, 1036], &[1042, 1036, 1036], &[]).rows.len(), 2, "other copies");
        let c = start_with(&[1042, 1036, 1042], &[1042, 1042, 1036], &[]);
        assert_eq!((c.rows.is_empty(), counted(&c)), (true, names(&[("Dagger", 2), ("Long Sword", 1)])));
        // Long Sword first on both, then Dagger on one and Doran's Ring on the other: two sets.
        assert_eq!(start_with(&[1036, 1056, 2022], &[1036, 1042, 3177], &[2022, 3177]).rows.len(), 2);
    }

    #[test]
    fn the_one_set_shown_for_two_rows_left_alike_is_the_better_winning_set_as_one_set_shows() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        // Better: Dagger, Amplifying Tome, Dagger; popular: Glowing Mote, Amplifying Tome, Dagger, Dagger.
        // One Dagger and the Mote held: both rows leave Amplifying Tome then a Dagger. As one set, the
        // better set shows as any one-set Start does: each item once, at its first place, with its count
        // left (Dagger, then Tome).
        let styles = starts_of(&[2022, 1052, 1042, 1042], &[1042, 1052, 1042]);
        let c = start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[1042, 2022]).unwrap();
        assert_eq!(counted(&c), names(&[("Dagger", 1), ("Amplifying Tome", 1)]));
    }

    #[test]
    fn two_rows_the_same_as_far_as_they_show_hold_back_the_better_sets_fifth_item_as_one_set_does() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        // A hand-made list's sets of five (the build keeps four at most): both rows show the first four,
        // Long Sword, Dagger, Doran's Ring, Glowing Mote, and differ only past them.
        let styles = starts_of(&[1036, 1042, 1056, 2022, 1052], &[1036, 1042, 1056, 2022, 3177]);
        let (c, more) = start_with_more(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!((c.rows.is_empty(), ids(&c.items), more), (true, vec![1036, 1042, 1056, 2022], 1));
    }

    #[test]
    fn a_start_row_marks_the_copy_built_4th_as_the_copies_before_it_are_held() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        // A hand-made list's popular set of five: two Daggers, Long Sword, Glowing Mote, Amplifying Tome.
        let styles = starts_of(&[1042, 1042, 1036, 2022, 1052], &[1036, 3177]);
        let s = scene(&pack, &styles, 1, &[1003], Some(&b));
        let popular = |held: &[i64]| -> Vec<(i64, bool)> {
            let c = start(&s, held).unwrap();
            c.rows[1].items.iter().map(|i| (i.item.id, i.fourth)).collect()
        };
        assert_eq!(popular(&[]), vec![(1042, false), (1042, false), (1036, false), (2022, true)]);
        assert_eq!(
            popular(&[1042]),
            vec![(1042, false), (1036, false), (2022, true), (1052, false)],
            "a Dagger held: the Tome comes into view, the Mote keeps its gap"
        );
    }

    #[test]
    fn on_the_shipped_list_no_two_start_rows_leave_the_same_items_at_any_holding_short_of_a_whole_set() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let b = build(0.0, false);
        let named = |set: &StartSet| -> Vec<i64> {
            let ids = set.items.iter().copied().filter(|id| !POTIONS.contains(&base_item(*id)));
            ids.filter(|id| styles.items.contains_key(id)).take(ITEMS).collect()
        };
        let whole = |set: &[i64], held: &[i64]| set.iter().all(|id| copies(held, *id) >= copies(set, *id));
        // The items a row leaves, in any order.
        let left = |r: &PathRow| {
            let mut ids: Vec<i64> = r.items.iter().map(|i| i.item.id).collect();
            ids.sort_unstable();
            ids
        };
        for (&id, data) in styles.champions.iter().filter(|(_, d)| d.starts.len() == 2) {
            let (popular, best) = (named(&data.starts[0]), named(&data.starts[1]));
            // Every holding of copies from the two sets: each item up to the most copies either lists.
            let mut pool: Vec<i64> = Vec::new();
            for &i in popular.iter().chain(&best) {
                if copies(&pool, i) < copies(&popular, i).max(copies(&best, i)) {
                    pool.push(i);
                }
            }
            for mask in 0u32..(1 << pool.len()) {
                let held: Vec<i64> =
                    (0..pool.len()).filter(|k| mask & (1 << k) != 0).map(|k| pool[k]).collect();
                if whole(&popular, &held) || whole(&best, &held) {
                    continue; // the window has ended the Start
                }
                let Some(c) = start(&scene(&pack, &styles, id, &[], Some(&b)), &held) else { continue };
                if let [one, two] = c.rows.as_slice() {
                    assert_ne!(left(one), left(two), "champion {id} holding {held:?}: two rows say one set");
                }
            }
        }
    }

    #[test]
    fn one_set_or_a_second_the_list_names_nothing_of_is_the_start_as_before() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let mut styles = two_starts();
        styles.champions.get_mut(&1).unwrap().starts.truncate(1);
        let c = start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!((counted(&c), c.rows.is_empty()), (names(&[("Dagger", 2)]), true));
        let mut styles = two_starts();
        styles.items.remove(&3177);
        styles.items.remove(&1036);
        let c = start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!(
            (counted(&c), c.rows.is_empty()),
            (names(&[("Dagger", 2)]), true),
            "the popular set alone"
        );
        // The popular set only potions, the better one real: the better one alone.
        let mut styles = two_starts();
        styles.champions.get_mut(&1).unwrap().starts[0].items = vec![2003, 2003];
        let c = start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!(ids(&c.items), vec![1036, 3177], "Long Sword and Guardian's Blade by name");
    }

    /// What the Start shows for one champion with no `starts`, worked out from the list alone: the
    /// named non-potion starters, each base id once at its first place, with the copies listed, at
    /// most `ITEMS` of them (as `one_start` cuts).
    fn expected_start(styles: &StylePack, starters: &[i64]) -> Vec<(i64, u8)> {
        let mut out: Vec<(i64, u8)> = Vec::new();
        for &id in starters {
            let base = base_item(id);
            if POTIONS.contains(&base) || !styles.items.contains_key(&id) {
                continue;
            }
            if let Some(seen) = out.iter_mut().find(|(i, _)| base_item(*i) == base) {
                seen.1 += 1;
            } else {
                out.push((id, 1));
            }
        }
        out.truncate(ITEMS);
        out
    }

    /// Every champion of the list (`list_text`) with no `starts` gets one row from its main build's
    /// starters when one is named. Champions with starts are left alone: their rows have their own tests.
    fn check_one_row_starts(list_text: &str) {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let (styles, _) = StylePack::from_json(list_text).unwrap();
        assert!(!styles.champions.is_empty(), "an empty list can't pass");
        let b = build(0.0, false);
        let (mut checked, mut with_start, mut with_names) = (0, 0, 0);
        for (&id, data) in styles.champions.iter().filter(|(_, d)| d.starts.is_empty()) {
            checked += 1;
            let starters = data.builds.first().map(|o| o.starters.clone()).unwrap_or_default();
            let sets = start::sets(data);
            let want_sets = if starters.is_empty() {
                vec![]
            } else {
                vec![StartSet { items: starters.clone(), lift: 0 }]
            };
            assert_eq!(sets, want_sets, "champion {id}: the main build's starters as one set");
            let want = expected_start(&styles, &starters);
            let got = start(&scene(&pack, &styles, id, &[], Some(&b)), &[]);
            assert_eq!(
                got.is_some(),
                !want.is_empty(),
                "champion {id}: a Start exactly when a starter is named"
            );
            if !want.is_empty() {
                with_names += 1;
            }
            let Some(c) = got else { continue };
            with_start += 1;
            assert!(c.rows.is_empty(), "champion {id}: one row, never path rows or popular");
            let shown: Vec<(i64, u8)> = c.items.iter().enumerate().map(|(k, i)| (i.id, c.count(k))).collect();
            assert_eq!(shown, want, "champion {id}: named starters in first-seen order with their copies");
        }
        if checked == 0 {
            return; // Every champion has starts; their rows have their own tests.
        }
        // Where some champions have starts, one without them often names no starters either.
        if checked == styles.champions.len() {
            assert!(with_start > 0, "an empty or broken list can't pass");
        }
        assert_eq!(with_start, with_names);
    }

    #[test]
    fn the_shipped_list_gives_every_champion_today_s_one_row_start() {
        check_one_row_starts(include_str!("../../../data/styles.json"));
    }

    #[test]
    fn a_list_where_only_some_champions_have_starts_is_checked_on_the_others_only() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&styles.to_json()).unwrap();
        let champions = value["champions"].as_object_mut().unwrap();
        let (own, _) = styles
            .champions
            .iter()
            .find(|(_, d)| d.builds.first().is_some_and(|o| !o.starters.is_empty()))
            .expect("a champion with starters");
        for (k, c) in champions.iter_mut() {
            if *k == own.to_string() {
                // Its own starters, as its one set.
                let starters = c["builds"][0]["starters"].clone();
                c["starts"] = serde_json::json!([{"items": starters, "lift": 0}]);
            } else if let Some(builds) = c.get_mut("builds").and_then(|b| b.as_array_mut()) {
                for o in builds {
                    o.as_object_mut().unwrap().remove("starters");
                }
            }
        }
        let (partial, _) = StylePack::from_json(&value.to_string()).unwrap();
        assert!(!partial.champions[own].starts.is_empty(), "the one champion keeps its starts");
        check_one_row_starts(&value.to_string());
    }

    #[test]
    fn a_list_with_no_starts_rows_reads_the_same_whether_the_field_is_missing_or_empty() {
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&styles.to_json()).unwrap();
        let champions = value["champions"].as_object_mut().expect("champions object");
        // A champion with no starts is written without the key.
        for (k, c) in champions.iter() {
            if styles.champions[&k.parse::<i64>().unwrap()].starts.is_empty() {
                assert!(c.get("starts").is_none(), "champion {k}: empty starts are skipped");
            }
        }
        // Strip every starts key so the text is a list from before them, whatever the shipped list holds.
        for c in champions.values_mut() {
            c.as_object_mut().unwrap().remove("starts");
        }
        let missing = serde_json::to_string(&value).unwrap();
        assert!(!missing.contains("\"starts\""), "no starts key written");
        let (read, warnings) = StylePack::from_json(&missing).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        for (id, data) in &read.champions {
            let was = &styles.champions[id];
            if was.starts.is_empty() {
                assert_eq!(start::sets(data), start::sets(was), "champion {id}");
            }
        }
        // A champion the shipped list gives no starts, with a main build that has starters.
        let Some((&id, data)) = read.champions.iter().find(|(id, d)| {
            styles.champions[id].starts.is_empty() && d.builds.first().is_some_and(|b| !b.starters.is_empty())
        }) else {
            return; // A later list gives every champion starts; their rows have their own tests.
        };
        let key = id.to_string();
        let before = start::sets(data);
        let one = vec![StartSet { items: data.builds[0].starters.clone(), lift: 0 }];
        assert_eq!(before, one, "a list from before starts gives the main build's starters as one set");
        value["champions"][&key]["starts"] = serde_json::json!([]);
        let empty = serde_json::to_string(&value).unwrap();
        assert!(empty.contains("\"starts\":[]"));
        let (read, warnings) = StylePack::from_json(&empty).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(read.champions[&id].starts.is_empty());
        assert_eq!(start::sets(&read.champions[&id]), before);
    }

    #[test]
    fn the_start_tracker_lists_the_main_builds_starting_items_a_repeat_once_with_its_count() {
        let (pack, styles) = (sample_pack(), starting(&[1056, 1042, 1042]));
        let b = build(0.0, false);
        // Upgrade Immolate starts no style, as most first picks: no usual tracker, and Start still shows.
        let s = scene(&pack, &styles, 1, &[1003], Some(&b));
        assert_eq!(Combo::new(&s, false), None);
        let c = start(&s, &[]).unwrap();
        assert_eq!((c.title.as_str(), c.expanded, c.star, c.destiny), ("Start", true, false, false));
        assert_eq!((&c.track, &c.condition, &c.tip), (&None, &None, &None));
        assert!(c.rows.is_empty(), "no paths on the Start tracker");
        assert_eq!(ids(&c.items), vec![1056, 1042], "in buying order, the Daggers once");
        assert_eq!((c.counts.as_slice(), c.count(1), c.count(9)), (&[1, 2][..], 2, 1));
        assert_eq!(counted(&c), names(&[("Doran's Ring", 1), ("Dagger", 2)]));
        let boots = starting(&[1001, 1056]);
        let c = start(&scene(&pack, &boots, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!(ids(&c.items), vec![1001, 1056], "boots too, and never the AD build's Long Swords");
    }

    #[test]
    fn a_starter_you_hold_drops_off_the_list_copy_by_copy() {
        let (pack, styles) = (sample_pack(), starting(&[1056, 1042, 1042]));
        let b = build(0.0, false);
        let s = scene(&pack, &styles, 1, &[1003], Some(&b));
        let left = |held: &[i64]| start(&s, held).map(|c| counted(&c));
        let ring_and_dagger = names(&[("Doran's Ring", 1), ("Dagger", 1)]);
        assert_eq!(left(&[1042]), Some(ring_and_dagger), "one of two Daggers held: ×1");
        let daggers = names(&[("Dagger", 2)]);
        assert_eq!(left(&[1056]), Some(daggers), "a Doran's Ring held at the first answer isn't listed");
        assert_eq!(left(&[1042, 1056, 1042]), None, "every starter held");
        assert_eq!(left(&[3070, 1036]), left(&[]), "a non-starter held changes nothing");
        let ring = names(&[("Doran's Ring", 1)]);
        assert_eq!(left(&[1042, 1042, 1042]), Some(ring), "more copies than listed are neither");
        assert_eq!(left(&[771042]), left(&[1042]), "a mode copy counts as its item");
        let dagger_first = starting(&[1042, 1056, 1042]);
        let s = scene(&pack, &dagger_first, 1, &[1003], Some(&b));
        assert_eq!(
            start(&s, &[1042]).map(|c| ids(&c.items)),
            Some(vec![1042, 1056]),
            "the copy left keeps its place"
        );
    }

    #[test]
    fn a_one_set_start_shows_at_most_four_items_and_the_next_comes_up_as_you_buy() {
        // The tracker's other lists stop at four, and the overlay keeps room for four.
        let (pack, b) = (sample_pack(), build(0.0, false));
        let mut styles = starting(&[1001, 1036, 1042, 1056, 1054, 1042]);
        styles.items.insert(1054, "Doran's Shield".into());
        let s = scene(&pack, &styles, 1, &[1003], Some(&b));
        let c = start(&s, &[]).unwrap();
        assert_eq!(ids(&c.items), vec![1001, 1036, 1042, 1056], "the first four, in buying order");
        assert_eq!(c.counts, vec![1, 1, 2, 1], "the Daggers keep their count");
        let c = start(&s, &[1001, 1036]).unwrap();
        assert_eq!(ids(&c.items), vec![1042, 1056, 1054], "two bought: the fifth comes up");
        assert_eq!(c.counts, vec![2, 1, 1]);
        // The same when two sets fall back to one: the popular set only potions, the better one five.
        let mut two = two_starts();
        two.items.insert(1054, "Doran's Shield".into());
        two.champions.get_mut(&1).unwrap().starts = vec![
            StartSet { items: vec![2003, 2003], lift: 4 },
            StartSet { items: vec![1001, 1036, 1042, 1056, 1054], lift: 28 },
        ];
        let c = start(&scene(&pack, &two, 1, &[1003], Some(&b)), &[]).unwrap();
        assert_eq!(ids(&c.items), vec![1001, 1036, 1042, 1056], "a fallback to one set keeps the cap");
        // What the log says is held back: one past the four, none once two are bought, one on the fallback.
        let more = |styles: &StylePack, held: &[i64]| {
            start_with_more(&scene(&pack, styles, 1, &[1003], Some(&b)), held).map(|(_, more)| more)
        };
        assert_eq!(
            (more(&styles, &[]), more(&styles, &[1001, 1036]), more(&two, &[])),
            (Some(1), Some(0), Some(1))
        );
        // Items, not copies: two Daggers held back are one more.
        let mut pair = starting(&[1001, 1036, 1056, 1054, 1042, 1042]);
        pair.items.insert(1054, "Doran's Shield".into());
        assert_eq!(more(&pair, &[]), Some(1), "two Daggers held back are one item");
        // Two rows hold nothing back, even with five in the better set: rows are cut, and say nothing.
        let mut rows = two_starts();
        rows.items.insert(1054, "Doran's Shield".into());
        rows.champions.get_mut(&1).unwrap().starts = vec![
            StartSet { items: vec![1042, 1042], lift: 4 },
            StartSet { items: vec![1001, 1036, 1042, 1056, 1054], lift: 28 },
        ];
        assert_eq!(more(&rows, &[]), Some(0), "rows hold nothing back");
    }

    #[test]
    fn the_start_tracker_never_lists_a_potion() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let start_of = |starters: &[i64], held: &[i64]| {
            let styles = starting(starters);
            start(&scene(&pack, &styles, 1, &[1003], Some(&b)), held).map(|c| counted(&c))
        };
        let ring = names(&[("Doran's Ring", 1)]);
        assert_eq!(
            start_of(&[1056, 2003, 2003], &[]),
            Some(ring),
            "two Health Potions listed: neither shows"
        );
        let daggers = names(&[("Dagger", 2)]);
        assert_eq!(start_of(&[1042, 2031, 1042], &[]), Some(daggers), "a Refillable Potion between");
        assert_eq!(start_of(&[1042, 1042, 2003], &[1042]), Some(names(&[("Dagger", 1)])), "×2 counts down");
        assert_eq!(start_of(&[2003, 2031, 2033], &[]), None, "only potions: no Start");
    }

    #[test]
    fn without_starting_items_a_name_for_one_or_a_fresh_answer_there_is_no_start() {
        let pack = sample_pack();
        let b = build(0.0, false);
        let none: &[i64] = &[];
        let ad_only = starting(&[]);
        assert_eq!(start(&scene(&pack, &ad_only, 1, &[], Some(&b)), none), None, "the main build has none");
        let c = start(&scene(&pack, &starting(&[9999, 1056]), 1, &[], Some(&b)), none).unwrap();
        assert_eq!((ids(&c.items), c.counts), (vec![1056], vec![1]), "only named items");
        assert_eq!(start(&scene(&pack, &starting(&[9999]), 1, &[], Some(&b)), none), None);
        assert_eq!(start(&scene(&pack, &starting(&[1056]), 1, &[], None), none), None, "no fresh answer");
        assert_eq!(
            start(&scene(&pack, &starting(&[1056]), 62, &[], Some(&b)), none),
            None,
            "Wukong has no builds"
        );
        let usual = Combo::new(&scene(&pack, &starting(&[1056]), 1, &[], Some(&b)), true).unwrap();
        assert!(usual.counts.is_empty() && usual.count(0) == 1, "the usual tracker counts one of each");
    }

    #[test]
    fn expanded_the_tracker_carries_the_rows_and_the_compact_one_the_first_rows_items() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (jinx.paths, jinx.fourth);
        let alive = build(0.0, false);
        let fighting = Combo::new(&scene(&pack, &styles, 62, &[1002], Some(&alive)), false).unwrap();
        assert_eq!((ids(&fighting.items), fighting.rows.len()), (vec![4629], 0), "compact: no rows");
        let c = Combo::new(&scene(&pack, &styles, 62, &[1002], Some(&alive)), true).unwrap();
        assert_eq!((c.title.as_str(), c.rows.len(), ids(&c.items)), ("Waltz Wukong", 2, vec![4629]));
        assert_eq!(c.rows[1].lift, Some(34));
        let dead = build(0.0, true);
        let jinx = Combo::new(&scene(&pack, &styles, 222, &[], Some(&dead)), true).unwrap();
        assert_eq!((jinx.title.as_str(), ids(&jinx.items)), ("Core build", vec![3032, 3085, 3031, 2523]));
        let urgot = Combo::new(&scene(&pack, &styles, 6, &[], Some(&dead)), true).unwrap();
        assert_eq!(urgot.title, "Core build", "a tank row and a bruiser row");
    }

    #[test]
    fn with_weapon_of_destiny_the_first_rows_first_icon_is_its_item_and_marked() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        styles.champions.get_mut(&222).unwrap().wod = vec![3036];
        let dead = build(0.0, true);
        let c = Combo::new(&scene(&pack, &styles, 222, &[WEAPON_OF_DESTINY], Some(&dead)), true).unwrap();
        assert_eq!((c.destiny, c.items[0].id, c.rows[0].items[0].item.id), (true, 3036, 3036));
        assert_eq!(c.rows[0].lift, Some(34), "the path keeps its own lift");
    }

    #[test]
    fn with_a_full_build_on_its_only_path_the_tracker_has_nothing_to_show_while_dead() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        let ahri = styles.champions.get_mut(&103).unwrap();
        ahri.paths.truncate(1);
        ahri.core_items = vec![3118];
        let all = Build { items: vec![2503, 4645, 3089, 3135], ..build(0.0, true) };
        assert_eq!(Combo::new(&scene(&pack, &styles, 103, &[], Some(&all)), true), None);
        let three = Build { items: vec![2503, 4645, 3089], ..build(0.0, true) };
        let c = Combo::new(&scene(&pack, &styles, 103, &[], Some(&three)), true).unwrap();
        assert_eq!((ids_of(&c.rows[0]), ids(&c.items)), (vec![3135], vec![3135]), "the 4th alone");
    }

    #[test]
    fn a_style_row_is_its_items_left_with_the_destiny_item_first_then_the_core_build() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (jinx.paths, jinx.fourth);
        (wukong.core_items, wukong.wod) = (vec![3118], vec![3036]);
        let dead = build(0.0, true);
        let picks = [1002, WEAPON_OF_DESTINY];
        let s = scene(&pack, &styles, 62, &picks, Some(&dead));
        let row = &s.rows()[0];
        assert_eq!((ids_of(row), row.lift), (vec![3036, 4629, 3118], None), "Destiny, style, core");
        let dead_panel = s.dead().unwrap();
        assert_eq!((dead_panel.items, dead_panel.title.as_str()), (vec![3036, 4629, 3118], "Waltz Wukong"));
        let c = Combo::new(&s, true).unwrap();
        assert_eq!((c.destiny, ids(&c.items), c.rows.len()), (true, vec![3036, 4629, 3118], 2));
        assert_eq!(c.rows[1].lift, Some(34));
    }

    /// A row's item ids.
    fn ids_of(row: &PathRow) -> Vec<i64> {
        row.items.iter().map(|i| i.item.id).collect()
    }

    #[test]
    fn a_unique_style_s_tracker_carries_the_star() {
        let (pack, mut styles) = (sample_pack(), sample_styles(1));
        let dead = build(85.0, true);
        let star = |styles: &StylePack| {
            Combo::new(&scene(&pack, styles, 1, &[1001], Some(&dead)), true).map(|c| c.star)
        };
        assert_eq!(star(&styles), Some(false));
        styles.styles[0].fun = true;
        assert_eq!(star(&styles), Some(true), "Missile loop, marked unique");
    }

    #[test]
    fn a_style_with_no_items_of_its_own_names_the_tracker_over_your_champion_s_paths() {
        let pack = sample_pack();
        let mut styles = crate::builds::fixtures::styles();
        let jinx = styles.champions[&222].clone();
        let wukong = styles.champions.get_mut(&62).unwrap();
        (wukong.paths, wukong.fourth) = (jinx.paths, jinx.fourth);
        let waltz = styles.styles.iter_mut().find(|s| s.name == "Waltz Wukong").expect("Wukong's style");
        (waltz.items, waltz.champion_items) = (crate::styles::StyleItems::default(), BTreeMap::new());
        waltz.fun = true;
        let dead = build(0.0, true);
        let paths = Combo::new(&scene(&pack, &styles, 62, &[], Some(&dead)), true).unwrap();
        let c = Combo::new(&scene(&pack, &styles, 62, &[1002], Some(&dead)), true).unwrap();
        assert_eq!((c.title.as_str(), c.star), ("Waltz Wukong", true), "the style's name, not the build's");
        assert_ne!(paths.title, c.title);
        assert_eq!(c.rows, paths.rows, "the rows are your champion's paths");
        assert!(c.rows[0].lift.is_some(), "a path row, not the style's");
    }

    #[test]
    fn with_weapon_of_destiny_the_start_is_its_part_marked_and_one_row_in_place_of_two() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let mut styles = two_starts();
        styles.items.extend([(4645, "Shadowflame".to_string()), (1058, "Needlessly Large Rod".to_string())]);
        styles.item_gold.extend([(4645, 3200), (1058, 1200)]);
        styles.parts.insert(1058, vec![4645]);
        styles.champions.get_mut(&1).unwrap().wod = vec![4645];
        let wod = [WEAPON_OF_DESTINY];
        let c = start(&scene(&pack, &styles, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!((c.title.as_str(), c.destiny, c.rows.is_empty()), ("Start", true, true));
        assert_eq!(counted(&c), names(&[("Needlessly Large Rod", 1)]));
        // Not picked: the two rows, unmarked.
        let c = start(&scene(&pack, &styles, 1, &[], Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, c.rows.len()), (false, 2));
        // No part that fits: the champion's own start, unmarked.
        let mut dear = styles.clone();
        dear.item_gold.insert(1058, 1600);
        let c = start(&scene(&pack, &dear, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, c.rows.len()), (false, 2));
        // A finished item owned: `destiny()` is done, so is the Destiny start.
        let mut priced = styles.clone();
        priced.item_gold.insert(3118, 2700);
        let malignance = Build { items: vec![3118], ..build(0.0, false) };
        let c = start(&scene(&pack, &priced, 1, &wod, Some(&malignance)), &[]).unwrap();
        assert_eq!((c.destiny, c.rows.len()), (false, 2));
    }

    /// `two_starts()` with Weapon of Destiny's items and their parts: Stormsurge from Hextech
    /// Alternator, Rabadon's Deathcap and Shadowflame from Needlessly Large Rod (the costlier of its
    /// two that fit), and Zhonya's Hourglass with no part that starting gold buys. Annie's `wod` is
    /// Stormsurge and her candidates `list`.
    fn destined_starts(list: Vec<DestinyItem>) -> StylePack {
        let mut styles = two_starts();
        for (id, name, gold) in [
            (4646, "Stormsurge", 2900),
            (3089, "Rabadon's Deathcap", 3500),
            (4645, "Shadowflame", 3200),
            (3157, "Zhonya's Hourglass", 3250),
            (3145, "Hextech Alternator", 1100),
            (1058, "Needlessly Large Rod", 1250),
            (3191, "Seeker's Armguard", 1600),
        ] {
            styles.items.insert(id, name.into());
            styles.item_gold.insert(id, gold);
        }
        styles.parts.extend([(3145, vec![4646, 4645]), (1058, vec![3089, 4645]), (3191, vec![3157])]);
        let annie = styles.champions.get_mut(&1).unwrap();
        (annie.wod, annie.destiny) = (vec![4646], list);
        styles
    }

    fn built(id: i64, rate: u16) -> DestinyItem {
        DestinyItem { id, rate: Some(rate), built: true, best: false }
    }

    fn best(id: i64, rate: Option<u16>) -> DestinyItem {
        DestinyItem { id, rate, built: false, best: true }
    }

    /// A Start's leads as (item, rate, part's id).
    fn leads(c: &Combo) -> Vec<(i64, Option<u16>, i64)> {
        c.leads.iter().map(|l| (l.item.id, l.rate, c.items[l.part].id)).collect()
    }

    #[test]
    fn with_two_destiny_items_the_start_is_both_parts_each_under_its_item() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let wod = [WEAPON_OF_DESTINY];
        let styles = destined_starts(vec![built(4646, 5290), best(3089, Some(5140))]);
        let s = scene(&pack, &styles, 1, &wod, Some(&b));
        assert_eq!(
            crate::start::scene_sets(&s),
            (vec![StartSet { items: vec![3145], lift: 0 }, StartSet { items: vec![1058], lift: 0 }], true)
        );
        let (c, more) = start_with_more(&s, &[]).unwrap();
        assert_eq!((c.title.as_str(), c.destiny, c.rows.is_empty(), more), ("Start", true, true, 0));
        assert_eq!(counted(&c), names(&[("Hextech Alternator", 1), ("Needlessly Large Rod", 1)]));
        assert_eq!(leads(&c), vec![(4646, Some(5290), 3145), (3089, Some(5140), 1058)]);
        assert_eq!(c.leads[1].item.name, "Rabadon's Deathcap");
        assert!(c.is_start());
        // Either part held: the Start is done.
        assert_eq!(start_with_more(&s, &[3145]), None, "Hextech Alternator held");
        assert_eq!(start_with_more(&s, &[1058]), None, "Needlessly Large Rod held");
        // The same part for both: once, under both.
        let shared = destined_starts(vec![built(3089, 5220), best(4645, Some(5360))]);
        let s = scene(&pack, &shared, 1, &wod, Some(&b));
        assert_eq!(crate::start::scene_sets(&s).0, vec![StartSet { items: vec![1058], lift: 0 }]);
        let c = start(&s, &[]).unwrap();
        assert_eq!(counted(&c), names(&[("Needlessly Large Rod", 1)]));
        assert_eq!(leads(&c), vec![(3089, Some(5220), 1058), (4645, Some(5360), 1058)]);
    }

    #[test]
    fn a_destiny_item_with_no_part_that_fits_stays_off_the_start() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let wod = [WEAPON_OF_DESTINY];
        let styles = destined_starts(vec![built(4646, 5290), best(3157, Some(5000))]);
        let c = start(&scene(&pack, &styles, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!(
            (counted(&c), leads(&c)),
            (names(&[("Hextech Alternator", 1)]), vec![(4646, Some(5290), 3145)])
        );
        // Neither fits: the champion's own start, unmarked.
        let mut dear = destined_starts(vec![built(4646, 5290), best(3157, Some(5000))]);
        dear.item_gold.insert(3145, 1600);
        let c = start(&scene(&pack, &dear, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, c.rows.len(), c.leads.len()), (false, 2, 0));
        assert!(!crate::start::scene_sets(&scene(&pack, &dear, 1, &wod, Some(&b))).1, "not Destiny's");
    }

    #[test]
    fn an_older_list_s_destiny_start_is_today_s_and_a_best_only_item_starts_from_its_part() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let wod = [WEAPON_OF_DESTINY];
        let older = destined_starts(vec![]);
        let c = start(&scene(&pack, &older, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, counted(&c), c.leads.len()), (true, names(&[("Hextech Alternator", 1)]), 0));
        let mut alone = destined_starts(vec![best(3089, Some(5140))]);
        alone.champions.get_mut(&1).unwrap().wod.clear();
        let c = start(&scene(&pack, &alone, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, leads(&c)), (true, vec![(3089, Some(5140), 1058)]));
        // Not picked, and every other tracker: no leads.
        let styles = destined_starts(vec![built(4646, 5290), best(3089, Some(5140))]);
        let c = start(&scene(&pack, &styles, 1, &[], Some(&b)), &[]).unwrap();
        assert_eq!((c.destiny, c.rows.len(), c.leads.len()), (false, 2, 0));
        let dead = build(0.0, true);
        let s = scene(&pack, &styles, 1, &wod, Some(&dead));
        assert_eq!(Combo::new(&s, true).map(|c| c.leads.len()), Some(0), "the death screen");
        let picking = scene(&pack, &styles, 1, &[1001, WEAPON_OF_DESTINY], Some(&b));
        assert_eq!(Combo::at_pick(&picking, true).map(|c| c.leads.len()), Some(0), "the pick");
    }

    /// `sample_pack()` with Weapon of Destiny offered at S to Annie.
    fn destiny_offered() -> DataPack {
        let mut pack = sample_pack();
        let name = "Weapon of Destiny".into();
        pack.augments.push(Augment { id: WEAPON_OF_DESTINY, name, rarity: Rarity::Prismatic, tags: vec![] });
        for (champion, letter, rate) in [(1, 'S', 5300), (62, 'C', 4800)] {
            pack.tiers.get_mut(&champion).unwrap().push(letter);
            pack.rates.get_mut(&champion).unwrap().push(rate);
        }
        pack
    }

    /// Weapon of Destiny's card for Annie on a 1080p client, with `reasons`.
    fn destiny_card(pack: &DataPack, styles: &StylePack, reasons: &Reasons) -> crate::overlay::Card {
        let b = build(0.0, false);
        let s = Scene { reasons, ..scene(pack, styles, 1, &[], Some(&b)) };
        let client = crate::geometry::Rect { x: 0, y: 0, w: 1920, h: 1080 };
        crate::overlay::Overlay::new(&s, Some(&[Some(WEAPON_OF_DESTINY)]), client, false).cards.remove(0)
    }

    #[test]
    fn a_best_only_champion_s_item_is_its_destiny_item_everywhere() {
        let pack = destiny_offered();
        let mut styles = destined_starts(vec![best(3089, Some(5140))]);
        styles.champions.get_mut(&1).unwrap().wod.clear();
        // Offered: no "First item" line for it, so the card shows its icon and rate where no note is.
        let card = destiny_card(&pack, &styles, &NO_REASONS);
        let shown: Vec<(i64, Option<u16>)> = card.destiny.iter().map(|c| (c.item.id, c.rate)).collect();
        assert_eq!((card.note, shown), (None, vec![(3089, Some(5140))]));
        let wod = [WEAPON_OF_DESTINY];
        let dead = build(0.0, true);
        let c = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&dead)), true).unwrap();
        assert_eq!(
            (c.destiny, c.items[0].id, c.destiny_ids),
            (true, 3089, vec![3089]),
            "dead: it leads, marked"
        );
        let c = start(&scene(&pack, &styles, 1, &wod, Some(&build(0.0, false))), &[]).unwrap();
        assert_eq!((c.destiny, leads(&c)), (true, vec![(3089, Some(5140), 1058)]), "the Start: its part");
    }

    #[test]
    fn an_older_list_without_destiny_s_items_works_as_before() {
        let json = destined_starts(vec![]).to_json();
        assert!(!json.contains("\"destiny\""), "an older list has no field");
        let (styles, _) = StylePack::from_json(&json).unwrap();
        let pack = destiny_offered();
        let mut reasons = Reasons::default();
        reasons.strings.push("First item: Stormsurge".into());
        reasons.strong.entry(1).or_default().insert(WEAPON_OF_DESTINY, 0);
        let card = destiny_card(&pack, &styles, &reasons);
        assert_eq!(
            (card.note.as_deref(), card.destiny.len()),
            (Some("First item: Stormsurge"), 0),
            "its text"
        );
        let wod = [WEAPON_OF_DESTINY];
        let alive = build(0.0, false);
        let s = scene(&pack, &styles, 1, &wod, Some(&alive));
        assert_eq!(s.destiny(), Some(4646));
        let c = start(&s, &[]).unwrap();
        assert_eq!((c.destiny, counted(&c), c.leads.len()), (true, names(&[("Hextech Alternator", 1)]), 0));
        let dead = build(0.0, true);
        let c = Combo::new(&scene(&pack, &styles, 1, &wod, Some(&dead)), true).unwrap();
        assert_eq!((c.destiny, c.items[0].id, c.destiny_ids), (true, 4646, vec![4646]), "dead: as before");
    }

    #[test]
    fn only_the_start_is_the_start() {
        let (pack, b) = (sample_pack(), build(0.0, false));
        let one = start(&scene(&pack, &starting(&[1042, 1042, 2003]), 1, &[1003], Some(&b)), &[]).unwrap();
        let mut styles = two_starts();
        let two = start(&scene(&pack, &styles, 1, &[1003], Some(&b)), &[]).unwrap();
        styles.items.extend([(4645, "Shadowflame".to_string()), (1058, "Needlessly Large Rod".to_string())]);
        styles.item_gold.extend([(4645, 3200), (1058, 1200)]);
        styles.parts.insert(1058, vec![4645]);
        styles.champions.get_mut(&1).unwrap().wod = vec![4645];
        let wod = [WEAPON_OF_DESTINY];
        let destiny = start(&scene(&pack, &styles, 1, &wod, Some(&b)), &[]).unwrap();
        assert_eq!(
            (one.rows.len(), two.rows.len(), destiny.destiny),
            (0, 2, true),
            "one set, two rows, Destiny's part"
        );
        assert!(one.is_start() && two.is_start() && destiny.is_start());
        // The fight's tracker, the dead one and the pick's are never the Start.
        let s = scene(&pack, &styles, 1, &[1001], Some(&b));
        for (c, what) in [
            (Combo::new(&s, false), "fight"),
            (Combo::new(&s, true), "dead"),
            (Combo::at_pick(&s, true), "pick"),
        ] {
            assert!(!c.expect(what).is_start(), "{what}");
        }
    }

    #[test]
    fn on_the_shipped_list_every_destiny_start_is_a_named_part_starting_gold_buys_or_the_usual_start() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let (styles, _) = StylePack::from_json(include_str!("../../../data/styles.json")).unwrap();
        let b = build(0.0, false);
        let wod = [WEAPON_OF_DESTINY];
        let (mut destined, mut usual) = (0, 0);
        for &champion in styles.champions.keys() {
            let on = scene(&pack, &styles, champion, &wod, Some(&b));
            let candidates = on.destiny_items();
            if candidates.is_empty() {
                continue;
            }
            let picked = start(&on, &[]);
            let not = start(&scene(&pack, &styles, champion, &[], Some(&b)), &[]);
            // Each candidate's part, once, in the candidates' order; one with none stays off.
            let mut parts: Vec<i64> = Vec::new();
            for item in candidates.iter().map(|c| c.item.id) {
                let Some(set) = crate::start::destiny_set(&styles, item) else { continue };
                let part = set.items[0];
                assert!(styles.parts[&part].contains(&item));
                assert!(styles.item_gold[&part] <= crate::start::START_GOLD);
                assert!(crate::builds::named(&styles, part));
                // The costliest part starting gold buys, named or not: a part left unnamed would
                // make the start a cheaper one.
                let costliest = styles
                    .parts
                    .iter()
                    .filter(|(_, into)| into.contains(&item))
                    .filter_map(|(part, _)| styles.item_gold.get(part))
                    .filter(|gold| **gold <= crate::start::START_GOLD)
                    .max();
                assert_eq!(costliest, Some(&styles.item_gold[&part]), "champion {champion}");
                if !parts.contains(&part) {
                    parts.push(part);
                }
            }
            if parts.is_empty() {
                assert_eq!(picked, not, "champion {champion}: no part fits, the usual start");
                usual += 1;
            } else {
                let c = picked.expect("a Destiny start");
                assert_eq!((c.destiny, ids(&c.items)), (true, parts), "champion {champion}");
                destined += 1;
            }
        }
        // On 16.24's list: 162 Destiny starts and none usual; a later list may move these, never to
        // no Destiny start at all.
        assert!(destined > 0, "{destined} Destiny starts, {usual} usual");
    }
}
