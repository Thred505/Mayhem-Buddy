//! Augment text, from Mayhem's mode data (kiwi.bin.json) and the game's string table.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// Both come from the build's patch folder ("16.24").
pub fn kiwi_bin_url(folder: &str) -> String {
    format!("https://raw.communitydragon.org/{folder}/game/maps/modespecificdata/kiwi.bin.json")
}

pub fn stringtable_url(folder: &str) -> String {
    format!("https://raw.communitydragon.org/{folder}/game/en_us/data/menu/en_us/lol.stringtable.json")
}

/// Download caps. `kiwi.bin.json` is about 10 MiB and the string table about 32 MiB.
pub const KIWI_BIN_MAX_BYTES: u64 = 64 * 1024 * 1024;
pub const STRINGTABLE_MAX_BYTES: u64 = 128 * 1024 * 1024;

/// Augment id -> tooltip text with Riot's markup (`<scaleAP>`, `<speed>`, …) still in it.
///
/// Each `AugmentData` entry in the bin has an `AugmentPlatformId` (the id everywhere else) and a
/// `DescriptionTra` and/or `AugmentTooltipTra` key; the first that the string table has (looked up
/// lowercased) gives the text. Some entries name a `DescriptionTra` the table lacks.
pub fn augment_texts(kiwi_bin: &str, stringtable: &str) -> Result<HashMap<i64, String>, String> {
    let bin: Value = serde_json::from_str(kiwi_bin).map_err(|e| format!("kiwi.bin.json: {e}"))?;
    let table: Value = serde_json::from_str(stringtable).map_err(|e| format!("lol.stringtable.json: {e}"))?;
    let entries =
        table.get("entries").and_then(Value::as_object).ok_or("lol.stringtable.json has no entries")?;
    let lowered: HashMap<String, &str> =
        entries.iter().filter_map(|(k, v)| Some((k.to_lowercase(), v.as_str()?))).collect();

    let mut out = HashMap::new();
    let mut stack = vec![&bin];
    while let Some(node) = stack.pop() {
        match node {
            Value::Object(map) => {
                if map.get("__type").and_then(Value::as_str) == Some("AugmentData") {
                    let id = map.get("AugmentPlatformId").and_then(Value::as_i64);
                    let text = ["DescriptionTra", "AugmentTooltipTra"]
                        .iter()
                        .filter_map(|k| map.get(*k).and_then(Value::as_str))
                        .find_map(|key| lowered.get(&key.to_lowercase()));
                    if let (Some(id), Some(text)) = (id, text) {
                        out.insert(id, text.to_string());
                    }
                }
                stack.extend(map.values());
            }
            Value::Array(items) => stack.extend(items.iter()),
            _ => {}
        }
    }
    if out.is_empty() {
        return Err("no augment text found in kiwi.bin.json".into());
    }
    Ok(out)
}

