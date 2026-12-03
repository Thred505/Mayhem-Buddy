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
