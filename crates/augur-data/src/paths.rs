//! Item paths: a champion's measured ways to build its first three finished items, and the items
//! bought 4th, each with how much more its games win than the champion's games on average (its
//! lift). From ARAMKit; AramHex's core builds stand in for a champion ARAMKit has none for. The
//! games they're chosen by never leave this module: the list keeps ids and lifts only.

use crate::builds::{self, Archetype, SlotScope};
use crate::items::{Items, base_id};
use augur_core::pack::DataPack;
use augur_core::styles::{ChampionData, FourthItem, ItemPath, StylePack};
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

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
    /// Its items as the source gives them, in buying order where it has one (an ARAMKit item set
    /// without a route keeps the set's order); `choose_paths` takes their base ids.
    pub items: Vec<i64>,
    /// How many games used this build.
    pub games: u64,
    /// The share of those games won, a fraction.
    pub win_rate: f64,
}

/// One item bought 4th: its games there, its share of the champion's slot-4 buys and its win
/// rate, both fractions.
#[derive(Clone, Debug, PartialEq)]
pub struct Slot {
    /// The item, as the source gives it (`choose_fourth` takes its base id).
    pub id: i64,
    /// How many games bought it 4th.
    pub games: u64,
    /// Its share of the champion's slot-4 buys, a fraction.
    pub share: f64,
    /// The share of those games won, a fraction.
    pub win_rate: f64,
}

/// `win_rate` against `average` (both fractions) in tenths of a percentage point, rounded half
/// away from zero: 0.508 against 0.474 is 34 (+3.4). `None` when it isn't a number or doesn't fit.
pub fn lift(win_rate: f64, average: f64) -> Option<i16> {
    // Both inputs are decimal fractions, so their float difference lands just off an exact half;
    // snap it to a fine grid first so halves round away from zero.
    let tenths = (((win_rate - average) * 1000.0 * 1e6).round() / 1e6).round();
    let fits = tenths.is_finite() && (f64::from(i16::MIN)..=f64::from(i16::MAX)).contains(&tenths);
    fits.then_some(tenths as i16)
}

/// A champion's paths from its measured builds: those with `MIN_PATH_GAMES` or more whose three
/// items, as `base_id`s (a copy or a transformed item is the one you buy), are three different finished
/// items the Abyss sells (no boots). The same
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

/// AramHex's per-champion games and win rate, the average its core builds are measured against.
pub const AVERAGES_FILE: &str = "equipment_recommendation_heroes.json";
/// The most the averages file may be; it is about 17 KiB.
pub const AVERAGES_MAX_BYTES: u64 = 256 * 1024;

/// AramHex's `core_builds.json` as measured rows: champion id -> each core build's items in
/// buying order, games and win rate. A row without a win rate or with an odd item id is left out.
pub fn aramhex_rows(core_builds_json: &str) -> Result<BTreeMap<i64, Vec<Measured>>, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        games: u64,
        #[serde(default)]
        items: Vec<String>,
        #[serde(default)]
        win: Option<f64>,
    }
    let all: BTreeMap<i64, Vec<Raw>> =
        serde_json::from_str(core_builds_json).map_err(|e| format!("AramHex core_builds.json: {e}"))?;
    let measured = |r: Raw| -> Option<Measured> {
        let items = r.items.iter().map(|i| i.parse().ok()).collect::<Option<Vec<i64>>>()?;
        Some(Measured { items, games: r.games, win_rate: r.win? })
    };
    Ok(all.into_iter().map(|(c, rows)| (c, rows.into_iter().filter_map(measured).collect())).collect())
}

/// AramHex's champion averages (`AVERAGES_FILE`): champion id -> win rate, a fraction. A champion
/// AramHex marks low sample is left out.
pub fn aramhex_averages(json: &str) -> Result<BTreeMap<i64, f64>, String> {
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        win_rate: Option<f64>,
        #[serde(default)]
        low_sample: bool,
    }
    let all: BTreeMap<i64, Raw> =
        serde_json::from_str(json).map_err(|e| format!("AramHex {AVERAGES_FILE}: {e}"))?;
    Ok(all.into_iter().filter(|(_, r)| !r.low_sample).filter_map(|(c, r)| Some((c, r.win_rate?))).collect())
}

