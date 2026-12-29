//! The data pack: every Mayhem augment, every champion, and a tier for each pair with the win rate
//! it came from.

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

/// The most spell pairs the pack keeps for a champion.
pub const MAX_SPELL_PAIRS: usize = 3;

/// A summoner-spell pair and how it does on one champion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PairRate {
    /// Summoner spell ids, lower first, as in Data Dragon's `summoner.json` keys (4 is Flash).
    pub spells: [i64; 2],
    /// The pair's own win rate on the champion, in basis points (5088 = 50.88 %).
    pub rate: u16,
}

/// The letters a tier string may hold: S A B C D, "?" for few games, "-" for no data.
const TIER_CHARS: &[u8] = b"SABCD?-";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DataPack {
    /// Rises by one with every change the Data Action publishes; Augur takes a downloaded pack only at a
    /// higher version. 0: a pack from before versions, or one an Augur built for itself from AramHex.
    #[serde(default)]
    pub version: u64,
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
    /// Champion id -> the win rate behind each tier letter, in basis points (5420 = 54.2 %), one
    /// per entry of `augments` in the same order; 0 where there's no letter, or where the letter
    /// came from fewer games (`tiers::THIN_GAMES`). Written as one string of numbers per champion.
    /// Packs from before win rates have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "rate_rows")]
    pub rates: BTreeMap<i64, Vec<u16>>,
    /// Champion id -> its best summoner-spell pairs in Mayhem, best first, at most
    /// `MAX_SPELL_PAIRS`, each with its own win rate. Written as one string per champion. Packs
    /// from before spell pairs have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "spell_rows")]
    pub spells: BTreeMap<i64, Vec<PairRate>>,
    /// Champion id -> the champion's own win rate in Mayhem, in basis points (5003 = 50.03 %), for
    /// the bench in champion select. A champion without a number has no entry. A plain map; packs
    /// from before bench win rates have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub champion_rates: BTreeMap<i64, u16>,
}

/// `rates` as `{"<champion id>": "5420 4980 0 …"}`: one line per champion in the pretty JSON.
mod rate_rows {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::collections::BTreeMap;

    pub fn serialize<S: Serializer>(rows: &BTreeMap<i64, Vec<u16>>, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(
            rows.iter().map(|(id, row)| (id, row.iter().map(u16::to_string).collect::<Vec<_>>().join(" "))),
        )
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<i64, Vec<u16>>, D::Error> {
        BTreeMap::<i64, String>::deserialize(d)?
            .into_iter()
            .map(|(id, row)| {
                let rates = row.split_whitespace().map(str::parse).collect::<Result<Vec<u16>, _>>();
                rates.map(|r| (id, r)).map_err(|e| D::Error::custom(format!("rates for champion {id}: {e}")))
            })
            .collect()
    }
}

/// `spells` as `{"<champion id>": "4+6:5088 4+13:5126 4+32:4995"}`: one line per champion in the
/// pretty JSON, each pair as its two spell ids and its win rate in basis points.
mod spell_rows {
    use super::PairRate;
    use serde::{Deserialize, Deserializer, Serializer, de::Error};
    use std::collections::BTreeMap;

