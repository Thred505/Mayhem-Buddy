//! ARAMKit (aramkit.com) public data. Its terms allow republishing its data with credit ("Data:
//! aramkit.com") and ask for no heavy load, so champion files are fetched one a second and only
//! when ARAMKit publishes a new data set. Rates are compared here and never leave this module.

use augur_core::fetch::{Fetch, text};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

pub const BASE: &str = "https://data.aramkit.com";
/// Where the digest is kept between builds, under `data/`.
pub const DIGEST_FILE: &str = "sources/aramkit.json";
/// A pair needs this many games.
pub const MIN_GAMES: u64 = 2000;
/// A pair's lift is its result over the better of its two augments alone. Holding any two
/// augments already goes with winning (it comes later in a game, and more to winning teams), so a
/// pair must beat its champion's median pair lift by this much (3 points of win rate).
pub const MIN_LIFT_OVER_MEDIAN: f64 = 0.03;
/// The fewest judged pairs a champion needs for a median to mean anything.
pub const MIN_PAIRS_TO_JUDGE: usize = 5;
/// The most pairs kept per champion, best lift first.
pub const MAX_PAIRS: usize = 3;
/// Goes up whenever the pair rule above changes, so a saved digest made by an older rule is
/// read again instead of reused.
pub const RULE: u32 = 1;
const MAX_FILE: usize = 4 * 1024 * 1024;

/// What the build keeps from one ARAMKit data set: no rates, only the pairs that passed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Digest {
    /// The pair rule that made it (`RULE`).
    #[serde(default)]
    pub rule: u32,
    /// ARAMKit's data set, e.g. "data/16.23-20261202-0210df8b018f".
    pub data_path: String,
    /// Champion id -> augment pairs that do better together than either alone, sorted.
    pub pairs: BTreeMap<i64, Vec<[i64; 2]>>,
}

impl Digest {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a digest always serializes") + "\n"
    }

    pub fn from_json(json: &str) -> Result<Digest, String> {
        serde_json::from_str(json).map_err(|e| format!("{DIGEST_FILE}: {e}"))
    }
}

/// A champion file's url, kept on auto entries as a ref.
pub fn champion_url(base: &str, data_path: &str, id: i64) -> String {
    format!("{base}/{data_path}/stats/all/champion-details/{id}.json")
}

fn parse<'a, T: Deserialize<'a>>(json: &'a str, what: &str) -> Result<T, String> {
    serde_json::from_str(json).map_err(|e| format!("ARAMKit {what}: {e}"))
}

