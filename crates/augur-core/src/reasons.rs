//! Card reasons: the line under a card that says why it stands out for your champion, the pairs
//! measured strong for it, and the cards that feed each other. `augur-data build` writes
//! `data/reasons.json` with every line worked out; Augur takes a newer copy from our repo at
//! startup and only looks lines up, in memory.

use crate::cache::{self, save_file};
use crate::fetch::{Fetch, text};
use crate::refresh::Outcome;
use crate::update::Step;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// The newest file format this Augur reads. A file with a higher number is refused whole.
pub const SCHEMA: u32 = 1;
pub const REASONS_FILE: &str = "reasons.json";
pub const MAX_REASONS_BYTES: usize = 1024 * 1024;
/// The longest line a card can show, in characters. `from_json` refuses a file with a longer one;
/// `from_json_noted` drops the line.
pub const MAX_LINE_CHARS: usize = 38;

/// Every line, once, and where each shows. Default is empty: no lines at all.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Reasons {
    pub schema: u32,
    /// Rises with every change. A refresh only takes a higher version.
    pub version: u64,
    /// The lines; everything below points into this list.
    #[serde(default)]
    pub strings: Vec<String>,
    /// Champion id -> augment id -> why that S or A card is strong there.
    #[serde(default)]
    pub strong: BTreeMap<i64, BTreeMap<i64, u32>>,
    /// Champion id -> augment id -> why that D card is weak there.
    #[serde(default)]
    pub weak: BTreeMap<i64, BTreeMap<i64, u32>>,
    /// Champion id -> offered augment id -> `[picked augment id, line]`, for measured strong pairs.
    #[serde(default)]
    pub pairs: BTreeMap<i64, BTreeMap<i64, Vec<[i64; 2]>>>,
    /// Offered augment id -> `[picked augment id, line]`, where one of the two feeds the other.
    #[serde(default)]
    pub feeds: BTreeMap<i64, Vec<[i64; 2]>>,
    /// The bench's win rates in champion select: `Some(false)` turns them off in every Augur that
    /// reads this file, with no release. Absent, as in every file from before it, means on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bench_labels: Option<bool>,
}

impl Reasons {
    /// The card lines it shows: its strong, weak, pair and feed entries (one string can serve
    /// several).
    pub fn line_count(&self) -> usize {
        let marks: usize = self.strong.values().chain(self.weak.values()).map(BTreeMap::len).sum();
        let pairs: usize = self.pairs.values().flat_map(BTreeMap::values).map(Vec::len).sum();
        marks + pairs + self.feeds.values().map(Vec::len).sum::<usize>()
    }

    /// The bench's win rates may show: the file doesn't turn them off.
    pub fn bench_labels_on(&self) -> bool {
        self.bench_labels != Some(false)
    }

    /// Parse a file, refusing any line a card can't show (see `line_problem`): for the built-in
    /// copy and the data build's own output, which must be clean. A file from the cache or our
    /// repo goes through `from_json_noted`. A newer schema, or a line that points past the string
    /// table, is an error for all three parses.
    pub fn from_json(json: &str) -> Result<Reasons, String> {
        let r = Reasons::from_json_as_is(json)?;
        match r.strings.iter().find_map(|l| line_problem(l)) {
            Some(problem) => Err(format!("reasons: a line {problem}")),
            None => Ok(r),
        }
    }

    /// `from_json`, for a file from the cache or our repo: a line a card can't show is dropped with
    /// the entries that show it, so one stray character takes a few card notes away, not all of
    /// them, and the note says what went. Its slot in the table is emptied, so no entry is
    /// renumbered. More than a quarter of the lines bad, or of the entries showing one, refuses the
    /// file: that build went wrong, and the reasons in use are the safer ones.
    pub fn from_json_noted(json: &str) -> Result<(Reasons, Option<String>), String> {
        let mut r = Reasons::from_json_as_is(json)?;
        let Some(first) = r.strings.iter().find_map(|l| line_problem(l)) else {
            return Ok((r, None));
        };
        let bad: Vec<bool> = r.strings.iter().map(|l| line_problem(l).is_some()).collect();
        // `from_json_as_is` checked that every entry points into the table.
        let shown = |i: i64| usize::try_from(i).is_ok_and(|i| !bad[i]);
        let (entries, lines) = (r.line_count(), r.strings.len());
        for marks in [&mut r.strong, &mut r.weak] {
            for m in marks.values_mut() {
                m.retain(|_, i| shown(i64::from(*i)));
            }
        }
        for links in r.pairs.values_mut().flat_map(|m| m.values_mut()).chain(r.feeds.values_mut()) {
            links.retain(|link| shown(link[1]));
        }
        for (line, bad) in r.strings.iter_mut().zip(&bad) {
            if *bad {
                *line = String::new();
            }
        }
        let dropped = entries - r.line_count();
        let bad_lines = bad.iter().filter(|b| **b).count();
        if bad_lines * 4 > lines || dropped * 4 > entries {
            return Err(format!(
                "reasons: too many bad lines to drop: {bad_lines} of {lines} (the first {first}), shown by {dropped} of {entries} entries"
            ));
        }
        let note = match bad_lines {
            1 => format!(
                "reasons: dropped a line that {first}, and the {dropped} of {entries} entries that show it"
            ),
            n => format!(
                "reasons: dropped {n} of {lines} lines (the first {first}), and the {dropped} of {entries} entries that show them"
            ),
        };
        Ok((r, Some(note)))
    }

