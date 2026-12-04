//! The data pack: every Mayhem augment, every champion, and a tier for each pair.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Rarity {
    Silver,
    Gold,
    Prismatic,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Augment {
    pub id: i64,
    pub name: String,
    pub rarity: Rarity,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Champion {
    pub id: i64,
    pub name: String,
    pub alias: String,
}

/// What a card shows for your champion. `FewGames` and `NoData` both read "few games" on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    S,
    A,
    B,
    C,
    D,
    FewGames,
    NoData,
}

impl Tier {
    pub fn to_char(self) -> char {
        match self {
            Tier::S => 'S',
            Tier::A => 'A',
            Tier::B => 'B',
            Tier::C => 'C',
            Tier::D => 'D',
            Tier::FewGames => '?',
            Tier::NoData => '-',
        }
    }

    pub fn from_char(c: char) -> Tier {
        match c {
            'S' => Tier::S,
            'A' => Tier::A,
            'B' => Tier::B,
            'C' => Tier::C,
            'D' => Tier::D,
            '?' => Tier::FewGames,
            _ => Tier::NoData,
        }
    }
}

/// The letters a tier string may hold: S A B C D, "?" for few games, "-" for no data.
const TIER_CHARS: &[u8] = b"SABCD?-";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataPack {
    /// AramHex patch the tiers come from, e.g. "16.22".
    pub patch: String,
    /// AramHex `latest.json` sequence number; higher is newer.
    pub aramhex_seq: u64,
    /// Sorted by id, no duplicates.
    pub augments: Vec<Augment>,
    /// Sorted by id, no duplicates.
    pub champions: Vec<Champion>,
    /// Champion id -> one tier char per entry of `augments`, in the same order.
    pub tiers: BTreeMap<i64, String>,
}

impl DataPack {
    pub fn from_json(json: &str) -> Result<DataPack, String> {
        let pack: DataPack = serde_json::from_str(json).map_err(|e| format!("data pack: {e}"))?;
        pack.validate()?;
        Ok(pack)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a data pack always serializes")
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        if !self.augments.windows(2).all(|w| w[0].id < w[1].id) {
            return Err("data pack: augments are not sorted by id".into());
        }
        if !self.champions.windows(2).all(|w| w[0].id < w[1].id) {
            return Err("data pack: champions are not sorted by id".into());
        }
        let n = self.augments.len();
        for (id, t) in &self.tiers {
            if self.champions.binary_search_by_key(id, |c| c.id).is_err() {
                return Err(format!("data pack: tiers for champion {id}, which isn't in the champion list"));
            }
            // One ASCII letter per augment, so `tier` can index bytes.
            if t.len() != n || !t.bytes().all(|b| TIER_CHARS.contains(&b)) {
                return Err(format!(
                    "data pack: champion {id} has the wrong number of tiers or a bad tier letter"
                ));
            }
        }
        Ok(())
    }

    /// Drops tier rows for champions the champion list doesn't have (AramHex can list a champion
    /// before CommunityDragon does). Whoever builds a pack calls this, so it always loads.
    pub fn drop_unknown_tiers(&mut self) -> usize {
        let before = self.tiers.len();
        let champions = &self.champions;
        self.tiers.retain(|id, _| champions.binary_search_by_key(id, |c| c.id).is_ok());
        before - self.tiers.len()
    }

    pub fn augment(&self, id: i64) -> Option<&Augment> {
        self.augment_index(id).map(|i| &self.augments[i])
    }

    pub fn augment_index(&self, id: i64) -> Option<usize> {
        self.augments.binary_search_by_key(&id, |a| a.id).ok()
    }

    /// Exact name, ignoring case.
    pub fn augment_by_name(&self, name: &str) -> Option<&Augment> {
        self.augments.iter().find(|a| a.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Display name ("Wukong") or alias ("MonkeyKing"), ignoring case.
    pub fn champion_by_name(&self, name: &str) -> Option<&Champion> {
        let name = name.trim();
        self.champions
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name) || c.alias.eq_ignore_ascii_case(name))
    }

