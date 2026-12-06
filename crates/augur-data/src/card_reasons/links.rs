//! Rows 3 and 3b of a card's note, written out as finished lines both ways round: pairs ARAMKit
//! measures strong for a champion (`aramkit::STRONG_LIFT_OVER_MEDIAN`), and one card feeding
//! another (DeepARAM's catalog: what one gives, the other uses).

use super::rules::{MAX_CHARS, clean, fit};
use crate::deeparam::Entry;
use augur_core::pack::DataPack;
use augur_core::styles::{Style, StylePack};
use std::collections::{BTreeMap, BTreeSet};

/// The most strong pairs kept per champion, best first. ARAMKit lists ten pairs per champion and
/// at most half of them can clear a bar above the median, so today this never cuts.
pub const MAX_STRONG_PAIRS: usize = 5;

/// The mechanisms a feed may name, in the order they're tried, with the words its line uses.
/// Never casts, health, armor, magic resist, mana or haste: nearly every card gives or uses them.
/// "big" and "small" stay apart: becoming large doesn't feed a card that wants you small.
pub const MECHANISMS: [(&str, &str); 13] = [
    ("dash", "dashes"),
    ("healing", "healing"),
    ("shield", "shields"),
    ("ally_hs", "ally heals, shields"),
    ("onhit", "on-hit"),
    ("crit", "crit"),
    ("attack_speed", "attack speed"),
    ("move_speed", "move speed"),
    ("immobilize", "lockdowns"),
    ("stealth", "stealth"),
    ("big", "size"),
    ("small", "size"),
    ("ult_casts", "ult casts"),
];

/// A finished line for `offer` while `pick` is one of your picks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub offer: i64,
    pub pick: i64,
    pub text: String,
}

/// What happened to the measured pairs, for the review file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PairCounts {
    pub kept: usize,
    /// Already one of the champion's chains: its "Builds" note covers it.
    pub chains: usize,
    /// Past `MAX_STRONG_PAIRS`.
    pub capped: usize,
    /// Lines over 38 characters, dropped.
    pub too_long: usize,
    /// Log lines for links whose text fails the clean rule (a stray or double space), dropped.
    pub unclean: Vec<String>,
}

fn member(s: &Style, id: i64) -> bool {
    s.core.contains(&id) || s.support.contains(&id)
}

/// "Strong with <pick>" lines per champion, for each measured pair (best first) that isn't
/// already one of the champion's chains, at most `MAX_STRONG_PAIRS` pairs. A line over 38
/// characters is dropped, not cut.
pub fn strong_pairs(
    pack: &DataPack,
    styles: &StylePack,
    measured: &BTreeMap<i64, Vec<[i64; 2]>>,
) -> (BTreeMap<i64, Vec<Link>>, PairCounts) {
    let mut out: BTreeMap<i64, Vec<Link>> = BTreeMap::new();
    let mut counts = PairCounts::default();
    for (champion, pairs) in measured {
        let roles = styles.champions.get(champion).map(|d| d.roles.as_slice()).unwrap_or(&[]);
        let chains: Vec<&Style> = styles.styles.iter().filter(|s| s.suits(*champion, roles)).collect();
        let mut kept = 0;
        for &[a, b] in pairs {
            let (Some(first), Some(second)) = (pack.augment(a), pack.augment(b)) else { continue };
            if chains.iter().any(|s| member(s, a) && member(s, b)) {
                counts.chains += 1;
                continue;
            }
            if kept == MAX_STRONG_PAIRS {
                counts.capped += 1;
                continue;
            }
            kept += 1;
            for (offer, pick) in [(a, second), (b, first)] {
                let text = format!("Strong with {}", pick.name);
                if !clean(&text) {
                    counts.unclean.push(format!(
                        "reasons: dropped the link {text:?}: it isn't trimmed or has a double space"
                    ));
                } else if text.chars().count() <= MAX_CHARS {
                    out.entry(*champion).or_default().push(Link { offer, pick: pick.id, text });
                } else {
                    counts.too_long += 1;
                }
            }
        }
        counts.kept += kept;
    }
    (out, counts)
}

