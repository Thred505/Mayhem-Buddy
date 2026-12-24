//! The data part of the startup update. Newer AramHex stats become new tiers and spell pairs in the
//! cache. On a new patch, the CommunityDragon lists are fetched too. A seq without rank bands is not
//! downloaded. Any failure keeps the pack Augur already has, except that spell pairs and champion win
//! rates that can't be had keep the old ones while the tiers update. `update::run` drives
//! `find_newer` and `apply`.

use crate::cache;
use crate::fetch::{Fetch, text};
use crate::pack::DataPack;
use crate::update::Step;
use crate::{aramhex, cdragon, champion_rates, spell_pairs, styles, tiers};
use std::collections::BTreeMap;
use std::path::Path;

pub const CACHE_FILE: &str = "pack.json";
/// The most a cached pack may be. A real one is far smaller; anything bigger is not ours.
pub const MAX_PACK_BYTES: usize = 4 * 1024 * 1024;
/// Kept in the cache folder: an AramHex seq refused for its own files, and why, in three lines
/// (seq, this Augur's version, reason). Those files come from the seq's tag, so the answer can't
/// change for this Augur, and the next start skips that seq instead of downloading the same 5–7 MB
/// again. A note from another version is not kept to: an update may read what this one couldn't.
/// The next seq is tried as usual. A refusal that rests on CommunityDragon's lists, when this
/// update fetched them, isn't kept: those can recover.
pub const REFUSED_FILE: &str = "aramhex-refused.txt";
/// A seq this far above ours is a typo at the source, not news. Taken, it would beat every later
/// built-in pack and every real update below it. AramHex posts about one seq every 3 days, so 100
/// is about ten months: an install idle longer refuses every seq until an app update brings a newer
/// built-in pack. Re-check the number if AramHex's cadence rises.
pub const MAX_SEQ_JUMP: u64 = 100;

pub struct Sources {
    pub aramhex: String,
    pub cdragon: String,
    /// Our repo's data folder, for the play-style list and the card reasons.
    pub styles: String,
}

