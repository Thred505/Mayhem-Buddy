//! Per-champion facts from Riot's Data Dragon `championFull.json`: roles, Q/W/E/R base cooldowns
//! by rank, and for the card reasons each spell's name, text, ranges and cooldowns, the passive's
//! text, the resource and the attack range.

use augur_core::styles::Cooldowns;
use serde_json::Value;
use std::collections::BTreeMap;

/// Data Dragon's champion tags, lowercased. A generic style's roles must come from this list.
pub const ROLES: [&str; 6] = ["assassin", "fighter", "mage", "marksman", "support", "tank"];

/// `championFull.json` is about 2.1 MiB.
pub const FULL_MAX_BYTES: u64 = 24 * 1024 * 1024;

pub fn full_url(version: &str) -> String {
    format!("https://ddragon.leagueoflegends.com/cdn/{version}/data/en_US/championFull.json")
}

/// One spell as Data Dragon lists it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spell {
    /// "Smoke Screen"; a spell with two forms reads "A / B".
    pub name: String,
    /// With Riot's markup and `{{ … }}` placeholders.
    pub description: String,
    pub tooltip: String,
    /// The numbers in `range`. 25000 stands for "self" and for very long spells alike.
    pub range: Vec<f64>,
    /// Every listed cooldown, ammo spells included.
    pub cooldown: Vec<f64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChampionFacts {
    pub roles: Vec<String>,
    pub cooldowns: Cooldowns,
    /// "Mana", "Energy", "None", …
    pub partype: String,
    pub attack_range: f64,
    /// The passive's description, with markup.
    pub passive: String,
    /// Q, W, E, R, as listed.
    pub spells: Vec<Spell>,
}

fn text_at(v: &Value, pointer: &str) -> String {
    v.pointer(pointer).and_then(Value::as_str).unwrap_or("").to_string()
}

fn numbers(v: &Value, key: &str) -> Vec<f64> {
    v.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_f64).collect()
}

