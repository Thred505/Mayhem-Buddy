//! AramHex's spell-pair stats turned into each champion's best summoner-spell pairs in Mayhem.
//!
//! A pair counts once it has enough games. Its win rate is pulled toward the champion's average in
//! proportion to how few games it has, so a thin pair can't lead on luck. Pairs rank by that, ties
//! going to more games, and the pack keeps the top three with their own win rates.

use crate::aramhex::{HeroSpells, Stat};
use crate::pack::{MAX_SPELL_PAIRS, PairRate};
use std::collections::{BTreeMap, HashMap};

/// The fewest games a pair needs, both key orders added together. AramHex flags pairs under 3,000
/// games `low_sample`; the floor is the same number, counted on the merged games rather than on the
/// flags, so a file without the flag can't let a thinner pair in.
pub const MIN_GAMES: u64 = 3000;
/// The pull toward the champion's average: a pair counts as if it had also played this many games
/// at that average, so a pair at the floor lands halfway between its own rate and the average.
pub const PULL: f64 = 3000.0;

/// One pair's games and wins, both orders of its key added together.
#[derive(Clone, Copy)]
struct Tally {
    games: u64,
    wins: u64,
}

/// Champion id -> its best pairs, best first: at most `MAX_SPELL_PAIRS`, never empty. With no pair
/// that counts, the most-played pair alone. A champion without a usable pair is left out.
pub fn rank(stats: &HeroSpells) -> BTreeMap<i64, Vec<PairRate>> {
    stats.iter().filter_map(|(&champion, pairs)| Some((champion, best(pairs)?))).collect()
}

fn best(pairs: &HashMap<String, Stat>) -> Option<Vec<PairRate>> {
    let mut tallies: BTreeMap<[i64; 2], Tally> = BTreeMap::new();
    for (key, s) in pairs {
        let Some(spells) = pair_key(key) else { continue };
        if s.games == 0 || s.wins > s.games {
            continue;
        }
        let t = tallies.entry(spells).or_insert(Tally { games: 0, wins: 0 });
        t.games = t.games.saturating_add(s.games);
        t.wins = t.wins.saturating_add(s.wins);
    }
    let games = tallies.values().map(|t| t.games).fold(0, u64::saturating_add);
    let wins = tallies.values().map(|t| t.wins).fold(0, u64::saturating_add);
    if games == 0 {
        return None;
    }
    let average = wins as f64 / games as f64;
    let pulled = |t: &Tally| (t.wins as f64 + PULL * average) / (t.games as f64 + PULL);
    let rate = |(spells, t): (&[i64; 2], &Tally)| PairRate { spells: *spells, rate: basis_points(t) };
    let mut counted: Vec<(&[i64; 2], &Tally)> =
        tallies.iter().filter(|(_, t)| t.games >= MIN_GAMES).collect();
    if counted.is_empty() {
        // Nothing counts: the most-played pair, the lower ids on a tie (`max_by_key` keeps the
        // last of equals, and the ids run downward here).
        return tallies.iter().rev().max_by_key(|(_, t)| t.games).map(|most| vec![rate(most)]);
    }
    // A stable sort: equal rates and games keep the ids' order.
    counted.sort_by(|a, b| pulled(b.1).total_cmp(&pulled(a.1)).then(b.1.games.cmp(&a.1.games)));
    Some(counted.into_iter().take(MAX_SPELL_PAIRS).map(rate).collect())
}

/// A pair's own win rate in basis points (5088 = 50.88 %).
fn basis_points(t: &Tally) -> u16 {
    (t.wins as f64 * 10_000.0 / t.games as f64).round() as u16
}