impl Default for Sources {
    fn default() -> Self {
        Sources { aramhex: aramhex::BASE.into(), cdragon: cdragon::BASE.into(), styles: styles::BASE.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Unchanged,
    Updated,
    /// The message says what failed. The returned pack is still usable.
    Failed(String),
}

/// The pack to start with: the cache if it is valid and strictly newer than the starter copy. At the
/// same seq the starter wins, so tags fixed in a new build reach users who already have a cache. A
/// winning cache still takes its tags from the starter for every augment the starter knows. A cache
/// from before win rates (no `rates`), before spell pairs (no `spells`), or before bench win rates (no
/// `champion_rates`) loses to a starter that has
/// them, so they show at once. If AramHex is newer still, the usual startup check fetches it.
pub fn load(cache_dir: &Path, starter: &DataPack) -> DataPack {
    load_noted(cache_dir, starter).0
}

/// `load`, and when a cache file was there but refused, a note saying why. No cache file, and a
/// cache that is simply not newer, give no note.
pub fn load_noted(cache_dir: &Path, starter: &DataPack) -> (DataPack, Option<String>) {
    let path = cache_dir.join(CACHE_FILE);
    if !path.exists() {
        return (starter.clone(), None);
    }
    let cached = cache::read_capped(&path, MAX_PACK_BYTES).and_then(|bytes| {
        let json = String::from_utf8(bytes).map_err(|_| format!("cached {CACHE_FILE} isn't text"))?;
        DataPack::from_json(&json).map_err(|e| format!("cached {CACHE_FILE} refused: {e}"))
    });
    match cached {
        Ok(mut c)
            if c.aramhex_seq > starter.aramhex_seq
                && (!c.rates.is_empty() || starter.rates.is_empty())
                && (!c.spells.is_empty() || starter.spells.is_empty())
                && (!c.champion_rates.is_empty() || starter.champion_rates.is_empty()) =>
        {
            for a in &mut c.augments {
                if let Some(s) = starter.augment(a.id) {
                    a.tags = s.tags.clone();
                }
            }
            (c, None)
        }
        // A cache that loses to the starter loses at every start of this build: removed, so the
        // next start doesn't read it. A newer download is saved as before.
        Ok(_) => {
            let _ = std::fs::remove_file(&path);
            (starter.clone(), None)
        }
        Err(e) => (starter.clone(), Some(e)),
    }
}

/// Newer AramHex data, found by `find_newer` and fetched by `apply`.
#[derive(Clone, Debug)]
pub struct Newer {
    latest: aramhex::Latest,
}

impl Newer {
    /// The downloads `apply` will make: the tier stats, and on a new patch the lists. A same-patch
    /// update can still meet an augment it doesn't know once the stats are in, and add the lists.
    pub fn steps(&self, current: &DataPack) -> Vec<Step> {
        let mut steps = vec![Step::Tiers { patch: self.latest.patch.clone() }];
        if self.latest.patch != current.patch {
            steps.push(Step::Lists);
        }
        steps
    }
}

/// Why `newer_pack` stopped. `Refused` is about the data itself, and is remembered.
enum Stop {
    Failed(String),
    Refused(String),
}

impl From<String> for Stop {
    fn from(e: String) -> Stop {
        Stop::Failed(e)
    }
}

/// The reason kept in `REFUSED_FILE` is cut to this many chars, so the note stays under the 4 KiB
/// `refused` reads.
const REFUSED_WHY_CHARS: usize = 900;

/// What `REFUSED_FILE` holds: the seq, this Augur's version and the reason, cut.
fn refused_note(seq: u64, why: &str) -> String {
    let why: String = why.chars().take(REFUSED_WHY_CHARS).collect();
    format!("{seq}\n{}\n{why}\n", env!("CARGO_PKG_VERSION"))
}

/// The seq in `REFUSED_FILE` and its reason, if the file is there, reads and is this Augur's.
fn refused(cache_dir: &Path) -> Option<(u64, String)> {
    let bytes = cache::read_capped(&cache_dir.join(REFUSED_FILE), 4096).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let mut lines = text.splitn(3, '\n');
    let seq = lines.next()?.parse().ok()?;
    if lines.next()? != env!("CARGO_PKG_VERSION") {
        return None;
    }
    Some((seq, lines.next()?.trim().to_string()))
}

/// Ask AramHex once whether it has data newer than `current`. A seq more than `MAX_SEQ_JUMP` above
/// ours, the seq an earlier start refused (`REFUSED_FILE` in `cache_dir`), or a seq whose
/// latest.json lists no rank bands (`aramhex::CASUAL_FILE`, which the tiers need) is an error: the
/// current pack stays, and nothing is downloaded. A seq without bands isn't remembered: the next
/// start reads latest.json again.
pub fn find_newer(
    fetch: &dyn Fetch,
    sources: &Sources,
    current: &DataPack,
    cache_dir: &Path,
) -> Result<Option<Newer>, String> {
    let latest = aramhex::fetch_latest(fetch, &sources.aramhex)?;
    if latest.seq <= current.aramhex_seq {
        return Ok(None);
    }
    if latest.seq > current.aramhex_seq.saturating_add(MAX_SEQ_JUMP) {
        return Err(format!(
            "AramHex's seq {} is more than {MAX_SEQ_JUMP} above ours ({}); not taking it",
            latest.seq, current.aramhex_seq
        ));
    }
    if let Some((seq, why)) = refused(cache_dir)
        && seq == latest.seq
    {
        return Err(format!(
            "AramHex seq {seq} was refused at an earlier start ({why}); waiting for a newer one"
        ));
    }
    // A new patch's first seq can come without its rank bands; its files can't make tiers.
    if !latest.files.contains_key(aramhex::CASUAL_FILE) {
        return Err(format!(
            "AramHex #{} ({}) has no rank bands yet; keeping patch {} data",
            latest.seq, latest.patch, current.patch
        ));
    }
    Ok(Some(Newer { latest }))
}

/// Fetch what `find_newer` found, build the new pack and save it to `cache_dir`. `step` hears each
/// download as it starts. A failed download or build keeps `current`; once the new pack is built it
/// is returned even when spell pairs or champion win rates were kept or the cache couldn't be saved,
/// as `Failed("updated, but …")`.
pub fn apply(
    fetch: &dyn Fetch,
    sources: &Sources,
    cache_dir: &Path,
    current: DataPack,
    newer: Newer,
    step: &mut dyn FnMut(Step),
) -> (DataPack, Outcome) {
    let seq = newer.latest.seq;
    match newer_pack(fetch, sources, &current, newer.latest, step) {
        Ok((next, warning)) => {
            // An earlier refusal is over once a newer seq is in.
            let _ = std::fs::remove_file(cache_dir.join(REFUSED_FILE));
            let json = next.to_json();
            // A cache the next start would refuse to read is not worth writing.
            match cache_size_ok(json.len())
                .and_then(|()| cache::save_file(cache_dir, CACHE_FILE, json.as_bytes()))
            {
                // Kept spell pairs: the pack is still usable, as `Failed` says, and the log hears why.
                Ok(()) => {
                    (next, warning.map_or(Outcome::Updated, |w| Outcome::Failed(format!("updated, but {w}"))))
                }
                Err(e) => (next, Outcome::Failed(format!("updated, but saving the cache failed: {e}"))),
            }
        }
        Err(Stop::Refused(e)) => {
            // Best effort: without the note, the next start only downloads this seq again.
            let _ = cache::save_file(cache_dir, REFUSED_FILE, refused_note(seq, &e).as_bytes());
            (current, Outcome::Failed(e))
        }
        Err(Stop::Failed(e)) => (current, Outcome::Failed(e)),
    }
}

/// The pack is loaded with a size cap (`MAX_PACK_BYTES`); one over it would be refused at the next
/// start, so it is not cached. (A function, because the cap is a const and a test can't shrink it.)
fn cache_size_ok(len: usize) -> Result<(), String> {
    if len > MAX_PACK_BYTES {
        return Err(format!("the pack is {len} bytes, over the {MAX_PACK_BYTES} byte cache limit"));
    }
    Ok(())
}

fn newer_pack(
    fetch: &dyn Fetch,
    s: &Sources,
    current: &DataPack,
    latest: aramhex::Latest,
    step: &mut dyn FnMut(Step),
) -> Result<(DataPack, Option<String>), Stop> {
    step(Step::Tiers { patch: latest.patch.clone() });
    // A transport error or a hash mismatch is `Failed`; bytes that match the hash but don't read are
    // the seq's own files, so `Refused`.
    let stats = |file: &str| -> Result<aramhex::HeroAugments, Stop> {
        let bytes = aramhex::download_bytes(fetch, &s.aramhex, &latest, file, aramhex::STATS_MAX_BYTES)?;
        aramhex::parse_stats(bytes).map_err(Stop::Refused)
    };
    let total = stats(aramhex::TOTAL_FILE)?;
    let casual = stats(aramhex::CASUAL_FILE)?;
    aramhex::check_rates(&total, aramhex::TOTAL_FILE).map_err(Stop::Refused)?;
    aramhex::check_rates(&casual, aramhex::CASUAL_FILE).map_err(Stop::Refused)?;
    // The spell pairs are a side dish: if they can't be had, the tiers still update.
    let spell_stats = aramhex::download_spells(fetch, &s.aramhex, &latest);
    // The champions' own win rates, for the bench, are a side dish too.
    let hero_stats = aramhex::download_heroes(fetch, &s.aramhex, &latest);
    // A new patch, or an augment the current pack has never heard of, means the lists are out of date.
    let unknown_augment = total.values().flat_map(|m| m.keys()).any(|id| current.augment(*id).is_none());
    let fetched_lists = !(latest.patch == current.patch && !unknown_augment);
    // The guards below depend on CommunityDragon's lists whenever this update fetched them, and
    // those can recover without a new seq: remembered only when the lists weren't fetched.
    let refuse = |e: String| if fetched_lists { Stop::Failed(e) } else { Stop::Refused(e) };
    let (augments, champions) = if !fetched_lists {
        (current.augments.clone(), current.champions.clone())
    } else {
        step(Step::Lists);
        let get = |file| -> Result<String, String> {
            text(fetch.get_capped(&cdragon::url(&s.cdragon, file), cdragon::MAX_BYTES)?)
        };
        let mut augments = cdragon::mayhem_augments(&get(cdragon::CHERRY)?, &get(cdragon::LISTS)?)?;
        // Tags are drafted at build time; keep them for augments that still exist.
        for a in &mut augments {
            if let Some(old) = current.augment(a.id) {
                a.tags = old.tags.clone();
            }
        }
        (augments, cdragon::champions(&get(cdragon::CHAMPIONS)?)?)
    };
    let tiers::Table { tiers, rates } = tiers::compute(&augments, &total, &casual);
    let spells = match &spell_stats {
        Ok(stats) => spell_pairs::rank(stats),
        Err(_) => BTreeMap::new(),
    };
    let seq = latest.seq;
    let mut pack = DataPack {
        patch: latest.patch,
        aramhex_seq: seq,
        augments,
        champions,
        tiers,
        rates,
        spells,
        champion_rates: hero_stats.as_ref().map(champion_rates::rates).unwrap_or_default(),
    };
    pack.drop_unknown_tiers();
    // A source that suddenly covers far fewer champions is broken, not news. Counted after the
    // drop, so a cut-short champion list counts as fewer champions too.
    if pack.tiers.len() * 10 < current.tiers.len() * 9 {
        return Err(refuse(format!(
            "AramHex seq {seq} has stats for {} listed champions, down from {}; keeping the old data",
            pack.tiers.len(),
            current.tiers.len()
        )));
    }
    // The same idea for the augment list and the letters, with looser bars. These guards compare
    // with the current data, so a refusal lasts until the next release (and, with the lists not
    // fetched, the seq is remembered as refused): a cut-short list (under
    // half the augments) or letterless stats (under a tenth of the letters) are caught, while a
    // real pool rework of up to half the augments, or a thin first seq of a patch, passes. The
    // augment guard applies only when the current pack has tiers (a pack whose tiers were cleared
    // is rebuilt on purpose, and may change size).
    if !current.tiers.is_empty() && pack.augments.len() * 2 < current.augments.len() {
        return Err(refuse(format!(
            "CommunityDragon's lists have {} augments, down from {}; keeping the old data",
            pack.augments.len(),
            current.augments.len()
        )));
    }
    let (new_cells, old_cells) = (lettered_cells(&pack), lettered_cells(current));
    if new_cells * 10 < old_cells {
        return Err(refuse(format!(
            "AramHex's stats give {new_cells} lettered cells, down from {old_cells}; keeping the old data"
        )));
    }
    // Spell pairs are best-effort. When they failed, or cover far fewer champions, the current ones
    // stay (trimmed to the new champion list) and the tiers still update. Never an empty map: a
    // cache without spells would lose to a starter that has them.
    let spells_warning = match &spell_stats {
        Err(e) => Some(format!("the spell pairs didn't come ({e}); keeping the old pairs")),
        Ok(_) if pack.spells.len() * 10 < current.spells.len() * 9 => Some(format!(
            "AramHex seq {seq} has spell pairs for {} listed champions, down from {}; keeping the old pairs",
            pack.spells.len(),
            current.spells.len()
        )),
        Ok(_) => None,
    };
    if spells_warning.is_some() {
        pack.spells = current.spells.clone();
        pack.drop_unknown_tiers();
    }
    // The same for the champion win rates: never an empty map while the current pack has some, or
    // a starter with them would win at the next start and the cache would be refreshed for nothing.
    // On the same patch, far fewer champions means a broken source, so the old ones stay. On a new
    // patch, last patch's numbers are the wrong ones: a thin map is taken, and fewer labels show.
    // The pack doesn't say which patch its numbers are from, so when a new patch's seq kept last
    // patch's, the next seq is the same patch's, and last patch's stay until one covers nine tenths
    // as many champions.
    let new_patch = pack.patch != current.patch;
    let rates_warning = match &hero_stats {
        Err(e) => Some(format!("the champion win rates didn't come ({e}); keeping the old ones")),
        Ok(_) if pack.champion_rates.is_empty() && !current.champion_rates.is_empty() => {
            Some(format!("AramHex seq {seq} has no champion win rates; keeping the old ones"))
        }
        Ok(_) if !new_patch && pack.champion_rates.len() * 10 < current.champion_rates.len() * 9 => {
            Some(format!(
                "AramHex seq {seq} has win rates for {} listed champions, down from {}; keeping the old ones",
                pack.champion_rates.len(),
                current.champion_rates.len()
            ))
        }
        Ok(_) => None,
    };
    if rates_warning.is_some() {
        pack.champion_rates = current.champion_rates.clone();
        pack.drop_unknown_tiers();
    }
    // What gets cached must load again at the next start.
    pack.validate().map_err(refuse)?;
    let warnings: Vec<String> = [spells_warning, rates_warning].into_iter().flatten().collect();
    Ok((pack, (!warnings.is_empty()).then(|| warnings.join("; "))))
}

/// How many tier cells carry a letter from S to D, over every champion.
fn lettered_cells(pack: &DataPack) -> usize {
    pack.tiers
        .values()
        .flat_map(|row| row.chars())
        .filter(|c| matches!(c, 'S' | 'A' | 'B' | 'C' | 'D'))
        .count()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::aramhex::sha256_hex;
    use crate::cdragon::{CHAMPIONS_SAMPLE, CHERRY_SAMPLE, LISTS_SAMPLE};
    use crate::pack::{Tier, sample_pack};
    use crate::testkit::{FakeFetch, temp_dir};
    use std::collections::BTreeMap;

    // Stats for Annie (1): Magic Missile is the only silver, so B. Gold median is 50 %, so
    // Blade Waltz (+6) is S and Upgrade Immolate (-6) is D. Shield Bash has no stats.
    const TOTAL: &str = r#"{"1": {"1001": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false},
                                  "1002": {"games": 9000, "wins": 5000, "win_rate": 0.56, "low_sample": false},
                                  "1003": {"games": 9000, "wins": 4000, "win_rate": 0.44, "low_sample": false}},
                           "62": {"1001": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false}}}"#;
    const CASUAL: &str = r#"{}"#;
    // Annie's pairs: Flash + Mark at 52.2 %, Flash + Ghost at 47.8 %.
    const SPELLS: &str = r#"{"1": {"4+32": {"games": 9000, "wins": 4700, "win_rate": 0.522222, "low_sample": false},
                                   "4+6": {"games": 9000, "wins": 4300, "win_rate": 0.477778, "low_sample": false}}}"#;
    // Annie's own win rate 51.11 %, Wukong's 48.89 %.
    const HEROES: &str = r#"{"1": {"games": 9000, "wins": 4600, "win_rate": 0.511111, "low_sample": false},
                             "62": {"games": 9000, "wins": 4400, "win_rate": 0.488889, "low_sample": false}}"#;

    /// `find_newer` then `apply`, as `update::run` does, with the steps heard.
    fn refresh(fetch: &FakeFetch, s: &Sources, dir: &Path, current: DataPack) -> (DataPack, Outcome) {
        refresh_steps(fetch, s, dir, current).0
    }

    fn refresh_steps(
        fetch: &FakeFetch,
        s: &Sources,
        dir: &Path,
        current: DataPack,
    ) -> ((DataPack, Outcome), Vec<Step>) {
        let mut steps = Vec::new();
        let out = match find_newer(fetch, s, &current, dir) {
            Ok(None) => (current, Outcome::Unchanged),
            Err(e) => (current, Outcome::Failed(e)),
            Ok(Some(newer)) => apply(fetch, s, dir, current, newer, &mut |step| steps.push(step)),
        };
        (out, steps)
    }

    pub(crate) fn sources() -> Sources {
        Sources { aramhex: "HX".into(), cdragon: "CD".into(), styles: "GH".into() }
    }

    fn latest(seq: u64, patch: &str, total_sha: &str) -> String {
        format!(
            r#"{{"patch": "{patch}", "mode": "normal", "path": "p", "seq": {seq},
                 "files": {{"hero_augments.json": {{"sha256": "{total_sha}"}},
                            "bands/casual/hero_augments.json": {{"sha256": "{}"}},
                            "bands/casual/hero_spells.json": {{"sha256": "{}"}},
                            "bands/casual/heroes.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(CASUAL.as_bytes()),
            sha256_hex(SPELLS.as_bytes()),
            sha256_hex(HEROES.as_bytes())
        )
    }

    pub(crate) fn network(seq: u64, patch: &str) -> FakeFetch {
        network_with_total(seq, patch, TOTAL)
    }

    /// AramHex at `seq` with these stats, and CommunityDragon's lists.
    pub(crate) fn network_with_total(seq: u64, patch: &str, total: &str) -> FakeFetch {
        FakeFetch::new()
            .with("HX/main/latest.json", &latest(seq, patch, &sha256_hex(total.as_bytes())))
            .with(&format!("HX/data-v{seq}/p/hero_augments.json"), total)
            .with(&format!("HX/data-v{seq}/p/bands/casual/hero_augments.json"), CASUAL)
            .with(&format!("HX/data-v{seq}/p/bands/casual/hero_spells.json"), SPELLS)
            .with(&format!("HX/data-v{seq}/p/bands/casual/heroes.json"), HEROES)
            .with("CD/cherry-augments.json", CHERRY_SAMPLE)
            .with("CD/augment-lists.json", LISTS_SAMPLE)
            .with("CD/champion-summary.json", CHAMPIONS_SAMPLE)
    }

    /// AramHex at `seq` whose stats give no letters: the letter guard refuses them.
    fn letterless(seq: u64) -> FakeFetch {
        network_with_total(seq, "16.22", r#"{"1": {}, "62": {}}"#)
    }

    #[test]
    fn a_refused_seq_is_remembered_and_not_downloaded_again() {
        let dir = temp_dir("refresh-refused");
        let (_, first) = refresh(&letterless(19), &sources(), &dir, sample_pack());
        assert!(matches!(&first, Outcome::Failed(e) if e.contains("lettered cells")), "{first:?}");
        let kept = std::fs::read_to_string(dir.join(REFUSED_FILE)).unwrap();
        assert!(kept.starts_with("19\n") && kept.contains("lettered cells"), "{kept}");
        assert_eq!(kept, refused_note(19, kept.lines().nth(2).unwrap()), "written as its note");
        let net = letterless(19);
        let (pack, again) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(
            matches!(&again, Outcome::Failed(e) if e.contains("AramHex seq 19 was refused at an earlier start")
                && e.contains("lettered cells") && e.contains("waiting for a newer one")),
            "{again:?}"
        );
        assert_eq!(net.asked.lock().unwrap().len(), 1, "only latest.json");
        assert_eq!(pack, sample_pack());
    }

    #[test]
    fn a_long_refusal_still_fits_its_note_and_is_remembered() {
        let dir = temp_dir("refresh-refused-long");
        let why = "é".repeat(5_000); // 10,000 bytes of UTF-8
        cache::save_file(&dir, REFUSED_FILE, refused_note(19, &why).as_bytes()).unwrap();
        let (seq, kept) = refused(&dir).expect("the note reads back");
        assert_eq!(seq, 19);
        assert_eq!(kept.chars().count(), 900);
        assert!(std::fs::metadata(dir.join(REFUSED_FILE)).unwrap().len() <= 4096);
    }

    #[test]
    fn a_cached_pack_that_loses_to_the_starter_is_removed_and_a_damaged_one_is_kept() {
        let dir = temp_dir("refresh-load-stale");
        let starter = sample_pack();
        let mut older = sample_pack();
        older.aramhex_seq = 17;
        std::fs::write(dir.join(CACHE_FILE), older.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), starter);
        assert!(!dir.join(CACHE_FILE).exists(), "never used by this build: gone");
        std::fs::write(dir.join(CACHE_FILE), "not json").unwrap();
        let (_, note) = load_noted(&dir, &starter);
        assert!(note.is_some() && dir.join(CACHE_FILE).exists(), "a damaged file stays, named");
        let mut newer = sample_pack();
        newer.aramhex_seq = 25;
        std::fs::write(dir.join(CACHE_FILE), newer.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), newer);
        assert!(dir.join(CACHE_FILE).exists(), "a used cache stays");
    }

    #[test]
    fn the_start_removes_only_its_own_files_and_never_an_unknown_one() {
        let dir = temp_dir("data-folder-unknown");
        let others = ["notes.txt", "pack.json.bak", "styles.json.old", "pack.json.abc.tmp"];
        for f in others {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let mut older = sample_pack();
        older.aramhex_seq = 17;
        std::fs::write(dir.join(CACHE_FILE), older.to_json()).unwrap();
        assert_eq!(load(&dir, &sample_pack()), sample_pack());
        let hour_on = std::time::SystemTime::now() + std::time::Duration::from_secs(3600);
        cache::sweep_stale(&dir, hour_on);
        assert!(!dir.join(CACHE_FILE).exists(), "its own stale file went");
        for f in others {
            assert!(dir.join(f).exists(), "{f} is not Augur's: it stays");
        }
    }

    #[test]
    fn the_next_seq_after_a_refusal_is_tried_and_clears_it() {
        let dir = temp_dir("refresh-refused-next");
        refresh(&letterless(19), &sources(), &dir, sample_pack());
        let (_, outcome) = refresh(&network(20, "16.22"), &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Updated);
        assert!(!dir.join(REFUSED_FILE).exists());
    }

    #[test]
    fn a_download_that_fails_is_not_remembered() {
        let dir = temp_dir("refresh-not-refused");
        let net = network(19, "16.22").without("HX/data-v19/p/hero_augments.json");
        let (_, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
        assert!(!dir.join(REFUSED_FILE).exists());
    }

    /// AramHex at `seq` on patch 16.23 with its total stats. `listed` puts the three casual band files
    /// in latest.json (with their hashes) and `served` puts them in the tag; a seq without bands has
    /// neither.
    fn bands(seq: u64, listed: bool, served: bool) -> FakeFetch {
        let total = sha256_hex(TOTAL.as_bytes());
        let band = if listed {
            format!(
                r#", "bands/casual/hero_augments.json": {{"sha256": "{}"}},
                     "bands/casual/hero_spells.json": {{"sha256": "{}"}},
                     "bands/casual/heroes.json": {{"sha256": "{}"}}"#,
                sha256_hex(CASUAL.as_bytes()),
                sha256_hex(SPELLS.as_bytes()),
                sha256_hex(HEROES.as_bytes())
            )
        } else {
            String::new()
        };
        let latest = format!(
            r#"{{"patch": "16.23", "mode": "normal", "path": "p", "seq": {seq}, "bands": {listed},
                 "files": {{"hero_augments.json": {{"sha256": "{total}"}}{band}}}}}"#
        );
        let net = FakeFetch::new()
            .with("HX/main/latest.json", &latest)
            .with(&format!("HX/data-v{seq}/p/hero_augments.json"), TOTAL)
            .with("CD/cherry-augments.json", CHERRY_SAMPLE)
            .with("CD/augment-lists.json", LISTS_SAMPLE)
            .with("CD/champion-summary.json", CHAMPIONS_SAMPLE);
        if !served {
            return net;
        }
        net.with(&format!("HX/data-v{seq}/p/bands/casual/hero_augments.json"), CASUAL)
            .with(&format!("HX/data-v{seq}/p/bands/casual/hero_spells.json"), SPELLS)
            .with(&format!("HX/data-v{seq}/p/bands/casual/heroes.json"), HEROES)
    }

    #[test]
    fn a_seq_without_bands_is_not_downloaded_and_keeps_the_whole_pack() {
        // A new patch's first seq can come without its rank bands ("bands": false): latest.json
        // lists no bands/ files. Nothing past latest.json is fetched, at this start or the next.
        let dir = temp_dir("refresh-no-bands");
        for start in 0..2 {
            let net = bands(26, false, false);
            let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
            assert_eq!(
                outcome,
                Outcome::Failed("AramHex #26 (16.23) has no rank bands yet; keeping patch 16.22 data".into()),
                "start {start}"
            );
            assert_eq!(pack, sample_pack(), "start {start}: the whole old pack");
            assert!(!dir.join(CACHE_FILE).exists() && !dir.join(REFUSED_FILE).exists(), "start {start}");
            assert_eq!(*net.asked.lock().unwrap(), ["HX/main/latest.json"], "start {start}");
        }
    }

    #[test]
    fn a_band_file_listed_but_missing_keeps_the_whole_pack_and_is_tried_again_at_the_next_start() {
        // A broken publish: latest.json lists the band file, the tag lacks it. As before the guard.
        let dir = temp_dir("refresh-band-missing");
        let asked = [
            "HX/main/latest.json",
            "HX/data-v26/p/hero_augments.json",
            "HX/data-v26/p/bands/casual/hero_augments.json",
        ];
        for start in 0..2 {
            let net = bands(26, true, false);
            let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
            assert_eq!(
                outcome,
                Outcome::Failed("HX/data-v26/p/bands/casual/hero_augments.json: 404".into()),
                "start {start}"
            );
            assert_eq!(pack, sample_pack(), "start {start}: the whole old pack, nothing of the new seq");
            assert!(!dir.join(CACHE_FILE).exists() && !dir.join(REFUSED_FILE).exists(), "start {start}");
            assert_eq!(*net.asked.lock().unwrap(), asked, "start {start}");
        }
    }

    #[test]
    fn the_same_seq_re_published_with_bands_is_taken_at_the_next_start() {
        let dir = temp_dir("refresh-bands-later");
        let (_, first) = refresh(&bands(26, false, false), &sources(), &dir, sample_pack());
        assert!(matches!(&first, Outcome::Failed(e) if e.contains("no rank bands yet")), "{first:?}");
        let (pack, again) = refresh(&bands(26, true, true), &sources(), &dir, sample_pack());
        assert_eq!(again, Outcome::Updated);
        assert_eq!((pack.patch.as_str(), pack.aramhex_seq), ("16.23", 26));
    }

    #[test]
    fn the_seq_checks_come_before_the_bands_line() {
        let dir = temp_dir("refresh-bands-current");
        // Up to date: nothing to say.
        let current = DataPack { aramhex_seq: 26, ..sample_pack() };
        let net = bands(26, false, false);
        let (pack, outcome) = refresh(&net, &sources(), &dir, current.clone());
        assert_eq!((pack, outcome), (current, Outcome::Unchanged));
        assert_eq!(*net.asked.lock().unwrap(), ["HX/main/latest.json"]);
        // A typo'd seq says the jump, not the bands.
        let typo = sample_pack().aramhex_seq + MAX_SEQ_JUMP + 1;
        let (_, outcome) = refresh(&bands(typo, false, false), &sources(), &dir, sample_pack());
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains(&format!("more than {MAX_SEQ_JUMP} above ours"))),
            "{outcome:?}"
        );
    }

    #[test]
    fn a_seq_with_casual_stats_but_no_casual_spell_pairs_still_updates_the_tiers() {
        // Only the casual stats are needed; the spell pairs stay a side dish.
        let dir = temp_dir("refresh-bands-no-spells");
        let latest = format!(
            r#"{{"patch": "16.22", "mode": "normal", "path": "p", "seq": 19,
                 "files": {{"hero_augments.json": {{"sha256": "{}"}},
                            "bands/casual/hero_augments.json": {{"sha256": "{}"}},
                            "bands/casual/heroes.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(TOTAL.as_bytes()),
            sha256_hex(CASUAL.as_bytes()),
            sha256_hex(HEROES.as_bytes())
        );
        let net = network(19, "16.22").with("HX/main/latest.json", &latest);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_new_tiers_old_spells(&pack, &outcome, &sample_pack(), &dir);
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("does not list bands/casual/hero_spells.json")),
            "{outcome:?}"
        );
        assert!(
            !net.was_asked("HX/data-v19/p/bands/casual/hero_spells.json"),
            "an unlisted file isn't fetched"
        );
    }

    #[test]
    fn a_refusal_on_a_new_patch_is_not_remembered() {
        let dir = temp_dir("refresh-new-patch-refused");
        let net = network_with_total(19, "16.23", r#"{"1": {}, "62": {}}"#);
        let (_, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(matches!(&outcome, Outcome::Failed(e) if e.contains("lettered cells")), "{outcome:?}");
        assert!(!dir.join(REFUSED_FILE).exists());
    }

    #[test]
    fn a_stats_file_that_matches_its_hash_but_does_not_read_is_remembered() {
        let dir = temp_dir("refresh-unreadable");
        let total = TOTAL.replace("win_rate", "winrate");
        let (_, first) = refresh(&network_with_total(19, "16.22", &total), &sources(), &dir, sample_pack());
        assert!(matches!(&first, Outcome::Failed(_)), "{first:?}");
        let kept = std::fs::read_to_string(dir.join(REFUSED_FILE)).unwrap();
        assert!(kept.starts_with(&format!("19\n{}\n", env!("CARGO_PKG_VERSION"))), "{kept}");
        let net = network_with_total(19, "16.22", &total);
        let (pack, again) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(
            matches!(&again, Outcome::Failed(e) if e.contains("refused at an earlier start")),
            "{again:?}"
        );
        assert_eq!(net.asked.lock().unwrap().len(), 1, "only latest.json");
        assert_eq!(pack, sample_pack());
    }

    #[test]
    fn a_note_left_by_another_version_is_not_kept_to() {
        let dir = temp_dir("refresh-other-version");
        std::fs::write(dir.join(REFUSED_FILE), "19\n0.0.0-other\nwhy\n").unwrap();
        let net = network(19, "16.22");
        let (_, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Updated);
        assert!(net.asked.lock().unwrap().len() > 1, "the seq was downloaded again");
    }

    #[test]
    fn a_seq_more_than_a_hundred_above_ours_is_not_taken() {
        let dir = temp_dir("refresh-seq-ceiling");
        let ours = sample_pack().aramhex_seq;
        let net = network(ours + MAX_SEQ_JUMP + 1, "16.22");
        let (_, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains(&format!("more than {MAX_SEQ_JUMP} above ours ({ours})"))),
            "{outcome:?}"
        );
        assert_eq!(net.asked.lock().unwrap().len(), 1);
        let (_, taken) = refresh(&network(ours + MAX_SEQ_JUMP, "16.22"), &sources(), &dir, sample_pack());
        assert_eq!(taken, Outcome::Updated);
    }

    #[test]
    fn win_rates_in_percent_are_refused_and_remembered() {
        let dir = temp_dir("refresh-percent");
        let total = TOTAL.replace("0.56", "56.0");
        let (pack, outcome) =
            refresh(&network_with_total(19, "16.22", &total), &sources(), &dir, sample_pack());
        assert!(matches!(&outcome, Outcome::Failed(e) if e.contains("not taking it")), "{outcome:?}");
        assert_eq!(pack, sample_pack());
        assert!(dir.join(REFUSED_FILE).exists());
    }

    #[test]
    fn does_nothing_when_aramhex_has_no_news() {
        let dir = temp_dir("refresh-unchanged");
        let net = network(18, "16.22");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Unchanged);
        assert_eq!(pack, sample_pack());
        assert_eq!(net.asked.lock().unwrap().len(), 1);
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn same_patch_recomputes_tiers_without_cdragon() {
        let dir = temp_dir("refresh-same-patch");
        let net = network(19, "16.22");
        let newer = find_newer(&net, &sources(), &sample_pack(), &dir).unwrap().unwrap();
        assert_eq!(newer.steps(&sample_pack()), vec![Step::Tiers { patch: "16.22".into() }]);
        let ((pack, outcome), steps) = refresh_steps(&net, &sources(), &dir, sample_pack());
        assert_eq!(steps, newer.steps(&sample_pack()));
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.aramhex_seq, 19);
        assert_eq!(pack.augments, sample_pack().augments);
        assert_eq!(pack.tier(1, 1002), Tier::S);
        assert_eq!(pack.tier(1, 1003), Tier::D);
        assert!(pack.win_rate(1, 1002).is_some(), "a refresh keeps the numbers");
        assert!(!net.was_asked("CD/cherry-augments.json"));
        assert_eq!(load(&dir, &sample_pack()), pack);
    }

    #[test]
    fn new_patch_refetches_lists_and_keeps_tags() {
        let dir = temp_dir("refresh-new-patch");
        let mut current = sample_pack();
        current.tiers.clear(); // no champion-count guard to trip
        let net = network(19, "16.23");
        let planned = find_newer(&net, &sources(), &current, &dir).unwrap().unwrap().steps(&current);
        assert_eq!(planned, vec![Step::Tiers { patch: "16.23".into() }, Step::Lists]);
        let ((pack, outcome), steps) = refresh_steps(&net, &sources(), &dir, current);
        assert_eq!(steps, planned);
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
            .with("HX/main/latest.json", &latest(19, "16.22", "00"))
            .with("HX/data-v19/p/hero_augments.json", TOTAL);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("SHA-256")));
        assert_eq!(pack, sample_pack());
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn a_cdragon_failure_on_a_new_patch_keeps_the_current_pack() {
        let dir = temp_dir("refresh-no-cdragon");
        let mut current = sample_pack();
        current.tiers.clear();
        let net = FakeFetch::new()
            .with("HX/main/latest.json", &latest(19, "16.23", &sha256_hex(TOTAL.as_bytes())))
            .with("HX/data-v19/p/hero_augments.json", TOTAL)
            .with("HX/data-v19/p/bands/casual/hero_augments.json", CASUAL)
            .with("HX/data-v19/p/bands/casual/hero_spells.json", SPELLS);
        let (pack, outcome) = refresh(&net, &sources(), &dir, current.clone());
        assert_eq!(pack, current);
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("cherry-augments.json: 404")),
            "{outcome:?}"
        );
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn a_cache_that_cannot_be_written_still_updates_and_leaves_no_temporary_file() {
        let dir = temp_dir("refresh-cache-blocked");
        std::fs::create_dir_all(dir.join(CACHE_FILE)).unwrap(); // a folder where the file goes
        let mut current = sample_pack();
        current.aramhex_seq = 18;
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, current);
        assert_eq!(pack.aramhex_seq, 19, "the new data is used anyway");
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("saving the cache failed")),
            "{outcome:?}"
        );
        assert!(!dir.join(format!("{CACHE_FILE}.tmp")).exists());
    }

    #[test]
    fn stats_for_an_unlisted_champion_are_dropped_and_the_cache_loads() {
        let dir = temp_dir("refresh-unlisted-champion");
        let with_seven = TOTAL.replacen(
            r#""62": {"#,
            r#""7": {"1001": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false}}, "62": {"#,
            1,
        );
        let mut current = sample_pack();
        current.aramhex_seq = 18;
        let (pack, outcome) =
            refresh(&network_with_total(19, "16.22", &with_seven), &sources(), &dir, current);
        assert_eq!(outcome, Outcome::Updated);
        assert!(!pack.tiers.contains_key(&7), "champion 7 isn't in the champion list");
        assert_eq!(load(&dir, &sample_pack()), pack, "the saved cache loads at the next start");
    }

    #[test]
    fn being_offline_keeps_the_current_pack() {
        let dir = temp_dir("refresh-offline");
        let (pack, outcome) = refresh(&FakeFetch::new(), &sources(), &dir, sample_pack());
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(pack, sample_pack());
    }

    #[test]
    fn a_cut_short_augment_list_keeps_the_current_pack() {
        let dir = temp_dir("refresh-cut-short");
        let one =
            r#"[{"augmentList": ["Maps/ModeSpecificData/Augments/VeilOfWarding"], "modeName": "KIWI"}]"#;
        let net = network(19, "16.23").with("CD/augment-lists.json", one);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("1 augments, down from 4") && e.contains("keeping the old data")),
            "{outcome:?}"
        );
        assert_eq!(pack, sample_pack());
        assert!(!dir.join(CACHE_FILE).exists());
    }

    #[test]
    fn a_pool_rework_dropping_thirty_percent_of_the_augments_is_taken() {
        let dir = temp_dir("refresh-rework");
        let mut current = sample_pack();
        let template = current.augments[0].clone();
        current.augments =
            (0..10).map(|i| crate::pack::Augment { id: 9000 + i, ..template.clone() }).collect();
        // The new lists name 7 of them (ids 1001..=1007), down from 10.
        let cherry: Vec<String> = (1001..=1007)
            .map(|id| format!(r#"{{"id": {id}, "augmentNameId": "A{id}", "nameTRA": "Augment {id}", "rarity": "kGold"}}"#))
            .collect();
        let listed: Vec<String> =
            (1001..=1007).map(|id| format!(r#""Maps/ModeSpecificData/Augments/A{id}""#)).collect();
        let net =
            network(19, "16.23").with("CD/cherry-augments.json", &format!("[{}]", cherry.join(","))).with(
                "CD/augment-lists.json",
                &format!(r#"[{{"augmentList": [{}], "modeName": "KIWI"}}]"#, listed.join(",")),
            );
        let (pack, outcome) = refresh(&net, &sources(), &dir, current);
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.augments.len(), 7);
    }

    #[test]
    fn a_thin_first_seq_with_a_third_of_the_letters_is_taken() {
        let dir = temp_dir("refresh-thin");
        let mut current = sample_pack();
        current.tiers.insert(1, "ABCDABCD".into());
        current.tiers.insert(62, "ABCDABCD".into());
        // The new stats give a handful of letters, a quarter of the old 16, fewer than half.
        let (_, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, current);
        assert_eq!(outcome, Outcome::Updated);
    }

    #[test]
    fn stats_without_letters_keep_the_current_pack() {
        let dir = temp_dir("refresh-letterless");
        let net = network_with_total(19, "16.22", r#"{"1": {}, "62": {}}"#);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("0 lettered cells, down from 6") && e.contains("keeping the old data")),
            "{outcome:?}"
        );
        assert_eq!(pack, sample_pack());
        assert!(!dir.join(CACHE_FILE).exists());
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
    fn a_pack_over_the_cache_cap_is_not_saved() {
        assert!(cache_size_ok(MAX_PACK_BYTES).is_ok());
        let e = cache_size_ok(MAX_PACK_BYTES + 1).unwrap_err();
        assert!(e.contains("over the"), "{e}");
    }

    #[test]
    fn a_pack_cache_over_the_size_cap_is_not_read() {
        let dir = temp_dir("refresh-load-big");
        let starter = sample_pack();
        std::fs::File::create(dir.join(CACHE_FILE)).unwrap().set_len(MAX_PACK_BYTES as u64 + 1).unwrap();
        let (pack, note) = load_noted(&dir, &starter);
        assert_eq!(pack, starter);
        assert!(note.unwrap().contains("cap"));
    }

    #[test]
    fn load_noted_says_why_a_cache_is_refused_and_is_quiet_otherwise() {
        let dir = temp_dir("refresh-load-noted");
        let starter = sample_pack();
        assert_eq!(load_noted(&dir, &starter), (starter.clone(), None), "no cache");
        std::fs::write(dir.join(CACHE_FILE), "not json").unwrap();
        let (pack, note) = load_noted(&dir, &starter);
        assert_eq!(pack, starter);
        assert!(note.unwrap().contains("refused"));
        let mut newer = sample_pack();
        newer.aramhex_seq = 25;
        std::fs::write(dir.join(CACHE_FILE), newer.to_json()).unwrap();
        assert_eq!(load_noted(&dir, &starter), (newer, None), "a newer cache is used");
        let mut older = sample_pack();
        older.aramhex_seq = 17;
        std::fs::write(dir.join(CACHE_FILE), older.to_json()).unwrap();
        assert_eq!(load_noted(&dir, &starter), (starter.clone(), None), "an older cache is normal");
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
        let mut same = sample_pack();
        same.augments[0].tags = vec!["stale".into()];
        std::fs::write(dir.join(CACHE_FILE), same.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), starter); // same seq: the starter wins
        let mut newer = sample_pack();
        newer.aramhex_seq = 25;
        std::fs::write(dir.join(CACHE_FILE), newer.to_json()).unwrap();
        assert_eq!(load(&dir, &starter), newer);
        let mut no_rates = newer.clone();
        no_rates.rates.clear();
        std::fs::write(dir.join(CACHE_FILE), no_rates.to_json()).unwrap();
        assert_eq!(
            load(&dir, &starter),
            starter,
            "a cache from before win rates loses to a starter with them"
        );
        let mut plain_starter = sample_pack();
        plain_starter.rates.clear();
        // A losing load removes the file: written again.
        std::fs::write(dir.join(CACHE_FILE), no_rates.to_json()).unwrap();
        assert_eq!(load(&dir, &plain_starter).aramhex_seq, 25, "unless the starter has none either");
    }

    #[test]
    fn a_refresh_ranks_the_spell_pairs_too() {
        let dir = temp_dir("refresh-spells");
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Updated);
        let annie: Vec<([i64; 2], u16)> = pack.spells[&1].iter().map(|p| (p.spells, p.rate)).collect();
        assert_eq!(annie, vec![([4, 32], 5222), ([4, 6], 4778)]);
        assert!(!pack.spells.contains_key(&62), "these stats have no pairs for Wukong");
        assert_eq!(load(&dir, &sample_pack()), pack, "the saved cache loads at the next start");
    }

    /// The new tiers, with the spell pairs of the current pack, and an outcome that says so.
    fn assert_new_tiers_old_spells(pack: &DataPack, outcome: &Outcome, current: &DataPack, dir: &Path) {
        let Outcome::Failed(why) = outcome else { panic!("{outcome:?}") };
        assert!(why.starts_with("updated, but ") && why.ends_with("keeping the old pairs"), "{why}");
        assert_eq!(pack.aramhex_seq, 19);
        assert_ne!(pack.tiers, current.tiers, "the new tiers arrived");
        assert_eq!(pack.spells, current.spells, "the spell pairs stayed as they were");
        assert!(!pack.spells.is_empty(), "never an empty spells map in the cache");
        assert_eq!(load(dir, current), *pack, "the saved cache loads at the next start");
    }

    #[test]
    fn missing_spell_pairs_update_the_tiers_and_keep_the_old_spell_pairs() {
        let dir = temp_dir("refresh-no-spells");
        let net = network(19, "16.22").without("HX/data-v19/p/bands/casual/hero_spells.json");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_new_tiers_old_spells(&pack, &outcome, &sample_pack(), &dir);
    }

    #[test]
    fn spell_pairs_that_do_not_parse_update_the_tiers_and_keep_the_old_spell_pairs() {
        let dir = temp_dir("refresh-bad-spells");
        let bad = "not json";
        let index = latest(19, "16.22", &sha256_hex(TOTAL.as_bytes()))
            .replace(&sha256_hex(SPELLS.as_bytes()), &sha256_hex(bad.as_bytes()));
        let net = network(19, "16.22")
            .with("HX/main/latest.json", &index)
            .with("HX/data-v19/p/bands/casual/hero_spells.json", bad);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        assert_new_tiers_old_spells(&pack, &outcome, &sample_pack(), &dir);
    }

    #[test]
    fn spell_pairs_for_far_fewer_champions_update_the_tiers_and_keep_the_old_spell_pairs() {
        let dir = temp_dir("refresh-spells-shrunk");
        let mut current = sample_pack();
        for id in 100..120 {
            current.spells.insert(id, current.spells[&1].clone());
        }
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, current.clone());
        let Outcome::Failed(why) = &outcome else { panic!("{outcome:?}") };
        assert!(why.starts_with("updated, but ") && why.ends_with("keeping the old pairs"), "{why}");
        assert_eq!(pack.aramhex_seq, 19);
        // Rows for champions the list doesn't have are trimmed; Annie keeps her old pairs.
        assert_eq!(pack.spells.get(&1), current.spells.get(&1));
        assert_ne!(pack.spells[&1].iter().map(|p| p.rate).collect::<Vec<_>>(), vec![5222, 4778]);
    }

    #[test]
    fn a_cache_from_before_spell_pairs_gives_way_to_a_starter_with_them() {
        let dir = temp_dir("refresh-load-spells");
        let mut cache = sample_pack();
        cache.aramhex_seq = 25;
        cache.spells.clear();
        std::fs::write(dir.join(CACHE_FILE), cache.to_json()).unwrap();
        assert_eq!(load(&dir, &sample_pack()), sample_pack());
        let mut plain_starter = sample_pack();
        plain_starter.spells.clear();
        // A losing load removes the file: written again.
        std::fs::write(dir.join(CACHE_FILE), cache.to_json()).unwrap();
        assert_eq!(load(&dir, &plain_starter), cache, "unless the starter has none either");
    }

    #[test]
    fn a_refresh_fills_the_champion_win_rates_too() {
        let dir = temp_dir("refresh-champion-rates");
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, sample_pack());
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.champion_rates, BTreeMap::from([(1, 5111), (62, 4889)]));
        assert_eq!(load(&dir, &sample_pack()), pack, "the saved cache loads at the next start");
    }

    #[test]
    fn missing_champion_stats_update_the_tiers_and_keep_the_old_win_rates() {
        let dir = temp_dir("refresh-no-heroes");
        let net = network(19, "16.22").without("HX/data-v19/p/bands/casual/heroes.json");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        let Outcome::Failed(why) = &outcome else { panic!("{outcome:?}") };
        assert!(why.starts_with("updated, but the champion win rates didn't come"), "{why}");
        assert!(why.ends_with("keeping the old ones"), "{why}");
        assert_eq!(pack.aramhex_seq, 19);
        assert_eq!(pack.champion_rates, sample_pack().champion_rates, "the old numbers stay");
        assert_eq!(load(&dir, &sample_pack()), pack, "never an empty map in the cache");
    }

    #[test]
    fn a_seq_that_doesn_t_list_champion_stats_never_asks_for_them_and_keeps_the_old_win_rates() {
        let dir = temp_dir("refresh-heroes-unlisted");
        let latest = format!(
            r#"{{"patch": "16.22", "mode": "normal", "path": "p", "seq": 19,
                 "files": {{"hero_augments.json": {{"sha256": "{}"}},
                            "bands/casual/hero_augments.json": {{"sha256": "{}"}},
                            "bands/casual/hero_spells.json": {{"sha256": "{}"}}}}}}"#,
            sha256_hex(TOTAL.as_bytes()),
            sha256_hex(CASUAL.as_bytes()),
            sha256_hex(SPELLS.as_bytes())
        );
        let net = network(19, "16.22").with("HX/main/latest.json", &latest);
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        let Outcome::Failed(why) = &outcome else { panic!("{outcome:?}") };
        assert!(why.contains("does not list bands/casual/heroes.json"), "{why}");
        assert!(why.ends_with("keeping the old ones"), "{why}");
        assert_eq!((pack.aramhex_seq, &pack.champion_rates), (19, &sample_pack().champion_rates));
        assert!(!net.was_asked("HX/data-v19/p/bands/casual/heroes.json"), "an unlisted file isn't fetched");
    }

    #[test]
    fn champion_win_rates_for_far_fewer_champions_keep_the_old_ones() {
        let dir = temp_dir("refresh-heroes-shrunk");
        let mut current = sample_pack();
        for id in 100..120 {
            current.champion_rates.insert(id, 5000);
        }
        let (pack, outcome) = refresh(&network(19, "16.22"), &sources(), &dir, current);
        let Outcome::Failed(why) = &outcome else { panic!("{outcome:?}") };
        assert!(why.contains("win rates for 2 listed champions, down from 22"), "{why}");
        // The kept rows are trimmed to the champion list.
        assert_eq!(pack.champion_rates, sample_pack().champion_rates);
    }

    #[test]
    fn on_a_new_patch_thin_champion_win_rates_replace_the_old_ones() {
        let dir = temp_dir("refresh-heroes-new-patch");
        let mut current = sample_pack();
        for id in 100..120 {
            current.champion_rates.insert(id, 5000);
        }
        // The same thin seq as the far-fewer test, but on the next patch.
        let (pack, outcome) = refresh(&network(19, "16.23"), &sources(), &dir, current);
        // No warning: sample_pack's spells are one champion's, so the pairs don't warn either.
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!(pack.patch, "16.23");
        // The new seq's numbers (heroes.json: 0.511111 and 0.488889), not last patch's 5003 and 5120.
        assert_eq!(pack.champion_rates, BTreeMap::from([(1, 5111), (62, 4889)]));
    }

    /// AramHex at `seq` on `patch` with a heroes.json that lists no champion: an empty map.
    fn without_champion_rates(seq: u64, patch: &str) -> FakeFetch {
        let latest = latest(seq, patch, &sha256_hex(TOTAL.as_bytes()))
            .replace(&sha256_hex(HEROES.as_bytes()), &sha256_hex(b"{}"));
        network(seq, patch)
            .with("HX/main/latest.json", &latest)
            .with(&format!("HX/data-v{seq}/p/bands/casual/heroes.json"), "{}")
    }

    #[test]
    fn on_a_new_patch_a_seq_without_champion_win_rates_keeps_the_old_ones() {
        let dir = temp_dir("refresh-heroes-new-patch-empty");
        // An empty map, which the cache can't hold.
        let net = without_champion_rates(19, "16.23");
        let (pack, outcome) = refresh(&net, &sources(), &dir, sample_pack());
        let Outcome::Failed(why) = &outcome else { panic!("{outcome:?}") };
        assert!(why.contains("AramHex seq 19 has no champion win rates; keeping the old ones"), "{why}");
        assert_eq!(pack.champion_rates, sample_pack().champion_rates);
        assert_eq!(load(&dir, &sample_pack()), pack, "never an empty map in the cache");
    }

    #[test]
    fn a_pack_without_champion_win_rates_takes_a_seq_without_them_quietly() {
        let dir = temp_dir("refresh-heroes-none-either");
        let mut current = sample_pack();
        current.champion_rates.clear();
        let (pack, outcome) = refresh(&without_champion_rates(19, "16.22"), &sources(), &dir, current);
        // Nothing was kept, so nothing to warn about.
        assert_eq!(outcome, Outcome::Updated);
        assert_eq!((pack.aramhex_seq, pack.champion_rates.len()), (19, 0));
    }

    #[test]
    fn a_cache_from_before_champion_win_rates_gives_way_to_a_starter_with_them() {
        let dir = temp_dir("refresh-load-champion-rates");
        let mut cache = sample_pack();
        cache.aramhex_seq = 25;
        cache.champion_rates.clear();
        std::fs::write(dir.join(CACHE_FILE), cache.to_json()).unwrap();
        assert_eq!(load(&dir, &sample_pack()), sample_pack());
        let mut plain_starter = sample_pack();
        plain_starter.champion_rates.clear();
        // A losing load removes the file: written again.
        std::fs::write(dir.join(CACHE_FILE), cache.to_json()).unwrap();
        assert_eq!(load(&dir, &plain_starter), cache, "unless the starter has none either");
    }

    #[test]
    fn a_newer_cache_takes_its_tags_from_the_starter() {
        let dir = temp_dir("refresh-load-tags");
        let starter = sample_pack();
        let mut cache = sample_pack();
        cache.aramhex_seq = 25;
        cache.augments[0].tags = vec!["stale".into()]; // 1001: the starter knows it
        let mut only_cached = cache.augments[1].clone();
        only_cached.id = 9999;
        only_cached.tags = vec!["kept".into()];
        cache.augments.push(only_cached);
        cache.tiers = BTreeMap::from([(1, "AAAAA".to_string()), (62, "DACB?".to_string())]);
        cache.rates = BTreeMap::from([(1, vec![5000; 5]), (62, vec![5000; 5])]);
        std::fs::write(dir.join(CACHE_FILE), cache.to_json()).unwrap();
        let loaded = load(&dir, &starter);
        assert_eq!(loaded.aramhex_seq, 25);
        assert_eq!(loaded.tiers, cache.tiers);
        assert_eq!(loaded.rates, cache.rates);
        assert_eq!(loaded.augment(1001).unwrap().tags, vec!["ap".to_string()]);
        assert_eq!(loaded.augment(9999).unwrap().tags, vec!["kept".to_string()]);
    }

    #[test]
    fn same_patch_with_an_unknown_augment_refetches_the_lists() {
        let dir = temp_dir("refresh-unknown-augment");
        let total =
            r#"{"1": {"1205": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false}}}"#;
        let net = FakeFetch::new()
            .with("HX/main/latest.json", &latest(19, "16.22", &sha256_hex(total.as_bytes())))
            .with("HX/data-v19/p/hero_augments.json", total)
            .with("HX/data-v19/p/bands/casual/hero_augments.json", CASUAL)
            .with("HX/data-v19/p/bands/casual/hero_spells.json", SPELLS)
            .with("HX/data-v19/p/bands/casual/heroes.json", HEROES)
            .with("CD/cherry-augments.json", CHERRY_SAMPLE)
            .with("CD/augment-lists.json", LISTS_SAMPLE)
            .with("CD/champion-summary.json", CHAMPIONS_SAMPLE);
        let mut current = sample_pack();
        current.tiers.clear();
        let planned = find_newer(&net, &sources(), &current, &dir).unwrap().unwrap().steps(&current);
        assert_eq!(planned, vec![Step::Tiers { patch: "16.22".into() }]);
        let ((pack, outcome), steps) = refresh_steps(&net, &sources(), &dir, current);
        assert_eq!(steps, vec![Step::Tiers { patch: "16.22".into() }, Step::Lists], "found on the way");
        assert_eq!(outcome, Outcome::Updated);
        assert!(net.was_asked("CD/cherry-augments.json"));
        assert!(pack.augment(1205).is_some());
        assert_eq!(pack.augment(1001).unwrap().tags, vec!["ap".to_string()]);
    }
}
