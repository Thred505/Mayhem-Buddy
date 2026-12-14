//! AramHex's champion stats turned into each champion's own Mayhem win rate, for the bench in
//! champion select. A champion counts with as many games as a spell pair needs
//! (`spell_pairs::MIN_GAMES`) and without AramHex's `low_sample` flag; any other has no number.

use crate::aramhex::Heroes;
use std::collections::BTreeMap;

/// The fewest games a champion needs for a number: the spell pairs' floor.
pub const MIN_GAMES: u64 = crate::spell_pairs::MIN_GAMES;

/// Champion id -> its own win rate in basis points (5003 = 50.03 %). A champion under the floor,
/// flagged `low_sample`, or with more wins than games is left out.
pub fn rates(stats: &Heroes) -> BTreeMap<i64, u16> {
    stats
        .iter()
        .filter(|(_, s)| s.games >= MIN_GAMES && !s.low_sample && s.wins <= s.games)
        .map(|(&id, s)| (id, (s.wins as f64 * 10_000.0 / s.games as f64).round() as u16))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aramhex::Stat;
    use std::collections::HashMap;

    fn stat(games: u64, wins: u64, low_sample: bool) -> Stat {
        Stat { games, wins, win_rate: wins as f64 / games.max(1) as f64, low_sample }
    }

    #[test]
    fn a_champion_with_enough_games_gets_its_own_win_rate_in_basis_points() {
        // AramHex's casual band: Annie 185,632 wins in 371,075 games, Kayle 650,822 in 1,155,063.
        let stats =
            HashMap::from([(1, stat(371_075, 185_632, false)), (10, stat(1_155_063, 650_822, false))]);
        assert_eq!(rates(&stats), BTreeMap::from([(1, 5003), (10, 5635)]));
    }

    #[test]
    fn under_the_floor_flagged_or_odd_counts_mean_no_number() {
        let stats = HashMap::from([
            (1, stat(2_999, 1_600, false)),
            (2, stat(3_000, 1_500, false)),
            (3, stat(50_000, 25_000, true)),
            (4, stat(0, 0, false)),
            (5, stat(5_000, 5_001, false)),
        ]);
        assert_eq!(rates(&stats), BTreeMap::from([(2, 5000)]), "only the champion on the floor counts");
        assert_eq!(MIN_GAMES, 3000, "the spell pairs' floor");
    }
}
