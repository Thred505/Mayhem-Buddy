//! Item paths: a champion's measured ways to build its first three finished items, and the items
//! bought 4th, each with how much more its games win than the champion's games on average (its
//! lift). From ARAMKit; AramHex's core builds stand in for a champion ARAMKit has none for. The
//! games they're chosen by never leave this module: the list keeps ids and lifts only.

use crate::builds::{self, Archetype, SlotScope};
use crate::items::{Items, base_id};
use augur_core::styles::{FourthItem, ItemPath};
use std::cmp::Reverse;

/// A path needs this many games.
pub const MIN_PATH_GAMES: u64 = 1_000;
/// A 4th item needs this many games in slot 4…
pub const MIN_FOURTH_GAMES: u64 = 1_000;
/// …and this share of the champion's slot-4 buys. Without it, off-build items with a few good
/// games come out on top (Spirit Visage on Jinx).
pub const MIN_FOURTH_SHARE: f64 = 0.02;
/// The most paths kept per champion.
pub const MAX_PATHS: usize = 10;
/// The most 4th items kept per champion.
pub const MAX_FOURTH: usize = 8;

/// One measured 3-item build before it's chosen: its items in buying order, its games and its
/// win rate (a fraction: 0.508 is 50.8 %).
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    pub items: Vec<i64>,
    pub games: u64,
    pub win_rate: f64,
}

/// One item bought 4th: its games there, its share of the champion's slot-4 buys and its win
/// rate, both fractions.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    pub id: i64,
    pub games: u64,
    pub share: f64,
    pub win_rate: f64,
}

/// `win_rate` against `average` (both fractions) in tenths of a percentage point, rounded half
/// away from zero: 0.508 against 0.474 is 34 (+3.4). `None` when it isn't a number or doesn't fit.
pub fn lift(win_rate: f64, average: f64) -> Option<i16> {
    let tenths = ((win_rate - average) * 1000.0).round();
    let fits = tenths.is_finite() && (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&tenths);
    fits.then_some(tenths as i16)
}

/// A champion's paths from its measured builds: those with `MIN_PATH_GAMES` or more whose three
/// items, as base ids, are three different finished items the Abyss sells (no boots). The same
/// three items in another order are one path: the one with more games, the first of equals. Best
/// lift first; ties go to more games, then to the lower ids. At most `MAX_PATHS`.
pub fn choose_paths(rows: &[Measured], average: f64, items: &Items) -> Vec<ItemPath> {
    let mut kept: Vec<(ItemPath, u64)> = Vec::new();
    for row in rows.iter().filter(|r| r.games >= MIN_PATH_GAMES) {
        let ids: Vec<i64> = row.items.iter().map(|id| base_id(*id)).collect();
        let [a, b, c] = ids[..] else { continue };
        if a == b || b == c || a == c || !ids.iter().all(|id| items.finished(*id)) {
            continue;
        }
        let Some(lift) = lift(row.win_rate, average) else { continue };
        let path = ItemPath { items: [a, b, c], lift };
        match kept.iter_mut().find(|(k, _)| builds::same_items(&k.items, &path.items)) {
            Some(k) if row.games > k.1 => *k = (path, row.games),
            Some(_) => {}
            None => kept.push((path, row.games)),
        }
    }
    kept.sort_by_key(|(p, games)| (Reverse(p.lift), Reverse(*games), p.items));
    kept.into_iter().take(MAX_PATHS).map(|(p, _)| p).collect()
}

/// A champion's 4th items from its slot-4 rows: `MIN_FOURTH_GAMES` and `MIN_FOURTH_SHARE` or more,
/// a finished item the Abyss sells (no boots), by base id; an Abyss copy and its base item are
/// one, the row with more games. Sorted as paths. At most `MAX_FOURTH`.
pub fn choose_fourth(rows: &[Slot], average: f64, items: &Items) -> Vec<FourthItem> {
    let mut kept: Vec<(FourthItem, u64)> = Vec::new();
    for row in rows.iter().filter(|r| r.games >= MIN_FOURTH_GAMES && r.share >= MIN_FOURTH_SHARE) {
        let id = base_id(row.id);
        if !items.finished(id) {
            continue;
        }
        let Some(lift) = lift(row.win_rate, average) else { continue };
        let item = FourthItem { id, lift };
        match kept.iter_mut().find(|(k, _)| k.id == id) {
            Some(k) if row.games > k.1 => *k = (item, row.games),
            Some(_) => {}
            None => kept.push((item, row.games)),
        }
    }
    kept.sort_by_key(|(f, games)| (Reverse(f.lift), Reverse(*games), f.id));
    kept.into_iter().take(MAX_FOURTH).map(|(f, _)| f).collect()
}

