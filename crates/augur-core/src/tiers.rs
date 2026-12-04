//! AramHex stats turned into tier letters. Raw win rates never leave this module.
//!
//! For each champion and each rarity, an augment's win rate is compared with the median win rate
//! of that champion's augments of the same rarity. The gap, in percentage points, picks the letter.

use crate::aramhex::HeroAugments;
use crate::pack::{Augment, Rarity, Tier};
use std::collections::BTreeMap;

/// Below this many games a stat isn't used (casual band falls back to all players; all players
/// gives "few games").
pub const MIN_GAMES: u64 = 100;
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

/// One tier string per champion in `total`: one char per augment, in `augments` order.
/// `casual` is used where it has at least `MIN_GAMES`; otherwise `total` is.
pub fn compute(augments: &[Augment], total: &HeroAugments, casual: &HeroAugments) -> BTreeMap<i64, String> {
    let mut out = BTreeMap::new();
    for (&champion, stats) in total {
        let casual_stats = casual.get(&champion);
        let mut fixed: Vec<Option<Tier>> = vec![None; augments.len()];
        let mut win_rate = vec![0.0f64; augments.len()];
        for (i, a) in augments.iter().enumerate() {
            match stats.get(&a.id) {
                None => fixed[i] = Some(Tier::NoData),
                Some(t) if t.low_sample || t.games < MIN_GAMES => fixed[i] = Some(Tier::FewGames),
                Some(t) => {
                    let s =
                        casual_stats.and_then(|c| c.get(&a.id)).filter(|c| c.games >= MIN_GAMES).unwrap_or(t);
                    win_rate[i] = s.win_rate * 100.0;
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
        let tiers: String = augments
            .iter()
            .enumerate()
            .map(|(i, a)| {
                fixed[i].unwrap_or_else(|| letter(win_rate[i] - centre[rarity_index(a.rarity)])).to_char()
            })
            .collect();
        out.insert(champion, tiers);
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
        assert_eq!(tiers[&1], "BACSDB");
    }

    #[test]
    fn marks_few_games_and_missing_stats() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.5)), (2, stat(2999, 0.9))]);
        assert_eq!(compute(&augs, &total, &HashMap::new())[&1], "B?-");
    }

    #[test]
    fn under_a_hundred_games_is_few_games_even_without_the_low_sample_flag() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver)];
        let thin = Stat { games: 99, wins: 90, win_rate: 0.9, low_sample: false };
        let total = table(1, &[(1, stat(5000, 0.5)), (2, thin)]);
        assert_eq!(compute(&augs, &total, &HashMap::new())[&1], "B?");
    }

    #[test]
    fn a_casual_row_of_exactly_a_hundred_games_is_used() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.50)), (2, stat(5000, 0.50)), (3, stat(5000, 0.50))]);
        let casual = table(1, &[(3, Stat { games: MIN_GAMES, wins: 55, win_rate: 0.55, low_sample: true })]);
        assert_eq!(compute(&augs, &total, &casual)[&1], "BBS");
    }

    #[test]
    fn an_even_number_of_augments_takes_the_middle_two_for_the_median() {
        // Silver win rates 50, 52, 48, 54: the median is 51, so the deltas are -1, +1, -3, +3.
        let augs: Vec<Augment> = (1..=4).map(|id| aug(id, Rarity::Silver)).collect();
        let total = table(
            1,
            &[(1, stat(5000, 0.50)), (2, stat(5000, 0.52)), (3, stat(5000, 0.48)), (4, stat(5000, 0.54))],
        );
        assert_eq!(compute(&augs, &total, &HashMap::new())[&1], "BBCA");
    }

    #[test]
    fn prefers_the_casual_band_when_it_has_enough_games() {
        let augs = vec![aug(1, Rarity::Silver), aug(2, Rarity::Silver), aug(3, Rarity::Silver)];
        let total = table(1, &[(1, stat(5000, 0.50)), (2, stat(5000, 0.50)), (3, stat(5000, 0.50))]);
        // Casual says augment 3 is +5 points; augment 2's casual row is too small to use.
        let casual = table(1, &[(1, stat(4000, 0.50)), (2, stat(99, 0.90)), (3, stat(4000, 0.55))]);
        assert_eq!(compute(&augs, &total, &casual)[&1], "BBS");
    }
}
