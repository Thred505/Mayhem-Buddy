//! Weapon of Destiny's first item, from AramHex's `hero_augment_items.json`: for each champion,
//! the finished items its Weapon of Destiny holders built first, with games. The list keeps item
//! ids only; the games go to `target/wod-items.md`, which is never committed.

use crate::items::base_id;
use augur_core::pack::DataPack;
use augur_core::styles::{StylePack, WEAPON_OF_DESTINY};
use serde::Deserialize;
use std::cmp::Reverse;
use std::collections::BTreeMap;

/// An item counts only with this many games as the Weapon of Destiny item.
pub const MIN_WOD_GAMES: u64 = 1_000;
/// The most items the list keeps per champion.
pub const MAX_WOD: usize = 3;

/// An item champions built first with Weapon of Destiny, and in how many games.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The base id: an Abyss copy counts under it.
    pub item: i64,
    /// Games its holders built it first in; a copy's games are added to its base item's.
    pub games: u64,
    /// Wins of those games, a copy's added; none when a row didn't say.
    pub wins: Option<u64>,
}

/// A win rate in basis points (5286 = 52.86 %), rounded to the nearest; `None` without games or with
/// more wins than games.
pub fn rate_bp(wins: u64, games: u64) -> Option<u16> {
    (games > 0 && wins <= games).then(|| ((wins * 10_000 + games / 2) / games) as u16)
}

/// Champion id -> its Weapon of Destiny items with `MIN_WOD_GAMES` or more that AramHex doesn't
/// mark low sample, most games first and ties by id. Champions with none are left out. The
/// `MIN_WOD_GAMES` floor applies to each AramHex row, before a copy's games join its base item's.
pub fn read(json: &str) -> Result<BTreeMap<i64, Vec<Row>>, String> {
    #[derive(Deserialize)]
    struct Augment {
        #[serde(default)]
        items: Vec<Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        item: String,
        #[serde(default)]
        games: u64,
        #[serde(default)]
        wins: Option<u64>,
        #[serde(default)]
        low_sample: bool,
    }
    let all: BTreeMap<i64, BTreeMap<i64, Augment>> =
        serde_json::from_str(json).map_err(|e| format!("AramHex hero_augment_items.json: {e}"))?;
    let mut out = BTreeMap::new();
    for (champion, mut augments) in all {
        let Some(wod) = augments.remove(&WEAPON_OF_DESTINY) else { continue };
        let mut rows: Vec<Row> = Vec::new();
        for raw in wod.items.iter().filter(|r| !r.low_sample && r.games >= MIN_WOD_GAMES) {
            let Ok(id) = raw.item.parse::<i64>() else { continue };
            let item = base_id(id);
            // AramHex names an Abyss-only item by its copy; both rows are the one item.
            match rows.iter_mut().find(|r| r.item == item) {
                Some(r) => {
                    r.games += raw.games;
                    r.wins = r.wins.zip(raw.wins).map(|(a, b)| a + b);
                }
                None => rows.push(Row { item, games: raw.games, wins: raw.wins }),
            }
        }
        rows.sort_by_key(|r| (Reverse(r.games), r.item));
        if !rows.is_empty() {
            out.insert(champion, rows);
        }
    }
    Ok(out)
}