/// Augment id -> each data value of its root spell (the numbers behind `@Name@` in its text), first
/// value only, rounded to 6 decimals. E.g. Archmage -> {"RefundPercent": 0.3}, Recursion ->
/// {"AbilityHaste": 60}.
///
/// Each `AugmentData` entry names its `RootSpell`, a key in the same bin whose
/// `mSpell.DataValues` is a list of `{name, values}`.
pub fn augment_values(kiwi_bin: &str) -> Result<HashMap<i64, BTreeMap<String, f64>>, String> {
    let bin: Value = serde_json::from_str(kiwi_bin).map_err(|e| format!("kiwi.bin.json: {e}"))?;
    let top = bin.as_object().ok_or("kiwi.bin.json is not an object")?;
    let mut out = HashMap::new();
    for entry in top.values().filter(|v| v.get("__type").and_then(Value::as_str) == Some("AugmentData")) {
        let Some(id) = entry.get("AugmentPlatformId").and_then(Value::as_i64) else { continue };
        let Some(spell) = entry.get("RootSpell").and_then(Value::as_str).and_then(|k| top.get(k)) else {
            continue;
        };
        let values: BTreeMap<String, f64> = spell
            .pointer("/mSpell/DataValues")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|dv| {
                let name = dv.get("name")?.as_str()?;
                let first = dv.get("values")?.as_array()?.first()?.as_f64()?;
                // The bin stores 32-bit floats: 0.30000001192092896 is 0.3.
                Some((name.to_string(), (first * 1e6).round() / 1e6))
            })
            .collect();
        out.insert(id, values);
    }
    if out.is_empty() {
        return Err("no augment data values found in kiwi.bin.json".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_data_and_string_table_come_from_one_patch_folder() {
        assert_eq!(
            kiwi_bin_url("16.24"),
            "https://raw.communitydragon.org/16.24/game/maps/modespecificdata/kiwi.bin.json"
        );
        assert_eq!(
            stringtable_url("16.24"),
            "https://raw.communitydragon.org/16.24/game/en_us/data/menu/en_us/lol.stringtable.json"
        );
    }

    const BIN: &str = r#"{"Maps/ModeSpecificData/Augments/ARAM_LegDay": {
        "AugmentNameId": "ARAM_LegDay", "DescriptionTra": "Cherry_LegDay_Tooltip",
        "AugmentPlatformId": 1305, "__type": "AugmentData"},
      "nested": {"list": [{"AugmentPlatformId": 1001, "AugmentTooltipTra": "Kiwi_Veil_Tooltip", "__type": "AugmentData"},
                          {"AugmentPlatformId": 1002, "DescriptionTra": "Missing_Key", "__type": "AugmentData"},
                          {"AugmentPlatformId": 1003, "DescriptionTra": "Missing_Summary",
                           "AugmentTooltipTra": "Kiwi_Boomerang_Tooltip", "__type": "AugmentData"},
                          {"AugmentPlatformId": 9, "DescriptionTra": "Cherry_LegDay_Tooltip", "__type": "SomethingElse"}]}}"#;
    const TABLE: &str = r#"{"entries": {"cherry_legday_tooltip": "Gain <speed>Movement Speed</speed>.",
                                        "kiwi_veil_tooltip": "Gain a <shield>Shield</shield>.",
                                        "kiwi_boomerang_tooltip": "Throw a boomerang."}}"#;

    #[test]
    fn finds_text_for_every_augment_entry_anywhere_in_the_bin() {
        let texts = augment_texts(BIN, TABLE).unwrap();
        assert_eq!(texts.len(), 3);
        assert_eq!(
            texts[&1003], "Throw a boomerang.",
            "a description the table lacks falls back to the tooltip"
        );
        assert_eq!(texts[&1305], "Gain <speed>Movement Speed</speed>.");
        assert_eq!(texts[&1001], "Gain a <shield>Shield</shield>.");
    }

    const VALUES_BIN: &str = r#"{
      "Maps/ModeSpecificData/Augments/ARAM_Archmage": {"__type": "AugmentData", "AugmentPlatformId": 2087,
          "RootSpell": "Maps/ModeSpecificData/Augments/ARAM_Archmage/Augment_ARAM_Archmage"},
      "Maps/ModeSpecificData/Augments/ARAM_Archmage/Augment_ARAM_Archmage": {"__type": "SpellObject",
          "mSpell": {"DataValues": [{"name": "RefundPercent", "values": [0.30000001192092896, 0.3]},
                                    {"name": "Tooltip"}, {"name": "MaxLevel", "values": [1.0]}]}},
      "Maps/ModeSpecificData/Augments/ARAM_Lost": {"__type": "AugmentData", "AugmentPlatformId": 9,
          "RootSpell": "Nowhere"}
    }"#;

    #[test]
    fn reads_each_augments_data_values() {
        let values = augment_values(VALUES_BIN).unwrap();
        assert_eq!(values.len(), 1);
        let archmage = &values[&2087];
        assert_eq!(archmage["RefundPercent"], 0.3);
        assert_eq!(archmage["MaxLevel"], 1.0);
        assert!(!archmage.contains_key("Tooltip"));
        assert!(augment_values("{}").is_err());
    }

    #[test]
    fn fails_when_nothing_matches() {
        assert!(augment_texts("{}", TABLE).is_err());
        assert!(augment_texts(BIN, "{}").unwrap_err().contains("no entries"));
    }
}
