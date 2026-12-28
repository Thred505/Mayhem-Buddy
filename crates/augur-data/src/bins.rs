//! Riot's spell trait tags (`mSpellTags`) from CommunityDragon's champion files: what each of a
//! champion's spells does (dash, root, heal, shield, …), as the game's own ability augments read
//! it. Fetched by `augur-data build` only, one file a second from the build's patch folder. Only yes/no facts derived from the
//! tags ship.

use augur_core::fetch::{Fetch, text};
use augur_core::pack::Champion;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

/// Files are 50 to 120 KB; anything far bigger isn't a champion file.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

pub fn url(folder: &str, alias: &str) -> String {
    let a = alias.to_lowercase();
    format!("https://raw.communitydragon.org/{folder}/game/data/characters/{a}/{a}.bin.json")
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

/// Every champion's tags, `pause` apart. A champion CommunityDragon has no file for (a 404) is left
/// out with a warning that the Data workflow publishes with a notice; one whose file doesn't read,
/// or whose four spells carry no tag at all (the passive's aren't counted: most have none), is left
/// out with a warning that holds the publish: none of its lines may rest on facts its file didn't
/// give. Any other failure stops the build, because that
/// champion would ship without its computed card lines. Fewer than nine in ten read with tags
/// means CommunityDragon is down or renamed a field, and the build stops. The tags are checked
/// for being there, not for being ones the kit reads: a renamed tag value isn't caught here.
pub fn fetch_all(
    fetch: &dyn Fetch,
    folder: &str,
    champions: &[Champion],
    pause: Duration,
) -> Result<(BTreeMap<i64, SlotTags>, Vec<String>), String> {
    let mut found = BTreeMap::new();
    let mut warnings = Vec::new();
    // What kept a champion out, for the floor's stop: files not found, files that don't read (their
    // causes), and files with no tags on the four spells.
    let (mut missing, mut unread, mut tagless) = (0, Vec::new(), 0);
    for (i, c) in champions.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(pause);
        }
        let bytes = match fetch.get_capped(&url(folder, &c.alias), MAX_BYTES as u64) {
            Ok(b) => b,
            Err(e) if crate::retry::is_not_found(&e) => {
                missing += 1;
                warnings.push(format!("{}: no spell tags ({e}); only hand lines for it", c.name));
                continue;
            }
            Err(e) => {
                return Err(format!(
                    "CommunityDragon champion file for {}: {e}; stopping (only a missing file is skipped)",
                    c.name
                ));
            }
        };
        match text(bytes).and_then(|t| slot_tags(&t)) {
            Ok(tags) if tags.slots.iter().all(BTreeSet::is_empty) => {
                tagless += 1;
                warnings.push(format!(
                    "{}: no spell tags (its file has none on Q, W, E or R); only hand lines for it",
                    c.name
                ));
            }
            Ok(tags) => {
                found.insert(c.id, tags);
            }
            Err(e) => {
                warnings.push(format!("{}: no spell tags ({e}); only hand lines for it", c.name));
                unread.push(e);
            }
        }
    }
    if found.len() * 10 < champions.len() * 9 {
        let mut why = Vec::new();
        if missing > 0 {
            why.push(format!("{missing} not found"));
        }
        if let Some(first) = unread.first() {
            why.push(format!("{} unreadable, the first: {first}", unread.len()));
        }
        if tagless > 0 {
            why.push(format!("{tagless} with no tags on Q, W, E or R"));
        }
        // A file that reads but carries nothing, or doesn't read at all, points at a format change.
        let hint = if unread.is_empty() && tagless == 0 { "" } else { "; a renamed field?" };
        return Err(format!(
            "CommunityDragon champion files: only {} of {} read with spell tags ({}{hint}); stopping",
            found.len(),
            champions.len(),
            why.join(", ")
        ));
    }
    Ok((found, warnings))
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
            self.0.get(url).map(|b| b.as_bytes().to_vec()).ok_or_else(|| format!("{url}: http status: 404"))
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
        fetch_all(&fetch, "16.24", &[champion(1)], Duration::ZERO).unwrap();
        assert_eq!(fetch.0.get(), Some(MAX_BYTES as u64));
        assert_eq!(MAX_BYTES, 2 << 20);
    }

    #[test]
    fn a_champion_file_that_fails_for_any_reason_but_a_404_stops_the_build() {
        struct Down;
        impl Fetch for Down {
            fn get(&self, url: &str) -> Result<Vec<u8>, String> {
                Err(format!("{url}: http status: 503"))
            }
        }
        let err = fetch_all(&Down, "16.24", &[champion(3)], Duration::ZERO).unwrap_err();
        assert!(err.contains("C3") && err.contains("http status: 503") && err.contains("stopping"), "{err}");
    }

    #[test]
    fn a_champion_file_that_does_not_parse_is_skipped_with_a_warning() {
        let all = vec![champion(1)];
        let bodies = HashMap::from([(url("16.24", &all[0].alias), "{}".to_string())]);
        // One in one unread is under nine in ten, so this stops; the warning still names the cause.
        let err = fetch_all(&Fake(bodies.clone()), "16.24", &all, Duration::ZERO).unwrap_err();
        assert_eq!(
            err,
            "CommunityDragon champion files: only 0 of 1 read with spell tags (1 unreadable, the first: champion \
             file has no root CharacterRecord; a renamed field?); stopping"
        );
        let mut many: HashMap<String, String> =
            (2..11).map(|i| (url("16.24", &format!("C{i}")), GRAVES.to_string())).collect();
        many.extend(bodies);
        let ten: Vec<Champion> = (1..11).map(champion).collect();
        let (_, warnings) = fetch_all(&Fake(many), "16.24", &ten, Duration::ZERO).unwrap();
        assert!(
            warnings[0].contains("C1: no spell tags (champion file has no root CharacterRecord)"),
            "{warnings:?}"
        );
    }

    #[test]
    fn the_url_is_the_lowercased_alias() {
        assert_eq!(
            url("16.24", "MonkeyKing"),
            "https://raw.communitydragon.org/16.24/game/data/characters/monkeyking/monkeyking.bin.json"
        );
    }

    #[test]
    fn a_champion_without_a_file_is_skipped_but_many_stop_the_build() {
        let all: Vec<Champion> = (0..10).map(champion).collect();
        let mut bodies: HashMap<String, String> =
            all[..9].iter().map(|c| (url("16.24", &c.alias), GRAVES.to_string())).collect();
        let (found, warnings) = fetch_all(&Fake(bodies.clone()), "16.24", &all, Duration::ZERO).unwrap();
        assert_eq!(found.len(), 9);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("C9: no spell tags"), "{warnings:?}");
        bodies.remove(&url("16.24", "C8"));
        let err = fetch_all(&Fake(bodies), "16.24", &all, Duration::ZERO).unwrap_err();
        assert_eq!(
            err,
            "CommunityDragon champion files: only 8 of 10 read with spell tags (2 not found); stopping"
        );
    }

    /// Graves's file with the tags of these spells (0 = Q … 3 = R) taken off.
    fn graves_without(slots: &[usize]) -> String {
        let mut v: Value = serde_json::from_str(GRAVES).unwrap();
        let spells: Vec<String> = v["Characters/Graves/CharacterRecords/Root"]["spells"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s.as_str().unwrap().to_string())
            .collect();
        for &i in slots {
            v[spells[i].as_str()]["mSpell"].as_object_mut().unwrap().remove("mSpellTags");
        }
        v.to_string()
    }

    /// Ten champions, C0 to C9, each served Graves's file but for the ones given.
    fn ten_with(files: &[(i64, String)]) -> (Fake, Vec<Champion>) {
        let all: Vec<Champion> = (0..10).map(champion).collect();
        let mut bodies: HashMap<String, String> =
            all.iter().map(|c| (url("16.24", &c.alias), GRAVES.to_string())).collect();
        for (id, body) in files {
            bodies.insert(url("16.24", &format!("C{id}")), body.clone());
        }
        (Fake(bodies), all)
    }

    #[test]
    fn a_champion_whose_four_spells_have_no_tags_is_left_out_with_a_warning() {
        let (fake, all) = ten_with(&[(4, graves_without(&[0, 1, 2, 3]))]);
        let (found, warnings) = fetch_all(&fake, "16.24", &all, Duration::ZERO).unwrap();
        assert_eq!(found.len(), 9);
        assert!(!found.contains_key(&4));
        assert_eq!(
            warnings,
            ["C4: no spell tags (its file has none on Q, W, E or R); only hand lines for it"]
        );
    }

    #[test]
    fn one_tagged_spell_keeps_a_champion_and_a_tagged_passive_alone_does_not() {
        let mut passive_only: Value = serde_json::from_str(&graves_without(&[0, 1, 2, 3])).unwrap();
        passive_only["Characters/Graves/Spells/GravesPassiveAbility/GravesPassive"]["mSpell"]["mSpellTags"] =
            serde_json::json!(["Trait_Invisibility"]);
        let (fake, all) = ten_with(&[(1, graves_without(&[0, 1, 2])), (2, passive_only.to_string())]);
        let (found, warnings) = fetch_all(&fake, "16.24", &all, Duration::ZERO).unwrap();
        assert!(found[&1].slots[3].contains("Trait_Ultimate") && found[&1].slots[0].is_empty());
        assert!(!found.contains_key(&2));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("C2: no spell tags (its file has none"), "{warnings:?}");
    }

    #[test]
    fn a_renamed_tag_field_stops_the_build_with_a_keyed_stop() {
        let renamed = GRAVES.replace("mSpellTags", "mSpellTraits");
        let every: Vec<(i64, String)> = (0..10).map(|i| (i, renamed.clone())).collect();
        let (fake, all) = ten_with(&every);
        let err = fetch_all(&fake, "16.24", &all, Duration::ZERO).unwrap_err();
        assert_eq!(
            err,
            "CommunityDragon champion files: only 0 of 10 read with spell tags (10 with no tags on Q, W, E or R; a \
             renamed field?); stopping"
        );
        // data-action reads `<url>: …` as a download another day may fix; this must stay a keyed stop.
        assert!(!err.contains("://"), "{err}");
        // Two of ten is past the floor too.
        let (fake, all) = ten_with(&[(3, renamed.clone()), (7, renamed)]);
        let err = fetch_all(&fake, "16.24", &all, Duration::ZERO).unwrap_err();
        assert!(
            err.contains(
                "only 8 of 10 read with spell tags (2 with no tags on Q, W, E or R; a renamed field?)"
            ),
            "{err}"
        );
        // A renamed spell list in the root record reads the same way.
        let no_list = GRAVES.replace("\"spells\"", "\"mSpells\"");
        let every: Vec<(i64, String)> = (0..10).map(|i| (i, no_list.clone())).collect();
        let (fake, all) = ten_with(&every);
        assert!(fetch_all(&fake, "16.24", &all, Duration::ZERO).unwrap_err().contains("only 0 of 10"));
    }
}
