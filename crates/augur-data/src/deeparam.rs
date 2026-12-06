//! DeepARAM (github.com/nicothomas02/DeepARAM, MIT; credit "DeepARAM (MIT)"), read at a pinned
//! commit: its augment catalog (what each augment gives, what it uses, what it needs from a kit)
//! and its per-champion kit numbers (dashes, on-hit hits, ratios, ultimate cooldown). Only yes/no
//! facts and counts are kept; none of its text ships.

use augur_core::pack::DataPack;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// DeepARAM's `main` on 2026-12-05. Move it on purpose, after reading what changed.
pub const COMMIT: &str = "0347a6be71be6e844e5f37134be68beb9e8049e4";
pub const CATALOG_FILE: &str = "data/estimates/synergy_catalog_augments.json";
pub const KITS_FILE: &str = "data/estimates/kit_relations.json";
/// The catalog is 18 KB and the kit file 652 KB.
pub const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Download caps: the catalog is a few hundred KiB, the kit numbers about 1 MiB.
pub const CATALOG_MAX_BYTES: u64 = 1024 * 1024;
pub const KITS_MAX_BYTES: u64 = MAX_BYTES as u64;
/// Catalog names no Mayhem augment of ours matches.
pub const CATALOG_ONLY: &[&str] = &["Guilty Pleasure", "Yowch, My Coins!"];
/// Our augments the catalog doesn't list.
pub const NOT_IN_CATALOG: &[&str] = &[];

pub fn url(file: &str) -> String {
    format!("https://raw.githubusercontent.com/nicothomas02/DeepARAM/{COMMIT}/{file}")
}

/// One augment in the catalog.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Mechanisms it adds: "dash", "healing", "crit", …
    pub gives: BTreeSet<String>,
    /// Mechanisms it scales with or triggers on.
    pub uses: BTreeSet<String>,
    /// What it needs from the kit, lowercased ("heals or shields on allies"); empty for nothing.
    pub kit: String,
}

/// One champion's kit numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeepKit {
    /// Dashes and blinks; `None` when DeepARAM gives no count.
    pub moves: Option<u32>,
    pub onhit_hits: u32,
    /// 0 when it gives none.
    pub ult_cd: f64,
    /// The stats its damage scales with: "ap", "bonus_ad", "bonus_armor", "bonus_mr", …
    pub ratios: BTreeSet<String>,
}

fn parse<'a, T: Deserialize<'a>>(bytes: &'a [u8], what: &str) -> Result<T, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("DeepARAM {what} is {} bytes, over the {MAX_BYTES}-byte cap", bytes.len()));
    }
    serde_json::from_slice(bytes).map_err(|e| format!("DeepARAM {what}: {e}"))
}

/// Augment name (DeepARAM's spelling) -> entry.
pub fn catalog(bytes: &[u8]) -> Result<BTreeMap<String, Entry>, String> {
    #[derive(Deserialize)]
    struct File {
        augments: BTreeMap<String, Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        gives: Vec<String>,
        #[serde(default)]
        uses: Vec<String>,
        #[serde(default)]
        kit: Option<String>,
    }
    let file: File = parse(bytes, CATALOG_FILE)?;
    if file.augments.is_empty() {
        return Err("DeepARAM's catalog lists no augments".into());
    }
    Ok(file
        .augments
        .into_iter()
        .map(|(name, r)| {
            let entry = Entry {
                gives: r.gives.into_iter().collect(),
                uses: r.uses.into_iter().collect(),
                kit: r.kit.unwrap_or_default().to_lowercase(),
            };
            (name, entry)
        })
        .collect())
}

/// Champion alias, lowercased -> kit numbers. A champion without a `kit` is left out, which
/// reads the same as not listed.
pub fn kits(bytes: &[u8]) -> Result<BTreeMap<String, DeepKit>, String> {
    #[derive(Deserialize)]
    struct File {
        champions: BTreeMap<String, Champ>,
    }
    #[derive(Deserialize)]
    struct Champ {
        #[serde(default)]
        kit: Option<Raw>,
    }
    #[derive(Deserialize)]
    struct Raw {
        #[serde(default)]
        moves: Option<f64>,
        #[serde(default)]
        onhit_hits: Option<f64>,
        #[serde(default)]
        ult_cd: Option<f64>,
        #[serde(default)]
        ratios: BTreeMap<String, Value>,
    }
    let file: File = parse(bytes, KITS_FILE)?;
    let out: BTreeMap<String, DeepKit> = file
        .champions
        .into_iter()
        .filter_map(|(alias, c)| {
            let k = c.kit?;
            let kit = DeepKit {
                moves: k.moves.map(|m| m.round() as u32),
                onhit_hits: k.onhit_hits.map_or(0, |h| h.round() as u32),
                ult_cd: k.ult_cd.unwrap_or(0.0),
                ratios: k.ratios.into_keys().collect(),
            };
            Some((alias.to_lowercase(), kit))
        })
        .collect();
    if out.is_empty() {
        return Err("DeepARAM's kit file lists no champions".into());
    }
    Ok(out)
}

