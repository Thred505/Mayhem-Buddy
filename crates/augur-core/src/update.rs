//! The startup update: ask AramHex and our repo what's new (tiers, the play-style list, the card
//! reasons), then fetch it one step at a time and say which step is running, so the startup window
//! can show it. Every failure keeps what Augur already has; only when neither source answers
//! does the window say it couldn't check.

use crate::fetch::{Deadline, Fetch};
use crate::pack::DataPack;
use crate::reasons::{self, Reasons};
use crate::refresh::{self, Outcome, Sources};
use crate::styles::{self, Refreshed, StylePack};
use std::path::Path;
use std::time::{Duration, Instant};

/// How long the startup update may take in all. Past it nothing more is asked for, and what hadn't
/// arrived stays as it was. The startup window's button goes on at any time.
pub const UPDATE_TIME: Duration = Duration::from_secs(60);

/// One download the check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// AramHex's stats for a newer data update.
    Tiers { patch: String },
    /// CommunityDragon's augment and champion lists.
    Lists,
    /// A newer play-style list. The list came with the check; its item icons are what's left.
    Styles { version: u64 },
    /// Newer card reasons. The file came with the check; caching it is what's left.
    Reasons { version: u64 },
}

impl Step {
    /// The download, as in "Downloading <what> (1 of 2)."
    pub fn what(&self) -> String {
        match self {
            Step::Tiers { patch } => format!("tier stats for patch {patch}"),
            Step::Lists => "the augment and champion lists".into(),
            Step::Styles { version } => format!("play styles v{version}"),
            Step::Reasons { version } => format!("card reasons v{version}"),
        }
    }
}

/// What the update is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Progress {
    Checking,
    /// Downloading `what`, step `n` of `m`.
    Step {
        what: String,
        n: u32,
        m: u32,
    },
}

pub struct Updated {
    /// The list to use, as `styles::apply` explains.
    pub styles: Refreshed,
    /// The card reasons to use: the newer file when one came, else the ones passed in.
    pub reasons: Reasons,
    pub reasons_outcome: Outcome,
    /// What the newer card reasons dropped as they were read, if anything: said with their line.
    pub reasons_note: Option<String>,
    /// None of AramHex, the play-style list and the card reasons could be checked.
    pub offline: bool,
    /// The update ran into `UPDATE_TIME`: what hadn't arrived by then stays as it was.
    pub timed_out: bool,
}

/// Check AramHex, the play-style list and the card reasons at once (so being offline costs one timeout,
/// not two), then fetch what they have that's newer. `report` hears `Checking` first, then each download
/// as it starts. A seq AramHex has that is more than `refresh::MAX_SEQ_JUMP` above ours, that an
/// earlier start refused (`refresh::REFUSED_FILE` in `cache_dir`), or that lists no rank bands, is
/// not downloaded: the data step reports `Failed` and the current pack stays.
/// `pack_ready` gets the data pack, new or kept, once, on this thread, as soon as the AramHex
/// step is done and before the play-style and card-reason steps.
/// It takes at most `UPDATE_TIME` in all: past it nothing more is asked for, a request under way is
/// cut, and what hadn't arrived stays as it was.
#[allow(clippy::too_many_arguments)] // the startup's inputs, then its two listeners
pub fn run(
    fetch: &(dyn Fetch + Sync),
    sources: &Sources,
    cache_dir: &Path,
    pack: DataPack,
    list: &StylePack,
    reasons: &Reasons,
    report: &mut dyn FnMut(Progress),
    pack_ready: &mut dyn FnMut(DataPack, Outcome),
) -> Updated {
    let deadline = Deadline::new(fetch, Instant::now() + UPDATE_TIME, &Instant::now);
    run_on(&deadline, sources, cache_dir, pack, list, reasons, report, pack_ready)
}

