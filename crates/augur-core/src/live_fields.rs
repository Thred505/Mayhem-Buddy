//! The field names in a Live Client answer, never its values: what the game sends, for the logs.

use serde_json::{Map, Value};
use std::collections::{BTreeSet, HashSet};

/// Fields deeper than this are cut (the Live Client's go about 5 deep).
pub const DEPTH: usize = 12;
/// The names written stop at about this many bytes.
pub const BYTES: usize = 64 * 1024;

/// An answer's field names: each field's path from the top, `.` between keys and `[]` for an array's
/// items (`allPlayers[].items[].itemID`), sorted and once each.
#[derive(Debug, Default, PartialEq)]
pub struct Fields {
    /// The paths, sorted, once each.
    pub names: Vec<String>,
    /// Keys left out, each once where it is, with all under them: not a plain name (letters, digits
    /// and `_`, 1 to 64), an id (all digits, or 6 or more), or a text value in the answer, as a
    /// player's name is.
    pub left_out: usize,
    /// Fields past `DEPTH`, or past `BYTES` of names, each once.
    pub cut: usize,
}

/// The field names in `json`; `None` when it isn't JSON.
pub fn fields(json: &str) -> Option<Fields> {
    let v: Value = serde_json::from_str(json).ok()?;
    let mut texts = HashSet::new();
    gather_texts(&v, &mut texts);
    let mut walk = Walk { texts, ..Walk::default() };
    if let Value::Object(map) = &v {
        walk.object(map, "", 0);
    }
    Some(Fields {
        names: walk.names.into_iter().collect(),
        left_out: walk.left_out.len(),
        cut: walk.cut.len(),
    })
}

/// Every text value in `v` in the forms a key could take: lowercased, each part of a Riot id
/// (`Name#TAG`), and those without spaces, `_` and `#`.
fn gather_texts(v: &Value, texts: &mut HashSet<String>) {
    match v {
        Value::String(s) => {
            let lower = s.to_lowercase();
            for part in lower.split('#').chain([lower.as_str()]) {
                texts.insert(fold(part));
                texts.insert(part.to_string());
            }
        }
        Value::Array(items) => items.iter().for_each(|i| gather_texts(i, texts)),
        Value::Object(map) => map.values().for_each(|i| gather_texts(i, texts)),
        _ => {}
    }
}

/// `text` without its spaces, `_` and `#`.
fn fold(text: &str) -> String {
    text.chars().filter(|c| *c != ' ' && *c != '_' && *c != '#').collect()
}