    pub fn tier(&self, champion_id: i64, augment_id: i64) -> Tier {
        let Some(i) = self.augment_index(augment_id) else {
            return Tier::NoData;
        };
        // `validate` keeps tier strings ASCII, one byte per augment.
        self.tiers
            .get(&champion_id)
            .and_then(|t| t.as_bytes().get(i))
            .map_or(Tier::NoData, |b| Tier::from_char(*b as char))
    }
}

#[cfg(test)]
pub(crate) fn sample_pack() -> DataPack {
    let aug = |id, name: &str, rarity, tags: &[&str]| Augment {
        id,
        name: name.into(),
        rarity,
        tags: tags.iter().map(|t| t.to_string()).collect(),
    };
    DataPack {
        patch: "16.22".into(),
        aramhex_seq: 18,
        augments: vec![
            aug(1001, "Magic Missile", Rarity::Silver, &["ap"]),
            aug(1002, "Blade Waltz", Rarity::Gold, &["ad", "mobility"]),
            aug(1003, "Upgrade Immolate", Rarity::Gold, &["tank", "burn"]),
            aug(1004, "Shield Bash", Rarity::Prismatic, &["tank", "shield"]),
        ],
        champions: vec![
            Champion { id: 1, name: "Annie".into(), alias: "Annie".into() },
            Champion { id: 62, name: "Wukong".into(), alias: "MonkeyKing".into() },
        ],
        tiers: BTreeMap::from([(1, "SB?-".to_string()), (62, "DACB".to_string())]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_json() {
        let pack = sample_pack();
        assert_eq!(DataPack::from_json(&pack.to_json()).unwrap(), pack);
    }

    #[test]
    fn looks_up_tiers() {
        let pack = sample_pack();
        assert_eq!(pack.tier(1, 1001), Tier::S);
        assert_eq!(pack.tier(1, 1003), Tier::FewGames);
        assert_eq!(pack.tier(1, 1004), Tier::NoData);
        assert_eq!(pack.tier(62, 1002), Tier::A);
        assert_eq!(pack.tier(999, 1001), Tier::NoData);
        assert_eq!(pack.tier(1, 4242), Tier::NoData);
    }

    #[test]
    fn finds_by_name_ignoring_case() {
        let pack = sample_pack();
        assert_eq!(pack.augment_by_name("magic missile").unwrap().id, 1001);
        assert_eq!(pack.champion_by_name("monkeyking").unwrap().id, 62);
        assert_eq!(pack.champion_by_name(" Wukong ").unwrap().id, 62);
        assert!(pack.augment_by_name("Nope").is_none());
    }

    #[test]
    fn rejects_tier_strings_of_the_wrong_length() {
        let mut pack = sample_pack();
        pack.tiers.insert(1, "SB".into());
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 1"));
    }

    #[test]
    fn rejects_bad_tier_letters_and_unknown_champions() {
        let mut pack = sample_pack();
        pack.tiers.insert(1, "SBX-".into());
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("bad tier letter"));
        pack.tiers.insert(1, "SBé-".into()); // 4 chars but 5 bytes: not one ASCII letter per augment
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 1"));
        let mut pack = sample_pack();
        pack.tiers.insert(7, "SSSS".into());
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 7, which isn't"));
        assert_eq!(pack.drop_unknown_tiers(), 1);
        assert_eq!(DataPack::from_json(&pack.to_json()).unwrap(), sample_pack());
    }

    #[test]
    fn rejects_unsorted_augments() {
        let mut pack = sample_pack();
        pack.augments.swap(0, 1);
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("not sorted"));
    }

    #[test]
    fn tier_chars_round_trip() {
        for t in [Tier::S, Tier::A, Tier::B, Tier::C, Tier::D, Tier::FewGames, Tier::NoData] {
            assert_eq!(Tier::from_char(t.to_char()), t);
        }
    }
}