/// `target/wod-items.md`: every champion's Weapon of Destiny items with their games, which ones the
/// list left out, and AramMeta's pick: its share and whether it shows with AramHex's rate, or why it was
/// left out.
pub fn report(
    pack: &DataPack,
    rows: &BTreeMap<i64, Vec<Row>>,
    styles: &StylePack,
    picks: &crate::arammeta::Picks,
) -> String {
    let kept = |id: i64| styles.champions.get(&id).map_or(&[][..], |c| c.wod.as_slice());
    let with = pack.champions.iter().filter(|c| !kept(c.id).is_empty()).count();
    let mut out = vec![
        "# Weapon of Destiny first items".to_string(),
        String::new(),
        format!(
            "AramHex hero_augment_items.json: items with {MIN_WOD_GAMES} games or more, most played first. \
             The list keeps up to {MAX_WOD} finished items the Abyss sells; the first is the card's line."
        ),
        format!("{with} of {} champions have one.", pack.champions.len()),
        String::new(),
    ];
    for c in &pack.champions {
        let items: Vec<String> = rows
            .get(&c.id)
            .into_iter()
            .flatten()
            .map(|r| {
                let name = styles.items.get(&r.item).cloned().unwrap_or_else(|| r.item.to_string());
                let left = if kept(c.id).contains(&r.item) { "" } else { " (left out)" };
                format!("{name} {}{left}", r.games)
            })
            .collect();
        let items = if items.is_empty() { "none".to_string() } else { items.join(", ") };
        let name = |id: i64| styles.items.get(&id).cloned().unwrap_or_else(|| id.to_string());
        let meta = match picks.by_champion.get(&c.id) {
            _ if picks.carried.contains(&c.id) => "; AramMeta: left out (carried over)".to_string(),
            None => String::new(),
            Some(p) => {
                // As shipped: every rate there is AramHex's.
                let shown =
                    styles.champions.get(&c.id).and_then(|d| d.destiny.iter().find(|e| e.id == p.item));
                let share = p.pick * 100.0;
                match shown {
                    _ if p.pick < crate::arammeta::MIN_BEST_PICK => {
                        format!("; AramMeta: {} left out ({share:.1} %, under the floor)", name(p.item))
                    }
                    None => format!("; AramMeta: {} left out (not sold)", name(p.item)),
                    Some(e) => {
                        let rate = if e.rate.is_some() { "rate from AramHex" } else { "no rate" };
                        format!("; AramMeta: {} ({share:.1} %, {rate})", name(p.item))
                    }
                }
            }
        };
        out.push(format!("- {}: {items}{meta}", c.name));
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    // Cut down from AramHex's 16.23 file, with made-up rows for the edge cases: Annie (1) as it
    // is; Ashe (22) whose AP item has more games though AramHex lists it second; Kayle (10) with
    // a low-sample row, a row of 999 games, a tie at 2,000 and Sword of Blossoming Dawn under both
    // its id and its Abyss copy's; Viego (234) with no rows; and 99, which has no Weapon of
    // Destiny entry at all.
    const FILE: &str = r#"{
      "1": {"3081": {"baseline": {"games": 850258, "wins": 424733}, "total": 56508, "source": "stats",
            "items": [{"item": "4646", "games": 10994, "wins": 5820, "style": "不拆", "low_sample": false},
                      {"item": "4645", "games": 9294, "wins": 4800, "style": "不拆", "low_sample": false}]}},
      "22": {"3081": {"items": [{"item": "3153", "games": 38425, "style": "AD", "low_sample": false},
                                {"item": "4005", "games": 70505, "style": "AP", "low_sample": false}]}},
      "10": {"3081": {"items": [{"item": "3146", "games": 90000, "low_sample": true},
                                {"item": "3302", "games": 2000},
                                {"item": "3115", "games": 999},
                                {"item": "3087", "games": 2000},
                                {"item": "4011", "games": 1500},
                                {"item": "124011", "games": 1200}]}},
      "234": {"3081": {"note": "not enough sample", "items": []}},
      "99": {"1001": {"items": [{"item": "3089", "games": 5000}]}}
    }"#;

    fn ids(rows: &[Row]) -> Vec<(i64, u64)> {
        rows.iter().map(|r| (r.item, r.games)).collect()
    }

    #[test]
    fn keeps_the_items_with_enough_games_most_played_first() {
        let wod = read(FILE).unwrap();
        assert_eq!(ids(&wod[&1]), vec![(4646, 10994), (4645, 9294)]);
        assert_eq!(ids(&wod[&22]), vec![(4005, 70505), (3153, 38425)], "by games, not the file's order");
        assert_eq!(
            ids(&wod[&10]),
            vec![(4011, 2700), (3087, 2000), (3302, 2000)],
            "no low-sample row or one under 1,000 games; the copy adds to its item; a tie goes by id"
        );
        assert!(!wod.contains_key(&234) && !wod.contains_key(&99), "no rows, no entry");
        assert_eq!(wod.len(), 3);
    }

    #[test]
    fn the_report_lists_each_champions_items_with_games_and_what_was_left_out() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 24, "augments": [],
                "champions": [{"id": 1, "name": "Annie", "alias": "Annie"}, {"id": 10, "name": "Kayle", "alias": "Kayle"},
                              {"id": 234, "name": "Viego", "alias": "Viego"}],
                "tiers": {}}"#,
        )
        .unwrap();
        let mut styles = StylePack::from_json(r#"{"schema": 1, "version": 1}"#).unwrap().0;
        let annie = r#"{"damage": "ap", "wod": [4646, 4645]}"#;
        styles.champions.insert(1, serde_json::from_str(annie).unwrap());
        styles.items = BTreeMap::from([(4645, "Shadowflame".into()), (4646, "Stormsurge".into())]);
        let mut rows = read(FILE).unwrap();
        rows.get_mut(&10).unwrap().truncate(1);
        let report = report(&pack, &rows, &styles, &crate::arammeta::Picks::default());
        for want in [
            "# Weapon of Destiny first items",
            "1 of 3 champions have one.",
            "- Annie: Stormsurge 10994, Shadowflame 9294",
            "- Kayle: 4011 2700 (left out)",
            "- Viego: none",
        ] {
            assert!(report.contains(want), "{want:?} in\n{report}");
        }
    }

    #[test]
    fn the_report_names_whether_a_shown_pick_has_a_rate() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.24", "aramhex_seq": 27, "augments": [],
                "champions": [{"id": 1, "name": "Annie", "alias": "Annie"}, {"id": 10, "name": "Kayle", "alias": "Kayle"},
                              {"id": 22, "name": "Ashe", "alias": "Ashe"}, {"id": 99, "name": "Lux", "alias": "Lux"},
                              {"id": 234, "name": "Viego", "alias": "Viego"}],
                "tiers": {}}"#,
        )
        .unwrap();
        let mut styles = StylePack::from_json(r#"{"schema": 1, "version": 1}"#).unwrap().0;
        let annie = r#"{"damage": "ap", "wod": [4646, 4645], "destiny": [[4646, 5294, true, true]]}"#;
        let kayle = r#"{"damage": "ad", "wod": [3087], "destiny": [[3087, null, true, false], [3302, null, false, true]]}"#;
        styles.champions.insert(1, serde_json::from_str(annie).unwrap());
        styles.champions.insert(10, serde_json::from_str(kayle).unwrap());
        styles.items = BTreeMap::from([
            (3087, "Statikk Shiv".into()),
            (3302, "Terminus".into()),
            (4646, "Stormsurge".into()),
        ]);
        let pick = |item, pick| crate::arammeta::Pick { item, pick };
        let picks = crate::arammeta::Picks {
            by_champion: BTreeMap::from([
                (1, pick(4646, 0.55)),
                (10, pick(3302, 0.3)),
                (22, pick(3153, 0.5)),
                (234, pick(4646, 0.1)),
            ]),
            carried: [99].into(),
            unread: 0,
        };
        let report = report(&pack, &read(FILE).unwrap(), &styles, &picks);
        for want in [
            "; AramMeta: Stormsurge (55.0 %, rate from AramHex)",
            "; AramMeta: Terminus (30.0 %, no rate)",
            "- Ashe: 4005 70505 (left out), 3153 38425 (left out); AramMeta: 3153 left out (not sold)",
            "- Lux: none; AramMeta: left out (carried over)",
            "- Viego: none; AramMeta: Stormsurge left out (10.0 %, under the floor)",
        ] {
            assert!(report.contains(want), "{want:?} in\n{report}");
        }
        assert_eq!(report.matches("no rate)").count(), 1, "only Kayle's pick ships without one:\n{report}");
    }

    #[test]
    fn a_file_of_another_shape_is_an_error() {
        assert!(read("[]").unwrap_err().contains("hero_augment_items.json"));
        assert!(read(r#"{"1": {"3081": {"items": [{"games": 5}]}}}"#).is_err(), "a row without its item");
    }

    #[test]
    fn a_transformed_destiny_item_joins_the_item_you_buy() {
        let file = r#"{"13": {"3081": {"items": [{"item": "3040", "games": 2000},
                                              {"item": "3003", "games": 1500},
                                              {"item": "773040", "games": 1000}]}}}"#;
        assert_eq!(ids(&read(file).unwrap()[&13]), vec![(3003, 4500)]);
    }

    #[test]
    fn a_row_keeps_its_wins_and_a_copy_adds_its_wins_too() {
        let file = r#"{"13": {"3081": {"items": [{"item": "3040", "games": 2000, "wins": 1100},
                                              {"item": "3003", "games": 1500, "wins": 750}]}}}"#;
        let rows = &read(file).unwrap()[&13];
        assert_eq!((rows[0].item, rows[0].games, rows[0].wins), (3003, 3500, Some(1850)));
        assert_eq!(rate_bp(1850, 3500), Some(5286));
        let one_without = r#"{"13": {"3081": {"items": [{"item": "3003", "games": 2000, "wins": 1100},
                                                     {"item": "773003", "games": 1500}]}}}"#;
        assert_eq!(read(one_without).unwrap()[&13][0].wins, None, "a row without wins: no rate, never 0 %");
    }

    #[test]
    fn a_rate_needs_games_and_no_more_wins_than_games() {
        assert_eq!((rate_bp(0, 0), rate_bp(5, 4), rate_bp(1, 3)), (None, None, Some(3333)));
        assert_eq!((rate_bp(1, 1), rate_bp(2, 3)), (Some(10000), Some(6667)), "rounds to the nearest");
    }
}