/// The newest data set's folder, from `data/versions.json`. Refuses anything but a plain
/// `data/<name>` path.
pub fn data_path(versions_json: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct Versions {
        latest: String,
        versions: Vec<Version>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Version {
        version: String,
        data_path: String,
    }
    let v: Versions = parse(versions_json, "versions.json")?;
    let path = v
        .versions
        .into_iter()
        .find(|x| x.version == v.latest)
        .ok_or("ARAMKit versions.json doesn't list its latest version")?
        .data_path;
    let plain = path.strip_prefix("data/").is_some_and(|rest| {
        !rest.is_empty()
            && !rest.contains("..")
            && rest.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    });
    if !plain {
        return Err(format!("ARAMKit versions.json has an unsafe path: {path:?}"));
    }
    Ok(path)
}

/// Every champion id in a data set's `champion-rankings.json`.
pub fn champion_ids(rankings_json: &str) -> Result<Vec<i64>, String> {
    #[derive(Deserialize)]
    struct Rankings {
        rows: Vec<Row>,
    }
    #[derive(Deserialize)]
    struct Row {
        id: i64,
    }
    let r: Rankings = parse(rankings_json, "champion-rankings.json")?;
    Ok(r.rows.into_iter().map(|row| row.id).collect())
}

/// The pairs in one champion file whose lift beats the champion's median pair lift by
/// `MIN_LIFT_OVER_MEDIAN`, with `MIN_GAMES` or more: at most `MAX_PAIRS`, each sorted by id.
pub fn synergy_pairs(details_json: &str) -> Result<Vec<[i64; 2]>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Details {
        augments: Augments,
        #[serde(default)]
        augment_combinations: Vec<Pair>,
    }
    #[derive(Deserialize)]
    struct Augments {
        all: Vec<Alone>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Alone {
        id: i64,
        win_rate: f64,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Pair {
        augment_ids: Vec<i64>,
        sample_count: u64,
        win_rate: f64,
    }
    let d: Details = parse(details_json, "champion file")?;
    let alone: HashMap<i64, f64> = d.augments.all.iter().map(|a| (a.id, a.win_rate)).collect();
    let mut judged: Vec<([i64; 2], u64, f64)> = Vec::new();
    for p in &d.augment_combinations {
        let [a, b] = p.augment_ids[..] else { continue };
        let (Some(wa), Some(wb)) = (alone.get(&a), alone.get(&b)) else { continue };
        if a != b {
            judged.push(([a.min(b), a.max(b)], p.sample_count, p.win_rate - wa.max(*wb)));
        }
    }
    if judged.len() < MIN_PAIRS_TO_JUDGE {
        return Ok(Vec::new());
    }
    let mut lifts: Vec<f64> = judged.iter().map(|j| j.2).collect();
    lifts.sort_by(f64::total_cmp);
    let n = lifts.len();
    let median = if n % 2 == 1 { lifts[n / 2] } else { (lifts[n / 2 - 1] + lifts[n / 2]) / 2.0 };
    judged.retain(|(_, games, lift)| *games >= MIN_GAMES && *lift >= median + MIN_LIFT_OVER_MEDIAN);
    judged.sort_by(|x, y| y.2.total_cmp(&x.2));
    let mut out: Vec<[i64; 2]> = judged.into_iter().map(|j| j.0).collect();
    out.dedup();
    out.truncate(MAX_PAIRS);
    out.sort();
    Ok(out)
}

/// The digest for ARAMKit's current data set. When `previous` is for the same set and rule, it's
/// reused and only `versions.json` is downloaded. Otherwise every champion file is read, `pause`
/// apart.
pub fn fetch_digest(
    fetch: &dyn Fetch,
    base: &str,
    previous: Option<&Digest>,
    pause: Duration,
) -> Result<Digest, String> {
    let data_path = data_path(&text(fetch.get(&format!("{base}/data/versions.json"))?)?)?;
    if let Some(p) = previous.filter(|p| p.data_path == data_path && p.rule == RULE) {
        return Ok(p.clone());
    }
    let rankings = text(fetch.get(&format!("{base}/{data_path}/stats/all/champion-rankings.json"))?)?;
    let mut pairs = BTreeMap::new();
    for (i, id) in champion_ids(&rankings)?.into_iter().enumerate() {
        if i > 0 {
            std::thread::sleep(pause);
        }
        let bytes = fetch.get(&champion_url(base, &data_path, id))?;
        if bytes.len() > MAX_FILE {
            return Err(format!(
                "ARAMKit champion {id}: {} bytes, over the {MAX_FILE}-byte cap",
                bytes.len()
            ));
        }
        let found = synergy_pairs(&text(bytes)?).map_err(|e| format!("champion {id}: {e}"))?;
        if !found.is_empty() {
            pairs.insert(id, found);
        }
    }
    Ok(Digest { rule: RULE, data_path, pairs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const VERSIONS: &str = r#"{"latest": "16.23", "versions": [
      {"version": "16.23", "dataPath": "data/16.23-20261202-0210df8b018f", "dataDate": "2026-12-02"},
      {"version": "16.22", "dataPath": "data/16.22-20261115-1574a0cb06d7"}]}"#;
    const RANKINGS: &str = r#"{"rows": [{"id": 22, "tier": "S"}, {"id": 1, "tier": "A"}]}"#;
    // Ashe alone: Archmage (2087) 55%, Infinite Recursion (1388) 50%, Shrink Engine (1420) 54%,
    // 3001 and 3002 50%. Pair lifts: 25.7, 0.5, 16 (too few games), 5, 6, 6 points; the median
    // is 6, so a pair needs 9.
    const ASHE: &str = r#"{"champion": {"id": 22},
      "augments": {"all": [{"id": 2087, "winRate": 0.55}, {"id": 1388, "winRate": 0.50},
                           {"id": 1420, "winRate": 0.54}, {"id": 3001, "winRate": 0.50},
                           {"id": 3002, "winRate": 0.50}]},
      "augmentCombinations": [
        {"rank": 1, "augmentIds": [2087, 1388], "sampleCount": 6457, "winRate": 0.807},
        {"rank": 2, "augmentIds": [1420, 2087], "sampleCount": 47613, "winRate": 0.555},
        {"rank": 3, "augmentIds": [1388, 1420], "sampleCount": 900, "winRate": 0.70},
        {"rank": 4, "augmentIds": [1388, 9999], "sampleCount": 5000, "winRate": 0.70},
        {"rank": 5, "augmentIds": [2087, 3001], "sampleCount": 5000, "winRate": 0.60},
        {"rank": 6, "augmentIds": [1420, 3002], "sampleCount": 5000, "winRate": 0.60},
        {"rank": 7, "augmentIds": [3001, 3002], "sampleCount": 5000, "winRate": 0.56}]}"#;
    const ANNIE: &str = r#"{"augments": {"all": []}}"#;

    struct Fake {
        bodies: HashMap<String, String>,
        asked: RefCell<Vec<String>>,
    }

    impl Fetch for Fake {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.to_string());
            self.bodies.get(url).map(|b| b.as_bytes().to_vec()).ok_or(format!("{url}: 404"))
        }
    }

    fn fake() -> Fake {
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        let bodies = [
            ("B/data/versions.json".to_string(), VERSIONS),
            (format!("{p}/champion-rankings.json"), RANKINGS),
            (format!("{p}/champion-details/22.json"), ASHE),
            (format!("{p}/champion-details/1.json"), ANNIE),
        ];
        Fake {
            bodies: bodies.into_iter().map(|(u, b)| (u, b.to_string())).collect(),
            asked: RefCell::new(vec![]),
        }
    }

    #[test]
    fn a_pair_must_beat_the_champions_typical_pair_with_enough_games() {
        // Only 2087+1388 clears the median by 3 points with enough games; 9999 has no single result.
        assert_eq!(synergy_pairs(ASHE).unwrap(), vec![[1388, 2087]]);
        assert_eq!(synergy_pairs(ANNIE).unwrap(), Vec::<[i64; 2]>::new());
        assert!(synergy_pairs("[]").unwrap_err().starts_with("ARAMKit champion file"));
    }

    #[test]
    fn too_few_pairs_judge_nothing_and_at_most_three_are_kept() {
        let four = ASHE
            .replace(r#"{"rank": 7, "augmentIds": [3001, 3002], "sampleCount": 5000, "winRate": 0.56}"#, "")
            .replace(r#"{"rank": 6, "augmentIds": [1420, 3002], "sampleCount": 5000, "winRate": 0.60},"#, "")
            .replace("0.60},\n        ", "0.60}\n        ");
        assert_eq!(synergy_pairs(&four).unwrap(), Vec::<[i64; 2]>::new(), "4 judged pairs");
        // Five strong pairs over seven weak ones: all five clear the median, the best three stay.
        let combos: Vec<String> = (0..12)
            .map(|i| {
                let rate = if i < 5 { 0.70 + 0.01 * i as f64 } else { 0.51 };
                format!(
                    r#"{{"augmentIds": [{}, {}], "sampleCount": 5000, "winRate": {rate}}}"#,
                    100 + i,
                    200 + i
                )
            })
            .collect();
        let singles: Vec<String> = (0..12)
            .flat_map(|i| [100 + i, 200 + i])
            .map(|id| format!(r#"{{"id": {id}, "winRate": 0.5}}"#))
            .collect();
        let json = format!(
            r#"{{"augments": {{"all": [{}]}}, "augmentCombinations": [{}]}}"#,
            singles.join(","),
            combos.join(",")
        );
        assert_eq!(synergy_pairs(&json).unwrap(), vec![[102, 202], [103, 203], [104, 204]]);
    }

    #[test]
    fn reads_the_latest_data_set_and_refuses_odd_paths() {
        assert_eq!(data_path(VERSIONS).unwrap(), "data/16.23-20261202-0210df8b018f");
        for bad in ["../x", "data/../x", "data/a/b", "https://x/y", "data/"] {
            let v = VERSIONS.replace("data/16.23-20261202-0210df8b018f", bad);
            assert!(data_path(&v).unwrap_err().contains("unsafe path"), "{bad:?}");
        }
        assert_eq!(champion_ids(RANKINGS).unwrap(), vec![22, 1]);
    }

    #[test]
    fn downloads_a_new_data_set_and_reuses_a_known_one() {
        let f = fake();
        let d = fetch_digest(&f, "B", None, Duration::ZERO).unwrap();
        assert_eq!(d.data_path, "data/16.23-20261202-0210df8b018f");
        assert_eq!(d.pairs, BTreeMap::from([(22, vec![[1388, 2087]])]), "Annie has no pair");
        assert_eq!(f.asked.borrow().len(), 4);
        let again = fake();
        assert_eq!(fetch_digest(&again, "B", Some(&d), Duration::ZERO).unwrap(), d);
        assert_eq!(*again.asked.borrow(), vec!["B/data/versions.json"], "same data set: one small file");
        assert_eq!(Digest::from_json(&d.to_json()).unwrap(), d);
        let old_rule = Digest { rule: RULE - 1, ..d.clone() };
        let third = fake();
        assert_eq!(fetch_digest(&third, "B", Some(&old_rule), Duration::ZERO).unwrap(), d);
        assert_eq!(third.asked.borrow().len(), 4, "an older rule reads everything again");
    }

    #[test]
    fn a_missing_champion_file_stops_the_download() {
        let mut f = fake();
        f.bodies.retain(|u, _| !u.ends_with("/1.json"));
        assert!(fetch_digest(&f, "B", None, Duration::ZERO).unwrap_err().contains("1.json: 404"));
    }
}
