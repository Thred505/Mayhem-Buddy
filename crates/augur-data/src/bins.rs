//! Riot's spell trait tags (`mSpellTags`) from CommunityDragon's champion files: what each of a
//! champion's spells does (dash, root, heal, shield, …), as the game's own ability augments read
//! it. Fetched by `augur-data build` only, one file a second. Only yes/no facts derived from the
//! tags ship.

use augur_core::fetch::{Fetch, text};
use augur_core::pack::Champion;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// Files are 50 to 120 KB; anything far bigger isn't a champion file.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

pub fn url(alias: &str) -> String {
    let a = alias.to_lowercase();
    format!("https://raw.communitydragon.org/latest/game/data/characters/{a}/{a}.bin.json")
}

/// Riot's trait tags on a champion's spells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlotTags {
    /// Q, W, E, R.
    pub slots: [BTreeSet<String>; 4],
    pub passive: BTreeSet<String>,
}

/// The tags of the first four spells and the passive named by the `CharacterRecord` whose key
/// ends in `/Root`.
pub fn slot_tags(bin_json: &str) -> Result<SlotTags, String> {
    let bin: Value = serde_json::from_str(bin_json).map_err(|e| format!("champion file: {e}"))?;
    let top = bin.as_object().ok_or("champion file is not an object")?;
    let root = top
        .iter()
        .find(|(k, v)| {
            k.ends_with("/Root") && v.get("__type").and_then(Value::as_str) == Some("CharacterRecord")
        })
        .map(|(_, v)| v)
        .ok_or("champion file has no root CharacterRecord")?;
    let tags_of = |key: Option<&str>| -> BTreeSet<String> {
        key.and_then(|k| top.get(k))
            .and_then(|s| s.pointer("/mSpell/mSpellTags"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| Some(t.as_str()?.to_string()))
            .collect()
    };
    let spells: Vec<&str> = root
        .get("spells")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut out = SlotTags {
        passive: tags_of(root.get("mCharacterPassiveSpell").and_then(Value::as_str)),
        ..SlotTags::default()
    };
    for (i, slot) in out.slots.iter_mut().enumerate() {
        *slot = tags_of(spells.get(i).copied());
    }
    Ok(out)
}

/// Every champion's tags, `pause` apart. A champion whose file fails is left out with a warning;
/// fewer than nine in ten read means CommunityDragon is down, and the build stops.
pub fn fetch_all(
    fetch: &dyn Fetch,
    champions: &[Champion],
    pause: Duration,
) -> Result<(BTreeMap<i64, SlotTags>, Vec<String>), String> {
    let mut found = BTreeMap::new();
    let mut warnings = Vec::new();
    for (i, c) in champions.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(pause);
        }
        match read(fetch, &c.alias) {
            Ok(tags) => {
                found.insert(c.id, tags);
            }
            Err(e) => warnings.push(format!("{}: no spell tags ({e}); only hand lines for it", c.name)),
        }
    }
    if found.len() * 10 < champions.len() * 9 {
        return Err(format!(
            "CommunityDragon champion files: only {} of {} read; stopping",
            found.len(),
            champions.len()
        ));
    }
    Ok((found, warnings))
}

