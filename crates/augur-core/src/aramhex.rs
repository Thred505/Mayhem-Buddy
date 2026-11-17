//! AramHex (github.com/czgreat/aramhex-data, CC BY-NC 4.0): champion × augment stats per patch.

use crate::fetch::{Fetch, text};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// AramHex asks for downloads from the repository rather than its website.
pub const BASE: &str = "https://raw.githubusercontent.com/czgreat/aramhex-data/main";
pub const TOTAL_FILE: &str = "hero_augments.json";
pub const CASUAL_FILE: &str = "bands/casual/hero_augments.json";

#[derive(Clone, Debug, Deserialize)]
pub struct FileEntry {
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Latest {
    pub patch: String,
    /// Folder of the current data, e.g. "patches/16.22/normal".
    pub path: String,
    /// Goes up by one with every data update.
    pub seq: u64,
    pub files: HashMap<String, FileEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Stat {
    pub games: u64,
    pub wins: u64,
    pub win_rate: f64,
    #[serde(default)]
    pub low_sample: bool,
}

/// Champion id -> augment id -> stats.
pub type HeroAugments = HashMap<i64, HashMap<i64, Stat>>;

pub fn latest_url(base: &str) -> String {
    format!("{base}/latest.json")
}

pub fn file_url(base: &str, latest: &Latest, file: &str) -> String {
    format!("{base}/{}/{file}", latest.path)
}

pub fn parse_latest(json: &str) -> Result<Latest, String> {
    serde_json::from_str(json).map_err(|e| format!("AramHex latest.json: {e}"))
}

pub fn parse_hero_augments(json: &str) -> Result<HeroAugments, String> {
    serde_json::from_str(json).map_err(|e| format!("AramHex hero_augments: {e}"))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Checks a downloaded file against the SHA-256 that `latest.json` lists for it.
pub fn verify(latest: &Latest, file: &str, bytes: &[u8]) -> Result<(), String> {
    let want = latest.files.get(file).ok_or(format!("AramHex latest.json does not list {file}"))?;
    let got = sha256_hex(bytes);
    if got.eq_ignore_ascii_case(&want.sha256) {
        Ok(())
    } else {
        Err(format!("AramHex {file}: SHA-256 mismatch (got {got})"))
    }
}

pub fn fetch_latest(fetch: &dyn Fetch, base: &str) -> Result<Latest, String> {
    parse_latest(&text(fetch.get(&latest_url(base))?)?)
}

/// Download one stats file of `latest`, verify it, and parse it.
pub fn download(fetch: &dyn Fetch, base: &str, latest: &Latest, file: &str) -> Result<HeroAugments, String> {
    let bytes = fetch.get(&file_url(base, latest, file))?;
    verify(latest, file, &bytes)?;
    parse_hero_augments(&text(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::FakeFetch;

    const TOTAL: &str = r#"{"1": {"1001": {"games": 10847, "low_sample": false, "win_rate": 0.463446, "wins": 5027},
                                  "1002": {"games": 2830, "low_sample": true, "win_rate": 0.45, "wins": 1276}}}"#;

    fn latest_for(total: &str) -> String {
        format!(
            r#"{{"patch": "16.22", "path": "patches/16.22/normal", "seq": 18, "bands": true,
                 "files": {{"hero_augments.json": {{"sha256": "{}", "size": 1}}}}}}"#,
            sha256_hex(total.as_bytes())
        )
    }

    #[test]
    fn parses_stats_with_numeric_keys() {
        let stats = parse_hero_augments(TOTAL).unwrap();
        let s = stats[&1][&1001];
        assert_eq!((s.games, s.wins, s.low_sample), (10847, 5027, false));
        assert!(stats[&1][&1002].low_sample);
    }

    #[test]
    fn downloads_and_verifies_a_file() {
        let fake = FakeFetch::new()
            .with(&latest_url("B"), &latest_for(TOTAL))
            .with("B/patches/16.22/normal/hero_augments.json", TOTAL);
        let latest = fetch_latest(&fake, "B").unwrap();
        assert_eq!((latest.patch.as_str(), latest.seq), ("16.22", 18));
        let stats = download(&fake, "B", &latest, TOTAL_FILE).unwrap();
        assert_eq!(stats[&1].len(), 2);
    }

    #[test]
    fn rejects_a_file_whose_hash_differs() {
        let fake = FakeFetch::new()
            .with(&latest_url("B"), &latest_for("something else"))
            .with("B/patches/16.22/normal/hero_augments.json", TOTAL);
        let latest = fetch_latest(&fake, "B").unwrap();
        assert!(download(&fake, "B", &latest, TOTAL_FILE).unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn rejects_a_file_latest_does_not_list() {
        let latest = parse_latest(&latest_for(TOTAL)).unwrap();
        assert!(verify(&latest, CASUAL_FILE, b"x").unwrap_err().contains("does not list"));
    }
}
