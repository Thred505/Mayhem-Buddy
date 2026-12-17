//! AramHex stats turned into tier letters, and the win rate each letter came from.
//!
//! For each champion and each rarity, an augment's win rate is compared with the median win rate
//! of that champion's augments of the same rarity. The gap, in percentage points, picks the letter.
//! A cell with fewer games than AramHex's floor can get one from `THIN_GAMES` up, when its rarity
//! has `THIN_MIN_FULL` full cells: from its total-file rate pulled toward the median, with no number.

use crate::aramhex::HeroAugments;
use crate::pack::{Augment, Rarity, Tier};
use std::collections::BTreeMap;

/// Below this many games a stat isn't used: the casual band falls back to all players, and all
/// players gives "few games". AramHex's own floor (`Stat::low_sample`, 3,000 games) comes first;
/// `THIN_GAMES` grades a low-sample cell anyway.
pub const MIN_GAMES: u64 = 100;
/// A cell AramHex flags low sample can still get a letter from this many games (`THIN_MIN_FULL`),
/// its rate pulled toward the champion's median (`PRIOR_GAMES`, `THIN_LEAN`). It keeps rate 0: the
/// card shows no number.
pub const THIN_GAMES: u64 = 1_000;
/// How hard a thin cell's rate is pulled: the pull counts as this many games. On 16.24 the gaps to
/// the median spread 2.65 to 3.1 points once sampling noise is taken out, which gives 260 to 355 (a
/// quarter over the spread squared).
pub const PRIOR_GAMES: f64 = 350.0;
/// Where the pull points, in points from the median: thin cells are the rarely taken picks, and on
/// 16.24 they sat 1.6 to 2.1 points under it.
pub const THIN_LEAN: f64 = -1.5;
/// A thin cell is graded only when its champion has this many full cells of its rarity: a median of
/// a few, mostly the popular picks, sits high.
pub const THIN_MIN_FULL: usize = 10;
// `median` panics on an empty slice; this keeps at least one full cell under the thin median.
const _: () = assert!(THIN_MIN_FULL > 0);
/// Cutoffs in percentage points from the median. On 16.22 they give S 9 %, A 18 %, B 46 %, C 19 %,
/// D 8.5 %.
pub const S_AT: f64 = 3.5;
pub const A_AT: f64 = 1.5;

pub fn letter(delta: f64) -> Tier {
    if delta >= S_AT {
        Tier::S
    } else if delta >= A_AT {
        Tier::A
    } else if delta > -A_AT {
        Tier::B
    } else if delta > -S_AT {
        Tier::C
    } else {
        Tier::D
    }
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 }
}

fn rarity_index(r: Rarity) -> usize {
    match r {
        Rarity::Silver => 0,
        Rarity::Gold => 1,
        Rarity::Prismatic => 2,
    }
}

/// Per champion, in `augments` order: one tier char per augment, and the win rate each letter
/// came from in basis points (5420 = 54.2 %), 0 where there's no letter or where it came from
/// fewer games (`THIN_GAMES`).
#[derive(Debug, Default, PartialEq)]
pub struct Table {
    pub tiers: BTreeMap<i64, String>,
    pub rates: BTreeMap<i64, Vec<u16>>,
}