fn read(fetch: &dyn Fetch, alias: &str) -> Result<SlotTags, String> {
    let bytes = fetch.get_capped(&url(alias), MAX_BYTES as u64)?;
    slot_tags(&text(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    // Graves's file (CommunityDragon, December 2026), cut down to the root record and its spells.
    const GRAVES: &str = r#"{
      "Characters/Graves/CharacterRecords/Root": {"__type": "CharacterRecord", "mCharacterName": "Graves",
        "spells": ["Characters/Graves/Spells/GravesQLineSpellAbility/GravesQLineSpell",
                   "Characters/Graves/Spells/GravesSmokeGrenadeAbility/GravesSmokeGrenade",
                   "Characters/Graves/Spells/GravesMoveAbility/GravesMove",
                   "Characters/Graves/Spells/GravesChargeShotAbility/GravesChargeShot"],
        "mCharacterPassiveSpell": "Characters/Graves/Spells/GravesPassiveAbility/GravesPassive"},
      "Characters/Graves/Spells/GravesQLineSpellAbility/GravesQLineSpell": {"__type": "SpellObject",
        "mSpell": {"mSpellTags": ["Trait_DamageAbility", "Trait_SignatureSpell", "Trait_AoE"]}},
      "Characters/Graves/Spells/GravesSmokeGrenadeAbility/GravesSmokeGrenade": {"__type": "SpellObject",
        "mSpell": {"mSpellTags": ["Trait_DamageAbility", "Trait_Target_Area", "Trait_Low_Damage", "Trait_AoE"]}},
      "Characters/Graves/Spells/GravesMoveAbility/GravesMove": {"__type": "SpellObject",
        "mSpell": {"mSpellTags": ["PositiveEffect_MoveBlock", "Trait_PlayerSelectedDashDirection"]}},
      "Characters/Graves/Spells/GravesChargeShotAbility/GravesChargeShot": {"__type": "SpellObject",
        "mSpell": {"mSpellTags": ["Trait_Ultimate", "Trait_DamageAbility", "Trait_AoE"]}},
      "Characters/Graves/Spells/GravesPassiveAbility/GravesPassive": {"__type": "SpellObject", "mSpell": {}}
    }"#;

    struct Fake(HashMap<String, String>);

    /// Serves one champion file and keeps the cap it was asked with.
    struct Capped(std::cell::Cell<Option<u64>>);

    impl Fetch for Capped {
        fn get(&self, _url: &str) -> Result<Vec<u8>, String> {
            Ok(GRAVES.as_bytes().to_vec())
        }

        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.0.set(Some(max));
            self.get(url)
        }
    }

    impl Fetch for Fake {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.0.get(url).map(|b| b.as_bytes().to_vec()).ok_or_else(|| format!("{url}: 404"))
        }
    }

    fn champion(id: i64) -> Champion {
        Champion { id, name: format!("C{id}"), alias: format!("C{id}") }
    }

    #[test]
    fn reads_each_slots_tags_from_the_root_record() {
        let t = slot_tags(GRAVES).unwrap();
        assert_eq!(t.slots[0].len(), 3);
        assert!(
            t.slots[2].contains("PositiveEffect_MoveBlock")
                && t.slots[2].contains("Trait_PlayerSelectedDashDirection")
        );
        assert!(t.slots[3].contains("Trait_Ultimate"));
        assert!(t.passive.is_empty(), "the passive has no tags");
        assert!(slot_tags("{}").unwrap_err().contains("no root CharacterRecord"));
        assert!(slot_tags("[]").is_err());
    }

    #[test]
    fn a_champion_file_is_asked_with_its_cap() {
        let fetch = Capped(std::cell::Cell::new(None));
        read(&fetch, "Graves").unwrap();
        assert_eq!(fetch.0.get(), Some(MAX_BYTES as u64));
        assert_eq!(MAX_BYTES, 2 << 20);
    }

    #[test]
    fn the_url_is_the_lowercased_alias() {
        assert_eq!(
            url("MonkeyKing"),
            "https://raw.communitydragon.org/latest/game/data/characters/monkeyking/monkeyking.bin.json"
        );
    }

    #[test]
    fn a_champion_without_a_file_is_skipped_but_many_stop_the_build() {
        let all: Vec<Champion> = (0..10).map(champion).collect();
        let mut bodies: HashMap<String, String> =
            all[..9].iter().map(|c| (url(&c.alias), GRAVES.to_string())).collect();
        let (found, warnings) = fetch_all(&Fake(bodies.clone()), &all, Duration::ZERO).unwrap();
        assert_eq!(found.len(), 9);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("C9: no spell tags"), "{warnings:?}");
        bodies.remove(&url("C8"));
        let err = fetch_all(&Fake(bodies), &all, Duration::ZERO).unwrap_err();
        assert!(err.contains("only 8 of 10"), "{err}");
    }
}
