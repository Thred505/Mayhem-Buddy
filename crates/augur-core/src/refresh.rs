//! Startup refresh. Newer AramHex stats become new tiers in the cache. On a new patch, the
//! CommunityDragon lists are fetched too. Any failure keeps the pack Augur already has.

use crate::fetch::{Fetch, text};
use crate::pack::DataPack;
use crate::{aramhex, cdragon, tiers};
use std::path::Path;

pub const CACHE_FILE: &str = "pack.json";

pub struct Sources {
    pub aramhex: String,
    pub cdragon: String,
}

impl Default for Sources {
    fn default() -> Self {
        Sources { aramhex: aramhex::BASE.into(), cdragon: cdragon::BASE.into() }
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Updated,
    /// The message says what failed. The returned pack is still usable.
    Failed(String),
}

/// The pack to start with: the cache if it is valid and at least as new as the starter copy.
pub fn load(cache_dir: &Path, starter: &DataPack) -> DataPack {
    let cached =
        std::fs::read_to_string(cache_dir.join(CACHE_FILE)).ok().and_then(|s| DataPack::from_json(&s).ok());
    match cached {
        Some(c) if c.aramhex_seq >= starter.aramhex_seq => c,
        _ => starter.clone(),
    }
}

/// Ask AramHex once. On newer data, build a new pack and save it to `cache_dir`.
pub fn refresh(
    fetch: &dyn Fetch,
    sources: &Sources,
    cache_dir: &Path,
    current: DataPack,
) -> (DataPack, Outcome) {
    match newer_pack(fetch, sources, &current) {
        Ok(None) => (current, Outcome::Unchanged),
        Ok(Some(next)) => match save(cache_dir, &next) {
            Ok(()) => (next, Outcome::Updated),
            Err(e) => (next, Outcome::Failed(format!("updated, but saving the cache failed: {e}"))),
        },
        Err(e) => (current, Outcome::Failed(e)),
    }
}

fn newer_pack(fetch: &dyn Fetch, s: &Sources, current: &DataPack) -> Result<Option<DataPack>, String> {
    let latest = aramhex::fetch_latest(fetch, &s.aramhex)?;
    if latest.seq <= current.aramhex_seq {
        return Ok(None);
    }
    let total = aramhex::download(fetch, &s.aramhex, &latest, aramhex::TOTAL_FILE)?;
    let casual = aramhex::download(fetch, &s.aramhex, &latest, aramhex::CASUAL_FILE)?;
    let (augments, champions) = if latest.patch == current.patch {
        (current.augments.clone(), current.champions.clone())
    } else {
        let get = |file| -> Result<String, String> { text(fetch.get(&cdragon::url(&s.cdragon, file))?) };
        let mut augments = cdragon::mayhem_augments(&get(cdragon::CHERRY)?, &get(cdragon::LISTS)?)?;
        // Tags are drafted at build time; keep them for augments that still exist.
        for a in &mut augments {
            if let Some(old) = current.augment(a.id) {
                a.tags = old.tags.clone();
            }
        }
        (augments, cdragon::champions(&get(cdragon::CHAMPIONS)?)?)
    };
    let tiers = tiers::compute(&augments, &total, &casual);
    // A source that suddenly covers far fewer champions is broken, not news.
    if tiers.len() * 10 < current.tiers.len() * 9 {
        return Err(format!(
            "AramHex seq {} has stats for {} champions, down from {}; keeping the old data",
            latest.seq,
            tiers.len(),
            current.tiers.len()
        ));
    }
    Ok(Some(DataPack { patch: latest.patch, aramhex_seq: latest.seq, augments, champions, tiers }))
}

fn save(dir: &Path, pack: &DataPack) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!("{CACHE_FILE}.tmp"));
    std::fs::write(&tmp, pack.to_json()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, dir.join(CACHE_FILE)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aramhex::sha256_hex;
    use crate::cdragon::{CHAMPIONS_SAMPLE, CHERRY_SAMPLE, LISTS_SAMPLE};
    use crate::pack::{Tier, sample_pack};
    use crate::testkit::{FakeFetch, temp_dir};

    // Stats for Annie (1): Magic Missile is the only silver, so B. Gold median is 50 %, so
    // Blade Waltz (+6) is S and Upgrade Immolate (-6) is D. Shield Bash has no stats.
    const TOTAL: &str = r#"{"1": {"1001": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false},
                                  "1002": {"games": 9000, "wins": 5000, "win_rate": 0.56, "low_sample": false},
                                  "1003": {"games": 9000, "wins": 4000, "win_rate": 0.44, "low_sample": false}},
                           "62": {"1001": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false}}}"#;
    const CASUAL: &str = r#"{}"#;

    fn sources() -> Sources {
        Sources { aramhex: "HX".into(), cdragon: "CD".into() }
    }

    fn latest(seq: u64, patch: &str, total_sha: &str) -> String {
        format!(
            r#"{{"patch": "{patch}", "path": "p", "seq": {seq},
                 "files": {{"hero_augments.json": {{"sha256": "{total_sha}"}},
                            "bands/casual/hero_augments.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(CASUAL.as_bytes())
        )
    }

    fn network(seq: u64, patch: &str) -> FakeFetch {
        FakeFetch::new()
            .with("HX/latest.json", &latest(seq, patch, &sha256_hex(TOTAL.as_bytes())))
            .with("HX/p/hero_augments.json", TOTAL)
            .with("HX/p/bands/casual/hero_augments.json", CASUAL)
            .with("CD/cherry-augments.json", CHERRY_SAMPLE)
            .with("CD/augment-lists.json", LISTS_SAMPLE)
            .with("CD/champion-summary.json", CHAMPIONS_SAMPLE)
    }

    #[test]
    fn does_nothing_when_aramhex_has_no_news() {
        let dir = temp_dir("refresh-unchanged");
        let net = network(18, "16.22");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Unchanged);
        assert_eq!(pack, sample_pack());
        assert_eq!(net.asked.borrow().len(), 1);
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn same_patch_recomputes_tiers_without_cdragon() {
        let dir = temp_dir("refresh-same-patch");
        let net = network(19, "16.22");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.aramhex_seq, 19);
        assert_eq!(pack.augments, sample_pack().augments);
        assert_eq!(pack.tier(1, 1002), Tier::S);
        assert_eq!(pack.tier(1, 1003), Tier::D);
        assert!(!net.was_asked("CD/cherry-augments.json"));
        assert_eq!(load(&dir, &sample_pack()), pack);
    }

    #[test]
    fn new_patch_refetches_lists_and_keeps_tags() {
        let dir = temp_dir("refresh-new-patch");
        let mut current = sample_pack();
        current.tiers.clear(); // no champion-count guard to trip
        let net = network(19, "16.23");
        let (pack, outcome) = refresh(&net, &sources(), &dir, current);
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.patch, "16.23");
        let ids: Vec<i64> = pack.augments.iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![1001, 1205, 3036]);
        // 1001 exists in the old pack (as Magic Missile with tag "ap"): its tags carry over.
        assert_eq!(pack.augment(1001).unwrap().tags, vec!["ap".to_string()]);
        assert!(pack.augment(1205).unwrap().tags.is_empty());
        assert_eq!(pack.champions.len(), 2);
    }

    #[test]
    fn a_bad_hash_keeps_the_current_pack() {
        let dir = temp_dir("refresh-bad-hash");
        let net = FakeFetch::new()
            .with("HX/latest.json", &latest(19, "16.22", "00"))
            .with("HX/p/hero_augments.json", TOTAL);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("SHA-256")));
        assert_eq!(pack, sample_pack());
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn being_offline_keeps_the_current_pack() {
        let dir = temp_dir("refresh-offline");
        let (pack, outcome) = refresh(&FakeFetch::new(), &sources(), &dir, sample_pack());
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(pack, sample_pack());
    }

    #[test]
    fn far_fewer_champions_is_treated_as_broken() {
        let dir = temp_dir("refresh-shrunk");
        let mut current = sample_pack();
        for id in 100..120 {
            current.tiers.insert(id, "BBBB".into());
        }
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, current.clone());
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("keeping the old data")));
        assert_eq!(pack, current);
    }

    #[test]
    fn load_prefers_the_newer_of_cache_and_starter() {
        let dir = temp_dir("refresh-load");
        let starter = sample_pack();
        assert_eq!(load(&dir, &starter), starter); // no cache
        std::fs::write(dir.join(CACHE_FILE), "not json").unwrap();
        assert_eq!(load(&dir, &starter), starter); // corrupt cache
        let mut older = sample_pack();
        older.aramhex_seq = 17;
        std::fs::write(dir.join(CACHE_FILE), older.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), starter); // a newer Augur build ships newer data
        let mut newer = sample_pack();
        newer.aramhex_seq = 25;
        std::fs::write(dir.join(CACHE_FILE), newer.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), newer);
    }
}