/// "4+32", in either order, is [4, 32]. Anything else, or a spell paired with itself, is no pair.
fn pair_key(key: &str) -> Option<[i64; 2]> {
    let (a, b) = key.split_once('+')?;
    let (a, b): (i64, i64) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    (a > 0 && b > 0 && a != b).then_some([a.min(b), a.max(b)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One champion's pairs as (key, games, wins); `low_sample` under 3,000 games, as AramHex sets it.
    fn champion(rows: &[(&str, u64, u64)]) -> HeroSpells {
        let pairs = rows
            .iter()
            .map(|&(key, games, wins)| {
                let win_rate = wins as f64 / games.max(1) as f64;
                (key.to_string(), Stat { games, wins, win_rate, low_sample: games < 3000 })
            })
            .collect();
        HashMap::from([(1, pairs)])
    }

    fn top(rows: &[(&str, u64, u64)]) -> Vec<([i64; 2], u16)> {
        rank(&champion(rows)).remove(&1).unwrap_or_default().iter().map(|p| (p.spells, p.rate)).collect()
    }

    #[test]
    fn annie_on_16_23_gets_ghost_clarity_and_mark() {
        // AramHex's casual band, seq 24: the five pairs with 3,000+ games and some thin ones.
        let annie = [
            ("4+32", 278_416, 139_069),
            ("4+6", 72_126, 36_701),
            ("4+7", 7_333, 3_416),
            ("4+13", 3_999, 2_050),
            ("4+21", 3_584, 1_785),
            ("4+14", 2_737, 1_311),
            ("6+13", 31, 20),
            ("1+13", 4, 3),
        ];
        // Clarity's 51.3 % over 3,999 games is pulled under Ghost's 50.9 % over 72,126.
        assert_eq!(top(&annie), vec![([4, 6], 5088), ([4, 13], 5126), ([4, 32], 4995)]);
    }

    #[test]
    fn a_thin_pair_needs_a_real_lead_to_top_the_list() {
        let rows = |clarity_wins| {
            [("4+32", 200_000, 100_000), ("4+6", 50_000, 25_500), ("4+13", 3_000, clarity_wins)]
        };
        // 51.6 % over 3,000 games: pulled to about 50.9 %, under Ghost's 51.0 % over 50,000.
        assert_eq!(top(&rows(1_548))[0], ([4, 6], 5100));
        // 54.0 % over 3,000 games: still about 52.1 % after the pull, so it leads.
        assert_eq!(top(&rows(1_620))[0], ([4, 13], 5400));
    }

    #[test]
    fn the_floor_keeps_a_pair_out_whatever_the_flag_says() {
        let mut stats = champion(&[("4+32", 10_000, 5_000), ("4+6", 2_999, 2_000), ("4+7", 5_000, 3_000)]);
        let pairs = stats.get_mut(&1).unwrap();
        pairs.get_mut("4+6").unwrap().low_sample = false; // under the floor without the flag
        pairs.get_mut("4+7").unwrap().low_sample = true; // flagged, but the games count is what decides
        let spells: Vec<[i64; 2]> = rank(&stats)[&1].iter().map(|p| p.spells).collect();
        assert_eq!(spells, vec![[4, 7], [4, 32]], "4+7 leads on rate; 4+6 is under the floor");
    }

    #[test]
    fn equal_rates_go_to_more_games_then_lower_ids() {
        // Every pair at the champion's 50 %, so the pull leaves them level.
        let rows =
            [("6+32", 4_000, 2_000), ("4+32", 10_000, 5_000), ("4+6", 20_000, 10_000), ("4+7", 4_000, 2_000)];
        let spells: Vec<[i64; 2]> = top(&rows).into_iter().map(|(s, _)| s).collect();
        assert_eq!(spells, vec![[4, 6], [4, 32], [4, 7]]);
    }

    #[test]
    fn fewer_than_three_that_count_show_alone() {
        let rows = [("4+32", 50_000, 26_000), ("4+6", 9_000, 4_400), ("4+7", 2_000, 1_200)];
        assert_eq!(top(&rows), vec![([4, 32], 5200), ([4, 6], 4889)]);
    }

    #[test]
    fn with_none_that_count_the_most_played_pair_shows() {
        assert_eq!(top(&[("4+32", 2_500, 1_200), ("4+6", 900, 600)]), vec![([4, 32], 4800)]);
        assert_eq!(top(&[("6+32", 900, 450), ("4+6", 900, 600)]), vec![([4, 6], 6667)], "lower ids on a tie");
    }

    #[test]
    fn a_pair_is_the_same_pair_in_either_order() {
        // One row of 6,000 games, not two.
        assert_eq!(top(&[("32+4", 5_000, 2_600), ("4+32", 1_000, 500)]), vec![([4, 32], 5167)]);
    }

    #[test]
    fn huge_game_counts_do_not_overflow() {
        let half = 1u64 << 63;
        let rows = [("4+32", half, half), ("32+4", half, half), ("4+6", half, half / 2)];
        let ranked = top(&rows);
        assert!(!ranked.is_empty());
        assert!(ranked.iter().all(|&(_, rate)| rate <= 10_000), "{ranked:?}");
    }

    #[test]
    fn thin_halves_that_add_up_to_the_floor_count() {
        // Each order is flagged low_sample on its own; together they have 4,000 games.
        let rows = [("4+32", 2_000, 1_100), ("32+4", 2_000, 1_000), ("4+6", 10_000, 5_000)];
        let ranked: Vec<[i64; 2]> = top(&rows).into_iter().map(|(s, _)| s).collect();
        assert!(ranked.contains(&[4, 32]), "{ranked:?}");
    }

    #[test]
    fn rows_that_are_not_pairs_are_skipped() {
        let rows = [
            ("4", 9_000, 4_500),
            ("4+x", 9_000, 4_500),
            ("4+4", 9_000, 4_500),
            ("0+4", 9_000, 4_500),
            ("4+6", 0, 0),
            ("4+7", 9_000, 9_001),
        ];
        assert!(rank(&champion(&rows)).is_empty(), "a champion with no usable pair is left out");
        let mut good = rows.to_vec();
        good.push(("4+32", 9_000, 4_500));
        assert_eq!(top(&good), vec![([4, 32], 5000)]);
    }
}