/// Champion id -> facts. Spells come in Q, W, E, R order; Q/W/E keep five ranks and R three. A
/// spell that charges ammo (`maxammo` above 0) or lists too few ranks is left empty, so the
/// build treats it as having no plain cooldown.
pub fn champions(full_json: &str) -> Result<BTreeMap<i64, ChampionFacts>, String> {
    let root: Value = serde_json::from_str(full_json).map_err(|e| format!("championFull.json: {e}"))?;
    let data = root.get("data").and_then(Value::as_object).ok_or("championFull.json has no data")?;
    let mut out = BTreeMap::new();
    for champ in data.values() {
        let Some(id) = champ.get("key").and_then(Value::as_str).and_then(|k| k.parse::<i64>().ok()) else {
            continue;
        };
        let roles = champ
            .get("tags")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| Some(t.as_str()?.to_lowercase()))
            .collect();
        let spells: Vec<&Value> =
            champ.get("spells").and_then(Value::as_array).into_iter().flatten().collect();
        let ranks = |slot: usize, count: usize| -> Vec<f64> {
            let Some(spell) = spells.get(slot) else { return Vec::new() };
            let ammo = spell.get("maxammo").and_then(Value::as_str).and_then(|a| a.parse::<i64>().ok());
            if ammo.is_some_and(|a| a > 0) {
                return Vec::new();
            }
            let times: Vec<f64> = spell
                .get("cooldown")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .collect();
            if times.len() >= count { times[..count].to_vec() } else { Vec::new() }
        };
        let cooldowns = Cooldowns { q: ranks(0, 5), w: ranks(1, 5), e: ranks(2, 5), r: ranks(3, 3) };
        let spells = spells
            .iter()
            .map(|s| Spell {
                name: text_at(s, "/name"),
                description: text_at(s, "/description"),
                tooltip: text_at(s, "/tooltip"),
                range: numbers(s, "range"),
                cooldown: numbers(s, "cooldown"),
            })
            .collect();
        out.insert(
            id,
            ChampionFacts {
                roles,
                cooldowns,
                partype: text_at(champ, "/partype"),
                attack_range: champ.pointer("/stats/attackrange").and_then(Value::as_f64).unwrap_or(0.0),
                passive: text_at(champ, "/passive/description"),
                spells,
            },
        );
    }
    if out.is_empty() {
        return Err("championFull.json has no champions".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Real values (Data Dragon 16.23.1), cut down.
    const FULL: &str = r#"{"data": {
      "Ezreal": {"key": "81", "tags": ["Marksman", "Mage"], "spells": [
        {"id": "EzrealQ", "cooldown": [5.5, 5.25, 5, 4.75, 4.5], "maxammo": "-1"},
        {"id": "EzrealW", "cooldown": [8, 8, 8, 8, 8], "maxammo": "-1"},
        {"id": "EzrealE", "cooldown": [26, 23, 20, 17, 14], "maxammo": "-1"},
        {"id": "EzrealR", "cooldown": [120, 105, 90], "maxammo": "-1"}]},
      "Karthus": {"key": "30", "tags": ["Mage"], "spells": [
        {"id": "KarthusLayWasteA1", "cooldown": [0, 0, 0, 0, 0], "maxammo": "2"},
        {"id": "KarthusWallOfPain", "cooldown": [15, 15, 15, 15, 15], "maxammo": "-1"},
        {"id": "KarthusDefile", "cooldown": [0.5, 0.5, 0.5, 0.5, 0.5], "maxammo": "-1"},
        {"id": "KarthusFallenOne", "cooldown": [200, 180, 160], "maxammo": "-1"}]},
      "Yuumi": {"key": "350", "tags": ["Support", "Mage"], "spells": [
        {"id": "YuumiQ", "cooldown": [6.5, 6.5, 6.5, 6.5, 6.5, 6.5], "maxammo": "-1"},
        {"id": "YuumiW", "cooldown": [0, 0, 0, 0, 0], "maxammo": "-1"},
        {"id": "YuumiE", "cooldown": [10, 10], "maxammo": "0"}]},
      "Broken": {"tags": ["Mage"], "spells": []}
    }}"#;

    // Graves (Data Dragon 16.23.1), cut down.
    const GRAVES: &str = r#"{"data": {"Graves": {"key": "104", "tags": ["Marksman"], "partype": "Mana",
      "stats": {"attackrange": 425},
      "passive": {"name": "New Destiny", "description": "Graves's shotgun fires several bullets."},
      "spells": [
        {"name": "End of the Line", "description": "Graves fires a powder round.",
         "tooltip": "Deals {{ totaldamage }} damage.", "range": [925, 925, 925, 925, 925],
         "cooldown": [13, 11.25, 9.5, 7.75, 6], "maxammo": "-1"},
        {"name": "Smoke Screen", "description": "Graves throws a smoke canister.",
         "tooltip": "<status>Slows</status> by {{ e2 }}%.", "range": [950, 950, 950, 950, 950],
         "cooldown": [26, 24, 22, 20, 18], "maxammo": "-1"},
        {"name": "Quickdraw", "description": "Graves dashes forward.", "tooltip": "",
         "range": [425, 425, 425, 425, 425], "cooldown": [16, 15, 14, 13, 12], "maxammo": "-1"},
        {"name": "Collateral Damage", "description": "Graves fires an explosive shell.", "tooltip": "",
         "range": [1000, 1000, 1000], "cooldown": [100, 80, 60], "maxammo": "-1"}]}}}"#;

    #[test]
    fn keeps_what_the_card_reasons_read() {
        let g = &champions(GRAVES).unwrap()[&104];
        assert_eq!((g.partype.as_str(), g.attack_range), ("Mana", 425.0));
        assert_eq!(g.passive, "Graves's shotgun fires several bullets.");
        let names: Vec<&str> = g.spells.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["End of the Line", "Smoke Screen", "Quickdraw", "Collateral Damage"]);
        assert_eq!(g.spells[1].tooltip, "<status>Slows</status> by {{ e2 }}%.");
        assert_eq!(g.spells[0].range, vec![925.0; 5]);
        assert_eq!(g.spells[3].cooldown, vec![100.0, 80.0, 60.0]);
        assert_eq!(g.cooldowns.r, vec![100.0, 80.0, 60.0], "the cooldown ranks stay as they were");
        let karthus = &champions(FULL).unwrap()[&30];
        assert_eq!(
            (karthus.partype.as_str(), karthus.passive.as_str()),
            ("", ""),
            "missing fields are empty"
        );
    }

    #[test]
    fn reads_roles_and_cooldowns_by_rank() {
        let all = champions(FULL).unwrap();
        let ez = &all[&81];
        assert_eq!(ez.roles, vec!["marksman", "mage"]);
        assert_eq!(ez.cooldowns.q, vec![5.5, 5.25, 5.0, 4.75, 4.5]);
        assert_eq!(ez.cooldowns.w, vec![8.0; 5]);
        assert_eq!(ez.cooldowns.r, vec![120.0, 105.0, 90.0]);
    }

    #[test]
    fn ammo_spells_and_short_lists_are_left_empty() {
        let all = champions(FULL).unwrap();
        assert!(all[&30].cooldowns.q.is_empty()); // Karthus Q charges ammo
        assert_eq!(all[&30].cooldowns.e, vec![0.5; 5]);
        let yuumi = &all[&350].cooldowns;
        assert_eq!(yuumi.q, vec![6.5; 5]); // a sixth rank is ignored
        assert_eq!(yuumi.w, vec![0.0; 5]); // zero stays zero; the build flags it
        assert!(yuumi.e.is_empty() && yuumi.r.is_empty());
        assert_eq!(all.len(), 3); // "Broken" has no key
    }

    #[test]
    fn fails_without_champions() {
        assert!(champions(r#"{"data": {}}"#).unwrap_err().contains("no champions"));
        assert!(champions("[]").unwrap_err().contains("no data"));
    }

    #[test]
    fn full_url_is_per_version() {
        assert!(full_url("16.23.1").ends_with("/cdn/16.23.1/data/en_US/championFull.json"));
    }
}