fn canonical(key: &str) -> &str {
    if key == "ally_hs_power" { "ally_hs" } else { key }
}

/// The label of the first mechanism in `MECHANISMS` that `gives` has and `uses` takes.
pub fn fed(gives: &BTreeSet<String>, uses: &BTreeSet<String>) -> Option<&'static str> {
    MECHANISMS
        .iter()
        .find(|(key, _)| {
            gives.iter().any(|g| canonical(g) == *key) && uses.iter().any(|u| canonical(u) == *key)
        })
        .map(|(_, label)| *label)
}

/// A feed line for every (offer, pick) of different augments that feed each other: "Feeds
/// <pick>: …" when the offer feeds the pick, else "<pick> feeds it: …", whichever fits 38 first.
/// Returns the lines and how many pairs had only lines that were too long.
pub fn feeds(pack: &DataPack, catalog: &BTreeMap<i64, &Entry>) -> (Vec<Link>, usize) {
    let mut out = Vec::new();
    let mut too_long = 0;
    for offer in &pack.augments {
        let Some(o) = catalog.get(&offer.id) else { continue };
        for pick in pack.augments.iter().filter(|p| p.id != offer.id) {
            let Some(p) = catalog.get(&pick.id) else { continue };
            let mut lines = Vec::new();
            if let Some(label) = fed(&o.gives, &p.uses) {
                lines.push(format!("Feeds {}: {label}", pick.name));
            }
            if let Some(label) = fed(&p.gives, &o.uses) {
                lines.push(format!("{} feeds it: {label}", pick.name));
            }
            match fit(&lines) {
                Some(text) => out.push(Link { offer: offer.id, pick: pick.id, text }),
                None if !lines.is_empty() => too_long += 1,
                None => {}
            }
        }
    }
    (out, too_long)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1041, "name": "Goliath", "rarity": "gold"},
                   {"id": 1134, "name": "Draw Your Sword", "rarity": "prismatic"},
                   {"id": 1353, "name": "Tank Engine", "rarity": "gold"},
                   {"id": 1379, "name": "Upgrade Sword of Blossoming Dawn", "rarity": "gold"},
                   {"id": 2087, "name": "Archmage", "rarity": "prismatic"}],
      "champions": [{"id": 104, "name": "Graves", "alias": "Graves"},
                    {"id": 223, "name": "Tahm Kench", "alias": "TahmKench"}],
      "tiers": {}}"#;

    // Tahm Kench has one auto chain, Goliath + Tank Engine.
    const STYLES: &str = r#"{"schema": 1, "version": 1, "patch": "16.23",
      "styles": [{"id": "auto-tahmkench-goliath-tank-engine", "name": "Goliath chain", "kind": "champion",
                  "champions": [223], "core": [1041, 1353], "full": 2, "play": "", "source": "auto"}],
      "champions": {"223": {"roles": ["tank", "support"], "damage": "ap"}}}"#;

    fn fixture() -> (DataPack, StylePack) {
        (DataPack::from_json(PACK).unwrap(), StylePack::from_json(STYLES).unwrap().0)
    }

    fn link(offer: i64, pick: i64, text: &str) -> Link {
        Link { offer, pick, text: text.into() }
    }

    #[test]
    fn strong_pairs_skip_chains_and_long_lines_both_ways_round() {
        let (pack, styles) = fixture();
        let measured = BTreeMap::from([(223, vec![[1041, 1353], [1041, 1134], [1134, 1379], [1134, 9999]])]);
        let (links, counts) = strong_pairs(&pack, &styles, &measured);
        assert_eq!(
            links[&223],
            vec![
                link(1041, 1134, "Strong with Draw Your Sword"),
                link(1134, 1041, "Strong with Goliath"),
                link(1379, 1134, "Strong with Draw Your Sword"),
            ],
            "\"Strong with Upgrade Sword of Blossoming Dawn\" is too long; 9999 isn't an augment"
        );
        assert_eq!(counts, PairCounts { kept: 2, chains: 1, capped: 0, too_long: 1, unclean: vec![] });
    }

    #[test]
    fn a_name_with_a_double_space_gives_no_link_and_one_log_line() {
        let (_, styles) = fixture();
        let pack = DataPack::from_json(&PACK.replace("Draw Your Sword", "Draw  Your Sword")).unwrap();
        let measured = BTreeMap::from([(223, vec![[1041, 1134]])]);
        let (links, counts) = strong_pairs(&pack, &styles, &measured);
        assert_eq!(links[&223], vec![link(1134, 1041, "Strong with Goliath")]);
        assert_eq!(counts.unclean.len(), 1, "{:?}", counts.unclean);
        assert!(counts.unclean[0].contains("Draw  Your Sword"), "{:?}", counts.unclean);
    }

    #[test]
    fn at_most_five_pairs_a_champion() {
        let (pack, styles) = fixture();
        let ids = [1134, 1379, 2087, 1353];
        let pairs: Vec<[i64; 2]> =
            ids.iter().flat_map(|a| ids.iter().filter(move |b| a < *b).map(move |b| [*a, *b])).collect();
        assert_eq!(pairs.len(), 6);
        let (_, counts) = strong_pairs(&pack, &styles, &BTreeMap::from([(104, pairs)]));
        assert_eq!((counts.kept, counts.capped), (MAX_STRONG_PAIRS, 1));
    }

    fn set(keys: &[&str]) -> BTreeSet<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn only_listed_mechanisms_feed_in_their_order() {
        assert_eq!(
            fed(&set(&["move_speed", "dash", "crit"]), &set(&["crit", "dash", "move_speed"])),
            Some("dashes")
        );
        assert_eq!(fed(&set(&["ally_hs_power"]), &set(&["ally_hs"])), Some("ally heals, shields"));
        assert_eq!(fed(&set(&["small"]), &set(&["small"])), Some("size"));
        assert_eq!(fed(&set(&["big"]), &set(&["small"])), None, "a big card doesn't feed a small one");
        let common = set(&["casts", "health", "armor", "magic_resist", "mana", "haste_stat"]);
        assert_eq!(fed(&common, &common), None);
    }

    fn entry(gives: &[&str], uses: &[&str]) -> Entry {
        Entry { gives: set(gives), uses: set(uses), kit: String::new() }
    }

    #[test]
    fn feed_lines_prefer_the_offer_feeding_the_pick_and_never_cut() {
        let (pack, _) = fixture();
        let entries = [
            (1041, entry(&["health", "big", "onhit"], &["attack_speed"])),
            (1134, entry(&["attack_speed", "healing", "move_speed"], &["onhit"])),
            (1353, entry(&["big"], &["small", "health"])),
            (1379, entry(&["attack_speed", "healing"], &[])),
            (2087, entry(&["casts"], &["casts", "healing"])),
        ];
        let catalog: BTreeMap<i64, &Entry> = entries.iter().map(|(id, e)| (*id, e)).collect();
        let (links, too_long) = feeds(&pack, &catalog);
        assert_eq!(
            links,
            vec![
                link(1041, 1134, "Feeds Draw Your Sword: on-hit"),
                link(1134, 1041, "Feeds Goliath: attack speed"),
                link(1134, 2087, "Feeds Archmage: healing"),
                link(1379, 1041, "Feeds Goliath: attack speed"),
                link(1379, 2087, "Feeds Archmage: healing"),
                link(2087, 1134, "Draw Your Sword feeds it: healing"),
            ]
        );
        assert_eq!(too_long, 2, "Upgrade Sword of Blossoming Dawn feeds it: … is over 38, both times");
    }
}
