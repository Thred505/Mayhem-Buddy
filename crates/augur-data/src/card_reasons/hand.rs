//! Hand-written card reasons, `"reasons": {"<champion>": {"<augment>": "<line>"}}` in
//! `data/styles.edits.json`. A hand line replaces the computed line for that champion and card,
//! and "" removes it. Names that match nothing are warned about and skipped; a line that breaks
//! the line rules stops the build.

use super::rules::check_line;
use augur_core::pack::{DataPack, Tier};
use augur_core::styles::WEAPON_OF_DESTINY;
use std::collections::BTreeMap;

#[derive(Debug, Default, PartialEq)]
pub struct Hand {
    /// (champion id, augment id) -> line; "" removes the computed one.
    pub lines: BTreeMap<(i64, i64), String>,
    pub warnings: Vec<String>,
}

pub fn resolve(pack: &DataPack, edits: &BTreeMap<String, BTreeMap<String, String>>) -> Result<Hand, String> {
    let mut hand = Hand::default();
    for (champion, cards) in edits {
        let Some(c) = pack.champion_by_name(champion) else {
            hand.warnings.push(format!("reasons: no champion called \"{champion}\"; its lines are skipped"));
            continue;
        };
        for (augment, line) in cards {
            let Some(a) = pack.augment_by_name(augment) else {
                hand.warnings
                    .push(format!("reasons: {champion}: no Mayhem augment called \"{augment}\"; skipped"));
                continue;
            };
            if !line.is_empty() {
                check_line(line).map_err(|e| format!("reasons: {champion} / {augment}: {e}"))?;
            }
            let shown = match pack.tier(c.id, a.id) {
                Tier::S | Tier::A => None,
                Tier::D => {
                    hand.warnings.push(format!(
                        "reasons: {champion} / {augment} is D there; its hand line shows as why it's weak"
                    ));
                    None
                }
                Tier::B => Some("is B"),
                Tier::C => Some("is C"),
                Tier::FewGames | Tier::NoData => Some("has few games"),
            };
            // Weapon of Destiny's card shows a line on any tier.
            if let Some(tier) = shown.filter(|_| a.id != WEAPON_OF_DESTINY) {
                hand.warnings.push(format!(
                    "reasons: {champion} / {augment} {tier} there; only S, A and D cards show a line"
                ));
            }
            hand.lines.insert((c.id, a.id), line.clone());
        }
    }
    Ok(hand)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: &str = r#"{"patch": "16.23", "aramhex_seq": 24,
      "augments": [{"id": 1041, "name": "Goliath", "rarity": "gold"}, {"id": 1134, "name": "Draw Your Sword", "rarity": "prismatic"}],
      "champions": [{"id": 223, "name": "Tahm Kench", "alias": "TahmKench"}],
      "tiers": {"223": "SB"}}"#;

    fn edits(json: &str) -> BTreeMap<String, BTreeMap<String, String>> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn resolves_names_and_warns_on_what_matches_nothing() {
        let pack = DataPack::from_json(PACK).unwrap();
        let hand = resolve(
            &pack,
            &edits(
                r#"{"TahmKench": {"Goliath": "Big Tahm: size for the frontline", "Draw Your Sword": "", "Goliaths": "x"},
                    "Nobody": {"Goliath": "x"}}"#,
            ),
        )
        .unwrap();
        assert_eq!(hand.lines[&(223, 1041)], "Big Tahm: size for the frontline", "by alias too");
        assert_eq!(hand.lines[&(223, 1134)], "", "an empty line removes the computed one");
        assert_eq!(hand.lines.len(), 2);
        let all = hand.warnings.join("\n");
        assert!(all.contains("no champion called \"Nobody\""), "{all}");
        assert!(all.contains("no Mayhem augment called \"Goliaths\""), "{all}");
        assert!(all.contains("Draw Your Sword is B there"), "{all}");
    }

    #[test]
    fn a_hand_line_on_a_d_card_is_logged() {
        let pack = DataPack::from_json(&PACK.replace("\"SB\"", "\"DB\"")).unwrap();
        let hand =
            resolve(&pack, &edits(r#"{"Tahm Kench": {"Goliath": "Big Tahm: size for the frontline"}}"#))
                .unwrap();
        let all = hand.warnings.join("\n");
        assert!(all.contains("Goliath is D there"), "{all}");
        assert!(all.contains("its hand line shows as why it's weak"), "{all}");
    }

    #[test]
    fn a_hand_line_obeys_the_line_rules() {
        let pack = DataPack::from_json(PACK).unwrap();
        let long =
            edits(r#"{"Tahm Kench": {"Goliath": "Big Tahm swallows the whole enemy frontline whole"}}"#);
        assert!(resolve(&pack, &long).unwrap_err().contains("Tahm Kench / Goliath"));
        let rate = edits(r#"{"Tahm Kench": {"Goliath": "Take it: +20% size"}}"#);
        assert!(resolve(&pack, &rate).is_err());
    }
}
