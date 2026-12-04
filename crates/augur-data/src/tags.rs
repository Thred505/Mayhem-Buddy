//! Synergy tags: drafted from augment text by keyword rules, then the group's edits on top.

use augur_core::pack::Augment;
use regex::Regex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

/// Every tag Augur knows, in the order they are listed.
pub const VOCABULARY: [&str; 12] = [
    "ap",
    "ad",
    "on-hit",
    "crit",
    "attack-speed",
    "haste",
    "tank",
    "heal",
    "shield",
    "mobility",
    "burn",
    "execute",
];

/// A tag applies when the text uses one of its markup tags (`<scaleAP>`, lowercased here) or
/// its words match.
struct Rule {
    tag: &'static str,
    markup: &'static [&'static str],
    words: &'static str,
}

const RULES: [Rule; 12] = [
    Rule { tag: "ap", markup: &["scaleap", "scaleaf"], words: r"\bability power\b|\badaptive force\b" },
    Rule {
        tag: "ad",
        markup: &["scalead", "scaleaf", "scalelethality"],
        words: r"\battack damage\b|\blethality\b|\badaptive force\b",
    },
    Rule { tag: "on-hit", markup: &["onhit"], words: r"\bon-hit\b" },
    Rule { tag: "crit", markup: &["crit"], words: r"\bcrit(ical|s)?\b" },
    Rule { tag: "attack-speed", markup: &["attackspeed"], words: r"\battack speed\b" },
    Rule { tag: "haste", markup: &["scaleabilityhaste"], words: r"\bability haste\b" },
    Rule {
        tag: "tank",
        markup: &["scalehealth", "scalearmor", "scalemr"],
        words: r"\b(max|bonus) health\b|\barmor\b|\bmagic resist\b|\btenacity\b",
    },
    Rule {
        tag: "heal",
        markup: &["healing", "lifesteal", "omnivamp", "scalehealing"],
        words: r"\bheal(s|ing|ed)?\b|\bomnivamp\b|\blife ?steal\b",
    },
    Rule { tag: "shield", markup: &["shield"], words: r"\bshield(s|ed|ing)?\b" },
    Rule { tag: "mobility", markup: &["speed"], words: r"\bmovement speed\b|\bdash(es|ing)?\b" },
    Rule { tag: "burn", markup: &[], words: r"\bburn(s|ing)?\b" },
    Rule { tag: "execute", markup: &[], words: r"\bexecut(e|es|ing)\b" },
];

static WORDS: LazyLock<Vec<Regex>> =
    LazyLock::new(|| RULES.iter().map(|r| Regex::new(r.words).expect("rule regex")).collect());
static MARKUP_NAME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<([A-Za-z]+)").unwrap());
static MARKUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").unwrap());

/// Tags for one augment's text, in `VOCABULARY` order.
pub fn draft(text: &str) -> Vec<String> {
    let markup: Vec<String> = MARKUP_NAME.captures_iter(text).map(|c| c[1].to_lowercase()).collect();
    let plain = MARKUP.replace_all(text, " ").to_lowercase();
    RULES
        .iter()
        .zip(WORDS.iter())
        .filter(|(rule, words)| {
            rule.markup.iter().any(|m| markup.iter().any(|x| x == m)) || words.is_match(&plain)
        })
        .map(|(rule, _)| rule.tag.to_string())
        .collect()
}

/// Augment id -> drafted tags. Augments without text get no tags.
pub fn draft_all(augments: &[Augment], texts: &HashMap<i64, String>) -> BTreeMap<i64, Vec<String>> {
    augments.iter().map(|a| (a.id, texts.get(&a.id).map(|t| draft(t)).unwrap_or_default())).collect()
}

/// The contents of data/tags.auto.json: `{"<id>": {"name": …, "tags": […]}}`, one entry per
/// augment, so each patch's changes show up as a readable diff.
pub fn auto_json(augments: &[Augment], auto: &BTreeMap<i64, Vec<String>>) -> String {
    let map: serde_json::Map<String, Value> = augments
        .iter()
        .map(|a| {
            let tags = auto.get(&a.id).cloned().unwrap_or_default();
            (a.id.to_string(), json!({"name": a.name, "tags": tags}))
        })
        .collect();
    serde_json::to_string_pretty(&Value::Object(map)).unwrap() + "\n"
}

/// data/tags.edits.json: `{"<augment name>": ["tag", …]}`. An entry replaces that augment's
/// drafted tags; `[]` removes them all. Unknown tags, a tag listed twice, and two names that differ
/// only in case are errors.
pub fn load_edits(json: &str) -> Result<BTreeMap<String, Vec<String>>, String> {
    let Entries(entries) = serde_json::from_str(json).map_err(|e| format!("tags.edits.json: {e}"))?;
    let mut seen: BTreeMap<String, &str> = BTreeMap::new();
    for (name, tags) in &entries {
        if let Some(bad) = tags.iter().find(|t| !VOCABULARY.contains(&t.as_str())) {
            return Err(format!(
                "tags.edits.json: \"{name}\" has unknown tag \"{bad}\" (known: {})",
                VOCABULARY.join(", ")
            ));
        }
        if let Some((_, twice)) = tags.iter().enumerate().find(|(i, t)| tags[..*i].contains(t)) {
            return Err(format!("tags.edits.json: \"{name}\" lists \"{twice}\" twice"));
        }
        if let Some(other) = seen.insert(name.to_lowercase(), name) {
            return Err(if other == name {
                format!("tags.edits.json: \"{name}\" is listed twice")
            } else {
                format!("tags.edits.json: \"{other}\" and \"{name}\" are the same augment")
            });
        }
    }
    Ok(entries.into_iter().collect())
}

