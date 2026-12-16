//! Goal math. A goal is a stat a play style needs, e.g. the ability haste an Archmage loop needs
//! before two spells come back as fast as you can cast them.

/// A cooldown after ability haste: `base × 100 / (100 + haste)`. Negative haste counts as none.
pub fn cooldown_now(base: f64, haste: f64) -> f64 {
    base * 100.0 / (100.0 + haste.max(0.0))
}

/// The base cooldown at `rank` (1-based) from a list indexed by rank − 1. Rank 0, a spell not yet
/// learned, counts as rank 1; ranks past the end count as the last rank. `None` for an empty list.
pub fn base_at_rank(by_rank: &[f64], rank: u32) -> Option<f64> {
    let last = by_rank.len().checked_sub(1)?;
    Some(by_rank[(rank.max(1) as usize - 1).min(last)])
}

/// The haste a two-spell Archmage loop needs.
///
/// You alternate spells A and B. Each cast refunds `refund` (0.30) of the cast spell's base cooldown
/// to the other one. A spell is "back" when it comes off cooldown within `loop_s` seconds of its
/// last cast. For spell X with base cooldown `bx`, fed by the other spell's `bo`:
///
/// `need = 100 × (bx / (loop_s + refund × bo) − 1)`, floored at 0.
///
/// The target is the larger need of the two, rounded up to a multiple of 5 so it reads cleanly.
pub fn loop_target(base_a: f64, base_b: f64, refund: f64, loop_s: f64) -> f64 {
    let need = |own: f64, other: f64| (100.0 * (own / (loop_s + refund * other) - 1.0)).max(0.0);
    round_up_5(need(base_a, base_b).max(need(base_b, base_a)))
}

/// Archmage's card id: each cast refunds part of another spell's cooldown (`loop_target`).
pub const ARCHMAGE: i64 = 2087;

/// Purist - Caster's card id. CommunityDragon's kiwi data: `Calc_CDR` 0.10, `Haste_Per_AS` 0.65.
pub const PURIST_CASTER: i64 = 2018;

/// The haste an Archmage loop needs when the list has no maths for your champion, as the stat
/// sheet shows it: a rule of thumb for two spells with close base cooldowns. `loop_target` (refund 0.3, `loop_s` 0.75) gives 140
/// for two 6 s cooldowns up to 220 for two of 60 s.
pub const LOOP_FALLBACK: f64 = 220.0;

/// `LOOP_FALLBACK` with Purist - Caster held: the same rule of thumb, as stat-sheet haste with the
/// haste Purist turns attack speed into counted. `loop_target` with Purist's 10 % cooldown
/// reduction folded in gives 115 to 190 for the same cooldowns.
pub const LOOP_FALLBACK_PURIST: f64 = 160.0;

/// What a fallback target leads with, where a hold's ranks lead a champion's own target.
pub const LOOP_TIP: &str = "Two spells, close cooldowns";

/// A hold shows, and its target counts, only when it saves at least this much haste.
pub const HOLD_MIN: f64 = 50.0;

/// The ranks of a two-spell loop that need the least haste, and that haste.
///
/// `a` and `b` are the loop spells' base cooldowns by rank, indexed by rank − 1 (five ranks for Q,
/// W and E, three for R), and every pair of ranks is tried. On a tie, the pair that holds back the
/// fewest rank points wins, so max ranks win every tie they're in; then the pair that holds back
/// one spell, not two; then the one with the higher rank on spell A. A rank whose cooldown isn't
/// above 0 is skipped. Returns `[rank of A, rank of B]` and the target, or `None` with no pair.
pub fn best_ranks(a: &[f64], b: &[f64], refund: f64, loop_s: f64) -> Option<([u32; 2], f64)> {
    let pairs =
        a.iter().enumerate().flat_map(|(i, &x)| b.iter().enumerate().map(move |(j, &y)| (i, j, x, y)));
    pairs
        .filter(|&(_, _, x, y)| x > 0.0 && y > 0.0)
        .map(|(i, j, x, y)| {
            let (back_a, back_b) = (a.len() - 1 - i, b.len() - 1 - j);
            let held = usize::from(back_a > 0) + usize::from(back_b > 0);
            (loop_target(x, y, refund, loop_s), (back_a + back_b, held, back_a), [i as u32 + 1, j as u32 + 1])
        })
        .min_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)))
        .map(|(target, _, ranks)| (ranks, target))
}