/// The name both sides agree on: lowercased, without a leading "Quest: " or "Pentakill: ", only
/// letters, digits and single spaces.
pub fn normalise(name: &str) -> String {
    let lower = name.trim().to_lowercase();
    let rest = ["quest: ", "pentakill: "].iter().find_map(|p| lower.strip_prefix(p)).unwrap_or(&lower);
    let kept: String = rest.chars().filter(|c| c.is_ascii_alphanumeric() || c.is_whitespace()).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Our augment id -> its catalog entry, matched by normalised name, and a warning for each name
/// on either side that matches nothing and isn't on its allowlist.
pub fn by_augment<'a>(
    pack: &DataPack,
    catalog: &'a BTreeMap<String, Entry>,
) -> (BTreeMap<i64, &'a Entry>, Vec<String>) {
    let mut warnings = Vec::new();
    let by_name: BTreeMap<String, (&String, &Entry)> =
        catalog.iter().map(|(n, e)| (normalise(n), (n, e))).collect();
    if by_name.len() < catalog.len() {
        warnings.push("DeepARAM's catalog has two names that normalise to one; one is ignored".into());
    }
    let mut found = BTreeMap::new();
    let mut used = BTreeSet::new();
    for a in &pack.augments {
        let key = normalise(&a.name);
        match by_name.get(&key) {
            Some((_, e)) => {
                found.insert(a.id, *e);
                used.insert(key);
            }
            None if NOT_IN_CATALOG.contains(&a.name.as_str()) => {}
            None => warnings
                .push(format!("DeepARAM's catalog has no entry for {}; it gets text facts only", a.name)),
        }
    }
    for (key, (name, _)) in &by_name {
        if !used.contains(key) && !CATALOG_ONLY.contains(&name.as_str()) {
            warnings.push(format!("DeepARAM's catalog lists {name}, which no Mayhem augment matches"));
        }
    }
    (found, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CATALOG: &str = r#"{"_about": "Every Mayhem augment read one by one.", "augments": {
      "Back to Basics": {"gives": ["hs_power", "casts", "haste_stat"], "uses": [], "note": "seals the ultimate"},
      "Group Hug": {"gives": ["ally_hs"], "uses": [], "kit": "Ally-targeted heal or shield"},
      "Pentakill: DOOM": {"gives": [], "uses": []},
      "Quest: Steel Your Heart": {"gives": ["health"], "uses": []},
      "Guilty Pleasure": {"gives": ["healing"], "uses": ["immobilize"]},
      "Mystery Card": {"gives": [], "uses": []},
      "Swift and Safe": {"gives": ["shield"], "uses": ["dash"], "kit": null}}}"#;

    const KITS: &str = r#"{"patches": [16.22, 16.23], "trials": 1000, "note": "Per champion: …", "champions": {
      "Graves": {"kit": {"ratios": {"bonus_ad": 4.15, "ap": 0.6}, "onhit_hits": 0, "ult_cd": 60.0, "moves": 1, "parse": "good"}},
      "TahmKench": {"kit": {"ratios": {"ap": 2.501}, "onhit_hits": 0, "ult_cd": 80, "moves": 1}, "skipped": "path item"},
      "Kayle": {"kit": {"ratios": {"ap": 1.0, "bonus_ad": 1.0}, "onhit_hits": 2, "ult_cd": 160.0}},
      "Broken": {}}}"#;

    #[test]
    fn reads_what_each_augment_gives_and_uses() {
        let c = catalog(CATALOG.as_bytes()).unwrap();
        assert_eq!(c.len(), 7);
        let hug = &c["Group Hug"];
        assert!(hug.gives.contains("ally_hs") && hug.uses.is_empty());
        assert_eq!(hug.kit, "ally-targeted heal or shield", "lowercased");
        assert_eq!(c["Swift and Safe"].kit, "", "null is nothing");
        assert!(catalog(br#"{"augments": {}}"#).unwrap_err().contains("no augments"));
        assert!(catalog(b"[]").unwrap_err().starts_with("DeepARAM"));
        assert!(catalog(&vec![b' '; MAX_BYTES + 1]).unwrap_err().contains("cap"));
    }

    #[test]
    fn reads_kit_numbers_by_lowercased_alias() {
        let k = kits(KITS.as_bytes()).unwrap();
        assert_eq!(k.len(), 3, "a champion without a kit is left out");
        assert_eq!(k["graves"].moves, Some(1));
        assert_eq!(k["tahmkench"].ult_cd, 80.0);
        let kayle = &k["kayle"];
        assert_eq!((kayle.moves, kayle.onhit_hits), (None, 2), "no dash count: not sure of one");
        assert!(kayle.ratios.contains("ap") && kayle.ratios.contains("bonus_ad"));
        assert!(kits(br#"{"champions": {}}"#).is_err());
    }

    #[test]
    fn the_normaliser_matches_the_names_that_differ() {
        let pairs = [
            ("Back To Basics", "Back to Basics"),
            ("From Beginning To End", "From Beginning to End"),
            ("Light 'Em Up!", "Light 'em Up!"),
            ("Ok Boomerang", "OK Boomerang"),
            ("Bread and Cheese", "Bread And Cheese"),
            ("Steel Your Heart", "Quest: Steel Your Heart"),
            ("Urf's Champion", "Quest: Urf's Champion"),
            ("Wooglet's Witchcap", "Quest: Wooglet's Witchcap"),
            ("escAPADe", "EscAPADe"),
            ("FireFox", "Firefox"),
            ("Get Excited!", "Get Excited"),
            ("Sneakerhead", "Quest: Sneakerhead"),
            ("Icathia's Fall", "Quest: Icathia's Fall"),
            ("Stuck In Here With Me", "Stuck in Here With Me"),
            ("HEAVY", "Pentakill: HEAVY"),
            ("POWER", "Pentakill: POWER"),
            ("THRASH", "Pentakill: THRASH"),
            ("DOOM", "Pentakill: DOOM"),
        ];
        for (ours, theirs) in pairs {
            assert_eq!(normalise(ours), normalise(theirs), "{ours:?} vs {theirs:?}");
        }
        assert_eq!(normalise("  Purist - Caster "), "purist caster");
    }

    #[test]
    fn every_augment_we_ship_has_its_own_normalised_name() {
        let pack = DataPack::from_json(include_str!("../../../data/starter.json")).unwrap();
        let names: BTreeSet<String> = pack.augments.iter().map(|a| normalise(&a.name)).collect();
        assert_eq!(names.len(), pack.augments.len(), "two augments normalise to one name");
    }

    #[test]
    fn matching_warns_only_off_the_allowlists() {
        let pack = DataPack::from_json(
            r#"{"patch": "16.23", "aramhex_seq": 24, "augments": [
              {"id": 1004, "name": "Back To Basics", "rarity": "gold"},
              {"id": 1152, "name": "Steel Your Heart", "rarity": "prismatic"},
              {"id": 1315, "name": "Swift and Safe", "rarity": "gold"},
              {"id": 3149, "name": "Group Hug", "rarity": "prismatic"},
              {"id": 3173, "name": "DOOM", "rarity": "prismatic"},
              {"id": 9999, "name": "Brand New", "rarity": "gold"}],
              "champions": [], "tiers": {}}"#,
        )
        .unwrap();
        let c = catalog(CATALOG.as_bytes()).unwrap();
        let (by_id, warnings) = by_augment(&pack, &c);
        assert_eq!(by_id.len(), 5);
        assert!(by_id[&1004].gives.contains("casts"), "found through the normaliser");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("no entry for Brand New"), "{warnings:?}");
        assert!(warnings[1].contains("lists Mystery Card"), "Guilty Pleasure is allowlisted: {warnings:?}");
    }

    #[test]
    fn urls_are_pinned_to_the_commit() {
        assert_eq!(
            url(CATALOG_FILE),
            "https://raw.githubusercontent.com/nicothomas02/DeepARAM/0347a6be71be6e844e5f37134be68beb9e8049e4/data/estimates/synergy_catalog_augments.json"
        );
    }
}
