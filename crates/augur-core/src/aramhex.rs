//! AramHex (github.com/czgreat/aramhex-data, CC BY-NC 4.0): champion × augment stats per patch,
//! champion × summoner-spell-pair stats, and each champion's own stats.

use crate::fetch::{Fetch, text};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

/// AramHex asks for downloads from the repository rather than its website.
pub const BASE: &str = "https://raw.githubusercontent.com/czgreat/aramhex-data";
pub const TOTAL_FILE: &str = "hero_augments.json";
pub const CASUAL_FILE: &str = "bands/casual/hero_augments.json";
/// Champion id -> its most-played three-item builds (read by the play-style build).
pub const CORE_BUILDS_FILE: &str = "core_builds.json";
/// Champion id -> augment -> the finished items its holders built first (read for Weapon of
/// Destiny's first item).
pub const HERO_AUGMENT_ITEMS_FILE: &str = "hero_augment_items.json";
/// Champion id -> summoner-spell pair -> stats, casual band (read by the spell ranking).
pub const SPELLS_FILE: &str = "bands/casual/hero_spells.json";

/// Download caps. Each is a few times today's file, so growth is fine and a wrong file is not.
/// `latest.json` is about 4 KiB.
pub const LATEST_MAX_BYTES: u64 = 64 * 1024;
/// Each `hero_augments.json` is about 2.4 MiB.
pub const STATS_MAX_BYTES: u64 = 24 * 1024 * 1024;
/// `hero_spells.json` is under 1 MiB.
pub const SPELLS_MAX_BYTES: u64 = 4 * 1024 * 1024;
/// `core_builds.json` is under 200 KiB.
pub const CORE_BUILDS_MAX_BYTES: u64 = 1024 * 1024;
/// `hero_augment_items.json` is about 150 KiB.
pub const HERO_AUGMENT_ITEMS_MAX_BYTES: u64 = 1024 * 1024;
/// Champion id -> the champion's own stats in Mayhem, casual band (read for the bench's win rates).
pub const HEROES_FILE: &str = "bands/casual/heroes.json";
/// `heroes.json` is about 32 KiB.
pub const HEROES_MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub struct FileEntry {
    pub sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Latest {
    pub patch: String,
    /// "normal" for regular data. Event modes have win rates that are not comparable.
    pub mode: String,
    /// Folder of the current data, e.g. "patches/16.22/normal".
    pub path: String,
    /// Goes up by one with every data update.
    pub seq: u64,
    pub files: HashMap<String, FileEntry>,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Stat {
    pub(crate) games: u64,
    pub(crate) wins: u64,
    pub(crate) win_rate: f64,
    #[serde(default)]
    pub(crate) low_sample: bool,
}

/// Champion id -> augment id -> stats.
pub type HeroAugments = HashMap<i64, HashMap<i64, Stat>>;

/// How many games champion `champion` held augment `augment` in, or `None` where AramHex has no
/// cell for the pair.
pub fn games(stats: &HeroAugments, champion: i64, augment: i64) -> Option<u64> {
    stats.get(&champion)?.get(&augment).map(|s| s.games)
}

/// Champion id -> spell pair -> stats. AramHex writes a pair as its two spell ids, lower first,
/// joined by "+" ("4+32" is Flash and Mark).
pub type HeroSpells = HashMap<i64, HashMap<String, Stat>>;

/// Champion id -> its own stats. AramHex also writes its name, title, pick rate and rank, which
/// Augur doesn't read.
pub type Heroes = HashMap<i64, Stat>;

/// The letters use AramHex's own `win_rate`. One outside 0–1, or more wins than games, means the
/// file's format changed (a percentage, say), which would make every letter S or D. Every row with
/// `tiers::MIN_GAMES` or more counts: `tiers::compute` takes such a casual row whatever its
/// `low_sample`, so one rule covers both files; a thinner row is never used, so one odd thin row
/// doesn't refuse a whole seq. The first bad row by champion, then augment, is named.
pub fn check_rates(stats: &HeroAugments, file: &str) -> Result<(), String> {
    let mut bad: Vec<(i64, i64, &Stat)> = stats
        .iter()
        .flat_map(|(c, row)| row.iter().map(move |(a, s)| (*c, *a, s)))
        .filter(|(_, _, s)| s.games >= crate::tiers::MIN_GAMES)
        .filter(|(_, _, s)| !(0.0..=1.0).contains(&s.win_rate) || s.wins > s.games)
        .collect();
    bad.sort_by_key(|(c, a, _)| (*c, *a));
    match bad.first() {
        None => Ok(()),
        Some((c, a, s)) => Err(format!(
            "AramHex {file}: champion {c}, augment {a} has a win rate of {} ({} wins in {} games); not \
             taking it",
            s.win_rate, s.wins, s.games
        )),
    }
}

pub fn latest_url(base: &str) -> String {
    format!("{base}/main/latest.json")
}

/// Pinned to the `data-v{seq}` tag AramHex creates for every update, so the files cannot mix updates.
pub fn file_url(base: &str, latest: &Latest, file: &str) -> String {
    format!("{base}/data-v{}/{}/{file}", latest.seq, latest.path)
}

pub fn parse_latest(json: &str) -> Result<Latest, String> {
    let latest: Latest = serde_json::from_str(json).map_err(|e| format!("AramHex latest.json: {e}"))?;
    if latest.mode != "normal" {
        return Err(format!("AramHex latest.json is for mode {:?}, not \"normal\"", latest.mode));
    }
    let p = &latest.path;
    let safe_chars = p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'));
    if p.is_empty() || p.starts_with('/') || p.split('/').any(|seg| seg == "..") || !safe_chars {
        return Err(format!("AramHex latest.json has an unsafe path: {p:?}"));
    }
    Ok(latest)
}

pub fn parse_hero_augments(json: &str) -> Result<HeroAugments, String> {
    serde_json::from_str(json).map_err(|e| format!("AramHex hero_augments: {e}"))
}

pub fn parse_hero_spells(json: &str) -> Result<HeroSpells, String> {
    serde_json::from_str(json).map_err(|e| format!("AramHex hero_spells: {e}"))
}

pub fn parse_heroes(json: &str) -> Result<Heroes, String> {
    serde_json::from_str(json).map_err(|e| format!("AramHex heroes: {e}"))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// `file`'s entry in `latest.json`: a file it doesn't list can't be verified.
fn listed<'a>(latest: &'a Latest, file: &str) -> Result<&'a FileEntry, String> {
    latest.files.get(file).ok_or_else(|| format!("AramHex latest.json does not list {file}"))
}

/// Checks a downloaded file against the SHA-256 that `latest.json` lists for it.
pub fn verify(latest: &Latest, file: &str, bytes: &[u8]) -> Result<(), String> {
    let want = listed(latest, file)?;
    let got = sha256_hex(bytes);
    if got.eq_ignore_ascii_case(&want.sha256) {
        Ok(())
    } else {
        Err(format!("AramHex {file}: SHA-256 mismatch (got {got})"))
    }
}

pub fn fetch_latest(fetch: &dyn Fetch, base: &str) -> Result<Latest, String> {
    parse_latest(&text(fetch.get_capped(&latest_url(base), LATEST_MAX_BYTES)?)?)
}

/// Download one file of `latest`, at most `max` bytes, and verify it. A file `latest.json` doesn't
/// list is never fetched.
pub fn download_bytes(
    fetch: &dyn Fetch,
    base: &str,
    latest: &Latest,
    file: &str,
    max: u64,
) -> Result<Vec<u8>, String> {
    listed(latest, file)?;
    let bytes = fetch.get_capped(&file_url(base, latest, file), max)?;
    verify(latest, file, &bytes)?;
    Ok(bytes)
}

/// Read the bytes of a stats file that `download_bytes` has verified.
pub fn parse_stats(bytes: Vec<u8>) -> Result<HeroAugments, String> {
    parse_hero_augments(&text(bytes)?)
}

/// Download one stats file of `latest`, verify it, and parse it.
pub fn download(fetch: &dyn Fetch, base: &str, latest: &Latest, file: &str) -> Result<HeroAugments, String> {
    parse_stats(download_bytes(fetch, base, latest, file, STATS_MAX_BYTES)?)
}

/// Download the spell-pair stats of `latest`, verify them, and parse them.
pub fn download_spells(fetch: &dyn Fetch, base: &str, latest: &Latest) -> Result<HeroSpells, String> {
    parse_hero_spells(&text(download_bytes(fetch, base, latest, SPELLS_FILE, SPELLS_MAX_BYTES)?)?)
}

/// Download the champions' own stats of `latest`, verify them, and parse them.
pub fn download_heroes(fetch: &dyn Fetch, base: &str, latest: &Latest) -> Result<Heroes, String> {
    parse_heroes(&text(download_bytes(fetch, base, latest, HEROES_FILE, HEROES_MAX_BYTES)?)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::FakeFetch;

    const TOTAL: &str = r#"{"1": {"1001": {"games": 10847, "low_sample": false, "win_rate": 0.463446, "wins": 5027},
                                  "1002": {"games": 2830, "low_sample": true, "win_rate": 0.45, "wins": 1276}}}"#;

    fn latest_for(total: &str) -> String {
        format!(
            r#"{{"patch": "16.22", "mode": "normal", "path": "patches/16.22/normal", "seq": 18, "bands": true,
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
    fn games_reads_a_champions_cell_and_none_where_there_is_no_cell() {
        let stats = parse_hero_augments(TOTAL).unwrap();
        assert_eq!(games(&stats, 1, 1001), Some(10847));
        assert_eq!(games(&stats, 1, 1002), Some(2830));
        assert_eq!(games(&stats, 1, 1003), None, "no such augment for the champion");
        assert_eq!(games(&stats, 2, 1001), None, "no such champion");
    }

    #[test]
    fn games_takes_the_champion_first() {
        // Champion 1001 has augment 1 once; read the other way round, there's nothing.
        let stats =
            parse_hero_augments(r#"{"1001": {"1": {"games": 7, "win_rate": 0.5, "wins": 3}}}"#).unwrap();
        assert_eq!(games(&stats, 1001, 1), Some(7));
        assert_eq!(games(&stats, 1, 1001), None);
    }

    #[test]
    fn downloads_and_verifies_a_file() {
        let fake = FakeFetch::new()
            .with(&latest_url("B"), &latest_for(TOTAL))
            .with("B/data-v18/patches/16.22/normal/hero_augments.json", TOTAL);
        let latest = fetch_latest(&fake, "B").unwrap();
        assert_eq!((latest.patch.as_str(), latest.seq), ("16.22", 18));
        let stats = download(&fake, "B", &latest, TOTAL_FILE).unwrap();
        assert_eq!(stats[&1].len(), 2);
    }

    #[test]
    fn rejects_a_file_whose_hash_differs() {
        let fake = FakeFetch::new()
            .with(&latest_url("B"), &latest_for("something else"))
            .with("B/data-v18/patches/16.22/normal/hero_augments.json", TOTAL);
        let latest = fetch_latest(&fake, "B").unwrap();
        assert!(download(&fake, "B", &latest, TOTAL_FILE).unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn urls_are_pinned_to_the_update_tag() {
        let latest = parse_latest(&latest_for(TOTAL)).unwrap();
        assert_eq!(latest_url("B"), "B/main/latest.json");
        assert_eq!(file_url("B", &latest, TOTAL_FILE), "B/data-v18/patches/16.22/normal/hero_augments.json");
    }

    #[test]
    fn rejects_event_modes() {
        let json = latest_for(TOTAL).replace("\"normal\"", "\"first-prismatic\"");
        assert!(parse_latest(&json).unwrap_err().contains("first-prismatic"));
    }

    #[test]
    fn rejects_unsafe_paths() {
        for bad in ["../x", "a/../x", "/abs", "", "a b", "a?b", "a\\b", "a%2e"] {
            let json = latest_for(TOTAL).replace("patches/16.22/normal", bad);
            assert!(parse_latest(&json).unwrap_err().contains("unsafe path"), "{bad:?}");
        }
    }

    #[test]
    fn parses_spell_pairs_by_their_key() {
        let json = r#"{"1": {"4+32": {"games": 278416, "low_sample": false, "win_rate": 0.499501, "wins": 139069},
                             "1+13": {"games": 4, "low_sample": true, "win_rate": 0.75, "wins": 3}}}"#;
        let spells = parse_hero_spells(json).unwrap();
        let s = spells[&1]["4+32"];
        assert_eq!((s.games, s.wins, s.low_sample), (278416, 139069, false));
        assert!(spells[&1]["1+13"].low_sample);
        assert!(parse_hero_spells("[]").unwrap_err().contains("hero_spells"));
    }

    #[test]
    fn downloads_the_spell_pairs_of_the_same_update() {
        let spells =
            r#"{"1": {"4+32": {"games": 9000, "wins": 4600, "win_rate": 0.511111, "low_sample": false}}}"#;
        let latest = format!(
            r#"{{"patch": "16.23", "mode": "normal", "path": "patches/16.23/normal", "seq": 24,
                 "files": {{"bands/casual/hero_spells.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(spells.as_bytes())
        );
        let fake = FakeFetch::new()
            .with(&latest_url("B"), &latest)
            .with("B/data-v24/patches/16.23/normal/bands/casual/hero_spells.json", spells);
        let latest = fetch_latest(&fake, "B").unwrap();
        assert_eq!(download_spells(&fake, "B", &latest).unwrap()[&1]["4+32"].wins, 4600);
        let tampered = fake.with("B/data-v24/patches/16.23/normal/bands/casual/hero_spells.json", "{}");
        assert!(download_spells(&tampered, "B", &latest).unwrap_err().contains("SHA-256"));
    }

    #[test]
    fn an_unlisted_file_is_never_fetched() {
        // The tag may hold a file latest.json doesn't list; it can't be verified, so it isn't asked for.
        let spells = r#"{"1": {}}"#;
        let url = "B/data-v24/patches/16.23/normal/bands/casual/hero_spells.json";
        let latest = r#"{"patch": "16.23", "mode": "normal", "path": "patches/16.23/normal", "seq": 24,
                         "files": {}}"#;
        let fake = FakeFetch::new().with(&latest_url("B"), latest).with(url, spells);
        let latest = fetch_latest(&fake, "B").unwrap();
        let err = download_spells(&fake, "B", &latest).unwrap_err();
        assert_eq!(err, "AramHex latest.json does not list bands/casual/hero_spells.json");
        assert!(!fake.was_asked(url), "{:?}", fake.asks());
    }

    #[test]
    fn parses_a_champion_s_own_stats_and_skips_its_other_fields() {
        let json = r#"{"1": {"games": 371075, "low_sample": false, "name": "Annie", "pick_rate": 0.002289,
                             "rank": 75, "title": "the Dark Child", "win_rate": 0.500255, "wins": 185632}}"#;
        let s = parse_heroes(json).unwrap()[&1];
        assert_eq!((s.games, s.wins, s.low_sample), (371075, 185632, false));
        assert!(parse_heroes("[]").unwrap_err().contains("heroes"));
    }

    #[test]
    fn downloads_the_champion_stats_of_the_same_update_within_their_cap() {
        let json = r#"{"1": {"games": 9000, "wins": 4600, "win_rate": 0.511111, "low_sample": false}}"#;
        let listed = format!(
            r#"{{"patch": "16.23", "mode": "normal", "path": "patches/16.23/normal", "seq": 24,
                 "files": {{"bands/casual/heroes.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(json.as_bytes())
        );
        let latest = parse_latest(&listed).unwrap();
        let url = "B/data-v24/patches/16.23/normal/bands/casual/heroes.json";
        let get = |body: &str| download_heroes(&FakeFetch::new().with(url, body), "B", &latest);
        assert_eq!(get(json).unwrap()[&1].wins, 4600);
        assert!(get("{}").unwrap_err().contains("SHA-256"));
        assert!(get(&"x".repeat(1024 * 1024 + 1)).unwrap_err().contains("cap"), "1 MiB at most");
    }

    #[test]
    fn downloads_the_wod_items_of_the_same_update_within_their_cap() {
        let json = r#"{"1": {"3081": {"items": [{"item": "4646", "games": 10994, "low_sample": false}]}}}"#;
        let listed = format!(
            r#"{{"patch": "16.23", "mode": "normal", "path": "patches/16.23/normal", "seq": 24,
                 "files": {{"hero_augment_items.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(json.as_bytes())
        );
        let latest = parse_latest(&listed).unwrap();
        let get = |body: &str| {
            let url = "B/data-v24/patches/16.23/normal/hero_augment_items.json";
            let fake = FakeFetch::new().with(url, body);
            download_bytes(&fake, "B", &latest, HERO_AUGMENT_ITEMS_FILE, HERO_AUGMENT_ITEMS_MAX_BYTES)
        };
        assert_eq!(get(json).unwrap(), json.as_bytes());
        assert!(get("{}").unwrap_err().contains("SHA-256"));
        assert!(get(&"x".repeat(1024 * 1024 + 1)).unwrap_err().contains("cap"), "1 MiB at most");
    }

    #[test]
    fn rejects_a_file_latest_does_not_list() {
        let latest = parse_latest(&latest_for(TOTAL)).unwrap();
        assert!(verify(&latest, CASUAL_FILE, b"x").unwrap_err().contains("does not list"));
    }

    #[test]
    fn a_win_rate_outside_zero_to_one_or_more_wins_than_games_is_refused() {
        let ok: HeroAugments = serde_json::from_str(TOTAL).unwrap();
        assert_eq!(check_rates(&ok, TOTAL_FILE), Ok(()));
        for bad in [
            r#"{"1": {"1001": {"games": 500, "wins": 250, "win_rate": 54.2}}}"#,
            r#"{"1": {"1001": {"games": 500, "wins": 501, "win_rate": 0.5}}}"#,
            r#"{"1": {"1001": {"games": 500, "wins": 250, "win_rate": -0.1}}}"#,
        ] {
            let stats: HeroAugments = serde_json::from_str(bad).unwrap();
            let err = check_rates(&stats, TOTAL_FILE).unwrap_err();
            assert!(
                err.contains(TOTAL_FILE)
                    && err.contains("champion 1, augment 1001")
                    && err.contains("not taking it"),
                "{err}"
            );
        }
        // A row marked low_sample still counts when it has MIN_GAMES (a casual row is used whatever its mark).
        let marked: HeroAugments = serde_json::from_str(
            r#"{"1": {"1001": {"games": 500, "wins": 250, "win_rate": 54.2, "low_sample": true}}}"#,
        )
        .unwrap();
        let err = check_rates(&marked, CASUAL_FILE).unwrap_err();
        assert!(err.contains(CASUAL_FILE) && err.contains("champion 1, augment 1001"), "{err}");
        // Only rows under tiers::MIN_GAMES are left alone: the letters never use them.
        let thin: HeroAugments =
            serde_json::from_str(r#"{"1": {"1002": {"games": 99, "wins": 120, "win_rate": 1.2}}}"#).unwrap();
        assert_eq!(check_rates(&thin, TOTAL_FILE), Ok(()));
        // The first bad row by champion, then augment, is the one named.
        let two: HeroAugments = serde_json::from_str(
            r#"{"62": {"1001": {"games": 500, "wins": 250, "win_rate": 9.0}},
                "1": {"1003": {"games": 500, "wins": 250, "win_rate": 9.0},
                      "1002": {"games": 500, "wins": 250, "win_rate": 9.0}}}"#,
        )
        .unwrap();
        assert!(check_rates(&two, TOTAL_FILE).unwrap_err().contains("champion 1, augment 1002"));
    }
}