    /// A file's structure only: JSON, a schema this Augur reads, and every entry pointing into the
    /// table; its lines aren't judged. For the data build, which reads a published or previous file
    /// only for its version and to compare it, so a bad push can be repaired.
    pub fn from_json_as_is(json: &str) -> Result<Reasons, String> {
        let r: Reasons = serde_json::from_str(json).map_err(|e| format!("reasons: {e}"))?;
        if r.schema == 0 || r.schema > SCHEMA {
            return Err(format!("reasons: schema {} (this Augur reads up to {SCHEMA})", r.schema));
        }
        let n = r.strings.len() as i64;
        let in_table = |i: i64| (0..n).contains(&i);
        let lines = r
            .strong
            .values()
            .chain(r.weak.values())
            .flat_map(|m| m.values())
            .all(|i| in_table(i64::from(*i)));
        let links = r
            .pairs
            .values()
            .flat_map(|m| m.values())
            .chain(r.feeds.values())
            .flatten()
            .all(|link| in_table(link[1]));
        if !(lines && links) {
            return Err("reasons: a line points past the string table".into());
        }
        Ok(r)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("reasons always serialize")
    }

    /// Why an S or A card is strong on this champion.
    pub fn strong(&self, champion: i64, augment: i64) -> Option<&str> {
        self.text(i64::from(*self.strong.get(&champion)?.get(&augment)?))
    }

    /// Why a D card is weak on this champion.
    pub fn weak(&self, champion: i64, augment: i64) -> Option<&str> {
        self.text(i64::from(*self.weak.get(&champion)?.get(&augment)?))
    }

    /// "Strong with <pick>": the offer and the pick are measured strong together on this champion.
    pub fn pair(&self, champion: i64, offer: i64, pick: i64) -> Option<&str> {
        self.link(self.pairs.get(&champion)?.get(&offer)?, pick)
    }

    /// "Feeds <pick>: …" or "<pick> feeds it: …".
    pub fn feed(&self, offer: i64, pick: i64) -> Option<&str> {
        self.link(self.feeds.get(&offer)?, pick)
    }

    fn link(&self, links: &[[i64; 2]], pick: i64) -> Option<&str> {
        self.text(links.iter().find(|link| link[0] == pick)?[1])
    }

    fn text(&self, i: i64) -> Option<&str> {
        self.strings.get(usize::try_from(i).ok()?).map(String::as_str)
    }
}

/// What's wrong with a line a card would show, or `None` when it's fine: blank, holding a
/// character `styles::unshowable` names, over `MAX_LINE_CHARS`, or holding a '%'.
fn line_problem(line: &str) -> Option<String> {
    if line.trim().is_empty() {
        Some("is blank".into())
    } else if line.chars().any(crate::styles::unshowable) {
        Some("has a line break, a control or an invisible character".into())
    } else if line.chars().count() > MAX_LINE_CHARS {
        Some(format!("is over {MAX_LINE_CHARS} characters"))
    } else if line.contains('%') {
        Some("contains '%'".into())
    } else {
        None
    }
}

/// The reasons to start with: the cache when it loads and is strictly newer than `built_in`.
pub fn load(cache_dir: &Path, built_in: &Reasons) -> Reasons {
    load_noted(cache_dir, built_in).0
}

/// `load`, and when a cache file was there but refused, a note saying why. No cache file, and a
/// cache that is simply not newer, give no note. A cache used with lines dropped gives a note saying
/// what went.
pub fn load_noted(cache_dir: &Path, built_in: &Reasons) -> (Reasons, Option<String>) {
    let path = cache_dir.join(REASONS_FILE);
    if !path.exists() {
        return (built_in.clone(), None);
    }
    let cached = cache::read_capped(&path, MAX_REASONS_BYTES).and_then(|bytes| {
        let json = String::from_utf8(bytes).map_err(|_| format!("cached {REASONS_FILE} isn't text"))?;
        Reasons::from_json_noted(&json).map_err(|e| format!("cached {REASONS_FILE} refused: {e}"))
    });
    match cached {
        Ok((c, note)) if c.version > built_in.version => (c, note),
        // A file that loses to the built-in one loses at every start of this build: removed, so the
        // next start doesn't read it. A newer download is saved as before.
        Ok(_) => {
            let _ = std::fs::remove_file(&path);
            (built_in.clone(), None)
        }
        Err(e) => (built_in.clone(), Some(e)),
    }
}

/// A higher-version file from our repo, found by `find_newer`; `apply` caches it.
#[derive(Clone, Debug)]
pub struct Newer {
    json: String,
    reasons: Reasons,
    /// What the file dropped as it was read (`Reasons::from_json_noted`).
    note: Option<String>,
}

impl Newer {
    /// What the file dropped as it was read, to say with the update's line.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// The startup step for it. The file came with the check; caching it is what's left.
    pub fn step(&self) -> Step {
        Step::Reasons { version: self.reasons.version }
    }
}