/// `run`, with its requests under `fetch`'s time limit.
#[allow(clippy::too_many_arguments)]
fn run_on(
    fetch: &Deadline<'_>,
    sources: &Sources,
    cache_dir: &Path,
    pack: DataPack,
    list: &StylePack,
    reasons: &Reasons,
    report: &mut dyn FnMut(Progress),
    pack_ready: &mut dyn FnMut(DataPack, Outcome),
) -> Updated {
    report(Progress::Checking);
    let (data, found, found_reasons) = std::thread::scope(|s| {
        // Our repo's two files, each on its own thread, beside AramHex's check.
        let styles_check = s.spawn(|| styles::find_newer(fetch, &sources.styles, list));
        let reasons_check = s.spawn(|| reasons::find_newer(fetch, &sources.styles, reasons));
        let data = refresh::find_newer(fetch, sources, &pack, cache_dir);
        let found = styles_check.join().unwrap_or_else(|_| Err("the play-style check stopped".into()));
        let found_reasons =
            reasons_check.join().unwrap_or_else(|_| Err("the card reasons check stopped".to_string().into()));
        (data, found, found_reasons)
    });
    let offline = data.is_err() && found.is_err() && found_reasons.is_err();
    let mut planned = Vec::new();
    if let Ok(Some(newer)) = &data {
        planned.extend(newer.steps(&pack));
    }
    if let Ok(Some(newer)) = &found {
        planned.push(newer.step());
    }
    if let Ok(Some(newer)) = &found_reasons {
        planned.push(newer.step());
    }
    let mut steps = Steps { planned, started: Vec::new(), unplanned: 0, last: 0, report };
    let (pack, pack_outcome) = match data {
        Ok(None) => (pack, Outcome::Unchanged),
        Err(e) => (pack, Outcome::Failed(e)),
        Ok(Some(newer)) => refresh::apply(fetch, sources, cache_dir, pack, newer, &mut |s| steps.start(s)),
    };
    pack_ready(pack, pack_outcome);
    let styles = match found {
        Ok(None) => styles::keep(list, Outcome::Unchanged),
        Err(e) => styles::keep(list, Outcome::Failed(e)),
        Ok(Some(newer)) => {
            steps.start(newer.step());
            styles::apply(fetch, &sources.styles, cache_dir, newer)
        }
    };
    let (reasons, reasons_outcome, reasons_note) = match found_reasons {
        Ok(None) => (reasons.clone(), Outcome::Unchanged, None),
        // A file refused for its lines can still turn the bench labels off.
        Err(e) => (e.keep(reasons), Outcome::Failed(e.why), None),
        Ok(Some(newer)) => {
            steps.start(newer.step());
            let note = newer.note().map(String::from);
            let (r, outcome) = reasons::apply(cache_dir, newer);
            (r, outcome, note)
        }
    };
    Updated { styles, reasons, reasons_outcome, reasons_note, offline, timed_out: fetch.ran_out() }
}

/// Numbers the downloads. A step the check didn't foresee (the lists, for an augment the stats
/// brought) adds one to the total. A planned step that never started (its source failed first)
/// still takes its number, so the steps after it keep theirs and the last one reads "m of m".
struct Steps<'a> {
    planned: Vec<Step>,
    started: Vec<Step>,
    unplanned: u32,
    /// The last number given, so numbers only go up.
    last: u32,
    report: &'a mut dyn FnMut(Progress),
}

