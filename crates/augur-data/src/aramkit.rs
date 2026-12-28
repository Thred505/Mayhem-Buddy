//! ARAMKit (aramkit.com) public data. Its terms allow republishing its data with credit ("Data:
//! aramkit.com") and ask for no heavy load, so champion files are fetched one a second and only
//! when ARAMKit publishes a new data set; a download that stops part way resumes where it stopped.
//! Rates are compared here, in `builds`, in `paths` and in `starts`. Only the item paths', 4th items' and
//! starting sets' lifts leave them, and no game counts.

use crate::builds::{self, ChampionBuilds};
use crate::items::Items;
use crate::paths;
use crate::starts::{self, Starts};
use augur_core::fetch::{Fetch, text};
use augur_core::styles::{FourthItem, ItemPath};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

pub const BASE: &str = "https://data.aramkit.com";
/// Where the digest is kept between builds, under `data/`.
pub const DIGEST_FILE: &str = "sources/aramkit.json";
/// A pair needs this many games to be judged at all.
pub const MIN_GAMES: u64 = 2000;
/// A pair's lift is its result over the better of its two augments alone. Holding any two
/// augments already goes with winning (it comes later in a game, and more to winning teams), so a
/// pair must beat its champion's median lift, over the judged pairs, by this much (3 points).
pub const MIN_LIFT_OVER_MEDIAN: f64 = 0.03;
/// A card's "Strong with …" line (row 3) takes pairs that beat the median lift by this much
/// (1.5 points): a lower bar than a chain's.
pub const STRONG_LIFT_OVER_MEDIAN: f64 = 0.015;
/// The fewest judged pairs a champion needs for a median to mean anything.
pub const MIN_PAIRS_TO_JUDGE: usize = 5;
/// The most pairs kept per champion, best lift first.
pub const MAX_PAIRS: usize = 3;
/// Goes up whenever the pair rule above, the build rule (`builds`), the path rule (`paths`) or the
/// start rule (`starts`) changes, so a saved digest made by an older rule is read again instead of
/// reused. 6: builds keep their starting items. 7: each champion's item paths and 4th items, with their
/// lifts. 8: each champion's starting sets on its first item path, with their lifts. 9: an item that
/// turned into another counts as the one you buy (`items::base_id`, Seraph's Embrace as Archangel's
/// Staff) in builds, paths and starts. A rule that keeps
/// under half the augments measured with builds stops the build at `check_against` like a format
/// change: delete the saved digest to take it.
pub const RULE: u32 = 9;
const MAX_FILE: usize = 2 * 1024 * 1024;
/// `data/versions.json` is a few hundred bytes.
const VERSIONS_MAX_BYTES: u64 = 64 * 1024;
/// `champion-rankings.json` is under 100 KiB.
const RANKINGS_MAX_BYTES: u64 = 4 * 1024 * 1024;

/// What the build keeps from one ARAMKit data set: the pairs that passed, each champion's builds as
/// ids, and its item paths, 4th items and starting sets as ids with their lifts. No game counts, and no
/// other rates.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Digest {
    /// The pair, build, path or start rule that made it (`RULE`).
    #[serde(default)]
    pub rule: u32,
    /// The Data Dragon version its items were judged with (AP/AD weights, finished and sold items).
    /// A digest from another version is read again, never reused or resumed.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ddragon: String,
    /// ARAMKit's data set, e.g. "data/16.23-20261202-0210df8b018f".
    pub data_path: String,
    /// Every champion file was read. A digest that isn't complete is resumed, not reused.
    #[serde(default)]
    pub complete: bool,
    /// While not complete: the champions already read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub done: Vec<i64>,
    /// Champions the set ranks but has no file for (a 404): read as done, keeping the last set's entries
    /// when there was one, asked for again whenever this digest is reused, and named in each build's output.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<i64>,
    /// Champion id -> augment pairs that do much better together than the champion's other pairs.
    pub pairs: BTreeMap<i64, Vec<[i64; 2]>>,
    /// Champion id -> every pair over `STRONG_LIFT_OVER_MEDIAN`, best first (the chain pairs
    /// among them). For the card reasons; no rates.
    #[serde(default)]
    pub strong: BTreeMap<i64, Vec<[i64; 2]>>,
    /// Champion id -> the kind of build most of its games use. One word, no counts or rates;
    /// champions without a readable build are left out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub main_build: BTreeMap<i64, Family>,
    /// Champion id -> its builds and the augments measured with them (`builds::read`). Ids only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub builds: BTreeMap<i64, ChampionBuilds>,
    /// Champion id -> its item paths, best lift first (`paths::aramkit_paths`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub paths: BTreeMap<i64, Vec<ItemPath>>,
    /// Champion id -> its 4th items, best lift first (`paths::aramkit_fourth`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fourth: BTreeMap<i64, Vec<FourthItem>>,
    /// Champion id -> its starting sets and whether they follow its first item path (`starts::choose`).
    /// Ids and lifts only.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub starts: BTreeMap<i64, Starts>,
}

/// What a build's items add up to, judged from the items and not from ARAMKit's own build names
/// (its "on_hit" can be AP or AD).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Family {
    Ap,
    Ad,
    Tank,
    Mix,
}

/// A download that stopped part way: what was read so far, to save and resume from, and why.
#[derive(Debug)]
pub struct Stopped {
    pub partial: Option<Box<Digest>>,
    pub error: String,
}