/// AramHex's paths: each champion's core builds chosen as ARAMKit's are (`choose_paths`), against
/// AramHex's own average. Champions with none, or without an average, are left out.
pub fn aramhex_paths(
    rows: &BTreeMap<i64, Vec<Measured>>,
    averages: &BTreeMap<i64, f64>,
    items: &Items,
) -> BTreeMap<i64, Vec<ItemPath>> {
    rows.iter()
        .filter_map(|(c, rows)| {
            let paths = choose_paths(rows, *averages.get(c)?, items);
            (!paths.is_empty()).then_some((*c, paths))
        })
        .collect()
}

/// How many of AramHex's most-played core builds the cross-check reads.
const CROSS_CHECK_BUILDS: usize = 3;

/// ARAMKit's best path shares fewer than two items (by base id) with each of AramHex's
/// `CROSS_CHECK_BUILDS` most-played core builds. No AramHex build: nothing to disagree with.
pub fn disagrees(best: &ItemPath, aramhex: &[Measured]) -> bool {
    let mut by_games: Vec<&Measured> = aramhex.iter().collect();
    by_games.sort_by_key(|r| Reverse(r.games)); // stable: ties keep AramHex's order
    let shared =
        |r: &Measured| r.items.iter().map(|i| base_id(*i)).filter(|i| best.items.contains(i)).count();
    !by_games.is_empty() && by_games.iter().take(CROSS_CHECK_BUILDS).all(|r| shared(r) < 2)
}

/// What `target/item-paths.md` holds, and the build's one line about it.
pub struct Report {
    pub text: String,
    pub line: String,
}