impl Steps<'_> {
    fn start(&mut self, step: Step) {
        let skipped = match self.planned.iter().position(|p| *p == step) {
            Some(i) => self.planned[..i].iter().filter(|p| !self.started.contains(p)).count() as u32,
            None => {
                self.unplanned += 1;
                0
            }
        };
        self.started.push(step.clone());
        let n = (self.started.len() as u32 + skipped).max(self.last + 1);
        self.last = n;
        let m = (self.planned.len() as u32 + self.unplanned).max(n);
        (self.report)(Progress::Step { what: step.what(), n, m });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::sample_icons;
    use crate::pack::sample_pack;
    use crate::reasons::sample_reasons;
    use crate::refresh::tests::{network, sources};
    use crate::styles::sample_styles;
    use crate::testkit::{FakeFetch, temp_dir};
    use std::cell::RefCell;

    /// The update with card reasons v2 in hand: what came back, the pack handed over (checked to
    /// come exactly once), and the progress heard.
    fn heard(
        fetch: &FakeFetch,
        pack: DataPack,
        list: &StylePack,
        dir: &Path,
    ) -> (Updated, (DataPack, Outcome), Vec<Progress>) {
        let mut heard = Vec::new();
        let mut ready = Vec::new();
        let updated = run(
            fetch,
            &sources(),
            dir,
            pack,
            list,
            &sample_reasons(2),
            &mut |p| heard.push(p),
            &mut |p, o| ready.push((p, o)),
        );
        assert_eq!(ready.len(), 1, "the pack is handed over exactly once");
        (updated, ready.pop().expect("one pack"), heard)
    }

    fn step(what: &str, n: u32, m: u32) -> Progress {
        Progress::Step { what: what.into(), n, m }
    }

    #[test]
    fn nothing_new_only_checks() {
        let dir = temp_dir("update-nothing");
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", &sample_reasons(2).to_json());
        let (u, (_, pack_outcome), heard) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking]);
        assert_eq!(
            (pack_outcome, u.styles.outcome, u.reasons_outcome, u.offline),
            (Outcome::Unchanged, Outcome::Unchanged, Outcome::Unchanged, false)
        );
        assert!(!net.was_asked("GH/icons.bin"));
        assert_eq!(u.reasons, sample_reasons(2));
    }

    #[test]
    fn a_new_patch_a_new_list_and_new_reasons_are_four_steps() {
        let dir = temp_dir("update-four");
        let mut current = sample_pack();
        current.tiers.clear(); // no champion-count guard to trip
        let net = network(19, "16.23")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode())
            .with("GH/reasons.json", &sample_reasons(3).to_json());
        let (u, (pack, pack_outcome), heard) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            heard,
            vec![
                Progress::Checking,
                step("tier stats for patch 16.23", 1, 4),
                step("the augment and champion lists", 2, 4),
                step("play styles v5", 3, 4),
                step("card reasons v3", 4, 4),
            ]
        );
        assert_eq!(
            (pack_outcome, u.styles.outcome, u.reasons_outcome, u.offline),
            (Outcome::Updated, Outcome::Updated, Outcome::Updated, false)
        );
        assert_eq!(pack.patch, "16.23");
        assert_eq!((u.styles.styles.version, u.reasons.version), (5, 3));
        assert_eq!(crate::reasons::load(&dir, &sample_reasons(2)).version, 3, "the new reasons are cached");
    }

    /// `fetch` on a clock that moves `step` with every request.
    struct Slow<'a> {
        fetch: &'a FakeFetch,
        clock: &'a std::sync::Mutex<Instant>,
        step: Duration,
    }

    impl Fetch for Slow<'_> {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            *self.clock.lock().unwrap() += self.step;
            self.fetch.get(url)
        }
        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            *self.clock.lock().unwrap() += self.step;
            self.fetch.get_capped(url, max)
        }
    }

    /// `fetch` on a clock that reaches `until` as `after` arrives, as if that download took the rest
    /// of the time.
    struct CutAfter<'a> {
        fetch: &'a FakeFetch,
        clock: &'a std::sync::Mutex<Instant>,
        after: &'a str,
        until: Instant,
    }

    impl Fetch for CutAfter<'_> {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.get_capped(url, u64::MAX)
        }
        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            let got = self.fetch.get_capped(url, max);
            if url == self.after {
                *self.clock.lock().unwrap() = self.until;
            }
            got
        }
    }

    /// `run_on` with card reasons v2 in hand, under `deadline`: what came back and the pack handed over.
    fn under(
        deadline: &Deadline<'_>,
        pack: DataPack,
        list: &StylePack,
        dir: &Path,
    ) -> (Updated, (DataPack, Outcome)) {
        let mut ready = Vec::new();
        let u =
            run_on(deadline, &sources(), dir, pack, list, &sample_reasons(2), &mut |_| {}, &mut |p, o| {
                ready.push((p, o))
            });
        assert_eq!(ready.len(), 1, "the pack is handed over exactly once");
        (u, ready.pop().expect("one pack"))
    }

    fn past_the_limit(outcome: &Outcome) -> bool {
        matches!(outcome, Outcome::Failed(e) if e.contains("past the time limit"))
    }

    #[test]
    fn past_its_time_the_update_asks_for_nothing_more_and_keeps_what_it_had() {
        let dir = temp_dir("update-deadline");
        let mut current = sample_pack();
        current.tiers.clear();
        let net = network(19, "16.23")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode())
            .with("GH/reasons.json", &sample_reasons(3).to_json());
        let t0 = Instant::now();
        let clock = std::sync::Mutex::new(t0);
        // 20 s a request. The three checks (latest.json, styles.json, reasons.json: one request each)
        // start at 0, 20 and 40 s, whatever order their threads run in, so all three are asked; they
        // end at 60 s, so no download is.
        let slow = Slow { fetch: &net, clock: &clock, step: Duration::from_secs(20) };
        let now = || *clock.lock().unwrap();
        let deadline = Deadline::new(&slow, t0 + UPDATE_TIME, &now);
        let (u, (pack, pack_outcome)) = under(&deadline, current.clone(), &sample_styles(4), &dir);
        assert!(u.timed_out);
        assert!(past_the_limit(&pack_outcome), "{pack_outcome:?}");
        assert_eq!(pack, current, "the pack stays");
        assert!(!dir.join(refresh::CACHE_FILE).exists());
        assert!(past_the_limit(&u.styles.outcome), "{:?}", u.styles.outcome);
        // The list came with its check, in time; its icons didn't. As when the icons fail for any
        // reason: the new list for this run, with the icons in hand, and nothing cached.
        assert_eq!(u.styles.styles.version, 5);
        assert!(u.styles.icons.is_none());
        assert!(!dir.join(styles::STYLES_FILE).exists() && !dir.join(styles::ICONS_FILE).exists());
        assert!(!net.was_asked("GH/icons.bin"), "nothing is asked for past the limit");
        assert!(!net.was_asked("HX/data-v19/p/hero_augments.json"));
        assert_eq!(net.asked.lock().unwrap().len(), 3, "the three checks only");
        // The reasons came whole with their check: caching them asks for nothing.
        assert_eq!((u.reasons.version, u.reasons_outcome), (3, Outcome::Updated));
        assert!(!u.offline);
    }

    #[test]
    fn a_limit_that_cuts_the_data_midway_keeps_the_whole_old_pack_and_caches_nothing() {
        // A new patch, so the stats, the spell pairs and then CommunityDragon's lists are fetched.
        for after in [
            "HX/data-v19/p/hero_augments.json",
            "HX/data-v19/p/bands/casual/hero_augments.json",
            "HX/data-v19/p/bands/casual/hero_spells.json",
            "CD/cherry-augments.json",
            "CD/augment-lists.json",
        ] {
            let dir = temp_dir("update-cut-data");
            let mut current = sample_pack();
            current.tiers.clear();
            let net = network(19, "16.23");
            let t0 = Instant::now();
            let clock = std::sync::Mutex::new(t0);
            let cut = CutAfter { fetch: &net, clock: &clock, after, until: t0 + UPDATE_TIME };
            let now = || *clock.lock().unwrap();
            let deadline = Deadline::new(&cut, t0 + UPDATE_TIME, &now);
            let (u, (pack, outcome)) = under(&deadline, current.clone(), &sample_styles(4), &dir);
            assert!(net.was_asked(after), "{after}");
            assert_eq!(pack, current, "cut after {after}: the whole old pack");
            assert!(past_the_limit(&outcome), "{after}: {outcome:?}");
            assert!(!dir.join(refresh::CACHE_FILE).exists(), "{after}: nothing cached");
            assert!(!dir.join(refresh::REFUSED_FILE).exists(), "{after}: not remembered as refused");
            assert!(u.timed_out, "{after}");
        }
    }

    #[test]
    fn on_the_same_patch_a_limit_at_the_spell_pairs_keeps_the_old_pairs_as_any_failure_there_does() {
        // The pairs are a side dish: the new tiers come with the current pairs, and are cached.
        let dir = temp_dir("update-cut-spells");
        let net = network(19, "16.22");
        let t0 = Instant::now();
        let clock = std::sync::Mutex::new(t0);
        let after = "HX/data-v19/p/bands/casual/hero_augments.json";
        let cut = CutAfter { fetch: &net, clock: &clock, after, until: t0 + UPDATE_TIME };
        let now = || *clock.lock().unwrap();
        let deadline = Deadline::new(&cut, t0 + UPDATE_TIME, &now);
        let (u, (pack, outcome)) = under(&deadline, sample_pack(), &sample_styles(4), &dir);
        assert!(!net.was_asked("HX/data-v19/p/bands/casual/hero_spells.json"));
        assert_eq!(pack.aramhex_seq, 19, "the new tiers");
        assert_eq!(pack.spells, sample_pack().spells, "the current pairs");
        assert!(
            matches!(&outcome, Outcome::Failed(e) if e.starts_with("updated, but the spell pairs didn't come (")
                && e.contains("past the time limit")
                && e.contains("; the champion win rates didn't come (")),
            "{outcome:?}"
        );
        assert_eq!(crate::refresh::load(&dir, &sample_pack()), pack, "cached, as for any failure there");
        assert!(u.timed_out);
    }

    /// `fetch`, noting the time each request is given.
    struct Timed<'a>(&'a FakeFetch, std::sync::Mutex<Vec<Duration>>);

    impl Fetch for Timed<'_> {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.0.get(url)
        }
        fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
            self.0.get_capped(url, max)
        }
        fn get_capped_within(&self, url: &str, max: u64, within: Duration) -> Result<Vec<u8>, String> {
            self.1.lock().unwrap().push(within);
            self.0.get_capped(url, max)
        }
    }

    #[test]
    fn the_startup_update_gives_its_requests_a_minute_in_all() {
        let dir = temp_dir("update-minute");
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", &sample_reasons(2).to_json());
        let timed = Timed(&net, std::sync::Mutex::new(Vec::new()));
        let u = run(
            &timed,
            &sources(),
            &dir,
            sample_pack(),
            &sample_styles(4),
            &sample_reasons(2),
            &mut |_| {},
            &mut |_, _| {},
        );
        let given = timed.1.lock().unwrap().clone();
        assert_eq!(given.len(), 3, "the three checks: {given:?}");
        // What's left of the minute: a test machine takes well under 5 s to get here.
        let fair = |d: &Duration| *d <= UPDATE_TIME && *d > UPDATE_TIME - Duration::from_secs(5);
        assert!(given.iter().all(fair), "{given:?}");
        assert!(!u.timed_out);
    }

    #[test]
    fn every_startup_download_has_its_own_cap() {
        let dir = temp_dir("update-caps");
        let mut current = sample_pack();
        current.tiers.clear();
        let net = network(19, "16.23")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode())
            .with("GH/reasons.json", &sample_reasons(3).to_json());
        let (u, (_, pack_outcome), _) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            (pack_outcome, u.styles.outcome, u.reasons_outcome),
            (Outcome::Updated, Outcome::Updated, Outcome::Updated)
        );
        let asks = net.asks();
        assert!(asks.len() >= 8, "{asks:?}");
        for (url, cap) in &asks {
            assert!(cap.is_some_and(|c| c < 64 * 1024 * 1024), "{url} was asked with {cap:?}");
        }
        const KIB: u64 = 1024;
        const MIB: u64 = 1024 * KIB;
        let caps = [
            ("HX/main/latest.json", 64 * KIB),
            ("HX/data-v19/p/hero_augments.json", 24 * MIB),
            ("HX/data-v19/p/bands/casual/hero_augments.json", 24 * MIB),
            ("HX/data-v19/p/bands/casual/hero_spells.json", 4 * MIB),
            ("HX/data-v19/p/bands/casual/heroes.json", MIB),
            ("CD/cherry-augments.json", 4 * MIB),
            ("CD/augment-lists.json", 4 * MIB),
            ("CD/champion-summary.json", 4 * MIB),
            ("GH/styles.json", 2 * MIB),
            ("GH/icons.bin", 2 * MIB),
            ("GH/reasons.json", MIB),
        ];
        for (url, cap) in caps {
            assert_eq!(net.cap_for(url), Some(cap), "{url}");
        }
    }

    #[test]
    fn a_step_whose_source_failed_first_keeps_the_later_numbers() {
        let dir = temp_dir("update-skipped");
        let mut current = sample_pack();
        current.tiers.clear();
        // A new patch plans the stats and the lists; the stats download fails, so the lists never
        // start. Our repo has no card reasons file yet.
        let net = network(19, "16.23")
            .without("HX/data-v19/p/hero_augments.json")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let (u, (_, pack_outcome), heard) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            heard,
            vec![Progress::Checking, step("tier stats for patch 16.23", 1, 3), step("play styles v5", 3, 3)]
        );
        assert!(matches!(pack_outcome, Outcome::Failed(_)));
        assert_eq!(u.styles.outcome, Outcome::Updated);
        assert!(matches!(u.reasons_outcome, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(u.reasons, sample_reasons(2), "the reasons in hand stay");
    }

    #[test]
    fn numbers_only_go_up_when_an_unplanned_step_follows_a_skipped_one() {
        let mut heard = Vec::new();
        let (a, b) = (Step::Tiers { patch: "1".into() }, Step::Styles { version: 2 });
        let mut steps = Steps {
            planned: vec![a, Step::Lists, b.clone()],
            started: vec![],
            unplanned: 0,
            last: 0,
            report: &mut |p| heard.push(p),
        };
        steps.start(Step::Lists); // the first planned step never started
        steps.start(Step::Tiers { patch: "9".into() }); // not planned
        steps.start(b);
        assert_eq!(
            heard,
            vec![
                step("the augment and champion lists", 2, 3),
                step("tier stats for patch 9", 3, 4),
                step("play styles v2", 4, 4)
            ]
        );
    }

    #[test]
    fn the_pack_is_handed_over_before_the_play_style_and_reason_steps() {
        let dir = temp_dir("update-pack-first");
        let mut current = sample_pack();
        current.tiers.clear();
        // No icons file: the play-style step fails after the pack is handed over.
        let net = network(19, "16.23")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with("GH/reasons.json", &sample_reasons(3).to_json());
        let heard = RefCell::new(Vec::new());
        let mut at_ready = None;
        let u = run(
            &net,
            &sources(),
            &dir,
            current,
            &sample_styles(4),
            &sample_reasons(2),
            &mut |p| heard.borrow_mut().push(p),
            &mut |pack, outcome| {
                at_ready = Some((pack.patch, outcome, net.was_asked("GH/icons.bin"), heard.borrow().len()))
            },
        );
        let (patch, outcome, icons_asked, progress_heard) = at_ready.expect("the pack was handed over");
        assert_eq!((patch.as_str(), outcome), ("16.23", Outcome::Updated));
        assert!(!icons_asked, "the icons come after the pack");
        assert_eq!(progress_heard, 3, "checking and the two AramHex steps, not the play styles yet");
        assert!(net.was_asked("GH/icons.bin"));
        assert!(matches!(u.styles.outcome, Outcome::Failed(ref e) if e.contains("icons")));
        assert_eq!((u.reasons.version, u.reasons_outcome), (3, Outcome::Updated));
    }

    #[test]
    fn the_pack_is_handed_over_once_even_when_aramhex_fails() {
        let dir = temp_dir("update-pack-failed");
        let mut calls = Vec::new();
        let u = run(
            &FakeFetch::new(),
            &sources(),
            &dir,
            sample_pack(),
            &sample_styles(4),
            &sample_reasons(2),
            &mut |_| {},
            &mut |p, o| calls.push((p, o)),
        );
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, sample_pack());
        assert!(matches!(calls[0].1, Outcome::Failed(ref e) if e.contains("404")));
        assert!(u.offline);
        assert_eq!(u.reasons, sample_reasons(2));
    }

    #[test]
    fn new_card_reasons_alone_are_one_step() {
        let dir = temp_dir("update-reasons-only");
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", &sample_reasons(3).to_json());
        let (u, (_, pack_outcome), heard) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking, step("card reasons v3", 1, 1)]);
        assert_eq!(pack_outcome, Outcome::Unchanged);
        assert_eq!((u.reasons.version, u.reasons_outcome), (3, Outcome::Updated));
        assert_eq!(u.reasons_note, None);
    }

    #[test]
    fn new_card_reasons_with_a_bad_line_come_with_a_note() {
        let dir = temp_dir("update-reasons-bad-line");
        let mut file = sample_reasons(3);
        file.strings[6] = "A bell\u{7}".into();
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", &file.to_json());
        let (u, _, _) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!((u.reasons.version, u.reasons_outcome), (3, Outcome::Updated));
        assert_eq!(
            u.reasons_note.as_deref(),
            Some(
                "reasons: dropped a line that has a line break, a control or an invisible character, and the 2 of 10 entries that show it"
            )
        );
    }

    /// Fails every request, but only after waiting (up to 5 s) for the other two requests to arrive, and
    /// notes whether they did: checks made one after the other never meet.
    struct Rendezvous {
        arrived: std::sync::Mutex<u32>,
        both: std::sync::Condvar,
        met: std::sync::Mutex<Vec<bool>>,
    }

    impl Fetch for Rendezvous {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            let mut n = self.arrived.lock().unwrap();
            *n += 1;
            self.both.notify_all();
            let (_n, wait) =
                self.both.wait_timeout_while(n, std::time::Duration::from_secs(5), |n| *n < 3).unwrap();
            self.met.lock().unwrap().push(!wait.timed_out());
            Err(format!("{url}: offline"))
        }
    }

    #[test]
    fn the_checks_run_at_the_same_time() {
        let dir = temp_dir("update-parallel");
        let net = Rendezvous {
            arrived: std::sync::Mutex::new(0),
            both: std::sync::Condvar::new(),
            met: std::sync::Mutex::new(Vec::new()),
        };
        let started = std::time::Instant::now();
        let u = run(
            &net,
            &sources(),
            &dir,
            sample_pack(),
            &sample_styles(4),
            &sample_reasons(2),
            &mut |_| {},
            &mut |_, _| {},
        );
        assert!(u.offline);
        let met = net.met.lock().unwrap();
        assert_eq!(met.len(), 3, "AramHex, the play-style list and the card reasons");
        assert!(met.iter().all(|m| *m), "all three checks met: {met:?}");
        assert!(started.elapsed() < std::time::Duration::from_secs(4));
    }

    #[test]
    fn neither_source_answering_is_offline() {
        let dir = temp_dir("update-offline");
        let (u, (pack, _), heard) = heard(&FakeFetch::new(), sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking]);
        assert!(u.offline);
        assert_eq!(pack, sample_pack());
        assert_eq!(u.styles.styles, sample_styles(4));
        assert_eq!(u.reasons, sample_reasons(2));
    }

    #[test]
    fn one_source_failing_is_not_offline() {
        let dir = temp_dir("update-partial");
        let net = FakeFetch::new()
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let (u, (_, pack_outcome), heard) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking, step("play styles v5", 1, 1)]);
        assert!(!u.offline);
        assert!(matches!(pack_outcome, Outcome::Failed(ref e) if e.contains("404")));
        assert_eq!(u.styles.outcome, Outcome::Updated);
    }

    #[test]
    fn a_step_found_on_the_way_adds_to_the_total() {
        let dir = temp_dir("update-unplanned");
        // Same patch, but the stats name augment 1205, which the pack doesn't know.
        let total =
            r#"{"1": {"1205": {"games": 9000, "wins": 4500, "win_rate": 0.50, "low_sample": false}}}"#;
        let net = crate::refresh::tests::network_with_total(19, "16.22", total)
            .with("GH/styles.json", &sample_styles(4).to_json());
        let mut current = sample_pack();
        current.tiers.clear();
        let (_, _, heard) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            heard,
            vec![
                Progress::Checking,
                step("tier stats for patch 16.22", 1, 1),
                step("the augment and champion lists", 2, 2),
            ]
        );
    }

    #[test]
    fn a_card_reasons_file_that_doesn_t_load_leaves_the_bench_labels_as_they_were() {
        let dir = temp_dir("update-bench-switch");
        let off = Reasons { bench_labels: Some(false), ..sample_reasons(2) };
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", "{");
        let u =
            run(&net, &sources(), &dir, sample_pack(), &sample_styles(4), &off, &mut |_| {}, &mut |_, _| {});
        assert!(matches!(u.reasons_outcome, Outcome::Failed(_)), "{:?}", u.reasons_outcome);
        assert_eq!(u.reasons, off, "the reasons in hand, switch and all");
    }

    #[test]
    fn a_card_reasons_file_refused_for_its_lines_still_turns_the_bench_labels_off() {
        let dir = temp_dir("update-bench-switch-bad-lines");
        let mut file = Reasons { bench_labels: Some(false), ..sample_reasons(3) };
        file.strings[0] = "".into();
        file.strings[2] = "".into();
        let net = network(18, "16.22")
            .with("GH/styles.json", &sample_styles(4).to_json())
            .with("GH/reasons.json", &file.to_json());
        let current = sample_reasons(2);
        let u = run(
            &net,
            &sources(),
            &dir,
            sample_pack(),
            &sample_styles(4),
            &current,
            &mut |_| {},
            &mut |_, _| {},
        );
        assert!(
            matches!(&u.reasons_outcome, Outcome::Failed(e) if e.ends_with("labels off")),
            "{:?}",
            u.reasons_outcome
        );
        assert_eq!(
            (u.reasons.version, u.reasons.bench_labels_on()),
            (2, false),
            "the lines in hand, labels off"
        );
        assert!(!dir.join(crate::reasons::REASONS_FILE).exists(), "a refused file isn't cached");
    }
}