/// The edits in file order with repeated names kept; reading straight into a map would quietly
/// keep only the last of two entries with the same name.
struct Entries(Vec<(String, Vec<String>)>);

impl<'de> serde::Deserialize<'de> for Entries {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Entries, D::Error> {
        struct InOrder;
        impl<'de> serde::de::Visitor<'de> for InOrder {
            type Value = Entries;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object of augment names to tag lists")
            }
            fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Entries, M::Error> {
                let mut out = Vec::new();
                while let Some(entry) = map.next_entry::<String, Vec<String>>()? {
                    out.push(entry);
                }
                Ok(Entries(out))
            }
        }
        d.deserialize_map(InOrder)
    }
}

/// Sets each augment's tags: its edit if there is one (by name, ignoring case), else its draft.
/// Returns a warning for each edit that matches no augment.
pub fn apply(
    augments: &mut [Augment],
    auto: &BTreeMap<i64, Vec<String>>,
    edits: &BTreeMap<String, Vec<String>>,
) -> Vec<String> {
    for a in augments.iter_mut() {
        let edit = edits.iter().find(|(name, _)| name.eq_ignore_ascii_case(&a.name));
        a.tags = match edit {
            Some((_, tags)) => tags.clone(),
            None => auto.get(&a.id).cloned().unwrap_or_default(),
        };
    }
    edits
        .keys()
        .filter(|name| !augments.iter().any(|a| a.name.eq_ignore_ascii_case(name)))
        .map(|name| format!("tags.edits.json: no augment is called \"{name}\""))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::pack::Rarity;

    fn aug(id: i64, name: &str) -> Augment {
        Augment { id, name: name.into(), rarity: Rarity::Silver, tags: vec![] }
    }

    #[test]
    fn rules_follow_the_vocabulary_order() {
        let tags: Vec<&str> = RULES.iter().map(|r| r.tag).collect();
        assert_eq!(tags, VOCABULARY);
    }

    #[test]
    fn drafts_from_markup() {
        // Real 16.22 text (Hand of Baron).
        let text = "Gain <scaleAP>@AFAmp*100@% Adaptive Force</scaleAP>. Nearby allied minions are greatly empowered.";
        assert_eq!(draft(text), vec!["ap", "ad"]);
        assert_eq!(
            draft(
                "Gain <speed>@MovementSpeed*100@% Movement Speed</speed> towards enemies below <health>@HealthThreshold*100@% health</health>."
            ),
            vec!["mobility"]
        );
    }

    #[test]
    fn drafts_from_words_on_word_boundaries() {
        assert_eq!(draft("Your attacks heal you and Critical Strikes burn."), vec!["crit", "heal", "burn"]);
        // "health" alone is not "heal", and "dashboard" is not "dash".
        assert!(draft("Gain health from the dashboard.").is_empty());
        assert_eq!(draft("Gain 30 Ability Haste."), vec!["haste"]);
    }

    #[test]
    fn edits_replace_drafts_and_unknown_names_warn() {
        let mut augs = vec![aug(1, "Magic Missile"), aug(2, "Blade Waltz")];
        let auto = BTreeMap::from([(1, vec!["ap".to_string()]), (2, vec!["ad".to_string()])]);
        let edits = load_edits(r#"{"blade waltz": ["ad", "mobility"], "Gone Augment": []}"#).unwrap();
        let warnings = apply(&mut augs, &auto, &edits);
        assert_eq!(augs[0].tags, vec!["ap"]);
        assert_eq!(augs[1].tags, vec!["ad", "mobility"]);
        assert_eq!(warnings, vec!["tags.edits.json: no augment is called \"Gone Augment\""]);
    }

    #[test]
    fn edits_naming_an_augment_twice_or_a_tag_twice_are_refused() {
        let err = load_edits(r#"{"Magic Missile": ["ap"], "magic missile": ["ad"]}"#).unwrap_err();
        assert!(err.contains("are the same augment"), "{err}");
        let err = load_edits(r#"{"Magic Missile": ["ap"], "Magic Missile": ["ad"]}"#).unwrap_err();
        assert!(err.contains("\"Magic Missile\" is listed twice"), "{err}");
        assert!(load_edits("[]").unwrap_err().starts_with("tags.edits.json"));
        let err = load_edits(r#"{"Magic Missile": ["ap", "burn", "ap"]}"#).unwrap_err();
        assert!(err.contains("lists \"ap\" twice"), "{err}");
    }

    #[test]
    fn edits_with_unknown_tags_are_refused() {
        let err = load_edits(r#"{"Magic Missile": ["magic"]}"#).unwrap_err();
        assert!(err.contains("unknown tag \"magic\""));
    }

    #[test]
    fn auto_json_lists_every_augment_by_id() {
        let augs = vec![aug(1, "Magic Missile"), aug(2, "Blade Waltz")];
        let auto = BTreeMap::from([(1, vec!["ap".to_string()])]);
        let v: Value = serde_json::from_str(&auto_json(&augs, &auto)).unwrap();
        assert_eq!(v["1"]["tags"], json!(["ap"]));
        assert_eq!(v["2"]["name"], "Blade Waltz");
        assert_eq!(v["2"]["tags"], json!([]));
    }
}