/// Why `find_newer` didn't take a file (it didn't arrive, or it was refused), and whether its
/// bench switch is taken all the same.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    pub why: String,
    /// A newer file refused for its bad lines alone that turns the bench labels off: the switch
    /// holds (off only, never on). In an emergency the likeliest bad file is a hand edit. For this
    /// run only: the file isn't cached, so a start that can't fetch it keeps the cached setting.
    pub labels_off: bool,
}

impl From<String> for Refused {
    fn from(why: String) -> Refused {
        Refused { why, labels_off: false }
    }
}

impl Refused {
    /// `why` the noted parse refused `json`. Its switch holds when only its lines were bad (its
    /// structure reads), it is newer than `current` but not too far above it (as for a file that
    /// loads), and it turns the labels off.
    fn reading(why: String, json: &str, current: &Reasons) -> Refused {
        let most = current.version.saturating_add(crate::styles::MAX_VERSION_JUMP);
        let newer = |v: u64| v > current.version && v <= most;
        let labels_off =
            Reasons::from_json_as_is(json).is_ok_and(|r| newer(r.version) && !r.bench_labels_on());
        let why = if labels_off { format!("{why}; only its bench switch is taken: labels off") } else { why };
        Refused { why, labels_off }
    }

    /// The reasons to go on with: `current`, with the bench labels off when this file turned them
    /// off.
    pub fn keep(&self, current: &Reasons) -> Reasons {
        let mut kept = current.clone();
        if self.labels_off {
            kept.bench_labels = Some(false);
        }
        kept
    }
}

/// Ask our repo once whether its card reasons are newer than `current`. A file refused for its
/// lines can still turn the bench labels off (`Refused`).
pub fn find_newer(fetch: &dyn Fetch, base: &str, current: &Reasons) -> Result<Option<Newer>, Refused> {
    let bytes = fetch.get_capped(&format!("{base}/{REASONS_FILE}"), MAX_REASONS_BYTES as u64)?;
    let json = text(bytes)?;
    let (reasons, note) =
        Reasons::from_json_noted(&json).map_err(|why| Refused::reading(why, &json, current))?;
    if reasons.version <= current.version {
        return Ok(None);
    }
    if reasons.version > current.version.saturating_add(crate::styles::MAX_VERSION_JUMP) {
        return Err(format!(
            "the newer card reasons (v{}) are more than {} versions above ours (v{}); keeping the current card reasons",
            reasons.version,
            crate::styles::MAX_VERSION_JUMP,
            current.version
        )
        .into());
    }
    // Reasons that parse but carry no line would take away every line the current ones give.
    if reasons.strings.is_empty() && !current.strings.is_empty() {
        return Err(format!(
            "the newer card reasons (v{}) have no lines; keeping the current card reasons",
            reasons.version
        )
        .into());
    }
    // As for the play-style list: under a quarter of our lines is a sliver.
    if reasons.line_count() * 4 < current.line_count() {
        return Err(format!(
            "the newer card reasons (v{}) keep {} of {} lines; keeping the current card reasons",
            reasons.version,
            reasons.line_count(),
            current.line_count()
        )
        .into());
    }
    Ok(Some(Newer { json, reasons, note }))
}

/// Cache what `find_newer` found. The new reasons are the ones to use even when saving fails.
pub fn apply(cache_dir: &Path, newer: Newer) -> (Reasons, Outcome) {
    let Newer { json, reasons, .. } = newer;
    match save_file(cache_dir, REASONS_FILE, json.as_bytes()) {
        Ok(()) => (reasons, Outcome::Updated),
        Err(e) => {
            let why =
                format!("card reasons updated to v{}, but saving the cache failed: {e}", reasons.version);
            (reasons, Outcome::Failed(why))
        }
    }
}