impl Digest {
    pub fn to_json(&self) -> String {
        let pretty = serde_json::to_string_pretty(self).expect("a digest always serializes");
        crate::layout::one_line_lists(&pretty) + "\n"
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
            && !rest.starts_with('.')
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

/// One champion file's verdicts.
#[derive(Debug, Default, PartialEq)]
pub struct Judged {
    /// At most `MAX_PAIRS` over `MIN_LIFT_OVER_MEDIAN`, best first, then each sorted by id.
    pub chains: Vec<[i64; 2]>,
    /// Every pair over `STRONG_LIFT_OVER_MEDIAN`, best first.
    pub strong: Vec<[i64; 2]>,
    /// The family of the champion's most-played build kind; `None` when the file lists no builds.
    pub main_build: Option<Family>,
    /// The champion's builds; `None` when the file lists no builds.
    pub builds: Option<ChampionBuilds>,
    /// The champion's item paths, best lift first; none without an average win rate.
    pub paths: Vec<ItemPath>,
    /// Its 4th items, best lift first; none without an average.
    pub fourth: Vec<FourthItem>,
    /// Its starting sets; `None` when no route gives one.
    pub starts: Option<Starts>,
}

/// The chain pairs of one champion file (`judge`); only the tests read them alone now.
#[cfg(test)]
pub fn synergy_pairs(details_json: &str) -> Result<Vec<[i64; 2]>, String> {
    Ok(judge(details_json, &Items::default())?.chains)
}

/// The pairs in one champion file with `MIN_GAMES` or more ("judged"), measured against the
/// median lift of the judged pairs: those that clear the chain bar and those that clear the lower
/// row-3 bar. A champion with fewer than `MIN_PAIRS_TO_JUDGE` judged pairs gets neither. It also
/// reads the champion's builds (`builds::read`), its main build family, its item paths and 4th
/// items, and its starting sets.
pub fn judge(details_json: &str, items: &Items) -> Result<Judged, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Details {
        #[serde(default)]
        champion: Option<Champion>,
        augments: Augments,
        #[serde(default)]
        augment_combinations: Vec<Pair>,
        #[serde(default)]
        builds: builds::Scopes,
        #[serde(default)]
        items: builds::ItemScopes,
    }
    #[derive(Deserialize)]
    struct Champion {
        #[serde(default)]
        stats: Option<Stats>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Stats {
        #[serde(default)]
        win_rate: Option<f64>,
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
    let archetypes = &d.builds.unfiltered.archetypes;
    let main_build = main_family(
        archetypes.iter().map(|a| (archetype_family(&a.key, a.sets(), items), a.sample_count)).collect(),
    );
    let mut builds = builds::read(archetypes, &d.items.unfiltered, items);
    // Item paths compare each build with the champion's own average, from the same file.
    let (paths, fourth) = match d.champion.and_then(|c| c.stats).and_then(|s| s.win_rate) {
        Some(average) => (
            paths::aramkit_paths(&d.builds.filtered.archetypes, average, items),
            paths::aramkit_fourth(&d.items.filtered, average, items),
        ),
        None => (Vec::new(), Vec::new()),
    };
    let main_keys = builds.as_ref().and_then(|b| b.builds.first()).map(|b| b.keys.as_slice());
    let starts = starts::choose(&d.builds.filtered.archetypes, paths.first(), archetypes, main_keys, items);
    // Augurs from before the starting sets read the main build's starters: give them the first set.
    if let (Some(b), Some(s)) = (builds.as_mut().and_then(|c| c.builds.first_mut()), &starts) {
        b.starters = s.sets[0].items.clone();
    }
    let alone: HashMap<i64, f64> = d.augments.all.iter().map(|a| (a.id, a.win_rate)).collect();
    let mut judged: Vec<([i64; 2], f64)> = Vec::new();
    for p in d.augment_combinations.iter().filter(|p| p.sample_count >= MIN_GAMES) {
        let [a, b] = p.augment_ids[..] else { continue };
        let (Some(wa), Some(wb)) = (alone.get(&a), alone.get(&b)) else { continue };
        let key = [a.min(b), a.max(b)];
        if a != b && !judged.iter().any(|(k, _)| *k == key) {
            judged.push((key, p.win_rate - wa.max(*wb)));
        }
    }
    if judged.len() < MIN_PAIRS_TO_JUDGE {
        return Ok(Judged { main_build, builds, paths, fourth, starts, ..Judged::default() });
    }
    let mut lifts: Vec<f64> = judged.iter().map(|j| j.1).collect();
    lifts.sort_by(f64::total_cmp);
    let n = lifts.len();
    let median = if n % 2 == 1 { lifts[n / 2] } else { (lifts[n / 2 - 1] + lifts[n / 2]) / 2.0 };
    // Best first. The sort is stable, so equal lifts keep their file order, as they did when the
    // chain pairs were filtered before sorting.
    judged.sort_by(|x, y| y.1.total_cmp(&x.1));
    let strong: Vec<[i64; 2]> =
        judged.iter().filter(|(_, lift)| *lift >= median + STRONG_LIFT_OVER_MEDIAN).map(|j| j.0).collect();
    let mut chains: Vec<[i64; 2]> = judged
        .iter()
        .filter(|(_, lift)| *lift >= median + MIN_LIFT_OVER_MEDIAN)
        .map(|j| j.0)
        .take(MAX_PAIRS)
        .collect();
    chains.sort();
    Ok(Judged { chains, strong, main_build, builds, paths, fourth, starts })
}

/// One archetype's family from its items, not its key. `sets` are its profiles: games and item
/// ids. Each item counts for AP or AD (`Items::damage_weight`) as many times as its profile was
/// played. The `tank` key, or items that give neither, make a tank build; one side must reach 1.5
/// times the other to win, else the build is a mix.
pub(crate) fn archetype_family(
    key: &str,
    sets: impl Iterator<Item = (u64, impl Iterator<Item = i64>)>,
    items: &Items,
) -> Family {
    if key == "tank" {
        return Family::Tank;
    }
    let (ap, ad) = weights(sets, items);
    if ap == 0.0 && ad == 0.0 {
        Family::Tank
    } else if ap >= 1.5 * ad {
        Family::Ap
    } else if ad >= 1.5 * ap {
        Family::Ad
    } else {
        Family::Mix
    }
}

/// An archetype's AP and AD weight: each item's `Items::damage_weight` times its profile's games.
pub(crate) fn weights(
    sets: impl Iterator<Item = (u64, impl Iterator<Item = i64>)>,
    items: &Items,
) -> (f64, f64) {
    let (mut ap, mut ad) = (0.0, 0.0);
    for (games, ids) in sets {
        for id in ids {
            let (a, d) = items.damage_weight(id);
            ap += a * games as f64;
            ad += d * games as f64;
        }
    }
    (ap, ad)
}

/// The family with the most games over a champion's archetypes `(family, games)`. A tie goes to
/// the family of the most-played archetype; no archetypes give `None`.
fn main_family(archetypes: Vec<(Family, u64)>) -> Option<Family> {
    let mut by_games = archetypes;
    by_games.sort_by_key(|a| std::cmp::Reverse(a.1)); // stable: equal games keep file order
    let mut totals: Vec<(Family, u64)> = Vec::new();
    for (family, games) in by_games {
        match totals.iter_mut().find(|(f, _)| *f == family) {
            Some(t) => t.1 += games,
            None => totals.push((family, games)),
        }
    }
    // `max_by_key` keeps the last of equal maxima; reverse so the first (the most played) wins.
    totals.into_iter().rev().max_by_key(|t| t.1).map(|t| t.0)
}

/// A renamed field at ARAMKit reads as "none" for every champion (every part but `augments`
/// defaults to empty), and the empty digest would then be saved and reused. So a part that falls
/// under half of `before`'s champions, or to none where it had some, stops the build unsaved. The
/// augments measured with builds are counted one by one, not by champion: a format change can keep
/// every champion's builds and drop most of them (ARAMKit's set of 2026-12-15 kept a fifth).
pub fn check_against(before: &Digest, next: &Digest) -> Result<(), String> {
    let champions = [
        ("strong pairs", before.strong.len(), next.strong.len()),
        ("builds", before.builds.len(), next.builds.len()),
        ("item paths", before.paths.len(), next.paths.len()),
        ("4th items", before.fourth.len(), next.fourth.len()),
        ("starting items", before.starts.len(), next.starts.len()),
    ];
    let entries = [
        ("augments measured with builds", measured_with_builds(before), measured_with_builds(next)),
        (
            "augments measured with build families",
            measured_with_families(before),
            measured_with_families(next),
        ),
    ];
    let low = |(_, was, now): &&(&str, usize, usize)| now * 2 < *was;
    let low: Vec<String> = (champions.iter().filter(low))
        .map(|(what, was, now)| format!("{what} for {now} champions, down from {was}"))
        .chain(entries.iter().filter(low).map(|(what, was, now)| format!("{now} {what}, down from {was}")))
        .collect();
    if low.is_empty() {
        return Ok(());
    }
    Err(format!(
        "ARAMKit {}: {}. Its format may have changed, so the digest isn't saved. If ARAMKit really has \
         this little, delete data/{DIGEST_FILE} and build again to take it",
        next.data_path,
        low.join(", ")
    ))
}

/// Every champion's augments measured with one of its builds, or with two alike (`linked`, `split`).
fn measured_with_builds(d: &Digest) -> usize {
    (d.builds.values()).map(|c| c.split.len() + c.builds.iter().map(|b| b.linked.len()).sum::<usize>()).sum()
}

/// Every champion's augments measured with each of its build families (`links`).
fn measured_with_families(d: &Digest) -> usize {
    d.builds.values().flat_map(|c| c.links.values()).map(Vec::len).sum()
}

/// A champion's starts follow its first item path unless that path's routes give none. Thin data
/// early in a patch falls back for some, so under half of the champions with ARAMKit paths taking
/// theirs from it most likely means the paths and the starts no longer meet (a renamed field, a
/// changed scope), or else that the data set is still thin: the build stops, unsaved.
pub fn check_starts(next: &Digest) -> Result<(), String> {
    let on_path = next.starts.values().filter(|s| s.on_path).count();
    let with_paths = next.paths.len();
    if on_path * 2 >= with_paths {
        return Ok(());
    }
    Err(format!(
        "ARAMKit {}: starting items follow the first item path for {on_path} of {with_paths} champions with \
         paths, under half. Its format may have changed, or the data set is still thin (build again once \
         ARAMKit has more games), so the digest isn't saved",
        next.data_path
    ))
}

/// What a new digest is compared with:
/// - the saved one, when it's complete;
/// - the committed one, when the saved one is partial (a stopped download saves what it read over
///   the complete one);
/// - nothing, when there's no saved digest. Deleting it is how a maintainer takes what ARAMKit has.
pub fn baseline(
    saved: Option<&Digest>,
    committed: impl FnOnce() -> Result<Option<String>, String>,
) -> Result<Option<Digest>, String> {
    match saved {
        None => Ok(None),
        Some(d) if d.complete => Ok(Some(d.clone())),
        Some(_) => {
            let committed = committed().map_err(|e| format!("the committed ARAMKit digest: {e}"))?;
            Ok(committed.map(|s| Digest::from_json(&s)).transpose()?.filter(|d| d.complete))
        }
    }
}

/// The digest for ARAMKit's current data set. A complete `previous` for the same set, rule and Data Dragon version is
/// reused, so only `versions.json` is downloaded (and the files of champions it missed); an incomplete one is
/// resumed. Otherwise every champion file is read, `pause` apart. A champion the set has no file for (a 404) is
/// read as done, keeping what `previous` had for it when that is another complete digest under this rule; over a
/// tenth of them stops the read. When a champion file fails otherwise, what was read so far comes back in
/// `Stopped::partial` so the caller can save it.
pub fn fetch_digest(
    fetch: &dyn Fetch,
    base: &str,
    previous: Option<&Digest>,
    pause: Duration,
    items: &Items,
    ddragon: &str,
) -> Result<Digest, Stopped> {
    let stop = |error: String| Stopped { partial: None, error };
    let versions = fetch
        .get_capped(&format!("{base}/data/versions.json"), VERSIONS_MAX_BYTES)
        .and_then(text)
        .map_err(stop)?;
    let data_path = data_path(&versions).map_err(stop)?;
    let same = previous.filter(|p| p.data_path == data_path && p.rule == RULE && p.ddragon == ddragon);
    if let Some(p) = same.filter(|p| p.complete) {
        return Ok(if p.missing.is_empty() { p.clone() } else { ask_again(fetch, base, p, pause, items) });
    }
    // Another set, or this one judged on another Data Dragon version (a complete digest of this one has returned).
    let older = previous.filter(|p| p.complete && p.rule == RULE);
    let mut digest = same.cloned().unwrap_or(Digest {
        rule: RULE,
        ddragon: ddragon.to_string(),
        data_path: data_path.clone(),
        complete: false,
        done: Vec::new(),
        missing: Vec::new(),
        pairs: BTreeMap::new(),
        strong: BTreeMap::new(),
        main_build: BTreeMap::new(),
        builds: BTreeMap::new(),
        paths: BTreeMap::new(),
        fourth: BTreeMap::new(),
        starts: BTreeMap::new(),
    });
    let rankings = format!("{base}/{data_path}/stats/all/champion-rankings.json");
    let ids = fetch
        .get_capped(&rankings, RANKINGS_MAX_BYTES)
        .and_then(text)
        .and_then(|t| champion_ids(&t))
        .map_err(stop)?;
    let total = ids.len();
    let todo: Vec<i64> = ids.into_iter().filter(|id| !digest.done.contains(id)).collect();
    let mut first = true;
    for id in todo {
        if !first {
            std::thread::sleep(pause);
        }
        first = false;
        match read_champion(fetch, base, &data_path, id, items) {
            Ok(found) => {
                put(&mut digest, id, found);
                digest.done.push(id);
            }
            Err(e) if crate::retry::is_not_found(&e) => {
                // One set back at most: what the last set itself kept for a champion isn't kept again, unless
                // the last digest is this set's own (read again for a new Data Dragon version).
                if let Some(old) = older.filter(|o| o.data_path == data_path || !o.missing.contains(&id)) {
                    carry(&mut digest, old, id);
                }
                digest.missing.push(id);
                digest.done.push(id);
            }
            Err(e) => {
                return Err(Stopped {
                    partial: Some(Box::new(digest)),
                    error: format!("ARAMKit champion {id}: {e}"),
                });
            }
        }
    }
    // More than a tenth not found: ARAMKit is most likely still uploading the set (or moved its files). Nothing
    // is saved, and the error starts with a URL, so the Data workflow tries again the next day.
    if digest.missing.len() * 10 > total {
        return Err(Stopped {
            partial: None,
            error: format!(
                "{}: not found, nor {} more of the set's {total} champion files; ARAMKit may still be uploading \
                 it, so the digest isn't saved",
                champion_url(base, &data_path, digest.missing[0]),
                digest.missing.len() - 1
            ),
        });
    }
    digest.complete = true;
    digest.done.clear();
    Ok(digest)
}

/// `found`'s entries for `id`, as a champion file gives them.
fn put(d: &mut Digest, id: i64, found: Judged) {
    if !found.chains.is_empty() {
        d.pairs.insert(id, found.chains);
    }
    if !found.strong.is_empty() {
        d.strong.insert(id, found.strong);
    }
    if let Some(family) = found.main_build {
        d.main_build.insert(id, family);
    }
    if let Some(builds) = found.builds {
        d.builds.insert(id, builds);
    }
    if !found.paths.is_empty() {
        d.paths.insert(id, found.paths);
    }
    if !found.fourth.is_empty() {
        d.fourth.insert(id, found.fourth);
    }
    if let Some(s) = found.starts {
        d.starts.insert(id, s);
    }
}

/// Every entry for `id`.
fn drop_champion(d: &mut Digest, id: i64) {
    d.pairs.remove(&id);
    d.strong.remove(&id);
    d.main_build.remove(&id);
    d.builds.remove(&id);
    d.paths.remove(&id);
    d.fourth.remove(&id);
    d.starts.remove(&id);
}

/// `from`'s entries for `id`, kept while this set has no file for it.
fn carry(to: &mut Digest, from: &Digest, id: i64) {
    if let Some(v) = from.pairs.get(&id) {
        to.pairs.insert(id, v.clone());
    }
    if let Some(v) = from.strong.get(&id) {
        to.strong.insert(id, v.clone());
    }
    if let Some(v) = from.main_build.get(&id) {
        to.main_build.insert(id, *v);
    }
    if let Some(v) = from.builds.get(&id) {
        to.builds.insert(id, v.clone());
    }
    if let Some(v) = from.paths.get(&id) {
        to.paths.insert(id, v.clone());
    }
    if let Some(v) = from.fourth.get(&id) {
        to.fourth.insert(id, v.clone());
    }
    if let Some(v) = from.starts.get(&id) {
        to.starts.insert(id, v.clone());
    }
}

/// A complete digest of this set, with its missing champions asked for again, one a second: one that reads now
/// takes its own entries. Any other answer keeps it missing with what it has (said in one line), so a re-ask
/// never stops a build: the digest was published as it is.
fn ask_again(fetch: &dyn Fetch, base: &str, d: &Digest, pause: Duration, items: &Items) -> Digest {
    let mut out = d.clone();
    for (i, id) in d.missing.iter().enumerate() {
        if i > 0 {
            std::thread::sleep(pause);
        }
        match read_champion(fetch, base, &d.data_path, *id, items) {
            Ok(found) => {
                drop_champion(&mut out, *id);
                put(&mut out, *id, found);
                out.missing.retain(|m| m != id);
            }
            Err(e) if crate::retry::is_not_found(&e) => {}
            Err(e) => println!("ARAMKit champion {id} asked again: {e}; it stays missing"),
        }
    }
    out
}

/// The missing champions' kept entries cut to augments `known` has: the last set may name an augment this
/// patch removed. A pair stays when both of its augments are known.
pub fn trim_missing(d: &mut Digest, known: &dyn Fn(i64) -> bool) {
    let pair = |p: &[i64; 2]| known(p[0]) && known(p[1]);
    for id in d.missing.clone() {
        if let Some(v) = d.pairs.get_mut(&id) {
            v.retain(pair);
        }
        if let Some(v) = d.strong.get_mut(&id) {
            v.retain(pair);
        }
        if let Some(b) = d.builds.get_mut(&id) {
            b.split.retain(|a| known(*a));
            b.links.values_mut().for_each(|v| v.retain(|a| known(*a)));
            b.builds.iter_mut().for_each(|x| x.linked.retain(|a| known(*a)));
        }
    }
}

fn read_champion(
    fetch: &dyn Fetch,
    base: &str,
    data_path: &str,
    id: i64,
    items: &Items,
) -> Result<Judged, String> {
    let bytes = fetch.get_capped(&champion_url(base, data_path, id), MAX_FILE as u64)?;
    judge(&text(bytes)?, items)
}

#[cfg(test)]
mod tests {
    use augur_core::styles::StartSet;
    /// True when every number in the value is a whole number (no leaked rate).
    fn whole(v: &serde_json::Value) -> bool {
        match v {
            serde_json::Value::Number(n) => n.is_i64(),
            serde_json::Value::Array(a) => a.iter().all(whole),
            serde_json::Value::Object(o) => o.values().all(whole),
            _ => true,
        }
    }

    use super::*;
    use std::cell::RefCell;

    const VERSIONS: &str = r#"{"latest": "16.23", "versions": [
      {"version": "16.23", "dataPath": "data/16.23-20261202-0210df8b018f", "dataDate": "2026-12-02"},
      {"version": "16.22", "dataPath": "data/16.22-20261115-1574a0cb06d7"}]}"#;
    const RANKINGS: &str = r#"{"rows": [{"id": 22, "tier": "S"}, {"id": 1, "tier": "A"}]}"#;
    // Ashe alone: Archmage (2087) 55%, Infinite Recursion (1388) 50%, Shrink Engine (1420) 54%,
    // 3001 and 3002 50%. Judged lifts: 25.7, 0.5, 5, 6, 6 points (1388+1420 has too few games and
    // 9999 no single result); the median of the five is 6, so a pair needs 9.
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
    // Cut down from Jinx's 16.23 file (Data: aramkit.com): her average, two crit profiles of
    // the filtered scope, a lethality profile only the unfiltered scope lists, and slot 4.
    const JINX: &str = r#"{"champion": {"id": 222, "stats": {"sampleCount": 5601920, "winRate": 0.474}},
      "augments": {"all": []},
      "builds": {
        "filtered": {"archetypes": [{"key": "crit", "sampleCount": 3193642, "profiles": [
          {"sampleCount": 387096, "winRate": 0.508, "itemSet": [{"id": 3031}, {"id": 3032}, {"id": 3085}],
           "routes": [{"sampleCount": 241582, "purchaseOrder": [{"id": 3032}, {"id": 3085}, {"id": 3031}]},
                      {"sampleCount": 109102, "purchaseOrder": [{"id": 3032}, {"id": 3031}, {"id": 3085}]}]},
          {"sampleCount": 931213, "winRate": 0.4984, "itemSet": [{"id": 3031}, {"id": 3085}, {"id": 6676}],
           "routes": [{"sampleCount": 578009, "purchaseOrder": [{"id": 6676}, {"id": 3085}, {"id": 3031}]}]}]}]},
        "unfiltered": {"archetypes": [{"key": "lethality", "sampleCount": 118341, "profiles": [
          {"sampleCount": 47973, "winRate": 0.4131, "itemSet": [{"id": 3036}, {"id": 6676}, {"id": 6672}]}]}]}},
      "items": {"filtered": {"slots": {"4": [
          {"id": 3031, "sampleCount": 1049020, "pickRate": 0.2232, "winRate": 0.4932},
          {"id": 3036, "sampleCount": 916642, "pickRate": 0.1951, "winRate": 0.4829},
          {"id": 3008, "sampleCount": 300000, "pickRate": 0.1, "winRate": 0.518}]}}}}"#;