/// Up to the next multiple of 5, ignoring float noise (150.000000001 stays 150).
pub fn round_up_5(x: f64) -> f64 {
    ((x - 1e-6) / 5.0).ceil().max(0.0) * 5.0
}

#[cfg(test)]
mod tests {
    use super::*;

    // Max-rank base cooldowns from CommunityDragon (16.23) and the haste players quote.
    #[test]
    fn matches_the_haste_players_quote() {
        // Alistar W + Q, 10 s and 10 s. Players say about 190.
        assert_eq!(loop_target(10.0, 10.0, 0.3, 0.5), 190.0);
        assert_eq!(loop_target(10.0, 10.0, 0.3, 1.0), 150.0);
        // Miss Fortune W + E, 12 s and 14 s. Players say about 200.
        assert_eq!(loop_target(12.0, 14.0, 0.3, 1.0), 205.0);
        // Ezreal Q + W, 4.5 s and 8 s: the slow spell sets the target.
        assert_eq!(loop_target(4.5, 8.0, 0.3, 0.5), 335.0);
        assert_eq!(loop_target(8.0, 4.5, 0.3, 0.5), 335.0);
    }

    #[test]
    fn the_default_loop_time_sits_between_the_quotes() {
        assert_eq!(loop_target(10.0, 10.0, 0.3, 0.75), 170.0);
        assert_eq!(loop_target(12.0, 14.0, 0.3, 0.75), 225.0);
        assert_eq!(loop_target(4.5, 8.0, 0.3, 0.75), 285.0);
    }

    #[test]
    fn short_cooldowns_need_no_haste() {
        assert_eq!(loop_target(0.5, 0.5, 0.3, 0.75), 0.0);
    }

    #[test]
    fn rounding_ignores_float_noise() {
        assert_eq!(round_up_5(150.0), 150.0);
        assert_eq!(round_up_5(150.000_000_1), 150.0);
        assert_eq!(round_up_5(150.01), 155.0);
        assert_eq!(round_up_5(0.0), 0.0);
        assert_eq!(round_up_5(-3.0), 0.0);
    }

    #[test]
    fn cooldown_shrinks_with_haste() {
        assert_eq!(cooldown_now(8.0, 0.0), 8.0);
        assert_eq!(cooldown_now(8.0, 100.0), 4.0);
        assert_eq!(cooldown_now(8.0, -20.0), 8.0);
        assert!((cooldown_now(4.5, 85.0) - 2.4324).abs() < 1e-3);
    }

    // Base cooldowns by rank from Data Dragon (16.23), loop_s 0.75, refund 0.3.
    const SWAIN_Q: [f64; 5] = [7.0, 6.0, 5.0, 4.0, 3.0];
    const SWAIN_E: [f64; 5] = [12.0, 11.5, 11.0, 10.5, 10.0];

    #[test]
    fn holding_the_fast_spell_low_feeds_the_slow_one() {
        // Swain Q + E: max ranks need 510; Q at rank 1 refunds more of E and needs 255.
        assert_eq!(loop_target(3.0, 10.0, 0.3, 0.75), 510.0);
        assert_eq!(best_ranks(&SWAIN_Q, &SWAIN_E, 0.3, 0.75), Some(([1, 5], 255.0)));
        // The same pair the other way round.
        assert_eq!(best_ranks(&SWAIN_E, &SWAIN_Q, 0.3, 0.75), Some(([5, 1], 255.0)));
        // Nasus Q + W: 515 maxed, 270 with Q at rank 1.
        let (nasus_q, nasus_w) = ([7.5, 6.5, 5.5, 4.5, 3.5], [15.0, 14.0, 13.0, 12.0, 11.0]);
        assert_eq!(best_ranks(&nasus_q, &nasus_w, 0.3, 0.75), Some(([1, 5], 270.0)));
    }