    pub fn serialize<S: Serializer>(rows: &BTreeMap<i64, Vec<PairRate>>, s: S) -> Result<S::Ok, S::Error> {
        let token = |p: &PairRate| format!("{}+{}:{}", p.spells[0], p.spells[1], p.rate);
        s.collect_map(rows.iter().map(|(id, row)| (id, row.iter().map(token).collect::<Vec<_>>().join(" "))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<i64, Vec<PairRate>>, D::Error> {
        BTreeMap::<i64, String>::deserialize(d)?
            .into_iter()
            .map(|(id, row)| {
                let pairs =
                    row.split_whitespace().map(|t| pair(t).ok_or(t)).collect::<Result<Vec<PairRate>, &str>>();
                pairs.map(|p| (id, p)).map_err(|bad| {
                    D::Error::custom(format!("spells for champion {id}: bad pair {:?}", first_40(bad)))
                })
            })
            .collect()
    }

    /// `token`'s first 40 characters, and "…" when it had more: a hand-made row can be megabytes.
    fn first_40(token: &str) -> String {
        match token.char_indices().nth(40) {
            Some((at, _)) => format!("{}…", &token[..at]),
            None => token.to_string(),
        }
    }

    /// "4+32:4995".
    fn pair(token: &str) -> Option<PairRate> {
        let (spells, rate) = token.split_once(':')?;
        let (a, b) = spells.split_once('+')?;
        Some(PairRate { spells: [a.parse().ok()?, b.parse().ok()?], rate: rate.parse().ok()? })
    }
}

/// A win rate in percent as the overlay and the log write it: one decimal, "54.2%".
pub fn percent(rate: f32) -> String {
    let tenths = (rate * 10.0).round() as u32;
    format!("{}.{}%", tenths / 10, tenths % 10)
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
        for (id, row) in &self.rates {
            if self.champions.binary_search_by_key(id, |c| c.id).is_err() {
                return Err(format!("data pack: rates for champion {id}, which isn't in the champion list"));
            }
            if row.len() != n || row.iter().any(|&r| r > 10_000) {
                return Err(format!(
                    "data pack: champion {id} has the wrong number of rates or a rate over 100 %"
                ));
            }
        }
        for (id, row) in &self.spells {
            if self.champions.binary_search_by_key(id, |c| c.id).is_err() {
                return Err(format!("data pack: spells for champion {id}, which isn't in the champion list"));
            }
            let pair_ok = |p: &PairRate| 0 < p.spells[0] && p.spells[0] < p.spells[1] && p.rate <= 10_000;
            // Last: it compares every pair with every other, so a row too long is refused first.
            let distinct =
                || row.iter().enumerate().all(|(i, p)| row[..i].iter().all(|q| q.spells != p.spells));
            if row.is_empty() || row.len() > MAX_SPELL_PAIRS || !row.iter().all(pair_ok) || !distinct() {
                return Err(format!("data pack: champion {id} has a bad spell row"));
            }
        }
        for (id, rate) in &self.champion_rates {
            if self.champions.binary_search_by_key(id, |c| c.id).is_err() {
                return Err(format!(
                    "data pack: a win rate for champion {id}, which isn't in the champion list"
                ));
            }
            if *rate > 10_000 {
                return Err(format!("data pack: champion {id} has a win rate over 100 %"));
            }
        }
        Ok(())
    }

    /// Drops tier rows (and rate, spell and win-rate rows) for champions the champion list doesn't have
    /// (AramHex can list a champion before CommunityDragon does). Whoever builds a pack calls this,
    /// so it always loads. Returns the number of tier rows dropped.
    pub fn drop_unknown_tiers(&mut self) -> usize {
        let before = self.tiers.len();
        let champions = &self.champions;
        self.tiers.retain(|id, _| champions.binary_search_by_key(id, |c| c.id).is_ok());
        self.rates.retain(|id, _| champions.binary_search_by_key(id, |c| c.id).is_ok());
        self.spells.retain(|id, _| champions.binary_search_by_key(id, |c| c.id).is_ok());
        self.champion_rates.retain(|id, _| champions.binary_search_by_key(id, |c| c.id).is_ok());
        before - self.tiers.len()
    }

    pub fn augment(&self, id: i64) -> Option<&Augment> {
        self.augment_index(id).map(|i| &self.augments[i])
    }

    pub fn augment_index(&self, id: i64) -> Option<usize> {
        self.augments.binary_search_by_key(&id, |a| a.id).ok()
    }

    /// Two augments that grade alike for every champion: the same tier letter and the same win rate
    /// in each row. One augment a pack lists under two ids does. An id not in the pack grades like no
    /// other.
    pub fn same_grades(&self, a: i64, b: i64) -> bool {
        let (Some(i), Some(j)) = (self.augment_index(a), self.augment_index(b)) else { return false };
        // `validate` keeps tier strings ASCII, one byte per augment.
        self.tiers.values().all(|t| t.as_bytes().get(i) == t.as_bytes().get(j))
            && self.rates.values().all(|r| r.get(i) == r.get(j))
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

    /// `tier`, but a letter with no number behind it (one from fewer games, `tiers::THIN_GAMES`)
    /// reads as few games: for the data build, where some checks judge measured letters only. A pack
    /// or champion without rates reads as `tier`, since there's nothing to tell them apart.
    pub fn measured_tier(&self, champion_id: i64, augment_id: i64) -> Tier {
        let tier = self.tier(champion_id, augment_id);
        let letter = matches!(tier, Tier::S | Tier::A | Tier::B | Tier::C | Tier::D);
        let row = self.rates.get(&champion_id);
        let unnumbered = row.zip(self.augment_index(augment_id)).and_then(|(r, i)| r.get(i)) == Some(&0);
        if letter && unnumbered { Tier::FewGames } else { tier }
    }

    /// The win rate behind champion `champion_id`'s letter for `augment_id`, in percent (54.2).
    /// None without a letter (few games, no data), or without a number (a pack from before win
    /// rates, or a letter from fewer games).
    pub fn win_rate(&self, champion_id: i64, augment_id: i64) -> Option<f32> {
        if !matches!(self.tier(champion_id, augment_id), Tier::S | Tier::A | Tier::B | Tier::C | Tier::D) {
            return None;
        }
        let bp = *self.rates.get(&champion_id)?.get(self.augment_index(augment_id)?)?;
        (bp > 0).then(|| f32::from(bp) / 100.0)
    }

    /// Champion `id`'s own win rate in percent (50.03), for the bench. `None` without a number, and
    /// for a 0, as `win_rate` does.
    pub fn champion_rate(&self, id: i64) -> Option<f32> {
        self.champion_rates.get(&id).filter(|&&bp| bp > 0).map(|&bp| f32::from(bp) / 100.0)
    }
}

/// How a pack shrank past `shrink_check`'s bars, with the counts; each caller words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shrunk {
    Tiers { now: usize, was: usize },
    Augments { now: usize, was: usize },
    Letters { now: usize, was: usize },
}

impl std::fmt::Display for Shrunk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match *self {
            Shrunk::Tiers { now, was } => write!(f, "has tier rows for {now} champions, down from {was}"),
            Shrunk::Augments { now, was } => write!(f, "has {now} augments, down from {was}"),
            Shrunk::Letters { now, was } => write!(f, "has {now} lettered cells, down from {was}"),
        }
    }
}

/// A source that suddenly covers far fewer champions, augments or letters is broken, not news: tier rows under
/// nine tenths of `old`'s, augments under half (only when `old` has tiers: a pack whose tiers were cleared is
/// rebuilt on purpose), lettered cells under a tenth. A real pool rework of up to half the augments, or a thin
/// first seq of a patch, passes. The Data build checks a new pack against the published one, and Augur a
/// downloaded one against its own. Tighten these, never loosen them, while a release that downloads packs is
/// among the old-loader legs: it refuses what its own copy of the rules refuses.
pub fn shrink_check(new: &DataPack, old: &DataPack) -> Result<(), Shrunk> {
    if new.tiers.len() * 10 < old.tiers.len() * 9 {
        return Err(Shrunk::Tiers { now: new.tiers.len(), was: old.tiers.len() });
    }
    if !old.tiers.is_empty() && new.augments.len() * 2 < old.augments.len() {
        return Err(Shrunk::Augments { now: new.augments.len(), was: old.augments.len() });
    }
    let (now, was) = (lettered_cells(new), lettered_cells(old));
    if now * 10 < was {
        return Err(Shrunk::Letters { now, was });
    }
    Ok(())
}

/// How many tier cells carry a letter from S to D, over every champion.
pub fn lettered_cells(pack: &DataPack) -> usize {
    pack.tiers
        .values()
        .flat_map(|row| row.chars())
        .filter(|c| matches!(c, 'S' | 'A' | 'B' | 'C' | 'D'))
        .count()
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
        version: 0,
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
        // Annie's are S 54.2 and B 49.8.
        rates: BTreeMap::from([(1, vec![5420, 4980, 0, 0]), (62, vec![4610, 5260, 5130, 5010])]),
        // Annie's best spells: Flash + Ghost, Flash + Clarity, Flash + Mark. None for Wukong.
        spells: BTreeMap::from([(
            1,
            vec![
                PairRate { spells: [4, 6], rate: 5088 },
                PairRate { spells: [4, 13], rate: 5126 },
                PairRate { spells: [4, 32], rate: 4995 },
            ],
        )]),
        // Annie's own win rate is 50.03 %, Wukong's 51.2 %.
        champion_rates: BTreeMap::from([(1, 5003), (62, 5120)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_augments_grade_alike_only_with_the_same_letter_and_rate_for_every_champion() {
        let mut p = sample_pack();
        assert!(!p.same_grades(1001, 1002));
        // 1003 and 1004 made alike: Annie "?-" → "??", Wukong "CB" → "CC", rates 5130 and 5010 → 5130.
        p.tiers.insert(1, "SB??".into());
        p.tiers.insert(62, "DACC".into());
        p.rates.insert(62, vec![4610, 5260, 5130, 5130]);
        assert!(p.same_grades(1003, 1004));
        p.rates.insert(62, vec![4610, 5260, 5130, 5010]);
        assert!(!p.same_grades(1003, 1004), "the same letters, other rates");
        assert!(!p.same_grades(1003, 9999), "an id not in the pack");
    }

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
    fn with_the_bench_labels_on_the_built_in_pack_has_champion_win_rates() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        assert!(
            !crate::bench::LAYOUT_MEASURED || pack.champion_rates.len() * 10 >= pack.tiers.len() * 9,
            "the labels need starter.json rebuilt with champion win rates in the same release"
        );
    }

    #[test]
    fn the_built_in_starter_names_archmage_and_purist_caster_by_their_ids() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let id = |name| pack.augment_by_name(name).map(|a| a.id);
        let ids = (id("Archmage"), id("Purist - Caster"));
        assert_eq!(ids, (Some(crate::goals::ARCHMAGE), Some(crate::goals::PURIST_CASTER)));
    }

    #[test]
    fn the_built_in_starter_has_no_win_rate_without_a_letter_and_most_letters_have_one() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        assert_eq!(pack.rates.len(), pack.tiers.len(), "a rate row for every tier row");
        let (mut letters, mut numbered) = (0, 0);
        for (id, tiers) in &pack.tiers {
            for (t, r) in tiers.bytes().zip(&pack.rates[id]) {
                let letter = b"SABCD".contains(&t);
                assert!(letter || *r == 0, "champion {id}: a number without a letter");
                letters += usize::from(letter);
                numbered += usize::from(*r > 0);
            }
        }
        // A letter from fewer games (`tiers::THIN_GAMES`) has no number: 13 % of the letters on
        // 16.24, a quarter to a third on a young patch.
        assert!(numbered * 2 >= letters, "{numbered} of {letters} letters have a number");
    }