    fn item(id: i64, stats: &str) -> String {
        format!(
            r#""{id}": {{"name": "Item {id}", "maps": {{"12": true}}, "gold": {{"purchasable": true}}, "stats": {{{stats}}}}}"#
        )
    }

    /// Items on the Abyss: AP (3089, 4645, 3157, 3115), AD (3031, 6672), both (3124), neither (3047).
    fn items() -> Items {
        let ap = r#""FlatMagicDamageMod": 90"#;
        let ad = r#""FlatPhysicalDamageMod": 60"#;
        let both = format!("{ad}, {ap}");
        let list = [
            item(3089, ap),
            item(4645, ap),
            item(3157, ap),
            item(3115, ap),
            item(3031, ad),
            item(6672, ad),
            item(3124, &both),
            item(3047, r#""FlatArmorMod": 30"#),
        ];
        Items::parse(&format!(r#"{{"data": {{{}}}}}"#, list.join(","))).unwrap()
    }

    /// A champion file with no pairs and these builds: (key, games, item ids), one profile each.
    fn builds(archetypes: &[(&str, u64, &[i64])]) -> String {
        let list: Vec<String> = archetypes
            .iter()
            .map(|(key, games, ids)| {
                let set: Vec<String> = ids.iter().map(|i| format!(r#"{{"id": {i}}}"#)).collect();
                format!(
                    r#"{{"key": "{key}", "sampleCount": {games}, "winRate": 0.5,
                         "profiles": [{{"sampleCount": {games}, "itemSet": [{}]}}]}}"#,
                    set.join(",")
                )
            })
            .collect();
        format!(
            r#"{{"augments": {{"all": []}}, "builds": {{"unfiltered": {{"sampleCount": 99999,
                 "archetypes": [{}]}}}}}}"#,
            list.join(",")
        )
    }

    fn main_build(archetypes: &[(&str, u64, &[i64])]) -> Option<Family> {
        judge(&builds(archetypes), &items()).unwrap().main_build
    }

    struct Fake {
        bodies: HashMap<String, String>,
        /// URLs that answer ureq's 404 (`retry::is_not_found` reads it); other unknown URLs fail otherwise.
        gone: Vec<String>,
        asked: RefCell<Vec<String>>,
        caps: RefCell<Vec<(String, u64)>>,
    }

    impl Fetch for Fake {
        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.caps.borrow_mut().push((url.to_string(), max));
            self.get(url)
        }

        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.to_string());
            if self.gone.iter().any(|g| g == url) {
                return Err(format!("{url}: http status: 404"));
            }
            self.bodies
                .get(url)
                .map(|b| b.as_bytes().to_vec())
                .ok_or_else(|| format!("{url}: io: connection reset"))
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
            gone: vec![],
            asked: RefCell::new(vec![]),
            caps: RefCell::new(vec![]),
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
        assert_eq!(synergy_pairs(&four).unwrap(), Vec::<[i64; 2]>::new(), "3 judged pairs");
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
    fn a_pair_listed_twice_counts_once() {
        // Listed again the other way round with a far better rate: the first listing is the one judged.
        let twice = ASHE.replace(
            r#"{"rank": 7,"#,
            r#"{"rank": 8, "augmentIds": [3001, 2087], "sampleCount": 5000, "winRate": 0.85}, {"rank": 7,"#,
        );
        assert_eq!(synergy_pairs(&twice).unwrap(), vec![[1388, 2087]]);
    }

    #[test]
    fn reads_the_latest_data_set_and_refuses_odd_paths() {
        assert_eq!(data_path(VERSIONS).unwrap(), "data/16.23-20261202-0210df8b018f");
        for bad in ["../x", "data/../x", "data/a/b", "https://x/y", "data/", "data/.", "data/.x"] {
            let v = VERSIONS.replace("data/16.23-20261202-0210df8b018f", bad);
            assert!(data_path(&v).unwrap_err().contains("unsafe path"), "{bad:?}");
        }
        assert_eq!(champion_ids(RANKINGS).unwrap(), vec![22, 1]);
    }

    #[test]
    fn downloads_a_new_data_set_and_reuses_a_known_one() {
        let f = fake();
        let d = fetch_digest(&f, "B", None, Duration::ZERO, &items(), "16.23.1").unwrap();
        assert_eq!(d.data_path, "data/16.23-20261202-0210df8b018f");
        assert_eq!(d.pairs, BTreeMap::from([(22, vec![[1388, 2087]])]), "Annie has no pair");
        assert_eq!(
            d.strong,
            BTreeMap::from([(22, vec![[1388, 2087]])]),
            "the median is 6 points: only 25.7 clears 7.5"
        );
        assert_eq!(f.asked.borrow().len(), 4);
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        let want = vec![
            ("B/data/versions.json".to_string(), VERSIONS_MAX_BYTES),
            (format!("{p}/champion-rankings.json"), RANKINGS_MAX_BYTES),
            (format!("{p}/champion-details/22.json"), MAX_FILE as u64),
            (format!("{p}/champion-details/1.json"), MAX_FILE as u64),
        ];
        assert_eq!(*f.caps.borrow(), want, "each file is asked with its own cap");
        assert_eq!((VERSIONS_MAX_BYTES, RANKINGS_MAX_BYTES, MAX_FILE), (64 * 1024, 4 << 20, 2 << 20));
        let again = fake();
        assert_eq!(fetch_digest(&again, "B", Some(&d), Duration::ZERO, &items(), "16.23.1").unwrap(), d);
        assert_eq!(*again.asked.borrow(), vec!["B/data/versions.json"], "same data set: one small file");
        assert_eq!(Digest::from_json(&d.to_json()).unwrap(), d);
        let old_rule = Digest { rule: RULE - 1, ..d.clone() };
        let third = fake();
        assert_eq!(
            fetch_digest(&third, "B", Some(&old_rule), Duration::ZERO, &items(), "16.23.1").unwrap(),
            d
        );
        assert_eq!(third.asked.borrow().len(), 4, "an older rule reads everything again");
        let old_set = Digest { data_path: "data/16.22-20261115-1574a0cb06d7".into(), ..d.clone() };
        let fourth = fake();
        assert_eq!(
            fetch_digest(&fourth, "B", Some(&old_set), Duration::ZERO, &items(), "16.23.1").unwrap(),
            d
        );
        assert_eq!(fourth.asked.borrow().len(), 4, "a new data set reads everything again");
    }

    #[test]
    fn row_three_keeps_every_pair_over_the_lower_bar_best_first() {
        // Seven judged pairs with lifts 0, 1, 2, 2, 4, 6 and 10 points: the median is 2, so a
        // chain needs 5 and a row-3 pair 3.5.
        let lifts = [0.00, 0.01, 0.02, 0.02, 0.04, 0.06, 0.10];
        let singles: Vec<String> = (0..7)
            .flat_map(|i| [101 + i, 201 + i])
            .map(|id| format!(r#"{{"id": {id}, "winRate": 0.5}}"#))
            .collect();
        let combos: Vec<String> = lifts
            .iter()
            .enumerate()
            .map(|(i, l)| {
                format!(
                    r#"{{"augmentIds": [{}, {}], "sampleCount": 5000, "winRate": {}}}"#,
                    101 + i,
                    201 + i,
                    0.5 + l
                )
            })
            .collect();
        let json = format!(
            r#"{{"augments": {{"all": [{}]}}, "augmentCombinations": [{}]}}"#,
            singles.join(","),
            combos.join(",")
        );
        let j = judge(&json, &items()).unwrap();
        assert_eq!(j.chains, vec![[106, 206], [107, 207]], "3 points over the median, sorted by id");
        assert_eq!(
            j.strong,
            vec![[107, 207], [106, 206], [105, 205]],
            "1.5 points over the median, best first"
        );
        assert_eq!(synergy_pairs(&json).unwrap(), j.chains);
        assert_eq!(judge(ANNIE, &items()).unwrap(), Judged::default(), "too few judged pairs");
    }

    #[test]
    fn a_stopped_download_hands_back_what_it_read_and_resumes_from_it() {
        let mut f = fake();
        f.bodies.retain(|u, _| !u.ends_with("/1.json"));
        let stopped = fetch_digest(&f, "B", None, Duration::ZERO, &items(), "16.23.1").unwrap_err();
        assert!(
            stopped.error.contains("ARAMKit champion 1")
                && stopped.error.contains("1.json: io: connection reset")
        );
        let partial = stopped.partial.unwrap();
        assert_eq!((partial.complete, partial.done.clone()), (false, vec![22]));
        let partial = Digest::from_json(&partial.to_json()).unwrap(); // saved and read back
        let resume = fake();
        let d = fetch_digest(&resume, "B", Some(&partial), Duration::ZERO, &items(), "16.23.1").unwrap();
        assert!(resume.asked.borrow().last().unwrap().ends_with("/1.json"));
        assert_eq!(resume.asked.borrow().len(), 3, "versions, rankings and the one missing champion");
        assert_eq!((d.complete, d.done.len()), (true, 0));
        assert_eq!(d.pairs, BTreeMap::from([(22, vec![[1388, 2087]])]));
        let none = Fake {
            bodies: HashMap::new(),
            gone: vec![],
            asked: RefCell::new(vec![]),
            caps: RefCell::new(vec![]),
        };
        assert!(
            fetch_digest(&none, "B", None, Duration::ZERO, &items(), "16.23.1")
                .unwrap_err()
                .partial
                .is_none()
        );
    }

    #[test]
    fn the_most_played_family_is_the_main_build() {
        let main = main_build(&[("crit", 4000, &[3031, 6672]), ("ap", 6000, &[3089, 4645, 3157])]);
        assert_eq!(main, Some(Family::Ap));
        let main =
            main_build(&[("ap", 3000, &[3089]), ("crit", 5000, &[3031]), ("lethality", 4000, &[6672])]);
        assert_eq!(main, Some(Family::Ad), "two AD builds add up to more than the one AP build");
    }

    #[test]
    fn a_build_is_judged_by_its_items_and_not_its_key() {
        // Nashor's Tooth (AP), Guinsoo's (half each) and Kraken (AD): 1.5 AP to 1.5 AD.
        assert_eq!(main_build(&[("on_hit", 100, &[3115, 3124, 6672])]), Some(Family::Mix));
        // Dropping the Kraken makes it 1.5 AP to 0.5 AD: three times, so AP.
        assert_eq!(main_build(&[("on_hit", 100, &[3115, 3124])]), Some(Family::Ap));
        // Exactly 1.5 times counts: 3 AD to 2 AP is AD, 2 to 2 is a mix.
        assert_eq!(main_build(&[("x", 100, &[3031, 3031, 3031, 3089, 3089])]), Some(Family::Ad));
        assert_eq!(main_build(&[("x", 100, &[3031, 3031, 3089, 3089])]), Some(Family::Mix));
    }

    #[test]
    fn a_tank_key_or_no_damage_items_is_a_tank_build() {
        assert_eq!(main_build(&[("tank", 100, &[3089, 4645])]), Some(Family::Tank));
        assert_eq!(main_build(&[("bruiser", 100, &[3047, 9999])]), Some(Family::Tank));
    }

    #[test]
    fn mode_copies_count_as_their_base_item() {
        assert_eq!(main_build(&[("crit", 100, &[223031, 226672])]), Some(Family::Ad));
    }

    #[test]
    fn a_profile_counts_by_its_games() {
        let json = r#"{"augments": {"all": []}, "builds": {"unfiltered": {"archetypes": [
          {"key": "x", "sampleCount": 110, "winRate": 0.5, "profiles": [
            {"sampleCount": 10, "itemSet": [{"id": 3031}]},
            {"sampleCount": 100, "itemSet": [{"id": 3089}]}]}]}}}"#;
        assert_eq!(judge(json, &items()).unwrap().main_build, Some(Family::Ap));
    }

    #[test]
    fn a_tie_goes_to_the_most_played_archetype() {
        // AP and AD both total 5000 games; the biggest single archetype is AP.
        let main = main_build(&[
            ("ap", 3000, &[3089]),
            ("crit", 2500, &[3031]),
            ("lethality", 2500, &[6672]),
            ("ap2", 2000, &[4645]),
        ]);
        assert_eq!(main, Some(Family::Ap));
    }

    #[test]
    fn a_file_without_builds_has_no_main_build_and_the_same_pairs() {
        assert_eq!(judge(ANNIE, &items()).unwrap().main_build, None);
        assert_eq!(main_build(&[]), None, "an empty list of archetypes");
        let with = ASHE.replacen(
            r#""augments""#,
            r#""builds": {"unfiltered": {"archetypes": [{"key": "ap", "sampleCount": 5, "winRate": 0.5,
               "profiles": [{"sampleCount": 5, "itemSet": [{"id": 3089}]}]}]}}, "augments""#,
            1,
        );
        let (a, b) = (judge(ASHE, &items()).unwrap(), judge(&with, &items()).unwrap());
        assert_eq!((&a.chains, &a.strong), (&b.chains, &b.strong));
        assert_eq!((a.main_build, b.main_build), (None, Some(Family::Ap)));
    }

    #[test]
    fn the_digest_keeps_each_champions_builds_as_ids_only() {
        let mut f = fake();
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        let kayle = include_str!("../testdata/aramkit-kayle.json");
        f.bodies.insert(format!("{p}/champion-details/1.json"), kayle.to_string());
        let d =
            fetch_digest(&f, "B", None, Duration::ZERO, &crate::builds::tests::items(), "16.23.1").unwrap();
        assert_eq!(d.builds[&1].builds[0].items, vec![3115, 2510, 3124]);
        assert_eq!(d.main_build[&1], Family::Mix, "the main build word still reads a mix as a mix");
        assert!(!d.builds.contains_key(&22), "a file without builds has none");
        // Every number kept is a whole number: ids, the rule and nothing measured.
        let json = d.to_json();
        assert!(whole(&serde_json::from_str(&json).unwrap()) && !json.contains("sample"), "{json}");
        assert_eq!(Digest::from_json(&json).unwrap(), d);
        let before = Digest::from_json(r#"{"rule": 4, "data_path": "data/x", "pairs": {}}"#).unwrap();
        assert!(before.builds.is_empty() && !before.to_json().contains("builds"));
    }

    #[test]
    fn the_digest_keeps_each_builds_starting_items_as_ids_only() {
        let mut f = fake();
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        let file = r#"{"augments": {"all": []}, "builds": {"unfiltered": {"archetypes": [
          {"key": "ap", "sampleCount": 9000, "profiles": [{"sampleCount": 9000, "itemSet": [{"id": 3089}],
            "routes": [{"sampleCount": 9000, "purchaseOrder": [{"id": 3089}], "starters": [
              {"rank": 1, "sampleCount": 4000, "pickRate": 0.44, "winRate": 0.51,
               "items": [{"id": 2003}, {"id": 2003}, {"id": 1055}]}]}]}]}]}}}"#;
        f.bodies.insert(format!("{p}/champion-details/1.json"), file.to_string());
        let d =
            fetch_digest(&f, "B", None, Duration::ZERO, &crate::builds::tests::items(), "16.23.1").unwrap();
        assert_eq!(d.builds[&1].builds[0].starters, vec![2003, 2003, 1055]);
        // No path here, so the main build's routes give the start; its route has no win rate: no lift.
        assert_eq!(
            d.starts[&1],
            Starts { on_path: false, sets: vec![StartSet { items: vec![2003, 2003, 1055], lift: 0 }] }
        );
        let json = d.to_json();
        assert!(json.contains(r#""starters": [2003, 2003, 1055]"#), "{json}");
        assert!(!json.contains("sample") && !json.contains("0.4"), "no counts or rates: {json}");
        assert_eq!(Digest::from_json(&json).unwrap(), d);
    }

    #[test]
    fn the_digest_keeps_each_champions_paths_and_fourth_items_with_their_lifts() {
        let file = JINX;
        let mut f = fake();
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        f.bodies.insert(format!("{p}/champion-details/1.json"), file.to_string());
        let d =
            fetch_digest(&f, "B", None, Duration::ZERO, &crate::paths::tests::items(), "16.23.1").unwrap();
        let path = |items, lift| ItemPath { items, lift };
        assert_eq!(
            d.paths[&1],
            vec![path([3032, 3085, 3031], 34), path([6676, 3085, 3031], 24)],
            "the filtered scope, in each set's most-played order"
        );
        assert_eq!(d.fourth[&1], vec![FourthItem { id: 3031, lift: 19 }, FourthItem { id: 3036, lift: 9 }]);
        assert!(!d.paths.contains_key(&22) && !d.fourth.contains_key(&22), "no average, no paths");
        let json = d.to_json();
        assert!(json.contains("[3032, 3085, 3031, 34]") && json.contains("[3036, 9]"), "{json}");
        assert!(
            whole(&serde_json::from_str(&json).unwrap()) && !json.contains("sample"),
            "no counts and no rates but lifts: {json}"
        );
        assert_eq!(Digest::from_json(&json).unwrap(), d);
        assert_eq!(
            RULE, 9,
            "digests from before transformed items counted as the one you buy are read again"
        );
    }

    #[test]
    fn a_champion_file_without_an_average_win_rate_gives_no_paths_and_still_reads() {
        for stats in [r#""stats": {}"#, r#""stats": {"winRate": null}"#] {
            let file =
                ASHE.replace(r#""champion": {"id": 22}"#, &format!(r#""champion": {{"id": 22, {stats}}}"#));
            assert_ne!(file, ASHE, "the fixture changed");
            let judged = judge(&file, &crate::paths::tests::items()).unwrap();
            assert!(judged.paths.is_empty() && judged.fourth.is_empty(), "{stats}");
        }
        let null = ASHE.replace(r#""champion": {"id": 22}"#, r#""champion": null"#);
        assert_ne!(null, ASHE, "the fixture changed");
        let judged = judge(&null, &crate::paths::tests::items()).unwrap();
        assert!(judged.paths.is_empty() && judged.fourth.is_empty() && !judged.chains.is_empty());
        // Jinx has builds and slot 4, so only the missing average keeps her paths away.
        let mut jinx: serde_json::Value = serde_json::from_str(JINX).unwrap();
        jinx["champion"] = serde_json::Value::Null;
        let judged = judge(&jinx.to_string(), &crate::paths::tests::items()).unwrap();
        assert!(judged.paths.is_empty() && judged.fourth.is_empty() && judged.builds.is_some());
    }

    #[test]
    fn judged_pairs_and_item_paths_come_back_together() {
        // Jinx's builds and slot 4 with Ashe's five judged pairs: judge takes its full return.
        let mut file: serde_json::Value = serde_json::from_str(JINX).unwrap();
        let ashe: serde_json::Value = serde_json::from_str(ASHE).unwrap();
        file["augments"] = ashe["augments"].clone();
        file["augmentCombinations"] = ashe["augmentCombinations"].clone();
        let items = crate::paths::tests::items();
        let both = judge(&file.to_string(), &items).unwrap();
        let (pairs, paths) = (judge(ASHE, &items).unwrap(), judge(JINX, &items).unwrap());
        assert!(!pairs.chains.is_empty() && !pairs.strong.is_empty(), "Ashe alone has her pairs");
        assert!(
            !paths.paths.is_empty() && !paths.fourth.is_empty() && paths.builds.is_some(),
            "Jinx alone has her paths, 4th items and builds"
        );
        assert_eq!((&both.chains, &both.strong), (&pairs.chains, &pairs.strong));
        assert_eq!((&both.paths, &both.fourth), (&paths.paths, &paths.fourth));
        assert_eq!((&both.builds, &both.main_build), (&paths.builds, &paths.main_build));
    }

    #[test]
    fn the_digest_keeps_one_word_per_champion() {
        let mut f = fake();
        let p = "B/data/16.23-20261202-0210df8b018f/stats/all";
        f.bodies.insert(format!("{p}/champion-details/1.json"), builds(&[("ap", 10, &[3089])]));
        let d = fetch_digest(&f, "B", None, Duration::ZERO, &items(), "16.23.1").unwrap();
        assert_eq!(d.main_build, BTreeMap::from([(1, Family::Ap)]));
        assert!(d.to_json().contains(r#""main_build": {"#) && d.to_json().contains(r#""1": "ap""#));
        assert_eq!(Digest::from_json(&d.to_json()).unwrap(), d);
        let old = r#"{"rule": 3, "data_path": "data/x", "pairs": {}}"#;
        let loaded = Digest::from_json(old).unwrap();
        assert!(loaded.main_build.is_empty());
        assert!(!loaded.to_json().contains("main_build"), "an empty map is left out");
        // A digest from the rule before this one is read again, and gains the field.
        let stale = Digest { rule: RULE - 1, main_build: BTreeMap::new(), ..d.clone() };
        assert_eq!(fetch_digest(&f, "B", Some(&stale), Duration::ZERO, &items(), "16.23.1").unwrap(), d);
    }

    #[test]
    fn a_champion_s_starts_follow_its_first_path_and_its_main_build_takes_the_first_set() {
        // Jinx-like: one crit profile in the filtered scope (the path) whose route starts Long Sword +
        // B. F. Sword most and Doran's Blade better; the unfiltered main build starts Lost Chapter most.
        let starters = |sets: &[(u64, f64, &[i64])]| {
            let list: Vec<String> = (sets.iter())
                .map(|(n, w, ids)| {
                    let ids: Vec<String> = ids.iter().map(|i| format!(r#"{{"id": {i}}}"#)).collect();
                    format!(r#"{{"sampleCount": {n}, "winRate": {w}, "items": [{}]}}"#, ids.join(","))
                })
                .collect();
            list.join(",")
        };
        let profile = |starts: &str| {
            format!(
                r#"{{"sampleCount": 50000, "winRate": 0.52, "itemSet": [{{"id": 3031}}, {{"id": 3032}}, {{"id": 3036}}],
                    "routes": [{{"sampleCount": 50000, "winRate": 0.52,
                    "purchaseOrder": [{{"id": 3032}}, {{"id": 3031}}, {{"id": 3036}}], "starters": [{starts}]}}]}}"#
            )
        };
        let path = profile(&starters(&[(20_000, 0.52, &[1036, 1038]), (5_000, 0.55, &[1055])]));
        let main = profile(&starters(&[(30_000, 0.5, &[3802])]));
        let file = format!(
            r#"{{"champion": {{"stats": {{"winRate": 0.5}}}}, "augments": {{"all": []}},
                 "builds": {{"filtered": {{"archetypes": [{{"key": "crit", "sampleCount": 50000, "profiles": [{path}]}}]}},
                            "unfiltered": {{"archetypes": [{{"key": "crit", "sampleCount": 50000, "profiles": [{main}]}}]}}}}}}"#
        );
        let j = judge(&file, &crate::builds::tests::items()).unwrap();
        let s = j.starts.unwrap();
        // 5,000 x 0.03 / 6,000 = 0.025.
        assert_eq!(
            (s.on_path, s.sets),
            (
                true,
                vec![StartSet { items: vec![1036, 1038], lift: 0 }, StartSet { items: vec![1055], lift: 25 }]
            )
        );
        assert_eq!(
            j.builds.unwrap().builds[0].starters,
            vec![1036, 1038],
            "installed Augurs read the first set"
        );
    }

    #[test]
    fn under_half_the_champions_with_paths_on_their_path_stops_the_build() {
        let mut d = sized(4);
        let on = |on_path: bool| Starts { on_path, sets: vec![StartSet { items: vec![1055], lift: 0 }] };
        d.starts = BTreeMap::from([(1, on(true)), (2, on(true)), (3, on(false))]);
        assert_eq!(check_starts(&d), Ok(()), "2 of 4");
        d.starts.insert(2, on(false));
        let err = check_starts(&d).unwrap_err();
        assert!(err.contains("follow the first item path for 1 of 4 champions"), "{err}");
        assert!(err.contains("the data set is still thin"), "{err}");
        assert_eq!(check_starts(&Digest::default()), Ok(()), "no paths, nothing to follow");
    }

    /// A complete digest with `n` champions in each part.
    fn sized(n: i64) -> Digest {
        let ids = 1..=n;
        Digest {
            rule: RULE,
            data_path: "data/x".into(),
            complete: true,
            strong: ids.clone().map(|i| (i, vec![[1, 2]])).collect(),
            builds: ids.clone().map(|i| (i, ChampionBuilds::default())).collect(),
            paths: ids.clone().map(|i| (i, Vec::new())).collect(),
            fourth: ids.clone().map(|i| (i, Vec::new())).collect(),
            starts: ids.map(|i| (i, Starts { on_path: true, sets: Vec::new() })).collect(),
            ..Digest::default()
        }
    }

    #[test]
    fn a_digest_with_under_half_of_any_part_is_refused_and_says_which() {
        let before = sized(10);
        assert_eq!(check_against(&before, &sized(5)), Ok(()), "half is still taken");
        let mut thin = sized(10);
        thin.strong = sized(4).strong;
        thin.fourth.clear();
        thin.starts.clear();
        let err = check_against(&before, &thin).unwrap_err();
        assert!(err.contains("strong pairs for 4 champions, down from 10"), "{err}");
        assert!(err.contains("4th items for 0 champions, down from 10"), "{err}");
        assert!(err.contains("starting items for 0 champions, down from 10"), "{err}");
        assert!(!err.contains("builds") && !err.contains("item paths"), "{err}");
        assert!(err.contains("isn't saved") && err.contains("delete data/sources/aramkit.json"), "{err}");
        assert_eq!(check_against(&sized(1), &sized(0)).map_err(|e| e.contains("down from 1")), Err(true));
        assert_eq!(check_against(&Digest::default(), &sized(0)), Ok(()), "nothing to compare with");
    }

    /// `sized(2)` with champion 1's one build holding `linked` augments measured with it and `split`
    /// with two builds alike, and `links` measured with its build family.
    fn measured(linked: i64, split: i64, links: i64) -> Digest {
        use augur_core::styles::Family as Kind;
        let mut d = sized(2);
        let build = builds::Build {
            family: Kind::Ad,
            keys: vec![],
            items: vec![3031],
            next: vec![],
            sets: vec![],
            linked: (1..=linked).collect(),
            starters: vec![],
        };
        let c = ChampionBuilds {
            builds: vec![build],
            split: (100..100 + split).collect(),
            links: BTreeMap::from([(Kind::Ad, (1..=links).collect())]),
        };
        d.builds.insert(1, c);
        d
    }

    #[test]
    fn a_digest_that_keeps_its_champions_but_loses_most_augments_measured_with_builds_is_refused() {
        // ARAMKit's set of 2026-12-15 kept every champion's builds and cut the augments measured with
        // them to a fifth (361 to 74, and 637 to 126): the champion counts alone couldn't see it.
        let before = measured(8, 2, 20);
        assert_eq!(check_against(&before, &measured(4, 1, 10)), Ok(()), "half is still taken");
        let err = check_against(&before, &measured(3, 1, 20)).unwrap_err();
        assert!(err.contains("4 augments measured with builds, down from 10"), "{err}");
        assert!(!err.contains("build families"), "{err}");
        // The split one counts with the linked ones: 4 + 1 is half of 10, 4 alone isn't.
        assert_eq!(check_against(&before, &measured(4, 1, 20)), Ok(()));
        assert_eq!(
            check_against(&before, &measured(4, 0, 20)).map_err(|e| e.contains("4 augments")),
            Err(true)
        );
        let err = check_against(&before, &measured(8, 2, 9)).unwrap_err();
        assert!(err.contains("9 augments measured with build families, down from 20"), "{err}");
        assert!(!err.contains("measured with builds,"), "{err}");
        assert!(err.contains("isn't saved") && err.contains("delete data/sources/aramkit.json"), "{err}");
        // Every champion still there: no champion count is named.
        assert!(!err.contains("champions"), "{err}");
    }

    #[test]
    fn the_baseline_is_the_saved_digest_when_complete_the_committed_one_after_a_stop_and_none_when_deleted() {
        let never = || -> Result<Option<String>, String> { panic!("git isn't asked") };
        let saved = sized(3);
        assert_eq!(baseline(Some(&saved), never).unwrap(), Some(saved.clone()));
        // Deleting the saved digest is the way to take what ARAMKit has (check_against's error says so).
        assert_eq!(baseline(None, never).unwrap(), None);
        let partial = Digest { complete: false, ..saved };
        let committed = sized(7).to_json();
        assert_eq!(baseline(Some(&partial), || Ok(Some(committed.clone()))).unwrap(), Some(sized(7)));
        assert_eq!(baseline(Some(&partial), || Ok(None)).unwrap(), None);
        let half = Digest { complete: false, ..sized(2) }.to_json();
        assert_eq!(
            baseline(Some(&partial), || Ok(Some(half))).unwrap(),
            None,
            "a committed partial isn't one"
        );
        let err = baseline(Some(&partial), || Err("git: no repo".into())).unwrap_err();
        assert!(err.contains("git: no repo"), "{err}");
    }

    #[test]
    fn the_rule_number_goes_with_the_rule_constants() {
        // Raise RULE when any of these changes, so saved digests are read again; then update both.
        assert_eq!(RULE, 9);
        assert_eq!(
            (MIN_GAMES, MIN_LIFT_OVER_MEDIAN, STRONG_LIFT_OVER_MEDIAN, MIN_PAIRS_TO_JUDGE, MAX_PAIRS),
            (2000, 0.03, 0.015, 5, 3)
        );
        assert_eq!(
            (
                builds::MIN_SHARE,
                builds::MIN_GAMES,
                builds::CHOICE_SHARE,
                builds::MIN_LIFT,
                builds::MIN_LINK_GAMES
            ),
            (0.15, 20_000, 0.05, 2.0, 1000)
        );
        assert_eq!((builds::LINK_LEAD, builds::MAX_NEXT, builds::MAX_SETS), (1.5, 3, 5));
        assert_eq!(
            (
                starts::MIN_START_GAMES,
                starts::MIN_BEST_SHARE,
                starts::MIN_BEST_GAIN,
                starts::SHRINK_GAMES,
                starts::MAX_START_ITEMS
            ),
            (1_000, 0.05, 0.005, 1000.0, 4)
        );
        assert_eq!(
            (
                paths::MIN_PATH_GAMES,
                paths::MIN_FOURTH_GAMES,
                paths::MIN_FOURTH_SHARE,
                paths::MAX_PATHS,
                paths::MAX_FOURTH
            ),
            (1_000, 1_000, 0.02, 10, 8)
        );
    }

    #[test]
    fn a_digest_judged_on_another_data_dragon_version_is_read_again() {
        let net = fake();
        let d = fetch_digest(&net, "B", None, Duration::ZERO, &items(), "16.23.1").unwrap();
        assert_eq!(d.ddragon, "16.23.1");
        let asked = net.asked.borrow().len();
        assert_eq!(fetch_digest(&net, "B", Some(&d), Duration::ZERO, &items(), "16.23.1").unwrap(), d);
        assert_eq!(net.asked.borrow().len(), asked + 1, "same version: only versions.json");
        let again = fetch_digest(&net, "B", Some(&d), Duration::ZERO, &items(), "16.24.1").unwrap();
        assert_eq!(again.ddragon, "16.24.1");
        assert!(net.asked.borrow().len() > asked + 2, "a new Data Dragon version reads every champion again");
    }

    const SET: &str = "data/16.23-20261202-0210df8b018f";

    /// A set ranking champions 1..=n, each with Annie's file (it reads, with nothing to judge), but those in
    /// `gone`, which ARAMKit doesn't have (a 404).
    fn ranked(n: i64, gone: &[i64]) -> Fake {
        let p = format!("B/{SET}/stats/all");
        let rows: Vec<String> = (1..=n).map(|id| format!(r#"{{"id": {id}, "tier": "A"}}"#)).collect();
        let mut bodies = HashMap::from([
            ("B/data/versions.json".to_string(), VERSIONS.to_string()),
            (format!("{p}/champion-rankings.json"), format!(r#"{{"rows": [{}]}}"#, rows.join(", "))),
        ]);
        for id in (1..=n).filter(|id| !gone.contains(id)) {
            bodies.insert(format!("{p}/champion-details/{id}.json"), ANNIE.to_string());
        }
        let gone = gone.iter().map(|id| format!("{p}/champion-details/{id}.json")).collect();
        Fake { bodies, gone, asked: RefCell::new(vec![]), caps: RefCell::new(vec![]) }
    }

    /// The last set's digest (another data path, the same rule): champion 7 had a pair, a strong pair and a
    /// main build.
    fn last_set() -> Digest {
        Digest::from_json(&format!(
            r#"{{"rule": {RULE}, "ddragon": "16.22.1", "data_path": "data/16.22-20261115-1574a0cb06d7",
                "complete": true, "pairs": {{"7": [[1, 2]]}}, "strong": {{"7": [[1, 2]]}}, "main_build": {{"7": "ap"}}}}"#
        ))
        .unwrap()
    }

    fn digest(net: &Fake, previous: Option<&Digest>) -> Result<Digest, Stopped> {
        fetch_digest(net, "B", previous, Duration::ZERO, &items(), "16.23.1")
    }

    #[test]
    fn a_champion_file_that_is_not_found_is_listed_and_keeps_the_last_sets_entries() {
        let d = digest(&ranked(10, &[7]), Some(&last_set())).unwrap();
        assert!(d.complete && d.done.is_empty());
        assert_eq!(d.missing, [7]);
        assert_eq!(
            (d.pairs[&7].clone(), d.strong[&7].clone(), d.main_build[&7]),
            (vec![[1, 2]], vec![[1, 2]], Family::Ap)
        );
        assert_eq!(Digest::from_json(&d.to_json()).unwrap(), d, "kept, so a reused digest still says so");
        let bare = digest(&ranked(10, &[7]), None).unwrap();
        assert!(bare.missing == [7] && !bare.pairs.contains_key(&7), "nothing to keep without a last set");
        let whole = digest(&ranked(10, &[]), None).unwrap();
        assert!(
            whole.missing.is_empty() && !whole.to_json().contains("missing"),
            "no field when none is missing"
        );
    }

    #[test]
    fn a_reused_digest_asks_again_for_the_champions_it_missed() {
        // Twenty champions, so two missing stay under the one-in-ten floor.
        let d = digest(&ranked(20, &[6, 7]), Some(&last_set())).unwrap();
        // Champion 7's file has come since; 6's still hasn't.
        let later = ranked(20, &[6]);
        let again = digest(&later, Some(&d)).unwrap();
        let p = format!("B/{SET}/stats/all/champion-details");
        assert_eq!(
            *later.asked.borrow(),
            ["B/data/versions.json".to_string(), format!("{p}/6.json"), format!("{p}/7.json")]
        );
        assert_eq!(again.missing, [6]);
        assert!(
            !again.pairs.contains_key(&7) && !again.main_build.contains_key(&7),
            "7's own file replaced what it kept"
        );
        assert!(again.complete);
        let none_missing = digest(&ranked(10, &[]), None).unwrap();
        let same = ranked(10, &[]);
        assert_eq!(digest(&same, Some(&none_missing)).unwrap(), none_missing);
        assert_eq!(
            *same.asked.borrow(),
            ["B/data/versions.json"],
            "nothing missed: one small file, as before"
        );
        let mut broken = ranked(20, &[6]);
        broken.bodies.remove(&format!("{p}/7.json"));
        let kept = digest(&broken, Some(&d)).unwrap();
        assert_eq!(kept.missing, [6, 7], "a file that won't read keeps its champion missing");
        assert_eq!(kept.pairs.get(&7), d.pairs.get(&7), "with what it kept");
    }

    #[test]
    fn carried_entries_go_back_one_set_at_most() {
        let mut last = last_set();
        last.missing = vec![7]; // the last set carried 7 itself
        let d = digest(&ranked(10, &[7]), Some(&last)).unwrap();
        assert!(d.missing == [7] && !d.pairs.contains_key(&7) && !d.main_build.contains_key(&7));
    }

    #[test]
    fn a_set_read_again_on_a_new_data_dragon_keeps_what_it_kept() {
        // This very set, judged on the last Data Dragon: 7 was missing and kept the last set's entries.
        let mut this_set = last_set();
        this_set.data_path = SET.to_string();
        this_set.missing = vec![7];
        let d = digest(&ranked(10, &[7]), Some(&this_set)).unwrap();
        assert_eq!(d.missing, [7]);
        assert_eq!(
            (d.pairs[&7].clone(), d.strong[&7].clone(), d.main_build[&7]),
            (vec![[1, 2]], vec![[1, 2]], Family::Ap),
            "still the set after the one 7 went missing in"
        );
    }

    #[test]
    fn a_missing_champions_carried_augments_are_cut_to_the_patchs() {
        let mut d = digest(&ranked(10, &[7]), Some(&last_set())).unwrap();
        d.pairs.insert(7, vec![[1, 2], [1, 99]]);
        d.pairs.insert(8, vec![[1, 99]]); // read from this set: left alone
        trim_missing(&mut d, &|a| a != 99);
        assert_eq!((d.pairs[&7].clone(), d.pairs[&8].clone()), (vec![[1, 2]], vec![[1, 99]]));
    }

    #[test]
    fn more_than_one_in_ten_champion_files_not_found_stops_unsaved_and_names_the_first() {
        assert!(digest(&ranked(10, &[3]), None).is_ok(), "one in ten");
        let stopped = digest(&ranked(10, &[3, 4]), None).unwrap_err();
        assert!(stopped.partial.is_none(), "nothing saved");
        let first = format!("B/{SET}/stats/all/champion-details/3.json: ");
        assert!(stopped.error.starts_with(&first), "{}", stopped.error);
        assert!(
            stopped.error.contains("1 more of the set's 10") && !stopped.error.contains("http status"),
            "{}",
            stopped.error
        );
    }
}
