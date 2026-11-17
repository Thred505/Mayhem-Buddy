//! Augment text, from Mayhem's mode data (kiwi.bin.json) and the game's string table.

use serde_json::Value;
use std::collections::HashMap;

pub const KIWI_BIN_URL: &str =
    "https://raw.communitydragon.org/latest/game/maps/modespecificdata/kiwi.bin.json";
pub const STRINGTABLE_URL: &str =
    "https://raw.communitydragon.org/latest/game/en_us/data/menu/en_us/lol.stringtable.json";

/// Augment id -> tooltip text with Riot's markup (`<scaleAP>`, `<speed>`, …) still in it.
///
/// Each `AugmentData` entry in the bin has an `AugmentPlatformId` (the id everywhere else) and a
/// `DescriptionTra` key; that key, lowercased, finds the text in the string table.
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
                    let key =
                        map.get("DescriptionTra").or(map.get("AugmentTooltipTra")).and_then(Value::as_str);
                    if let (Some(id), Some(key)) = (id, key)
                        && let Some(text) = lowered.get(&key.to_lowercase())
                    {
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

#[cfg(test)]
mod tests {
    use super::*;

    const BIN: &str = r#"{"Maps/ModeSpecificData/Augments/ARAM_LegDay": {
        "AugmentNameId": "ARAM_LegDay", "DescriptionTra": "Cherry_LegDay_Tooltip",
        "AugmentPlatformId": 1305, "__type": "AugmentData"},
      "nested": {"list": [{"AugmentPlatformId": 1001, "AugmentTooltipTra": "Kiwi_Veil_Tooltip", "__type": "AugmentData"},
                          {"AugmentPlatformId": 1002, "DescriptionTra": "Missing_Key", "__type": "AugmentData"},
                          {"AugmentPlatformId": 9, "DescriptionTra": "Cherry_LegDay_Tooltip", "__type": "SomethingElse"}]}}"#;
    const TABLE: &str = r#"{"entries": {"cherry_legday_tooltip": "Gain <speed>Movement Speed</speed>.",
                                        "kiwi_veil_tooltip": "Gain a <shield>Shield</shield>."}}"#;

    #[test]
    fn finds_text_for_every_augment_entry_anywhere_in_the_bin() {
        let texts = augment_texts(BIN, TABLE).unwrap();
        assert_eq!(texts.len(), 2);
        assert_eq!(texts[&1305], "Gain <speed>Movement Speed</speed>.");
        assert_eq!(texts[&1001], "Gain a <shield>Shield</shield>.");
    }

    #[test]
    fn fails_when_nothing_matches() {
        assert!(augment_texts("{}", TABLE).is_err());
        assert!(augment_texts(BIN, "{}").unwrap_err().contains("no entries"));
    }
}