    #[test]
    fn tier_chars_round_trip() {
        for t in [Tier::S, Tier::A, Tier::B, Tier::C, Tier::D, Tier::FewGames, Tier::NoData] {
            assert_eq!(Tier::from_char(t.to_char()), t);
        }
    }

    #[test]
    fn rates_are_one_string_per_champion_and_round_trip() {
        let pack = sample_pack();
        let json = pack.to_json();
        assert!(json.contains(r#""1": "5420 4980 0 0""#), "{json}");
        assert_eq!(DataPack::from_json(&json).unwrap(), pack);
    }

    #[test]
    fn champion_rates_are_a_plain_map_and_round_trip() {
        let pack = sample_pack();
        let json = pack.to_json();
        assert!(json.contains(r#""champion_rates": {"#) && json.contains(r#""62": 5120"#), "{json}");
        assert_eq!(DataPack::from_json(&json).unwrap(), pack);
        assert_eq!(pack.champion_rate(1), Some(50.03));
        assert_eq!(pack.champion_rate(999), None, "no entry, no number");
        let mut zero = sample_pack();
        zero.champion_rates.insert(1, 0);
        assert_eq!(zero.champion_rate(1), None, "a 0 is no number, not a 0.0 % label");
    }

    #[test]
    fn a_pack_from_before_bench_win_rates_loads_without_them() {
        let mut old = sample_pack();
        old.champion_rates.clear();
        let json = old.to_json();
        assert!(!json.contains("champion_rates"), "an empty table isn't written");
        assert_eq!(DataPack::from_json(&json).unwrap().champion_rate(1), None);
    }

    #[test]
    fn rejects_champion_rates_over_100_percent_or_for_unknown_champions() {
        let mut pack = sample_pack();
        pack.champion_rates.insert(1, 10_001);
        let err = DataPack::from_json(&pack.to_json()).unwrap_err();
        assert!(err.contains("champion 1 has a win rate over 100 %"), "{err}");
        let mut pack = sample_pack();
        pack.champion_rates.insert(7, 5000);
        let err = DataPack::from_json(&pack.to_json()).unwrap_err();
        assert!(err.contains("a win rate for champion 7, which isn't"), "{err}");
        assert_eq!(pack.drop_unknown_tiers(), 0, "no tier row to drop");
        assert!(!pack.champion_rates.contains_key(&7), "but the win rate goes");
        let json = sample_pack().to_json().replace(r#""62": 5120"#, r#""62": "x""#);
        assert!(DataPack::from_json(&json).is_err());
    }

    #[test]
    fn a_pack_from_before_win_rates_loads_without_numbers() {
        let mut old = sample_pack();
        old.rates.clear();
        let json = old.to_json();
        assert!(!json.contains("\"rates\""), "an empty table isn't written");
        let loaded = DataPack::from_json(&json).unwrap();
        assert_eq!(loaded.win_rate(1, 1001), None);
        assert_eq!(loaded.tier(1, 1001), Tier::S);
    }

    #[test]
    fn a_measured_tier_reads_a_letter_with_no_number_as_few_games() {
        let mut pack = sample_pack();
        assert_eq!(pack.measured_tier(1, 1001), Tier::S);
        assert_eq!(
            (pack.measured_tier(1, 1003), pack.measured_tier(1, 1004)),
            (Tier::FewGames, Tier::NoData)
        );
        pack.rates.get_mut(&1).unwrap()[0] = 0;
        assert_eq!((pack.tier(1, 1001), pack.measured_tier(1, 1001)), (Tier::S, Tier::FewGames));
        // Without a rate row there's nothing to tell them apart.
        pack.rates.remove(&1);
        assert_eq!(pack.measured_tier(1, 1001), Tier::S);
    }

    #[test]
    fn a_win_rate_shows_only_behind_a_letter() {
        let pack = sample_pack();
        assert_eq!(pack.win_rate(1, 1001), Some(54.2));
        assert_eq!(pack.win_rate(62, 1004), Some(50.1));
        assert_eq!(pack.win_rate(1, 1003), None, "few games");
        assert_eq!(pack.win_rate(1, 1004), None, "no data");
        assert_eq!(pack.win_rate(999, 1001), None);
        assert_eq!(pack.win_rate(1, 4242), None);
        let mut odd = sample_pack();
        odd.rates.insert(1, vec![0, 4980, 0, 0]);
        assert_eq!(odd.win_rate(1, 1001), None, "a letter without a number shows no number");
    }

    #[test]
    fn rejects_bad_rate_rows() {
        let mut pack = sample_pack();
        pack.rates.insert(1, vec![5420, 4980, 0]);
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 1"));
        pack.rates.insert(1, vec![5420, 4980, 0, 10_001]);
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 1"));
        let mut pack = sample_pack();
        pack.rates.insert(7, vec![0, 0, 0, 0]);
        assert!(DataPack::from_json(&pack.to_json()).unwrap_err().contains("champion 7"));
        assert_eq!(pack.drop_unknown_tiers(), 0, "no tier row to drop");
        assert!(!pack.rates.contains_key(&7), "but the rate row goes");
        let json = sample_pack().to_json().replace("5420 4980 0 0", "5420 x 0 0");
        assert!(DataPack::from_json(&json).is_err());
    }

    #[test]
    fn spells_are_one_string_per_champion_and_round_trip() {
        let pack = sample_pack();
        let json = pack.to_json();
        assert!(json.contains(r#""1": "4+6:5088 4+13:5126 4+32:4995""#), "{json}");
        assert_eq!(DataPack::from_json(&json).unwrap(), pack);
    }

    #[test]
    fn a_pack_from_before_spell_pairs_loads_without_them() {
        let mut old = sample_pack();
        old.spells.clear();
        let json = old.to_json();
        assert!(!json.contains("spells"), "an empty table isn't written");
        assert!(DataPack::from_json(&json).unwrap().spells.is_empty());
    }

    #[test]
    fn rejects_bad_spell_rows() {
        let pair = |spells, rate| PairRate { spells, rate };
        let bad = [
            ("no pairs", vec![]),
            (
                "four pairs",
                vec![pair([4, 6], 5000), pair([4, 7], 5000), pair([4, 13], 5000), pair([4, 32], 5000)],
            ),
            ("the higher id first", vec![pair([32, 4], 5000)]),
            ("a spell with itself", vec![pair([4, 4], 5000)]),
            ("spell 0", vec![pair([0, 4], 5000)]),
            ("over 100 %", vec![pair([4, 32], 10_001)]),
            ("the same pair twice", vec![pair([4, 32], 5000), pair([4, 32], 4900)]),
        ];
        for (why, row) in bad {
            let mut pack = sample_pack();
            pack.spells.insert(1, row);
            let err = DataPack::from_json(&pack.to_json()).unwrap_err();
            assert!(err.contains("champion 1 has a bad spell row"), "{why}: {err}");
        }
        let mut pack = sample_pack();
        pack.spells.insert(7, vec![pair([4, 32], 5000)]);
        assert!(
            DataPack::from_json(&pack.to_json()).unwrap_err().contains("spells for champion 7, which isn't")
        );
        assert_eq!(pack.drop_unknown_tiers(), 0, "no tier row to drop");
        assert!(!pack.spells.contains_key(&7), "but the spell row goes");
        for token in ["4+32", "4:5000", "4+x:5000", "4+32:5000:1", "4+32:-1"] {
            let json = sample_pack().to_json().replace("4+32:4995", token);
            assert!(DataPack::from_json(&json).unwrap_err().contains("spells for champion 1"), "{token}");
        }
    }

    #[test]
    fn percent_has_one_decimal() {
        assert_eq!(percent(54.2), "54.2%");
        assert_eq!(percent(50.0), "50.0%");
        assert_eq!(percent(54.25), "54.3%");
        assert_eq!(percent(f32::from(4996u16) / 100.0), "50.0%");
    }

    #[test]
    fn a_spell_row_at_the_cap_is_refused_before_its_pairs_are_compared() {
        use crate::refresh::MAX_PACK_BYTES;
        // One champion's row as long as the pack's size cap allows: "1+100000:0 " is 11 bytes a
        // pair, distinct and each valid. Comparing them all takes minutes.
        let mut p = sample_pack();
        let id = p.champions[0].id;
        let n = (MAX_PACK_BYTES - p.to_json().len() - 64) / 11;
        p.spells.insert(id, (0..n as i64).map(|i| PairRate { spells: [1, 100_000 + i], rate: 0 }).collect());
        let json = p.to_json();
        assert!(json.len() <= MAX_PACK_BYTES, "{} bytes", json.len());
        // Parsed untimed; the check is what's timed, and the pack comes back to be freed untimed.
        let p: DataPack = serde_json::from_str(&json).unwrap();
        let checked = crate::testkit::within(std::time::Duration::from_secs(1), move || (p.validate(), p));
        assert_eq!(
            checked.map(|(r, _)| r),
            Some(Err(format!("data pack: champion {id} has a bad spell row")))
        );
    }

    #[test]
    fn a_bad_spell_pair_is_named_alone_in_the_error() {
        let json = sample_pack().to_json().replace("4+32:4995", "4+32:4995 4+x:5000");
        let e = DataPack::from_json(&json).unwrap_err();
        assert!(e.contains(r#"spells for champion 1: bad pair "4+x:5000""#), "{e}");
        // A long one is cut to 40 characters.
        let long = format!("4+32:{}", "9".repeat(4000));
        let json = sample_pack().to_json().replace("4+32:4995", &format!("4+32:4995 {long}"));
        let e = DataPack::from_json(&json).unwrap_err();
        assert!(e.contains(&format!("bad pair \"{}…\"", &long[..40])), "{e}");
        assert!(e.len() < 200, "{} bytes: {e}", e.len());
        // Cut by characters, not bytes: 40 "€" are 120 bytes.
        let euros = "€".repeat(50);
        let json = sample_pack().to_json().replace("4+32:4995", &format!("4+32:4995 {euros}"));
        let e = DataPack::from_json(&json).unwrap_err();
        assert!(e.contains(&format!("bad pair \"{}…\"", "€".repeat(40))), "{e}");
    }

    #[test]
    fn the_version_is_written_first_and_a_pack_without_one_reads_as_v0() {
        let mut p = sample_pack();
        p.version = 7;
        let json = p.to_json();
        assert!(json.starts_with("{\n  \"version\": 7,\n  \"patch\": "), "{}", &json[..60]);
        assert_eq!(DataPack::from_json(&json).unwrap(), p);
        let before_versions = json.replacen("  \"version\": 7,\n", "", 1);
        assert_eq!(DataPack::from_json(&before_versions).unwrap().version, 0);
    }

    #[test]
    fn a_pack_may_shrink_only_so_far_from_the_one_it_replaces() {
        // sample_pack: 2 tier rows, 4 augments, 6 lettered cells (Annie S B, Wukong D A C B).
        let old = sample_pack();
        assert_eq!(shrink_check(&old, &old), Ok(()));
        let mut fewer = old.clone();
        fewer.tiers.remove(&62);
        assert_eq!(shrink_check(&fewer, &old), Err(Shrunk::Tiers { now: 1, was: 2 }));
        let mut cut = old.clone();
        cut.augments.truncate(1);
        assert_eq!(shrink_check(&cut, &old), Err(Shrunk::Augments { now: 1, was: 4 }));
        let mut bare = old.clone();
        bare.tiers.clear();
        assert_eq!(
            shrink_check(&cut, &bare),
            Ok(()),
            "a pack whose tiers were cleared is rebuilt on purpose"
        );
        let mut letterless = old.clone();
        letterless.tiers = BTreeMap::from([(1, "????".to_string()), (62, "----".to_string())]);
        assert_eq!(shrink_check(&letterless, &old), Err(Shrunk::Letters { now: 0, was: 6 }));
        assert_eq!(lettered_cells(&old), 6);
        assert_eq!(
            Shrunk::Tiers { now: 1, was: 2 }.to_string(),
            "has tier rows for 1 champions, down from 2"
        );
        assert_eq!(Shrunk::Augments { now: 1, was: 4 }.to_string(), "has 1 augments, down from 4");
        assert_eq!(Shrunk::Letters { now: 0, was: 6 }.to_string(), "has 0 lettered cells, down from 6");
    }

    /// A pack with `rows` champions with tiers, `augments` augments, and one letter in each row's first cell.
    fn shaped(rows: i64, augments: i64) -> DataPack {
        let aug = |id| Augment { id, name: format!("a{id}"), rarity: Rarity::Gold, tags: vec![] };
        let row =
            |letter: bool| (if letter { "S" } else { "?" }).to_string() + &"?".repeat(augments as usize - 1);
        DataPack {
            version: 0,
            patch: "16.24".into(),
            aramhex_seq: 1,
            augments: (1..=augments).map(aug).collect(),
            champions: (1..=rows)
                .map(|id| Champion { id, name: format!("c{id}"), alias: format!("c{id}") })
                .collect(),
            tiers: (1..=rows).map(|id| (id, row(true))).collect(),
            rates: BTreeMap::new(),
            spells: BTreeMap::new(),
            champion_rates: BTreeMap::new(),
        }
    }

    #[test]
    fn the_shrink_bars_sit_exactly_at_nine_tenths_half_and_a_tenth() {
        let old = shaped(10, 10); // 10 rows, 10 augments, 10 lettered cells
        let rows = |n| {
            let mut p = old.clone();
            p.tiers.retain(|id, _| *id <= n);
            p
        };
        assert_eq!(shrink_check(&rows(9), &old), Ok(()), "nine tenths of the rows pass");
        assert_eq!(shrink_check(&rows(8), &old), Err(Shrunk::Tiers { now: 8, was: 10 }));
        let augments = |n: usize| {
            let mut p = old.clone();
            p.augments.truncate(n);
            p
        };
        assert_eq!(shrink_check(&augments(5), &old), Ok(()), "half the augments pass");
        assert_eq!(shrink_check(&augments(4), &old), Err(Shrunk::Augments { now: 4, was: 10 }));
        let letters = |n: i64| {
            let mut p = old.clone();
            for (id, t) in p.tiers.iter_mut() {
                if *id > n {
                    *t = "?".repeat(10);
                }
            }
            p
        };
        assert_eq!(shrink_check(&letters(1), &old), Ok(()), "a tenth of the letters pass");
        assert_eq!(shrink_check(&letters(0), &old), Err(Shrunk::Letters { now: 0, was: 10 }));
    }
}
