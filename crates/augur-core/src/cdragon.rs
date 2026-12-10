//! CommunityDragon's augment and champion files, turned into pack entries.

use crate::pack::{Augment, Champion, Rarity};
use serde::Deserialize;
use std::collections::HashMap;

pub const BASE: &str =
    "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/v1";
/// The same files from one patch's folder ("16.24"), or "latest".
pub fn base_for(folder: &str) -> String {
    format!("https://raw.communitydragon.org/{folder}/plugins/rcp-be-lol-game-data/global/default/v1")
}
pub const CHERRY: &str = "cherry-augments.json";
pub const LISTS: &str = "augment-lists.json";
pub const CHAMPIONS: &str = "champion-summary.json";
/// Cap for each of the three files; the largest is under 1 MiB.
pub const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Mayhem's codename in Riot's data.
pub const MAYHEM_MODE: &str = "KIWI";

pub fn url(base: &str, file: &str) -> String {
    format!("{base}/{file}")
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CherryAugment {
    id: i64,
    augment_name_id: String,
    #[serde(rename = "nameTRA")]
    name: String,
    rarity: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AugmentList {
    mode_name: String,
    augment_list: Vec<String>,
}

/// The Mayhem augments: the `KIWI` list from augment-lists.json, joined with cherry-augments.json
/// on `augmentNameId`. Sorted by id, tags empty.
pub fn mayhem_augments(cherry_json: &str, lists_json: &str) -> Result<Vec<Augment>, String> {
    let cherry: Vec<CherryAugment> =
        serde_json::from_str(cherry_json).map_err(|e| format!("{CHERRY}: {e}"))?;
    let lists: Vec<AugmentList> = serde_json::from_str(lists_json).map_err(|e| format!("{LISTS}: {e}"))?;
    let list = lists
        .iter()
        .find(|l| l.mode_name == MAYHEM_MODE)
        .ok_or_else(|| format!("{LISTS} has no {MAYHEM_MODE} list"))?;
    let by_name: HashMap<&str, &CherryAugment> =
        cherry.iter().map(|c| (c.augment_name_id.as_str(), c)).collect();
    let mut out = Vec::new();
    for path in &list.augment_list {
        let key = path.rsplit('/').next().unwrap_or(path);
        let Some(c) = by_name.get(key) else { continue };
        let rarity = match c.rarity.as_str() {
            "kSilver" => Rarity::Silver,
            "kGold" => Rarity::Gold,
            "kPrismatic" => Rarity::Prismatic,
            _ => continue,
        };
        // Blank names are per-champion templates (e.g. GoH_PentakillAug_Generic); nothing shows them.
        let name = c.name.trim();
        if name.is_empty() {
            continue;
        }
        out.push(Augment { id: c.id, name: name.to_string(), rarity, tags: Vec::new() });
    }
    out.sort_by_key(|a| a.id);
    out.dedup_by_key(|a| a.id);
    if out.is_empty() {
        return Err("no Mayhem augments found".into());
    }
    Ok(out)
}

#[derive(Deserialize)]
struct SummaryChampion {
    id: i64,
    name: String,
    alias: String,
}

/// Playable champions: 0 < id < 1000. The 60000+ ids are event variants, -1 is "None".
pub fn champions(summary_json: &str) -> Result<Vec<Champion>, String> {
    let all: Vec<SummaryChampion> =
        serde_json::from_str(summary_json).map_err(|e| format!("{CHAMPIONS}: {e}"))?;
    let mut out: Vec<Champion> = all
        .into_iter()
        .filter(|c| c.id > 0 && c.id < 1000)
        .map(|c| Champion { id: c.id, name: c.name, alias: c.alias })
        .collect();
    out.sort_by_key(|c| c.id);
    out.dedup_by_key(|c| c.id);
    if out.is_empty() {
        return Err("no champions found".into());
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) const CHERRY_SAMPLE: &str = r#"[
  {"id": 1205, "augmentNameId": "ARAM_ADAPt", "nameTRA": "ADAPt", "simpleNameTRA": "", "summaryDescription": "", "augmentSmallIconPath": "x.png", "rarity": "kSilver"},
  {"id": 1001, "augmentNameId": "VeilOfWarding", "nameTRA": "Veil of Warding ", "rarity": "kGold"},
  {"id": 2001, "augmentNameId": "ArenaOnly", "nameTRA": "Arena Only", "rarity": "kPrismatic"},
  {"id": 3036, "augmentNameId": "DoubleTime", "nameTRA": "Double Time", "rarity": "kPrismatic"},
  {"id": 4000, "augmentNameId": "EventThing", "nameTRA": "Event Thing", "rarity": "kEventChoice"},
  {"id": 3176, "augmentNameId": "GoH_Generic", "nameTRA": "   ", "rarity": "kGold"}
]"#;

#[cfg(test)]
pub(crate) const LISTS_SAMPLE: &str = r#"[
  {"augmentList": ["Maps/ModeSpecificData/Augments/ArenaOnly"], "modeName": "CHERRY"},
  {"augmentList": ["Maps/ModeSpecificData/Augments/ARAM_ADAPt", "Maps/ModeSpecificData/Augments/VeilOfWarding",
                   "Maps/ModeSpecificData/Augments/DoubleTime", "Maps/ModeSpecificData/Augments/EventThing",
                   "Maps/ModeSpecificData/Augments/GoH_Generic",
                   "Maps/ModeSpecificData/Augments/NotInCherry"], "modeName": "KIWI"},
  {"augmentList": ["Maps/ModeSpecificData/Augments/ArenaOnly"], "modeName": "KIWI_JADE"}
]"#;

#[cfg(test)]
pub(crate) const CHAMPIONS_SAMPLE: &str = r#"[
  {"id": -1, "name": "None", "description": "", "alias": "None", "roles": []},
  {"id": 62, "name": "Wukong", "alias": "MonkeyKing", "roles": ["fighter"]},
  {"id": 1, "name": "Annie", "alias": "Annie", "roles": ["mage"]},
  {"id": 60001, "name": "Annie", "alias": "Jade_Annie", "roles": []}
]"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_only_the_kiwi_list_sorted_by_id() {
        let augs = mayhem_augments(CHERRY_SAMPLE, LISTS_SAMPLE).unwrap();
        let ids: Vec<i64> = augs.iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![1001, 1205, 3036]);
        assert_eq!(augs[0].name, "Veil of Warding");
        assert_eq!(augs[0].rarity, Rarity::Gold);
        assert_eq!(augs[2].rarity, Rarity::Prismatic);
        assert!(augs.iter().all(|a| a.tags.is_empty()));
    }

    #[test]
    fn fails_without_a_kiwi_list() {
        let err =
            mayhem_augments(CHERRY_SAMPLE, r#"[{"augmentList": [], "modeName": "CHERRY"}]"#).unwrap_err();
        assert!(err.contains("KIWI"));
    }

    #[test]
    fn keeps_playable_champions_only() {
        let champs = champions(CHAMPIONS_SAMPLE).unwrap();
        let ids: Vec<i64> = champs.iter().map(|c| c.id).collect();
        assert_eq!(ids, vec![1, 62]);
        assert_eq!(champs[1].alias, "MonkeyKing");
    }

    #[test]
    fn a_patch_folder_has_the_same_files_as_latest() {
        assert_eq!(base_for("latest"), BASE);
        assert_eq!(
            url(&base_for("16.24"), LISTS),
            "https://raw.communitydragon.org/16.24/plugins/rcp-be-lol-game-data/global/default/v1/augment-lists.json"
        );
    }

    #[test]
    fn urls_join_the_base_and_the_file() {
        assert_eq!(url("B", CHERRY), "B/cherry-augments.json");
        assert!(url(BASE, CHAMPIONS).starts_with("https://raw.communitydragon.org/"));
    }

    #[test]
    fn an_augment_listed_twice_appears_once() {
        let lists =
            r#"[{"augmentList": ["A/DoubleTime", "B/DoubleTime", "A/VeilOfWarding"], "modeName": "KIWI"}]"#;
        let ids: Vec<i64> = mayhem_augments(CHERRY_SAMPLE, lists).unwrap().iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![1001, 3036]);
    }

    #[test]
    fn a_champion_listed_twice_appears_once() {
        let twice =
            r#"[{"id": 1, "name": "Annie", "alias": "Annie"}, {"id": 1, "name": "Annie", "alias": "Annie"}]"#;
        assert_eq!(champions(twice).unwrap().len(), 1);
    }

    #[test]
    fn empty_results_are_errors() {
        let lists =
            r#"[{"augmentList": ["A/NotInCherry", "A/EventThing", "A/GoH_Generic"], "modeName": "KIWI"}]"#;
        assert_eq!(mayhem_augments(CHERRY_SAMPLE, lists).unwrap_err(), "no Mayhem augments found");
        let only_variants = r#"[{"id": -1, "name": "None", "alias": "None"}, {"id": 60001, "name": "Annie", "alias": "Jade_Annie"}]"#;
        assert_eq!(champions(only_variants).unwrap_err(), "no champions found");
    }

    #[test]
    fn reports_bad_json_with_the_file_name() {
        assert!(champions("not json").unwrap_err().contains(CHAMPIONS));
    }
}