/// One tier string and one rate row per champion in `total`: one entry per augment, in `augments`
/// order. For a full cell `casual` is used where it has at least `MIN_GAMES`, otherwise `total`; a
/// thin cell uses `total`.
pub fn compute(augments: &[Augment], total: &HeroAugments, casual: &HeroAugments) -> Table {
    let mut out = Table::default();
    for (&champion, stats) in total {
        let casual_stats = casual.get(&champion);
        let mut fixed: Vec<Option<Tier>> = vec![None; augments.len()];
        let mut win_rate = vec![0.0f64; augments.len()];
        // Each cell's total-file rate, for the thin letters, and each thin cell's games.
        let mut total_rate = vec![0.0f64; augments.len()];
        let mut thin_games: Vec<Option<f64>> = vec![None; augments.len()];
        for (i, a) in augments.iter().enumerate() {
            match stats.get(&a.id) {
                None => fixed[i] = Some(Tier::NoData),
                Some(t) if t.low_sample || t.games < MIN_GAMES => {
                    fixed[i] = Some(Tier::FewGames);
                    // Graded below, once the medians are known; the same test of a sound row as
                    // `aramhex::check_rates`.
                    if t.low_sample
                        && t.games >= THIN_GAMES
                        && t.wins <= t.games
                        && (0.0..=1.0).contains(&t.win_rate)
                    {
                        thin_games[i] = Some(t.games as f64);
                        total_rate[i] = t.win_rate * 100.0;
                    }
                }
                Some(t) => {
                    let s =
                        casual_stats.and_then(|c| c.get(&a.id)).filter(|c| c.games >= MIN_GAMES).unwrap_or(t);
                    win_rate[i] = s.win_rate * 100.0;
                    total_rate[i] = t.win_rate * 100.0;
                }
            }
        }
        let mut centre = [0.0f64; 3];
        for r in [Rarity::Silver, Rarity::Gold, Rarity::Prismatic] {
            let mut group: Vec<f64> = (0..augments.len())
                .filter(|&i| augments[i].rarity == r && fixed[i].is_none())
                .map(|i| win_rate[i])
                .collect();
            if !group.is_empty() {
                centre[rarity_index(r)] = median(&mut group);
            }
        }
        // Thin cells: their total-file rate pulled toward `THIN_LEAN` under the median of the full
        // cells' total-file rates, then compared with that median. The full letters' median is
        // untouched.
        for r in [Rarity::Silver, Rarity::Gold, Rarity::Prismatic] {
            let thin: Vec<(usize, f64)> = (0..augments.len())
                .filter(|&i| augments[i].rarity == r)
                .filter_map(|i| thin_games[i].map(|games| (i, games)))
                .collect();
            if thin.is_empty() {
                continue;
            }
            let mut full: Vec<f64> = (0..augments.len())
                .filter(|&i| augments[i].rarity == r && fixed[i].is_none())
                .map(|i| total_rate[i])
                .collect();
            if full.len() < THIN_MIN_FULL {
                continue;
            }
            let m = median(&mut full);
            for (i, games) in thin {
                let shrunk = (games * total_rate[i] + PRIOR_GAMES * (m + THIN_LEAN)) / (games + PRIOR_GAMES);
                fixed[i] = Some(letter(shrunk - m));
            }
        }
        let tiers: String = augments
            .iter()
            .enumerate()
            .map(|(i, a)| {
                fixed[i].unwrap_or_else(|| letter(win_rate[i] - centre[rarity_index(a.rarity)])).to_char()
            })
            .collect();
        let rates: Vec<u16> = (0..augments.len())
            .map(|i| {
                if fixed[i].is_some() { 0 } else { (win_rate[i] * 100.0).round().clamp(0.0, 10_000.0) as u16 }
            })
            .collect();
        out.tiers.insert(champion, tiers);
        out.rates.insert(champion, rates);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aramhex::Stat;
    use std::collections::HashMap;

    fn aug(id: i64, rarity: Rarity) -> Augment {
        Augment { id, name: format!("A{id}"), rarity, tags: vec![] }
    }

    fn stat(games: u64, win_rate: f64) -> Stat {
        Stat { games, wins: (games as f64 * win_rate) as u64, win_rate, low_sample: games < 3000 }
    }

    fn table(champion: i64, rows: &[(i64, Stat)]) -> HeroAugments {
        HashMap::from([(champion, rows.iter().copied().collect())])
    }

    /// Ten full Silver cells, ids 1–10, 5,000 games each, median 50 %: D C C B B B B A A S.
    fn ten_full() -> Vec<(i64, Stat)> {
        [0.46, 0.47, 0.48, 0.49, 0.50, 0.50, 0.51, 0.52, 0.53, 0.545]
            .into_iter()
            .zip(1..)
            .map(|(wr, id)| (id, stat(5000, wr)))
            .collect()
    }

    fn silver(n: i64) -> Vec<Augment> {
        (1..=n).map(|id| aug(id, Rarity::Silver)).collect()
    }

    #[test]
    fn a_thin_cell_with_enough_games_gets_a_letter_pulled_toward_the_median_and_no_number() {
        // 12–15 are under AramHex's 3,000 (low sample); 11 has no stats. The pull is toward 1.5
        // points under the 50 % median (`THIN_LEAN`), 350 games' worth (`PRIOR_GAMES`).
        let thin =
            [(12, stat(1000, 0.55)), (13, stat(1000, 0.54)), (14, stat(999, 0.60)), (15, stat(1000, 0.40))];
        let rows: Vec<(i64, Stat)> = ten_full().into_iter().chain(thin).collect();
        let t = compute(&silver(15), &table(1, &rows), &HashMap::new());
        // 12: (550 + 350 × 0.485) / 1350 = 53.3 %, +3.3: A (toward the median itself it would be
        // +3.7, S). 13: 52.6 %, +2.6: A (its raw +4 would be S). 14: 999 games, under the floor:
        // few games. 15: 42.2 %, −7.8: D.
        assert_eq!(t.tiers[&1], "DCCBBBBAAS-AA?D");
        // No number behind a thin letter; the full cells keep theirs.
        assert_eq!(
            t.rates[&1],
            vec![4600, 4700, 4800, 4900, 5000, 5000, 5100, 5200, 5300, 5450, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn thin_cells_never_move_the_median_or_the_full_letters() {
        let without = compute(&silver(13), &table(1, &ten_full()), &HashMap::new());
        // Three high thin cells: counted in the median they would lift it to 51, turning 4 (49 %) C
        // and 8 (52 %) B.
        let high = [(11, stat(2000, 0.65)), (12, stat(2000, 0.70)), (13, stat(2000, 0.75))];
        let rows: Vec<(i64, Stat)> = ten_full().into_iter().chain(high).collect();
        let with = compute(&silver(13), &table(1, &rows), &HashMap::new());
        assert_eq!(&with.tiers[&1][..10], &without.tiers[&1][..10]);
        assert_eq!(&with.tiers[&1][10..], "SSS");
    }

    #[test]
    fn other_thin_cells_never_move_a_thin_letter() {
        // 17 is 51.5 % over 1,000 games: (515 + 350 × 0.485) / 1350 = 50.7 %, +0.7 against the full
        // cells' 50: B. Six thin cells at 30 % would pull the median to 48 if they counted (+2.2, A).
        let x = (17, stat(1000, 0.515));
        let alone: Vec<(i64, Stat)> = ten_full().into_iter().chain([x]).collect();
        let crowd: Vec<(i64, Stat)> =
            ten_full().into_iter().chain((11..=16).map(|id| (id, stat(1000, 0.30)))).chain([x]).collect();
        let augs = silver(17);
        assert_eq!(&compute(&augs, &table(1, &alone), &HashMap::new()).tiers[&1][10..], "------B");
        assert_eq!(&compute(&augs, &table(1, &crowd), &HashMap::new()).tiers[&1][10..], "DDDDDDB");
    }

    #[test]
    fn a_thin_cell_is_measured_on_the_total_file_against_its_median() {
        // Casual has every full cell 2 points up: their letters stay; the casual-built median is
        // 52, the total-file one 50. 11 is 53 % in the total file: (530 + 350 × 0.485) / 1350 =
        // 51.8 %, +1.8: A against 50 (against 52, +0.4: B). Its casual row (60 %) is never used:
        // that would make it S.
        let rows: Vec<(i64, Stat)> = ten_full().into_iter().chain([(11, stat(1000, 0.53))]).collect();
        let casual: Vec<(i64, Stat)> = ten_full()
            .into_iter()
            .map(|(id, s)| (id, stat(4000, s.win_rate + 0.02)))
            .chain([(11, stat(400, 0.60))])
            .collect();
        let t = compute(&silver(11), &table(1, &rows), &table(1, &casual));
        assert_eq!(t.tiers[&1], "DCCBBBBAASA");
    }

    #[test]
    fn a_thin_cell_needs_ten_full_cells_of_its_rarity() {
        let thin = (11, stat(1000, 0.56));
        let ten: Vec<(i64, Stat)> = ten_full().into_iter().chain([thin]).collect();
        assert_eq!(&compute(&silver(11), &table(1, &ten), &HashMap::new()).tiers[&1][10..], "S");
        // Nine full cells (median still 50): few games.
        let nine: Vec<(i64, Stat)> =
            ten_full().into_iter().filter(|(id, _)| *id != 10).chain([thin]).collect();
        assert_eq!(&compute(&silver(11), &table(1, &nine), &HashMap::new()).tiers[&1][9..], "-?");
        // A rarity with no full cell at all: few games.
        let augs: Vec<Augment> = silver(10).into_iter().chain([aug(11, Rarity::Gold)]).collect();
        assert_eq!(&compute(&augs, &table(1, &ten), &HashMap::new()).tiers[&1][10..], "?");
    }

    #[test]
    fn a_thin_cell_with_bad_stats_stays_few_games() {
        let more_wins = Stat { games: 1500, wins: 1600, win_rate: 0.5, low_sample: true };
        let past_one = Stat { games: 1500, wins: 750, win_rate: 1.07, low_sample: true };
        let rows: Vec<(i64, Stat)> =
            ten_full().into_iter().chain([(11, more_wins), (12, past_one)]).collect();
        assert_eq!(&compute(&silver(12), &table(1, &rows), &HashMap::new()).tiers[&1][10..], "??");
    }

    #[test]
    fn letters_follow_the_cutoffs() {
        assert_eq!(letter(3.5), Tier::S);
        assert_eq!(letter(1.5), Tier::A);
        assert_eq!(letter(1.49), Tier::B);
        assert_eq!(letter(-1.49), Tier::B);
        assert_eq!(letter(-1.5), Tier::C);
        assert_eq!(letter(-3.49), Tier::C);
        assert_eq!(letter(-3.5), Tier::D);
    }

    #[test]
    fn compares_with_the_median_of_the_same_rarity() {
        // Silver median is 50 %: deltas 0, +2, -3, +4.5, -4. The gold augment is alone, so it is B.
        let augs: Vec<Augment> =
            (1..=5).map(|id| aug(id, Rarity::Silver)).chain([aug(6, Rarity::Gold)]).collect();
        let total = table(
            1,
            &[
                (1, stat(5000, 0.50)),
                (2, stat(5000, 0.52)),
                (3, stat(5000, 0.47)),
                (4, stat(5000, 0.545)),
                (5, stat(5000, 0.46)),
                (6, stat(5000, 0.60)),
            ],
        );
        let tiers = compute(&augs, &total, &HashMap::new());
        assert_eq!(tiers.tiers[&1], "BACSDB");
    }

    #[test]
    fn marks_few_games_and_missing_stats() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.5)), (2, stat(2999, 0.9))]);
        let t = compute(&augs, &total, &HashMap::new());
        assert_eq!(t.tiers[&1], "B?-");
        assert_eq!(t.rates[&1], vec![5000, 0, 0]);
    }

    #[test]
    fn under_a_hundred_games_is_few_games_even_without_the_low_sample_flag() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver)];
        let thin = Stat { games: 99, wins: 90, win_rate: 0.9, low_sample: false };
        let total = table(1, &[(1, stat(5000, 0.5)), (2, thin)]);
        assert_eq!(compute(&augs, &total, &HashMap::new()).tiers[&1], "B?");
    }

    #[test]
    fn a_casual_row_of_exactly_a_hundred_games_is_used() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.50)), (2, stat(5000, 0.50)), (3, stat(5000, 0.50))]);
        let casual = table(1, &[(3, Stat { games: MIN_GAMES, wins: 55, win_rate: 0.55, low_sample: true })]);
        assert_eq!(compute(&augs, &total, &casual).tiers[&1], "BBS");
    }

    #[test]
    fn an_even_number_of_augments_takes_the_middle_two_for_the_median() {
        // Silver win rates 50, 52, 48, 54: the median is 51, so the deltas are -1, +1, -3, +3.
        let augs: Vec<Augment> = (1..=4).map(|id| aug(id, Rarity::Silver)).collect();
        let total = table(
            1,
            &[(1, stat(5000, 0.50)), (2, stat(5000, 0.52)), (3, stat(5000, 0.48)), (4, stat(5000, 0.54))],
        );
        assert_eq!(compute(&augs, &total, &HashMap::new()).tiers[&1], "BBCA");
    }

    #[test]
    fn prefers_the_casual_band_when_it_has_enough_games() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.50)), (2, stat(5000, 0.50)), (3, stat(5000, 0.50))]);
        // Casual says augment 3 is +5 points; augment 2's casual row is too small to use.
        let casual = table(1, &[(1, stat(4000, 0.50)), (2, stat(99, 0.90)), (3, stat(4000, 0.55))]);
        assert_eq!(compute(&augs, &total, &casual).tiers[&1], "BBS");
    }

    #[test]
    fn keeps_the_rate_each_letter_came_from_in_basis_points() {
        let augs = vec![
            aug(1, Rarity::Silver),
            aug(2, Rarity::Silver),
            aug(3, Rarity::Silver),
            aug(4, Rarity::Silver),
        ];
        let total = table(
            1,
            &[(1, stat(5000, 0.50)), (2, stat(5000, 0.5125)), (3, stat(5000, 0.47)), (4, stat(2999, 0.9))],
        );
        // Casual has enough games for augment 3, so its letter and its number both come from casual.
        let casual = table(1, &[(3, stat(4000, 0.5555)), (2, stat(99, 0.90))]);
        let t = compute(&augs, &total, &casual);
        assert_eq!(t.tiers[&1], "BBS?");
        assert_eq!(
            t.rates[&1],
            vec![5000, 5125, 5555, 0],
            "few games has no number; 2's casual row is too small"
        );
    }
}