/// `target/item-paths.md` (never committed): the champions with builds but fewer than two paths,
/// the champions whose best ARAMKit path ARAMKit and AramHex disagree on (`disagrees`, a log
/// only), and every champion's paths and 4th items with their lifts. `fallback` names the
/// champions whose paths are AramHex's. The cross-check reads `aramkit`, the digest's paths before
/// the list drops a path with an item the Abyss no longer sells, so on a digest older than the
/// patch's items it can name a best path the list doesn't hold.
pub fn report(
    pack: &DataPack,
    styles: &StylePack,
    aramkit: &BTreeMap<i64, Vec<ItemPath>>,
    aramhex: &BTreeMap<i64, Vec<Measured>>,
    fallback: &BTreeSet<i64>,
) -> Report {
    let item = |id: &i64| styles.items.get(id).cloned().unwrap_or_else(|| format!("item {id}"));
    let points = |lift: i16| format!("{:+.1}", f64::from(lift) / 10.0);
    let shown = |p: &ItemPath| {
        format!("{} {}", p.items.iter().map(item).collect::<Vec<_>>().join(" > "), points(p.lift))
    };
    let name = |id: i64| {
        pack.champions
            .iter()
            .find(|c| c.id == id)
            .map_or_else(|| format!("champion {id}"), |c| c.name.clone())
    };
    let with_builds: Vec<(i64, &ChampionData)> =
        styles.champions.iter().filter(|(_, c)| !c.builds.is_empty()).map(|(id, c)| (*id, c)).collect();
    let few: Vec<String> = with_builds
        .iter()
        .filter(|(_, c)| c.paths.len() < 2)
        .map(|(id, c)| {
            let from = if fallback.contains(id) { "AramHex" } else { "ARAMKit" };
            let measured = |rows: Option<&Vec<Measured>>| rows.map_or(0, |r| r.len());
            format!(
                "- {}: {} path(s) from {from}; ARAMKit had {} with {MIN_PATH_GAMES} games or more, \
                 AramHex {} core build(s)",
                name(*id),
                c.paths.len(),
                aramkit.get(id).map_or(0, Vec::len),
                measured(aramhex.get(id))
            )
        })
        .collect();
    let split: Vec<String> = aramkit
        .iter()
        .filter_map(|(id, paths)| {
            let rows = aramhex.get(id)?;
            let best = paths.first().filter(|best| disagrees(best, rows))?;
            let mut theirs: Vec<&Measured> = rows.iter().collect();
            theirs.sort_by_key(|r| Reverse(r.games));
            let theirs: Vec<String> = theirs
                .iter()
                .take(CROSS_CHECK_BUILDS)
                .map(|r| r.items.iter().map(|i| item(&base_id(*i))).collect::<Vec<_>>().join(" > "))
                .collect();
            Some(format!("- {}: ARAMKit {}; AramHex {}", name(*id), shown(best), theirs.join(" / ")))
        })
        .collect();
    let none = |lines: &[String]| if lines.is_empty() { vec!["None.".to_string()] } else { lines.to_vec() };
    let two = with_builds.len() - few.len();
    let mut out = vec![
        "# Item paths".to_string(),
        String::new(),
        format!(
            "Paths: ARAMKit's item sets with {MIN_PATH_GAMES} games or more (its filtered scope), as base \
             ids, three finished items without boots, best lift first, at most {MAX_PATHS}; AramHex's \
             core builds for a champion ARAMKit has none for. 4th items: ARAMKit's slot 4 with \
             {MIN_FOURTH_GAMES} games and {}% of the slot's buys, at most {MAX_FOURTH}. A lift is the \
             win rate against the champion's average, in points.",
            MIN_FOURTH_SHARE * 100.0
        ),
        format!(
            "{two} of {} champions with builds have two or more paths; {} {} AramHex's.",
            with_builds.len(),
            fallback.len(),
            agree(fallback.len(), "takes", "take")
        ),
        String::new(),
        "## Fewer than two paths".to_string(),
        String::new(),
    ];
    out.extend(none(&few));
    out.extend([
        String::new(),
        "## ARAMKit and AramHex disagree".to_string(),
        String::new(),
        format!(
            "ARAMKit's best path shares fewer than two items with each of AramHex's \
             {CROSS_CHECK_BUILDS} most-played core builds. A log only: the list keeps ARAMKit's."
        ),
        String::new(),
    ]);
    out.extend(none(&split));
    out.extend([String::new(), "## Every champion".to_string(), String::new()]);
    for (id, c) in &styles.champions {
        if c.paths.is_empty() && c.fourth.is_empty() {
            continue;
        }
        let from = if fallback.contains(id) { "AramHex" } else { "ARAMKit" };
        let paths: Vec<String> = c.paths.iter().map(shown).collect();
        let fourth: Vec<String> =
            c.fourth.iter().map(|f| format!("{} {}", item(&f.id), points(f.lift))).collect();
        let fourth = if fourth.is_empty() { "none".to_string() } else { fourth.join(", ") };
        out.push(format!("- {} ({from}): {}; 4th: {fourth}", name(*id), paths.join("; ")));
    }
    let with_fourth = styles.champions.values().filter(|c| !c.fourth.is_empty()).count();
    let line = format!(
        "Item paths: {two} of {} champions with builds have two or more, and {with_fourth} {} 4th items; \
         {} {} AramHex's paths; ARAMKit and AramHex disagree on {} best {}. See target/item-paths.md \
         (not committed).",
        with_builds.len(),
        agree(with_fourth, "has", "have"),
        fallback.len(),
        agree(fallback.len(), "takes", "take"),
        split.len(),
        agree(split.len(), "path", "paths")
    );
    Report { text: out.join("\n") + "\n", line }
}

