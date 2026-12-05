//! The card-reason tables: hand-made lists keyed by id with the name beside it, so the build can
//! say when the game renamed or dropped one (a warning; the unit tests against the shipped data
//! are what fail). Ports of the prototype's name-keyed tables.

use augur_core::pack::DataPack;
use std::collections::BTreeMap;

/// An item id and the name it had when the row was written (Data Dragon 16.23.1).
pub type ItemRow = (i64, &'static str);

/// Spellblade items (P:84).
pub const SHEEN: &[ItemRow] = &[
    (3057, "Sheen"),
    (3078, "Trinity Force"),
    (3100, "Lich Bane"),
    (6662, "Iceborn Gauntlet"),
    (3508, "Essence Reaver"),
];
/// Two of these in a core build make a crit build (P:85-86, P:508).
pub const CRIT_ITEMS: &[ItemRow] = &[
    (3031, "Infinity Edge"),
    (6675, "Navori Flickerblade"),
    (3032, "Yun Tal Wildarrows"),
    (3046, "Phantom Dancer"),
    (3085, "Runaan's Hurricane"),
    (3036, "Lord Dominik's Regards"),
    (3033, "Mortal Reminder"),
    (3508, "Essence Reaver"),
    (6676, "The Collector"),
    (2512, "Fiendhunter Bolts"),
];
/// One of these makes an on-hit build (P:87-88, P:512).
pub const ONHIT_ITEMS: &[ItemRow] = &[
    (3115, "Nashor's Tooth"),
    (3153, "Blade of The Ruined King"),
    (3124, "Guinsoo's Rageblade"),
    (6672, "Kraken Slayer"),
    (3091, "Wit's End"),
    (3302, "Terminus"),
    (3087, "Statikk Shiv"),
    (3748, "Titanic Hydra"),
    (4633, "Riftmaker"),
];
/// The items the prototype found by "Hydra" in the name (P:105, P:551).
pub const HYDRAS: &[ItemRow] = &[(3074, "Ravenous Hydra"), (3748, "Titanic Hydra"), (6698, "Profane Hydra")];
pub const HEARTSTEEL: ItemRow = (3084, "Heartsteel");
pub const RABADONS: ItemRow = (3089, "Rabadon's Deathcap");
/// Champions whose ultimate is usually cast from long range, away from the fight (P:120).
pub const LONG_ULT: &[(i64, &str)] = &[
    (22, "Ashe"),
    (222, "Jinx"),
    (81, "Ezreal"),
    (119, "Draven"),
    (235, "Senna"),
    (30, "Karthus"),
    (202, "Jhin"),
    (101, "Xerath"),
    (115, "Ziggs"),
    (99, "Lux"),
    (51, "Caitlyn"),
    (41, "Gangplank"),
    (166, "Akshan"),
    (96, "Kog'Maw"),
    (16, "Soraka"),
    (800, "Mel"),
];

/// A warning for each row whose id now names something else, or is gone. Items are checked
/// against `items` (the style list's item names), where an id that isn't listed is fine: no core
/// build uses it.
pub fn check(pack: &DataPack, items: &BTreeMap<i64, String>) -> Vec<String> {
    let mut out = Vec::new();
    let item_rows = SHEEN
        .iter()
        .chain(CRIT_ITEMS)
        .chain(ONHIT_ITEMS)
        .chain(HYDRAS)
        .chain([&HEARTSTEEL, &RABADONS])
        .copied();
    for (id, name) in item_rows {
        if let Some(now) = items.get(&id).filter(|now| now.as_str() != name) {
            out.push(format!("card reasons: item {id} is now called {now}, not {name}"));
        }
    }
    for (id, name) in LONG_ULT {
        match pack.champions.iter().find(|c| c.id == *id) {
            None => out.push(format!("card reasons: champion {id} ({name}) isn't in the champion list")),
            Some(c) if c.name != *name => {
                out.push(format!("card reasons: champion {id} is now called {}, not {name}", c.name))
            }
            Some(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_names_a_renamed_item_or_champion() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 1, "augments": [], "tiers": {},
                "champions": [{"id": 22, "name": "Ashe", "alias": "Ashe"},
                              {"id": 222, "name": "Jinx Prime", "alias": "Jinx"}]}"#,
        )
        .unwrap();
        let items = BTreeMap::from([(3084, "Heartsteel".to_string()), (3057, "Sheen Mk II".to_string())]);
        let warnings = check(&pack, &items);
        let has = |want: &str| warnings.iter().any(|w| w.contains(want));
        assert!(has("item 3057 is now called Sheen Mk II, not Sheen"), "{warnings:?}");
        assert!(has("champion 222 is now called Jinx Prime, not Jinx"), "{warnings:?}");
        assert!(has("champion 81 (Ezreal) isn't in the champion list"), "{warnings:?}");
        assert!(!warnings.iter().any(|w| w.contains("3084") || w.contains("champion 22 ")), "{warnings:?}");
    }
}