/// ARAMKit's paths: every profile (an item set) of the champion's archetypes, in the order its
/// most-played route bought it. A profile without a win rate is left out.
pub fn aramkit_paths(archetypes: &[Archetype], average: f64, items: &Items) -> Vec<ItemPath> {
    let rows: Vec<Measured> = archetypes
        .iter()
        .flat_map(|a| &a.profiles)
        .filter_map(|p| {
            let order: Vec<i64> = match builds::most_played(&p.routes) {
                Some(r) => r.purchase_order.iter().map(|x| x.id).collect(),
                None => p.item_set.iter().map(|x| x.id).collect(),
            };
            Some(Measured { items: order, games: p.sample_count, win_rate: p.win_rate? })
        })
        .collect();
    choose_paths(&rows, average, items)
}

/// ARAMKit's 4th items: slot 4 of the champion's item stats. Its `pickRate` is the item's share of
/// all the champion's slot-4 buys. A row without a win rate is left out.
pub fn aramkit_fourth(slots: &SlotScope, average: f64, items: &Items) -> Vec<FourthItem> {
    let rows: Vec<Slot> = slots
        .slots
        .get("4")
        .into_iter()
        .flatten()
        .filter_map(|x| {
            Some(Slot { id: x.id, games: x.sample_count, share: x.pick_rate, win_rate: x.win_rate? })
        })
        .collect();
    choose_fourth(&rows, average, items)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Items on the Abyss with their 16.23 gold: Infinity Edge 3031, Yun Tal 3032, Runaan's 3085,
    /// The Collector 6676, Lord Dominik's 3036, Mortal Reminder 3033, Kraken Slayer 6672, Hubris
    /// only as its Abyss copy 126697; B. F. Sword 1038 (a part), and Berserker's 3006 and
    /// Gluttonous Greaves 3008 (boots).
    pub(crate) fn items() -> Items {
        let entry = |id: i64, gold: u32, boots: bool| {
            let tags = if boots { r#""Boots""# } else { r#""Damage""# };
            format!(
                r#""{id}": {{"name": "Item {id}", "maps": {{"12": true}},
                    "gold": {{"purchasable": true, "total": {gold}}}, "tags": [{tags}]}}"#
            )
        };
        let list = [
            entry(3031, 3500, false),
            entry(3032, 3000, false),
            entry(3085, 2650, false),
            entry(6676, 3000, false),
            entry(3036, 3300, false),
            entry(3033, 3000, false),
            entry(6672, 3000, false),
            entry(126697, 2950, false),
            entry(1038, 1300, false),
            entry(3006, 1100, true),
            entry(3008, 1100, true),
        ];
        Items::parse(&format!(r#"{{"data": {{{}}}}}"#, list.join(","))).unwrap()
    }

    fn row(items: &[i64], games: u64, win_rate: f64) -> Measured {
        Measured { items: items.to_vec(), games, win_rate }
    }

    fn path(items: [i64; 3], lift: i16) -> ItemPath {
        ItemPath { items, lift }
    }

    #[test]
    fn a_lift_is_tenths_of_a_point_rounded() {
        assert_eq!(lift(0.508, 0.474), Some(34), "Jinx's Yun Tal path: +3.4");
        assert_eq!(lift(0.4597, 0.474), Some(-14), "-1.43 points");
        assert_eq!(lift(0.5346, 0.5), Some(35), "3.46 points round up");
        assert_eq!(lift(0.4654, 0.5), Some(-35), "and down below zero");
        assert_eq!(lift(0.5, 0.5), Some(0));
        assert_eq!(lift(f64::NAN, 0.5), None);
        assert_eq!(lift(40.0, 0.0), None, "40,000 tenths don't fit");
    }

    #[test]
    fn a_path_needs_a_thousand_games_and_three_different_finished_items_without_boots() {
        let rows = [
            row(&[3032, 3085, 3031], 387_096, 0.508),
            row(&[6676, 3085, 3031], 999, 0.60),
            row(&[3032, 3006, 3031], 50_000, 0.52),
            row(&[3032, 1038, 3031], 50_000, 0.52),
            row(&[3032, 9999, 3031], 50_000, 0.52),
            row(&[3032, 3031], 50_000, 0.52),
            row(&[3032, 3031, 3031], 50_000, 0.52),
            row(&[3032, 3085, 3031, 6676], 50_000, 0.52),
        ];
        assert_eq!(choose_paths(&rows, 0.474, &items()), vec![path([3032, 3085, 3031], 34)]);
    }

    #[test]
    fn an_abyss_copy_is_its_base_item_and_one_set_of_items_is_one_path() {
        let rows = [
            row(&[3032, 126697, 3031], 20_000, 0.50),
            row(&[6697, 3032, 3031], 30_000, 0.49),
            row(&[6676, 3085, 3031], 9_000, 0.52),
            row(&[3085, 6676, 3031], 9_000, 0.53),
        ];
        assert_eq!(
            choose_paths(&rows, 0.474, &items()),
            vec![path([6676, 3085, 3031], 46), path([6697, 3032, 3031], 16)],
            "the order with more games wins, the first of equals"
        );
    }

    #[test]
    fn paths_go_best_lift_first_then_most_games_then_lower_ids_and_at_most_ten() {
        let sets = [
            [3031, 3032, 3085],
            [3031, 3032, 6676],
            [3031, 3032, 3036],
            [3031, 3032, 3033],
            [3031, 3032, 6672],
            [3031, 3085, 6676],
            [3031, 3085, 3036],
            [3031, 3085, 3033],
            [3031, 3085, 6672],
            [3031, 6676, 3036],
            [3031, 6676, 3033],
            [3031, 6676, 6672],
        ];
        let rates = [0.50, 0.51, 0.51, 0.51, 0.49, 0.48, 0.47, 0.46, 0.45, 0.44, 0.43, 0.52];
        let games = [5000, 7000, 7000, 6000, 5000, 5000, 5000, 5000, 5000, 5000, 5000, 5000];
        let rows: Vec<Measured> = (0..12).map(|i| row(&sets[i], games[i], rates[i])).collect();
        let chosen = choose_paths(&rows, 0.474, &items());
        assert_eq!(chosen.len(), MAX_PATHS);
        assert_eq!(
            chosen[..5],
            [
                path([3031, 6676, 6672], 46),
                path([3031, 3032, 3036], 36),
                path([3031, 3032, 6676], 36),
                path([3031, 3032, 3033], 36),
                path([3031, 3032, 3085], 26),
            ],
            "+3.6 three times: 7,000 games before 6,000, then the lower ids"
        );
        assert_eq!(chosen[9], path([3031, 3085, 6672], -24), "the two worst are left out");
    }

    #[test]
    fn a_fourth_item_needs_a_thousand_games_and_two_percent_of_slot_four() {
        let slot = |id, games, share, win_rate| Slot { id, games, share, win_rate };
        let rows = [
            slot(3031, 1_049_020, 0.2232, 0.4932),
            slot(3036, 916_642, 0.1951, 0.4829),
            slot(3008, 300_000, 0.10, 0.5180),
            slot(1038, 200_000, 0.05, 0.50),
            slot(3033, 92_000, 0.0199, 0.55),
            slot(6676, 999, 0.03, 0.55),
            slot(126697, 120_000, 0.025, 0.49),
            slot(6697, 20_000, 0.021, 0.60),
            slot(6672, 400_000, 0.08, 0.4829),
        ];
        assert_eq!(
            choose_fourth(&rows, 0.474, &items()),
            vec![
                FourthItem { id: 3031, lift: 19 },
                FourthItem { id: 6697, lift: 16 },
                FourthItem { id: 3036, lift: 9 },
                FourthItem { id: 6672, lift: 9 },
            ],
            "no boots (Gluttonous Greaves +4.4), no part, the floors, a copy as its base with its \
             own games, and Lord Dominik's before Kraken Slayer on games"
        );
        let many: Vec<Slot> = (0..10).map(|_| slot(3031, 5000, 0.03, 0.5)).collect();
        assert_eq!(choose_fourth(&many, 0.474, &items()).len(), 1, "one item once");
    }
}