    #[test]
    fn on_a_tie_the_fewest_ranks_held_back_win() {
        // Orianna Q + W: W is 7 s at every rank, so W stays at 5. 325 maxed, 150 held.
        let (orianna_q, orianna_w) = ([7.0, 6.0, 5.0, 4.0, 3.0], [7.0; 5]);
        assert_eq!(loop_target(3.0, 7.0, 0.3, 0.75), 325.0);
        assert_eq!(best_ranks(&orianna_q, &orianna_w, 0.3, 0.75), Some(([1, 5], 150.0)));
        // Ezreal Q + W: W is 8 s at every rank too; Q at rank 1 saves exactly 50 (285 to 235).
        let (ezreal_q, ezreal_w) = ([5.5, 5.25, 5.0, 4.75, 4.5], [8.0; 5]);
        assert_eq!(best_ranks(&ezreal_q, &ezreal_w, 0.3, 0.75), Some(([1, 5], 235.0)));
        // Kennen Q + W: Q at rank 2 or 3 both need 150; rank 3 holds back fewer points.
        let (kennen_q, kennen_w) = ([7.0, 6.25, 5.5, 4.75, 4.0], [13.0, 11.25, 9.5, 7.75, 6.0]);
        assert_eq!(loop_target(6.25, 6.0, 0.3, 0.75), 150.0);
        assert_eq!(best_ranks(&kennen_q, &kennen_w, 0.3, 0.75), Some(([3, 5], 150.0)));
        // Alistar Q + W, 14 s down to 10 s each: nothing beats max ranks (170).
        let alistar = [14.0, 13.0, 12.0, 11.0, 10.0];
        assert_eq!(best_ranks(&alistar, &alistar, 0.3, 0.75), Some(([5, 5], 170.0)));
        // Flat cooldowns: max ranks.
        assert_eq!(best_ranks(&[4.0; 5], &[7.0; 5], 0.3, 0.75), Some(([5, 5], 260.0)));
    }

    #[test]
    fn both_spells_can_be_held() {
        // Thresh Q + E: Q at 4 and E at 3 need 175; max ranks need 190.
        let (q, e) = ([19.0, 16.5, 14.0, 11.5, 9.0], [13.0, 12.25, 11.5, 10.75, 10.0]);
        assert_eq!(loop_target(9.0, 10.0, 0.3, 0.75), 190.0);
        assert_eq!(best_ranks(&q, &e, 0.3, 0.75), Some(([4, 3], 175.0)));
    }

    #[test]
    fn r_has_three_ranks_and_cooldowns_of_0_are_skipped() {
        let (q, r) = ([10.0, 9.0, 8.0, 7.0, 6.0], [30.0, 25.0, 20.0]);
        assert_eq!(best_ranks(&q, &r, 0.3, 0.75), Some(([1, 3], 435.0)));
        assert_eq!(best_ranks(&r, &q, 0.3, 0.75), Some(([3, 1], 435.0)));
        let no_rank_1 = [0.0, 6.0, 5.0, 4.0, 3.0];
        assert_eq!(best_ranks(&no_rank_1, &SWAIN_E, 0.3, 0.75), Some(([2, 5], 295.0)));
        assert_eq!(best_ranks(&[], &SWAIN_E, 0.3, 0.75), None);
        assert_eq!(best_ranks(&[0.0, 0.0], &SWAIN_E, 0.3, 0.75), None);
    }

    #[test]
    fn ranks_clamp_to_the_list() {
        let q = [5.5, 5.25, 5.0, 4.75, 4.5];
        assert_eq!(base_at_rank(&q, 0), Some(5.5));
        assert_eq!(base_at_rank(&q, 1), Some(5.5));
        assert_eq!(base_at_rank(&q, 5), Some(4.5));
        assert_eq!(base_at_rank(&q, 9), Some(4.5));
        assert_eq!(base_at_rank(&[], 1), None);
    }
}