/// Lines for `pack::sample_pack`: Annie (1) has Magic Missile (S) and, never shown, a line on
/// Blade Waltz (B); Wukong (62) has Blade Waltz (A) and a weak line on Magic Missile (D). Wukong's
/// Upgrade Immolate and Blade Waltz are a strong pair both ways round, and so are Magic Missile
/// and Blade Waltz. Shield Bash feeds Blade Waltz; Upgrade Immolate feeds Blade Waltz and is fed
/// by Shield Bash.
#[cfg(test)]
pub(crate) fn sample_reasons(version: u64) -> Reasons {
    let strings = [
        "AP augment, you're AD",
        "Feeds Blade Waltz: dashes",
        "Missiles for your spells",
        "Shield Bash feeds it: shields",
        "Strong with Blade Waltz",
        "Strong with Upgrade Immolate",
        "Untargetable dashes for a diver",
    ];
    Reasons {
        schema: SCHEMA,
        version,
        strings: strings.map(String::from).to_vec(),
        strong: BTreeMap::from([
            (1, BTreeMap::from([(1001, 2), (1002, 6)])),
            (62, BTreeMap::from([(1002, 6)])),
        ]),
        weak: BTreeMap::from([(62, BTreeMap::from([(1001, 0)]))]),
        pairs: BTreeMap::from([(
            62,
            BTreeMap::from([(1001, vec![[1002, 4]]), (1002, vec![[1003, 5]]), (1003, vec![[1002, 4]])]),
        )]),
        feeds: BTreeMap::from([(1003, vec![[1004, 3], [1002, 1]]), (1004, vec![[1002, 1]])]),
        bench_labels: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::styles::MAX_VERSION_JUMP;
    use crate::testkit::{FakeFetch, temp_dir};

    #[test]
    fn looks_up_lines_pairs_and_feeds() {
        let r = sample_reasons(1);
        assert_eq!(r.strong(1, 1001), Some("Missiles for your spells"));
        assert_eq!(r.weak(62, 1001), Some("AP augment, you're AD"));
        assert_eq!(
            (r.strong(62, 1001), r.weak(1, 1001)),
            (None, None),
            "strong and weak lines are kept apart"
        );
        assert_eq!(r.pair(62, 1003, 1002), Some("Strong with Blade Waltz"));
        assert_eq!(r.pair(1, 1003, 1002), None, "pairs are per champion");
        assert_eq!(r.feed(1003, 1004), Some("Shield Bash feeds it: shields"));
        assert_eq!(r.feed(1004, 1003), None);
        assert_eq!(Reasons::default().strong(1, 1001), None);
    }

    #[test]
    fn round_trips_and_refuses_what_it_cannot_read() {
        let r = sample_reasons(4);
        assert_eq!(Reasons::from_json(&r.to_json()).unwrap(), r);
        let mut newer = sample_reasons(4);
        newer.schema = SCHEMA + 1;
        assert!(Reasons::from_json(&newer.to_json()).unwrap_err().contains("schema 2"));
        assert!(Reasons::from_json(r#"{"schema": 0, "version": 1}"#).unwrap_err().contains("schema 0"));
        let mut past = sample_reasons(4);
        past.feeds.insert(1001, vec![[1002, 99]]);
        assert!(Reasons::from_json(&past.to_json()).unwrap_err().contains("past the string table"));
        let mut negative = sample_reasons(4);
        negative.pairs.get_mut(&62).unwrap().insert(1004, vec![[1002, -1]]);
        assert!(Reasons::from_json(&negative.to_json()).is_err());
        assert!(Reasons::from_json("[]").unwrap_err().starts_with("reasons:"));
        let later = r#"{"schema": 1, "version": 2, "later": true}"#;
        assert_eq!(Reasons::from_json(later).unwrap().version, 2, "fields it doesn't know are skipped");
    }

    #[test]
    fn a_line_over_38_characters_is_refused() {
        let mut r = sample_reasons(4);
        r.strings[0] = "x".repeat(MAX_LINE_CHARS);
        assert!(Reasons::from_json(&r.to_json()).is_ok(), "exactly 38 is fine");
        r.strings[0] = "é".repeat(MAX_LINE_CHARS + 1);
        assert!(Reasons::from_json(&r.to_json()).unwrap_err().contains("38 characters"));
    }

    #[test]
    fn a_line_with_a_percent_sign_is_refused() {
        let mut r = sample_reasons(4);
        r.strings[3] = "Gains 20% more".into();
        assert!(Reasons::from_json(&r.to_json()).unwrap_err().contains("'%'"));
    }

    /// Lines a card can't show, each with what `from_json` says of it.
    fn bad_lines() -> Vec<(String, &'static str)> {
        let unshowable = "has a line break, a control or an invisible character";
        vec![
            ("".into(), "is blank"),
            ("   ".into(), "is blank"),
            ("Two\nlines".into(), unshowable),
            ("A\ttab".into(), unshowable),
            ("A line\u{2028}break".into(), unshowable),
            ("A bell\u{7}".into(), unshowable),
            ("Zero\u{200B}width".into(), unshowable),
            ("Back\u{202E}wards".into(), unshowable),
            ("Letter\u{061C}mark".into(), unshowable),
            ("Old\u{206A}mark".into(), unshowable),
            ("\u{FEFF}Marked".into(), unshowable),
            ("y".repeat(MAX_LINE_CHARS + 1), "is over 38 characters"),
            ("Gains 20% more".into(), "contains '%'"),
        ]
    }

    #[test]
    fn a_line_a_card_cannot_show_is_refused_by_the_strict_parse() {
        for (bad, problem) in bad_lines() {
            let mut r = sample_reasons(4);
            r.strings[3] = bad.clone();
            assert_eq!(
                Reasons::from_json(&r.to_json()).unwrap_err(),
                format!("reasons: a line {problem}"),
                "{bad:?}"
            );
        }
        let mut fine = sample_reasons(4);
        fine.strings[3] = "Shield Bash feeds it, twice".into();
        assert_eq!(Reasons::from_json(&fine.to_json()).unwrap(), fine);
    }

    /// Every entry `sample_reasons` has, in a fixed order, and the line each shows.
    fn every_entry(r: &Reasons) -> Vec<Option<&str>> {
        vec![
            r.strong(1, 1001),
            r.strong(1, 1002),
            r.strong(62, 1002),
            r.weak(62, 1001),
            r.pair(62, 1001, 1002),
            r.pair(62, 1002, 1003),
            r.pair(62, 1003, 1002),
            r.feed(1003, 1004),
            r.feed(1003, 1002),
            r.feed(1004, 1002),
        ]
    }
    const EVERY_ENTRY_LINE: [usize; 10] = [2, 6, 6, 0, 4, 5, 4, 3, 1, 1];

    #[test]
    fn a_bad_line_drops_only_the_entries_that_show_it() {
        // Lines 6, 4 and 1 are each shown by two entries (strong lines, pair lines, feed lines), line 0
        // by one (the weak line).
        let sample = sample_reasons(4);
        for ((bad, problem), line) in bad_lines().into_iter().zip([6, 4, 1, 0].into_iter().cycle()) {
            let shown = EVERY_ENTRY_LINE.iter().filter(|&&i| i == line).count();
            let mut file = sample_reasons(4);
            file.strings[line] = bad.clone();
            let (r, note) = Reasons::from_json_noted(&file.to_json()).unwrap();
            let want: Vec<Option<&str>> =
                EVERY_ENTRY_LINE.iter().map(|&i| (i != line).then_some(sample.strings[i].as_str())).collect();
            assert_eq!(every_entry(&r), want, "{bad:?}");
            assert_eq!(r.line_count(), 10 - shown, "{bad:?}");
            assert_eq!(r.strings[line], "", "{bad:?}: its text is let go");
            assert_eq!(
                note.unwrap(),
                format!("reasons: dropped a line that {problem}, and the {shown} of 10 entries that show it"),
                "{bad:?}"
            );
        }
        let mut fine = sample_reasons(4);
        fine.strings[4] = "Strong with Blade Waltz, twice".into();
        assert_eq!(Reasons::from_json_noted(&fine.to_json()).unwrap(), (fine.clone(), None));
    }

    #[test]
    fn bad_lines_past_a_quarter_of_the_lines_or_of_the_entries_refuse_the_file() {
        // 2 of 7 lines, each shown once: past a quarter of the lines, not of the entries (2 of 10).
        let mut lines = sample_reasons(4);
        lines.strings[0] = "".into();
        lines.strings[2] = "".into();
        assert_eq!(
            Reasons::from_json_noted(&lines.to_json()).unwrap_err(),
            "reasons: too many bad lines to drop: 2 of 7 (the first is blank), shown by 2 of 10 entries"
        );
        // 1 of 7 lines, shown by 3 of 10 entries: past a quarter of the entries. (Line 0's one
        // entry now shows line 6, so line 0 goes unused.)
        let mut shown = sample_reasons(4);
        shown.weak.get_mut(&62).unwrap().insert(1001, 6);
        shown.strings[6] = "".into();
        assert_eq!(
            Reasons::from_json_noted(&shown.to_json()).unwrap_err(),
            "reasons: too many bad lines to drop: 1 of 7 (the first is blank), shown by 3 of 10 entries"
        );
        // Exactly a quarter of both is still dropped: 2 of 8 lines, 2 of 8 entries.
        let mut quarter = sample_reasons(4);
        quarter.weak.clear();
        quarter.feeds.remove(&1004);
        quarter.strings.push("".into());
        quarter.strings[6] = "".into();
        let (r, note) = Reasons::from_json_noted(&quarter.to_json()).unwrap();
        assert_eq!(r.line_count(), 6);
        assert_eq!(
            note.unwrap(),
            "reasons: dropped 2 of 8 lines (the first is blank), and the 2 of 8 entries that show them"
        );
    }

    #[test]
    fn as_is_reads_a_file_whatever_its_lines() {
        // For the data build, which reads a published file only for its version and to compare it.
        let mut r = sample_reasons(4);
        r.strings[3] = "A bell\u{7}".into();
        assert_eq!(Reasons::from_json_as_is(&r.to_json()).unwrap(), r);
        r.feeds.insert(1001, vec![[1002, 99]]);
        assert!(Reasons::from_json_as_is(&r.to_json()).unwrap_err().contains("past the string table"));
    }

    #[test]
    fn a_cache_over_the_size_cap_is_not_read() {
        let dir = temp_dir("reasons-load-big");
        let built_in = sample_reasons(3);
        let json = sample_reasons(4).to_json();
        std::fs::write(dir.join(REASONS_FILE), format!("{json}{}", " ".repeat(MAX_REASONS_BYTES))).unwrap();
        assert_eq!(load(&dir, &built_in), built_in);
        std::fs::write(dir.join(REASONS_FILE), &json).unwrap();
        assert_eq!(load(&dir, &built_in).version, 4, "the same file within the cap loads");
    }

    #[test]
    fn a_huge_sparse_reasons_cache_gives_a_note_naming_the_cap() {
        let dir = temp_dir("reasons-load-sparse");
        let built_in = sample_reasons(3);
        std::fs::File::create(dir.join(REASONS_FILE)).unwrap().set_len(MAX_REASONS_BYTES as u64 + 1).unwrap();
        let (r, note) = load_noted(&dir, &built_in);
        assert_eq!(r, built_in);
        assert!(note.unwrap().contains("cap"));
    }

    #[test]
    fn load_noted_says_why_a_cache_is_refused_and_is_quiet_otherwise() {
        let dir = temp_dir("reasons-load-noted");
        let built_in = sample_reasons(3);
        assert_eq!(load_noted(&dir, &built_in), (built_in.clone(), None), "no cache");
        std::fs::write(dir.join(REASONS_FILE), "not json").unwrap();
        let (r, note) = load_noted(&dir, &built_in);
        assert_eq!(r, built_in);
        assert!(note.unwrap().contains("refused"));
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(2).to_json()).unwrap();
        assert_eq!(load_noted(&dir, &built_in), (built_in.clone(), None), "an older cache is normal");
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(4).to_json()).unwrap();
        assert_eq!(load_noted(&dir, &built_in), (sample_reasons(4), None), "a newer cache is used");
    }

    #[test]
    fn a_cached_file_that_loses_to_the_built_in_one_is_removed() {
        let dir = temp_dir("reasons-load-stale");
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(2).to_json()).unwrap();
        assert_eq!(load(&dir, &sample_reasons(3)), sample_reasons(3));
        assert!(!dir.join(REASONS_FILE).exists());
        std::fs::write(dir.join(REASONS_FILE), "not json").unwrap();
        load(&dir, &sample_reasons(3));
        assert!(dir.join(REASONS_FILE).exists(), "a damaged file stays");
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(4).to_json()).unwrap();
        assert_eq!(load(&dir, &sample_reasons(3)), sample_reasons(4));
        assert!(dir.join(REASONS_FILE).exists());
    }

    #[test]
    fn a_cached_file_with_a_bad_line_is_used_without_it_and_says_so() {
        let dir = temp_dir("reasons-load-bad-line");
        let built_in = sample_reasons(3);
        let mut cached = sample_reasons(4);
        cached.strings[1] = "Feeds\u{2028}it".into();
        std::fs::write(dir.join(REASONS_FILE), cached.to_json()).unwrap();
        let (r, note) = load_noted(&dir, &built_in);
        assert_eq!((r.version, r.feed(1003, 1002)), (4, None));
        assert_eq!(r.feed(1003, 1004), Some("Shield Bash feeds it: shields"));
        assert_eq!(
            note.unwrap(),
            "reasons: dropped a line that has a line break, a control or an invisible character, and the 2 of 10 entries that show it"
        );
        // An older cache isn't used, so its bad line isn't said.
        cached.version = 2;
        std::fs::write(dir.join(REASONS_FILE), cached.to_json()).unwrap();
        assert_eq!(load_noted(&dir, &built_in), (built_in.clone(), None));
        // Past a quarter: the built-in reasons, with why.
        cached.version = 4;
        cached.strings[4] = "".into();
        std::fs::write(dir.join(REASONS_FILE), cached.to_json()).unwrap();
        let (r, note) = load_noted(&dir, &built_in);
        assert_eq!(r, built_in);
        let note = note.unwrap();
        assert!(
            note.starts_with("cached reasons.json refused: reasons: too many bad lines to drop: 2 of 7"),
            "{note}"
        );
    }

    #[test]
    fn the_cache_is_used_only_when_strictly_newer() {
        let dir = temp_dir("reasons-load");
        let built_in = sample_reasons(3);
        assert_eq!(load(&dir, &built_in), built_in, "no cache");
        std::fs::write(dir.join(REASONS_FILE), "not json").unwrap();
        assert_eq!(load(&dir, &built_in), built_in, "a broken cache");
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(3).to_json()).unwrap();
        assert_eq!(load(&dir, &built_in).version, 3);
        std::fs::write(dir.join(REASONS_FILE), sample_reasons(4).to_json()).unwrap();
        assert_eq!(load(&dir, &built_in).version, 4);
    }

    /// `find_newer` then `apply`, as `update::run` does.
    fn refresh(fetch: &FakeFetch, dir: &Path, current: &Reasons) -> (Reasons, Outcome) {
        match find_newer(fetch, "GH", current) {
            Ok(None) => (current.clone(), Outcome::Unchanged),
            Err(e) => (e.keep(current), Outcome::Failed(e.why)),
            Ok(Some(newer)) => {
                assert_eq!(newer.step(), Step::Reasons { version: newer.reasons.version });
                apply(dir, newer)
            }
        }
    }

    #[test]
    fn a_newer_file_is_taken_and_cached() {
        let dir = temp_dir("reasons-newer");
        let net = FakeFetch::new().with("GH/reasons.json", &sample_reasons(5).to_json());
        let (r, outcome) = refresh(&net, &dir, &sample_reasons(4));
        assert_eq!((r.version, outcome), (5, Outcome::Updated));
        assert_eq!(load(&dir, &sample_reasons(4)).version, 5);
    }

    #[test]
    fn a_newer_file_with_a_bad_line_is_taken_without_it_with_a_note_and_cached_as_it_came() {
        let dir = temp_dir("reasons-newer-bad-line");
        let mut file = sample_reasons(5);
        file.strings[6] = "A bell\u{7}".into();
        let net = FakeFetch::new().with("GH/reasons.json", &file.to_json());
        let newer = find_newer(&net, "GH", &sample_reasons(4)).unwrap().unwrap();
        assert_eq!(
            newer.note(),
            Some(
                "reasons: dropped a line that has a line break, a control or an invisible character, and the 2 of 10 entries that show it"
            )
        );
        let (r, outcome) = apply(&dir, newer);
        assert_eq!((r.version, outcome), (5, Outcome::Updated));
        assert_eq!((r.strong(1, 1002), r.strong(1, 1001)), (None, Some("Missiles for your spells")));
        // The next start reads the file the same way, and says what it dropped.
        assert_eq!(std::fs::read_to_string(dir.join(REASONS_FILE)).unwrap(), file.to_json());
        // Past a quarter: refused, and the current reasons stay.
        let dir = temp_dir("reasons-newer-broken-lines");
        file.strings[4] = "".into();
        let net = FakeFetch::new().with("GH/reasons.json", &file.to_json());
        let (r, outcome) = refresh(&net, &dir, &sample_reasons(4));
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("too many bad lines to drop")),
            "{outcome:?}"
        );
        assert_eq!(r, sample_reasons(4));
        assert!(!dir.join(REASONS_FILE).exists());
    }

    #[test]
    fn the_same_version_a_big_file_or_a_broken_one_is_not_taken() {
        let dir = temp_dir("reasons-not-taken");
        let same = FakeFetch::new().with("GH/reasons.json", &sample_reasons(4).to_json());
        assert_eq!(refresh(&same, &dir, &sample_reasons(4)).1, Outcome::Unchanged);
        let big = FakeFetch::new().with("GH/reasons.json", &" ".repeat(MAX_REASONS_BYTES + 1));
        assert!(
            matches!(refresh(&big, &dir, &sample_reasons(4)).1, Outcome::Failed(ref e) if e.contains("cap"))
        );
        let broken = FakeFetch::new().with("GH/reasons.json", "{\"schema\": 1}");
        assert!(
            matches!(refresh(&broken, &dir, &sample_reasons(4)).1, Outcome::Failed(ref e) if e.contains("version"))
        );
        let offline = refresh(&FakeFetch::new(), &dir, &sample_reasons(4));
        assert!(matches!(offline.1, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(offline.0, sample_reasons(4));
        assert!(!dir.join(REASONS_FILE).exists());
    }

    #[test]
    fn empty_newer_reasons_are_refused() {
        let dir = temp_dir("reasons-empty");
        let empty =
            Reasons { strings: vec![], ..Reasons::from_json(r#"{"schema": 1, "version": 5}"#).unwrap() };
        let net = FakeFetch::new().with("GH/reasons.json", &empty.to_json());
        let (r, outcome) = refresh(&net, &dir, &sample_reasons(4));
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("keeping the current card reasons")),
            "{outcome:?}"
        );
        assert_eq!(r, sample_reasons(4));
        assert!(!dir.join(REASONS_FILE).exists());
    }

    #[test]
    fn newer_reasons_with_under_a_quarter_of_the_lines_or_far_above_ours_are_refused() {
        let dir = temp_dir("reasons-sliver");
        let current = sample_reasons(4);
        assert_eq!(current.line_count(), 10, "3 strong, 1 weak, 3 pair and 3 feed lines");
        let one = BTreeMap::from([(62, BTreeMap::from([(1002, 6)]))]);
        let thin = Reasons {
            strong: one,
            weak: BTreeMap::new(),
            pairs: BTreeMap::new(),
            feeds: BTreeMap::new(),
            ..sample_reasons(5)
        };
        let (r, outcome) =
            refresh(&FakeFetch::new().with("GH/reasons.json", &thin.to_json()), &dir, &current);
        assert!(
            matches!(&outcome, Outcome::Failed(e)
                if e == "the newer card reasons (v5) keep 1 of 10 lines; keeping the current card reasons"),
            "{outcome:?}"
        );
        assert_eq!(r, current);
        assert!(!dir.join(REASONS_FILE).exists());
        let far = 4 + MAX_VERSION_JUMP + 1;
        let (_, outcome) = refresh(
            &FakeFetch::new().with("GH/reasons.json", &sample_reasons(far).to_json()),
            &dir,
            &current,
        );
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.contains("more than 1000 versions above ours (v4)")),
            "{outcome:?}"
        );
        let four = Reasons { pairs: BTreeMap::new(), feeds: BTreeMap::new(), ..sample_reasons(5) };
        let (r, outcome) =
            refresh(&FakeFetch::new().with("GH/reasons.json", &four.to_json()), &dir, &current);
        assert_eq!((r.version, outcome), (5, Outcome::Updated), "4 of 10 is taken");
    }

    #[test]
    fn a_failed_save_still_uses_the_new_reasons() {
        let dir = temp_dir("reasons-save-blocked");
        std::fs::create_dir_all(dir.join(REASONS_FILE)).unwrap(); // a folder where the file goes
        let net = FakeFetch::new().with("GH/reasons.json", &sample_reasons(5).to_json());
        let (r, outcome) = refresh(&net, &dir, &sample_reasons(4));
        assert_eq!(r.version, 5);
        assert!(matches!(outcome, Outcome::Failed(ref e) if e.contains("saving the cache failed")));
    }

    #[test]
    fn the_shipped_file_loads_and_stays_under_the_cap() {
        let json = include_str!("../../../data/reasons.json");
        assert!(json.len() <= MAX_REASONS_BYTES, "{} bytes", json.len());
        Reasons::from_json(json).unwrap();
    }

    #[test]
    fn its_startup_step_names_the_version() {
        assert_eq!(Step::Reasons { version: 3 }.what(), "card reasons v3");
    }

    #[test]
    fn the_bench_labels_are_on_unless_the_file_turns_them_off() {
        assert!(sample_reasons(4).bench_labels_on() && Reasons::default().bench_labels_on());
        // A file from before the switch has no flag: the labels stay on.
        let old = Reasons::from_json(r#"{"schema": 1, "version": 2}"#).unwrap();
        assert_eq!((old.bench_labels, old.bench_labels_on()), (None, true));
        assert!(!sample_reasons(4).to_json().contains("bench_labels"), "no flag, nothing written");
        let off = Reasons::from_json(r#"{"schema": 1, "version": 3, "bench_labels": false}"#).unwrap();
        assert!(!off.bench_labels_on());
        assert_eq!(Reasons::from_json(&off.to_json()).unwrap(), off, "the flag round-trips");
        let on = Reasons::from_json(r#"{"schema": 1, "version": 3, "bench_labels": true}"#).unwrap();
        assert!(on.bench_labels_on());
    }

    #[test]
    fn a_newer_file_turns_the_labels_off_and_the_cache_keeps_them_off() {
        let dir = temp_dir("reasons-bench-switch");
        let current = sample_reasons(4);
        let off = Reasons { bench_labels: Some(false), ..sample_reasons(5) };
        let fetch = FakeFetch::new().with("GH/reasons.json", &off.to_json());
        let newer = find_newer(&fetch, "GH", &current).unwrap().expect("a higher version, every line kept");
        let (taken, outcome) = apply(&dir, newer);
        assert_eq!((taken.bench_labels_on(), outcome), (false, Outcome::Updated));
        // The next start, offline: the cached copy is newer than the built-in, so they stay off.
        assert!(!load(&dir, &current).bench_labels_on());
        // A newer file that doesn't load is refused whole: the startup keeps the reasons in hand.
        for broken in ["{".to_string(), Reasons { schema: SCHEMA + 1, ..sample_reasons(6) }.to_json()] {
            let fetch = FakeFetch::new().with("GH/reasons.json", &broken);
            assert!(find_newer(&fetch, "GH", &taken).is_err(), "{broken}");
        }
    }

    #[test]
    fn a_newer_file_refused_for_its_lines_still_turns_the_bench_labels_off_never_on() {
        // In an emergency the likeliest bad file is a hand edit: its off switch holds, its lines don't.
        let current = sample_reasons(4);
        let mut file = Reasons { bench_labels: Some(false), ..sample_reasons(5) };
        file.strings[0] = "".into();
        file.strings[2] = "".into();
        let at = |file: &Reasons| FakeFetch::new().with("GH/reasons.json", &file.to_json());
        let refused = find_newer(&at(&file), "GH", &current).unwrap_err();
        assert!(refused.labels_off, "{refused:?}");
        assert!(refused.why.starts_with("reasons: too many bad lines to drop"), "{refused:?}");
        assert!(refused.why.ends_with("; only its bench switch is taken: labels off"), "{refused:?}");
        let kept = refused.keep(&current);
        assert_eq!((kept.version, kept.bench_labels_on()), (4, false));
        assert_eq!(Reasons { bench_labels: None, ..kept }, current, "the lines in hand stay");
        // Never on: a refused file without the switch, or with it on, leaves the labels as they were.
        let off_now = Reasons { bench_labels: Some(false), ..current.clone() };
        for flag in [None, Some(true)] {
            let refused =
                find_newer(&at(&Reasons { bench_labels: flag, ..file.clone() }), "GH", &off_now).unwrap_err();
            assert!(!refused.labels_off, "{flag:?}");
            assert_eq!(refused.keep(&off_now), off_now, "{flag:?}: still off");
        }
        // Only a newer file counts, and not one too far above ours, as for a file that loads.
        let far = 4 + MAX_VERSION_JUMP + 1;
        for version in [4, far] {
            let refused = find_newer(&at(&Reasons { version, ..file.clone() }), "GH", &current).unwrap_err();
            assert!(!refused.labels_off, "v{version}: {refused:?}");
        }
        // A clean file the guards refuse (too far above ours) takes nothing, its switch included.
        let clean = Reasons { version: far, bench_labels: Some(false), ..sample_reasons(5) };
        let refused = find_newer(&at(&clean), "GH", &current).unwrap_err();
        assert!(!refused.labels_off && refused.why.contains("versions above ours"), "{refused:?}");
        // And only one whose structure reads: a line past the table says nothing to trust.
        let mut broken = file.clone();
        broken.feeds.insert(1001, vec![[1002, 99]]);
        let refused = find_newer(&at(&broken), "GH", &current).unwrap_err();
        assert!(!refused.labels_off && refused.why.contains("past the string table"), "{refused:?}");
    }
}