/// `one` when `n` is 1, else `many`: "1 has", "2 have".
fn agree(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 { one } else { many }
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

    /// Jinx's three AramHex core builds and her average on 16.23 (AramHex seq 24), cut down.
    const CORE_BUILDS: &str = r#"{"222": [
        {"games": 5792, "items": ["6676", "3085", "3031"], "ordered": true, "win": 0.5, "wins": 2896},
        {"games": 5460, "items": ["3032", "3085", "3031"], "ordered": true, "win": 0.506043956043956},
        {"games": 1691, "items": ["3032", "3031", "3085"], "ordered": true, "win": 0.4920165582495565},
        {"games": 4000, "items": ["3032", "x", "3031"], "win": 0.6},
        {"games": 4000, "items": ["3032", "3036", "3031"]}],
      "1": []}"#;
    const AVERAGES: &str = r#"{"222": {"games": 1913691, "low_sample": false, "win_rate": 0.467035},
      "1": {"games": 10, "low_sample": true, "win_rate": 0.9}}"#;

    #[test]
    fn aramhex_core_builds_are_paths_against_aramhex_s_own_average() {
        let rows = aramhex_rows(CORE_BUILDS).unwrap();
        assert_eq!(rows[&222].len(), 3, "an odd item id or no win rate: left out");
        assert_eq!(
            rows[&222][1],
            Measured { items: vec![3032, 3085, 3031], games: 5460, win_rate: 0.506043956043956 }
        );
        let averages = aramhex_averages(AVERAGES).unwrap();
        assert_eq!(averages, BTreeMap::from([(222, 0.467035)]), "a low-sample champion has none");
        let paths = aramhex_paths(&rows, &averages, &items());
        assert_eq!(
            paths[&222],
            vec![path([3032, 3085, 3031], 39), path([6676, 3085, 3031], 33)],
            "Yun Tal's path: +3.9 against AramHex's own average; the same three items bought another \
             way are one path"
        );
        assert!(!paths.contains_key(&1), "no core builds, no paths");
        assert!(aramhex_rows("[]").unwrap_err().starts_with("AramHex core_builds.json"));
        assert!(
            aramhex_averages("[]").unwrap_err().starts_with("AramHex equipment_recommendation_heroes.json")
        );
    }

    #[test]
    fn aramkit_and_aramhex_disagree_when_the_best_path_shares_under_two_items_with_each_top_build() {
        let rows = aramhex_rows(CORE_BUILDS).unwrap();
        let jinx = &rows[&222];
        assert!(!disagrees(&path([3032, 3085, 3031], 34), jinx), "the same path");
        assert!(disagrees(&path([3032, 3036, 3033], 20), jinx), "only Yun Tal in common: under two");
        assert!(!disagrees(&path([3032, 3031, 3036], 20), jinx), "two shared with one build is enough");
        assert!(disagrees(&path([6672, 3036, 3033], 20), jinx));
        let fourth_most_played = [
            row(&[3036, 3033, 6672], 900, 0.5),
            row(&[6676, 3085, 3031], 5792, 0.5),
            row(&[3032, 3085, 3031], 5460, 0.5),
            row(&[3032, 3031, 3085], 1691, 0.5),
        ];
        assert!(disagrees(&path([6672, 3036, 3033], 20), &fourth_most_played), "only the top 3 count");
        assert!(!disagrees(&path([6672, 3036, 3033], 20), &[]), "nothing to disagree with");
    }

    #[test]
    fn the_report_names_champions_with_fewer_than_two_paths_and_where_the_sources_disagree() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 24, "augments": [],
                "champions": [{"id": 1, "name": "Annie", "alias": "Annie"},
                              {"id": 12, "name": "Alistar", "alias": "Alistar"},
                              {"id": 222, "name": "Jinx", "alias": "Jinx"}], "tiers": {}}"#,
        )
        .unwrap();
        let styles: StylePack = serde_json::from_str(
            r#"{"schema": 1, "version": 1, "patch": "16.23", "styles": [],
                "champions": {
                  "222": {"damage": "ad", "builds": [{"family": "ad", "items": [3032]}],
                          "paths": [[6672, 3036, 3033, 20], [3032, 3085, 3031, 12]], "fourth": [[3031, 19]]},
                  "1": {"damage": "ap", "builds": [{"family": "ap", "items": [3089]}],
                        "paths": [[6676, 3085, 3031, -3]]},
                  "12": {"damage": "ap"}},
                "items": {"3031": "Infinity Edge", "3032": "Yun Tal Wildarrows", "3033": "Mortal Reminder",
                          "3036": "Lord Dominik's Regards", "3085": "Runaan's Hurricane",
                          "6672": "Kraken Slayer", "6676": "The Collector"}}"#,
        )
        .unwrap();
        let aramkit = BTreeMap::from([(222, styles.champions[&222].paths.clone())]);
        let rows = aramhex_rows(CORE_BUILDS).unwrap();
        let r = report(&pack, &styles, &aramkit, &rows, &BTreeSet::from([1]));
        for want in [
            "1 of 2 champions with builds have two or more paths; 1 takes AramHex's.",
            "- Annie: 1 path(s) from AramHex; ARAMKit had 0 with 1000 games or more, AramHex 0 core build(s)",
            "- Jinx: ARAMKit Kraken Slayer > Lord Dominik's Regards > Mortal Reminder +2.0; AramHex The \
             Collector > Runaan's Hurricane > Infinity Edge / Yun Tal Wildarrows > Runaan's Hurricane > \
             Infinity Edge / Yun Tal Wildarrows > Infinity Edge > Runaan's Hurricane",
            "- Jinx (ARAMKit): Kraken Slayer > Lord Dominik's Regards > Mortal Reminder +2.0; Yun Tal \
             Wildarrows > Runaan's Hurricane > Infinity Edge +1.2; 4th: Infinity Edge +1.9",
            "- Annie (AramHex): The Collector > Runaan's Hurricane > Infinity Edge -0.3; 4th: none",
        ] {
            assert!(r.text.contains(want), "{want}\n{}", r.text);
        }
        assert!(!r.text.contains("Alistar"), "no builds and no paths: not listed");
        assert_eq!(
            r.line,
            "Item paths: 1 of 2 champions with builds have two or more, and 1 has 4th items; 1 takes \
             AramHex's paths; ARAMKit and AramHex disagree on 1 best path. See target/item-paths.md (not \
             committed)."
        );
    }

    #[test]
    fn a_count_word_agrees_with_its_number() {
        assert_eq!([0, 1, 2].map(|n| agree(n, "path", "paths")), ["paths", "path", "paths"]);
    }

    #[test]
    fn a_lift_is_tenths_of_a_point_rounded() {
        assert_eq!(lift(0.508, 0.474), Some(34), "Jinx's Yun Tal path: +3.4");
        assert_eq!(lift(0.4597, 0.474), Some(-14), "-1.43 points");
        assert_eq!(lift(0.5346, 0.5), Some(35), "3.46 points round up");
        assert_eq!(lift(0.4654, 0.5), Some(-35), "and down below zero");
        assert_eq!(lift(0.5, 0.5), Some(0));
        assert_eq!(lift(0.5085, 0.474), Some(35), "an exact half rounds away from zero");
        assert_eq!(lift(0.5005, 0.5), Some(1));
        assert_eq!(lift(0.4875, 0.5), Some(-13));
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
    fn a_path_through_a_transformed_item_is_the_path_through_the_one_you_buy() {
        let mut items = items();
        let staff = crate::items::Item { name: "Archangel's Staff".into(), gold: 2900, ..Default::default() };
        items.by_id.insert(3003, staff);
        let rows = [row(&[3040, 3085, 3031], 20_000, 0.50), row(&[3003, 3085, 3031], 9_000, 0.52)];
        assert_eq!(
            choose_paths(&rows, 0.474, &items),
            vec![path([3003, 3085, 3031], 26)],
            "one path, the busier row"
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
