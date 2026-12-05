//! What each card shows: the tier for your champion with the win rate behind it, and which earlier
//! pick it fits.

use crate::pack::{DataPack, Tier, percent};

#[derive(Clone, Debug, PartialEq)]
pub struct CardView {
    pub augment_id: i64,
    pub tier: Tier,
    /// The win rate behind the letter, in percent; see DataPack::win_rate.
    pub win_rate: Option<f32>,
    /// Name of the picked augment this offer shares the most tags with (the most recent on a tie).
    pub fits: Option<String>,
}

impl CardView {
    /// The grade as the game log writes it: "S 54.2%", "S" without a number, or "few games".
    pub fn label(&self) -> String {
        match (self.tier, self.win_rate) {
            (Tier::FewGames | Tier::NoData, _) => "few games".to_string(),
            (t, Some(rate)) => format!("{} {}", t.to_char(), percent(rate)),
            (t, None) => t.to_char().to_string(),
        }
    }
}

/// One view per offer, in offer order. `picks` are in the order they were taken.
pub fn score(pack: &DataPack, champion_id: Option<i64>, offers: &[i64], picks: &[i64]) -> Vec<CardView> {
    offers
        .iter()
        .map(|&offer| CardView {
            augment_id: offer,
            tier: champion_id.map_or(Tier::NoData, |c| pack.tier(c, offer)),
            win_rate: champion_id.and_then(|c| pack.win_rate(c, offer)),
            fits: fits(pack, offer, picks),
        })
        .collect()
}

fn fits(pack: &DataPack, offer: i64, picks: &[i64]) -> Option<String> {
    let offer_tags = &pack.augment(offer)?.tags;
    let mut best: Option<(usize, &str)> = None;
    for &p in picks {
        if p == offer {
            continue;
        }
        let Some(picked) = pack.augment(p) else { continue };
        // Each tag counts once, even if a list names it twice.
        let mut shared: Vec<&String> = picked.tags.iter().filter(|t| offer_tags.contains(t)).collect();
        shared.sort();
        shared.dedup();
        let shared = shared.len();
        if shared > 0 && best.is_none_or(|(most, _)| shared >= most) {
            best = Some((shared, &picked.name));
        }
    }
    best.map(|(_, name)| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;

    // sample_pack: 1001 Magic Missile [ap], 1002 Blade Waltz [ad, mobility],
    // 1003 Upgrade Immolate [tank, burn], 1004 Shield Bash [tank, shield]. Annie (1) tiers "SB?-".

    #[test]
    fn gives_each_offer_its_tier_in_order() {
        let views = score(&sample_pack(), Some(1), &[1003, 1001, 1004], &[]);
        let tiers: Vec<Tier> = views.iter().map(|v| v.tier).collect();
        assert_eq!(tiers, vec![Tier::FewGames, Tier::S, Tier::NoData]);
        assert!(views.iter().all(|v| v.fits.is_none()));
    }

    #[test]
    fn unknown_champion_has_no_tiers() {
        let views = score(&sample_pack(), None, &[1001], &[]);
        assert_eq!(views[0].tier, Tier::NoData);
    }

    #[test]
    fn fits_the_pick_sharing_a_tag() {
        let views = score(&sample_pack(), Some(1), &[1004, 1002], &[1003]);
        assert_eq!(views[0].fits.as_deref(), Some("Upgrade Immolate"));
        assert_eq!(views[1].fits, None);
    }

    #[test]
    fn prefers_more_shared_tags_then_the_latest_pick() {
        let mut pack = sample_pack();
        pack.augments[0].tags = vec!["tank".into()]; // Magic Missile now [tank]
        // Shield Bash [tank, shield]: Immolate shares 1, Magic Missile shares 1 and is later.
        let views = score(&pack, Some(1), &[1004], &[1003, 1001]);
        assert_eq!(views[0].fits.as_deref(), Some("Magic Missile"));
        pack.augments[2].tags = vec!["tank".into(), "shield".into()]; // Immolate shares 2 now
        let views = score(&pack, Some(1), &[1004], &[1003, 1001]);
        assert_eq!(views[0].fits.as_deref(), Some("Upgrade Immolate"));
    }

    #[test]
    fn a_tag_listed_twice_counts_once() {
        let mut pack = sample_pack();
        pack.augments[0].tags = vec!["tank".into(), "tank".into()]; // Magic Missile [tank, tank]
        // Shield Bash [tank, shield]: Magic Missile shares one tag, Immolate [tank, burn] one too and
        // is later, so Immolate wins; the doubled tank mustn't make Magic Missile look closer.
        let views = score(&pack, Some(1), &[1004], &[1001, 1003]);
        assert_eq!(views[0].fits.as_deref(), Some("Upgrade Immolate"));
    }

    #[test]
    fn unknown_offers_and_picks_are_skipped() {
        let pack = sample_pack();
        let views = score(&pack, Some(1), &[4242, 1004], &[9999, 1003]);
        assert_eq!(views.len(), 2);
        assert_eq!(
            (views[0].tier, views[0].fits.clone()),
            (Tier::NoData, None),
            "an unknown offer has nothing"
        );
        assert_eq!(views[1].fits.as_deref(), Some("Upgrade Immolate"), "an unknown pick is ignored");
    }

    #[test]
    fn never_fits_itself() {
        let views = score(&sample_pack(), Some(1), &[1003], &[1003]);
        assert_eq!(views[0].fits, None);
    }

    #[test]
    fn each_view_carries_the_rate_behind_its_letter_and_a_log_label() {
        let views = score(&sample_pack(), Some(1), &[1001, 1003, 1004], &[]);
        let rates: Vec<Option<f32>> = views.iter().map(|v| v.win_rate).collect();
        assert_eq!(rates, vec![Some(54.2), None, None]);
        let labels: Vec<String> = views.iter().map(CardView::label).collect();
        assert_eq!(labels, vec!["S 54.2%", "few games", "few games"]);
        let mut old = sample_pack();
        old.rates.clear();
        assert_eq!(score(&old, Some(1), &[1001], &[])[0].label(), "S", "an old pack: the letter alone");
        assert_eq!(score(&sample_pack(), None, &[1001], &[])[0].win_rate, None, "no champion yet");
    }
}