/// A key that can be written: letters, digits and `_`, 1 to 64 of them.
fn plain(key: &str) -> bool {
    (1..=64).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

#[derive(Default)]
struct Walk {
    texts: HashSet<String>,
    names: BTreeSet<String>,
    bytes: usize,
    /// The keys left out, by where they are and what they are: kept here only to count them.
    left_out: HashSet<(String, String)>,
    /// The paths cut.
    cut: HashSet<String>,
}

impl Walk {
    fn object(&mut self, map: &Map<String, Value>, path: &str, depth: usize) {
        let mut walked = false;
        for (key, v) in map {
            // A key that names a player (or anything the answer also sends as text), or an id (all
            // digits, or 6 or more of them), never goes in.
            let lower = key.to_lowercase();
            let digits = key.bytes().filter(u8::is_ascii_digit).count();
            if !plain(key)
                || digits == key.len()
                || digits >= 6
                || self.texts.contains(&lower)
                || self.texts.contains(&fold(&lower))
            {
                self.left_out.insert((path.to_string(), key.clone()));
                continue;
            }
            walked = true;
            let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
            self.value(v, &path, depth + 1);
        }
        // An object with nothing to walk under it is still a field the answer has.
        if !walked && !path.is_empty() {
            self.name(path);
        }
    }

    fn value(&mut self, v: &Value, path: &str, depth: usize) {
        if depth > DEPTH {
            self.cut.insert(path.to_string());
            return;
        }
        match v {
            Value::Object(map) => self.object(map, path, depth),
            Value::Array(items) => {
                let path = format!("{path}[]");
                if items.is_empty() {
                    self.name(&path);
                }
                items.iter().for_each(|i| self.value(i, &path, depth + 1));
            }
            _ => self.name(path),
        }
    }

    fn name(&mut self, path: &str) {
        if self.names.contains(path) {
            return;
        }
        if self.bytes + path.len() + 1 > BYTES {
            self.cut.insert(path.to_string());
            return;
        }
        self.bytes += path.len() + 1;
        self.names.insert(path.to_string());
    }
}

impl Fields {
    /// The names, one a line, after a line that says what they are.
    pub fn text(&self) -> String {
        let mut text = format!("# Live Client field names, no values: {}\n", self.names.len());
        for name in &self.names {
            text.push_str(name);
            text.push('\n');
        }
        text
    }

    /// The names with "augment" in them, any case, in order.
    pub fn augment_names(&self) -> Vec<&str> {
        self.names.iter().map(String::as_str).filter(|n| n.to_lowercase().contains("augment")).collect()
    }

    /// The log line for the names: how many, saved to `file` or not saved, and those with
    /// "augment" in them.
    pub fn line(&self, file: Option<&str>) -> String {
        let augment = self.augment_names();
        let listed = match augment.len() {
            0 => "none".to_string(),
            n if n <= 10 => augment.join(", "),
            n => format!("{} and {} more", augment[..10].join(", "), n - 10),
        };
        let saved = file.map_or_else(|| ", not saved".to_string(), |file| format!(" saved to {file}"));
        let mut line = format!(
            "Live Client fields: {} names{saved}; with \"augment\" in the name: {listed}",
            self.names.len()
        );
        if self.left_out > 0 {
            line.push_str(&format!("; {} keys left out", self.left_out));
        }
        if self.cut > 0 {
            line.push_str(&format!("; {} cut", self.cut));
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_paths_sorted_once_each_with_arrays_as_brackets_and_no_values() {
        let json = r#"{"activePlayer":{"level":3,"riotId":"Faker#KR1","abilities":{"Q":{"abilityLevel":1}}},
            "allPlayers":[{"riotId":"Faker#KR1","items":[{"itemID":3089,"count":1},{"itemID":3157,"count":1}]},
                          {"riotId":"Other#EUW","items":[]}],
            "events":{"Events":[]},"gameData":{"gameMode":"KIWI","mapTerrain":{}}}"#;
        let f = fields(json).unwrap();
        assert_eq!(
            f.names,
            [
                "activePlayer.abilities.Q.abilityLevel",
                "activePlayer.level",
                "activePlayer.riotId",
                "allPlayers[].items[]",
                "allPlayers[].items[].count",
                "allPlayers[].items[].itemID",
                "allPlayers[].riotId",
                "events.Events[]",
                "gameData.gameMode",
                "gameData.mapTerrain",
            ]
        );
        assert_eq!((f.left_out, f.cut), (0, 0));
        let text = f.text();
        for value in ["Faker", "KR1", "Other", "KIWI", "3089"] {
            assert!(!text.contains(value), "{value} in\n{text}");
        }
        assert!(
            text.starts_with("# Live Client field names, no values: 10\nactivePlayer.abilities"),
            "{text}"
        );
    }

    #[test]
    fn a_key_that_isn_t_a_plain_name_or_that_the_answer_sends_as_text_is_left_out_with_all_under_it() {
        // A player's name as a key: as plain as any other, but the answer sends it as text too.
        let json = format!(
            r#"{{"allPlayers":[{{"riotIdGameName":"Faker","items":[]}},{{"riotId":"Other Name#EUW","items":[]}}],
            "scores":{{"Faker":{{"kills":3}},"FAKER":{{"kills":3}},"Other Name":{{"kills":1}},"Other_Name":{{"kills":1}},
                "OtherName":{{"kills":1}},"EUW":{{"kills":1}},"Name#TAG":{{"kills":0}},"ok_key_1":{{"kills":2}},
                "20431":{{"kills":5}},"OtherNameEUW":{{"kills":1}},"Other_Name_EUW":{{"kills":1}},
                "x1y2z3w4v5u6":{{"kills":0}},"slot12345":{{"kills":0}}}},
            "long":{{"{}":1,"{}":1}},"":{{"x":1}},"név":2}}"#,
            "a".repeat(64),
            "b".repeat(65)
        );
        let f = fields(&json).unwrap();
        let sixty_four = format!("long.{}", "a".repeat(64));
        assert_eq!(
            f.names,
            [
                "allPlayers[].items[]",
                "allPlayers[].riotId",
                "allPlayers[].riotIdGameName",
                sixty_four.as_str(),
                "scores.ok_key_1.kills",
                "scores.slot12345.kills"
            ]
        );
        // Faker and FAKER (a text value, any case), "Other Name" (a space), Other_Name and OtherName
        // (a text value without its space), EUW (a Riot id's tag), "Name#TAG", 20431 (a number), the
        // 65-letter key, "" and "név", OtherNameEUW and Other_Name_EUW (a Riot id without its `#`),
        // x1y2z3w4v5u6 (6 digits: an id).
        assert_eq!(f.left_out, 14);
        let text = f.text().to_lowercase();
        for value in ["faker", "other", "euw", "20431", "bbb"] {
            assert!(!text.contains(value), "{value} in\n{text}");
        }
    }

    /// Every text value in `json`, lowercased, and its Riot id parts.
    fn texts_of(json: &str) -> HashSet<String> {
        let mut texts = HashSet::new();
        gather_texts(&serde_json::from_str(json).unwrap(), &mut texts);
        texts
    }

    #[test]
    fn no_part_of_a_name_from_a_whole_answer_is_one_of_its_text_values() {
        // The Live Client's answer, cut down, with a made-up part keyed by a name in another case,
        // an id and a name with a space.
        let json = r#"{
            "activePlayer":{"abilities":{"Q":{"abilityLevel":1,"displayName":"Disintegrate","id":"AnnieQ"}},
                "championStats":{"abilityHaste":0.0,"currentHealth":600.0},
                "fullRunes":{"keystone":{"displayName":"Electrocute","id":8112}},
                "level":3,"riotId":"Faker#KR1","riotIdGameName":"Faker","riotIdTagLine":"KR1","summonerName":"Faker#KR1"},
            "allPlayers":[
                {"championName":"Annie","isDead":false,"items":[{"itemID":3089,"displayName":"Rabadon's Deathcap","count":1}],
                 "level":3,"rawChampionName":"game_character_displayname_Annie","riotId":"Faker#KR1",
                 "riotIdGameName":"Faker","riotIdTagLine":"KR1","runes":{"keystone":{"displayName":"Electrocute","id":8112}},
                 "scores":{"kills":1,"deaths":0},"summonerName":"Faker#KR1",
                 "summonerSpells":{"summonerSpellOne":{"displayName":"Mark"}},"team":"ORDER","a b":0},
                {"championName":"Wukong","isDead":true,"items":[],"level":2,
                 "rawChampionName":"game_character_displayname_MonkeyKing","riotId":"Third One#EUW",
                 "riotIdGameName":"Third One","riotIdTagLine":"EUW","team":"CHAOS","a b":0}],
            "events":{"Events":[{"EventID":0,"EventName":"GameStart","EventTime":0.05},
                {"EventID":1,"EventName":"ChampionKill","KillerName":"Faker","VictimName":"Third One",
                 "Assisters":["Somebody"],"EventTime":90.5}]},
            "gameData":{"gameMode":"KIWI","gameTime":95.2,"mapName":"Map12","mapNumber":12,"mapTerrain":"Default"},
            "kiwi_x":{"FAKER":{"augments":[1]},"20431":{},"Third One":{},"third_one":{},"somebody":{}}}"#;
        let f = fields(json).unwrap();
        let texts = texts_of(json);
        for name in &f.names {
            for part in name.split('.') {
                let part = part.trim_end_matches("[]").to_lowercase();
                assert!(!texts.contains(&part) && !texts.contains(&fold(&part)), "{part} in {name}");
            }
        }
        // "a b" (once, though each player has it), FAKER, 20431, "Third One", third_one and somebody.
        assert_eq!(f.left_out, 6);
        assert!(f.names.contains(&"kiwi_x".to_string()), "{:?}", f.names);
        assert!(f.names.contains(&"events.Events[].Assisters[]".to_string()), "{:?}", f.names);
        assert!(f.names.contains(&"allPlayers[].items[].itemID".to_string()), "{:?}", f.names);
        let text = f.text().to_lowercase();
        for value in ["faker", "kr1", "third", "euw", "somebody", "annie", "wukong", "monkeyking", "3089"] {
            assert!(!text.contains(value), "{value} in\n{text}");
        }
    }

    #[test]
    fn deep_fields_and_names_past_the_bytes_are_cut() {
        let mut json = String::from("1");
        for _ in 0..20 {
            json = format!(r#"{{"a":{json}}}"#);
        }
        let f = fields(&json).unwrap();
        assert_eq!((f.names.len(), f.cut), (0, 1), "{:?}", f.names);
        // The same deep field in three items is cut once.
        let f = fields(&format!(r#"{{"list":[{json},{json},{json}]}}"#)).unwrap();
        assert_eq!((f.names.len(), f.cut), (0, 1), "{:?}", f.names);
        let many: Vec<String> = (0..3000).map(|k| format!(r#""key_{k:04}_{}":1"#, "x".repeat(20))).collect();
        let f = fields(&format!("{{{}}}", many.join(","))).unwrap();
        let bytes: usize = f.names.iter().map(|n| n.len() + 1).sum();
        assert!(bytes <= BYTES && f.cut > 0 && f.names.len() + f.cut == 3000, "{bytes} bytes, {} cut", f.cut);
        assert_eq!(fields("not json"), None);
    }

    #[test]
    fn the_line_says_how_many_and_lists_the_augment_names() {
        let f = Fields {
            names: vec!["activePlayer.level".into(), "allPlayers[].riotId".into()],
            left_out: 0,
            cut: 0,
        };
        assert_eq!(
            f.line(Some("live-fields-1.txt")),
            "Live Client fields: 2 names saved to live-fields-1.txt; with \"augment\" in the name: none"
        );
        let f = Fields {
            names: vec![
                "activePlayer.augments[].id".into(),
                "activePlayer.level".into(),
                "x.AugmentSlot".into(),
            ],
            left_out: 3,
            cut: 1,
        };
        assert_eq!(
            f.line(Some("live-fields-1.txt")),
            "Live Client fields: 3 names saved to live-fields-1.txt; with \"augment\" in the name: \
             activePlayer.augments[].id, x.AugmentSlot; 3 keys left out; 1 cut"
        );
        // Ten are listed; past them, how many more.
        let ten = Fields { names: (0..10).map(|k| format!("augment{k:02}")).collect(), left_out: 0, cut: 0 };
        let listed: Vec<String> = (0..10).map(|k| format!("augment{k:02}")).collect();
        assert_eq!(
            ten.line(Some("f.txt")),
            format!(
                "Live Client fields: 10 names saved to f.txt; with \"augment\" in the name: {}",
                listed.join(", ")
            )
        );
        let eleven =
            Fields { names: (0..11).map(|k| format!("augment{k:02}")).collect(), left_out: 0, cut: 0 };
        assert_eq!(
            eleven.line(Some("f.txt")),
            format!(
                "Live Client fields: 11 names saved to f.txt; with \"augment\" in the name: {} and 1 more",
                listed.join(", ")
            )
        );
        let none = Fields { names: vec!["activePlayer.level".into()], left_out: 2, cut: 0 };
        assert_eq!(
            none.line(None),
            "Live Client fields: 1 names, not saved; with \"augment\" in the name: none; 2 keys left out"
        );
        assert!(none.augment_names().is_empty());
        let one = Fields { names: vec!["a.AugmentSlot".into(), "b".into()], left_out: 0, cut: 0 };
        assert_eq!(one.augment_names(), ["a.AugmentSlot"]);
    }
}
