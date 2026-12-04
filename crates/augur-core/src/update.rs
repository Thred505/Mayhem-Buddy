//! The startup update: ask AramHex and our repo what's new, then fetch it one step at a time and
//! say which step is running, so the startup window can show it. Every failure keeps what Augur
//! already has; only when neither source answers does the window say it couldn't check.

use crate::fetch::Fetch;
use crate::pack::DataPack;
use crate::refresh::{self, Outcome, Sources};
use crate::styles::{self, Refreshed, StylePack};
use std::path::Path;

/// One download the check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// AramHex's stats for a newer data update.
    Tiers { patch: String },
    /// CommunityDragon's augment and champion lists.
    Lists,
    /// A newer play-style list. The list came with the check; its item icons are what's left.
    Styles { version: u64 },
}

impl Step {
    /// The download, as in "Downloading <what> (1 of 2)."
    pub fn what(&self) -> String {
        match self {
            Step::Tiers { patch } => format!("tier stats for patch {patch}"),
            Step::Lists => "the augment and champion lists".into(),
            Step::Styles { version } => format!("play styles v{version}"),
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
    pub pack: DataPack,
    pub pack_outcome: Outcome,
    /// The list to use, as `styles::apply` explains.
    pub styles: Refreshed,
    /// Neither AramHex nor our repo could be checked.
    pub offline: bool,
}

/// Check both sources, then fetch what they have that's newer. `report` hears `Checking` first,
/// then each download as it starts.
pub fn run(
    fetch: &dyn Fetch,
    sources: &Sources,
    cache_dir: &Path,
    pack: DataPack,
    list: &StylePack,
    report: &mut dyn FnMut(Progress),
) -> Updated {
    report(Progress::Checking);
    let data = refresh::find_newer(fetch, sources, &pack);
    let found = styles::find_newer(fetch, &sources.styles, list);
    let offline = data.is_err() && found.is_err();
    let mut planned = Vec::new();
    if let Ok(Some(newer)) = &data {
        planned.extend(newer.steps(&pack));
    }
    if let Ok(Some(newer)) = &found {
        planned.push(newer.step());
    }
    let mut steps = Steps { planned, started: 0, unplanned: 0, report };
    let (pack, pack_outcome) = match data {
        Ok(None) => (pack, Outcome::Unchanged),
        Err(e) => (pack, Outcome::Failed(e)),
        Ok(Some(newer)) => refresh::apply(fetch, sources, cache_dir, pack, newer, &mut |s| steps.start(s)),
    };
    let styles = match found {
        Ok(None) => styles::keep(list, Outcome::Unchanged),
        Err(e) => styles::keep(list, Outcome::Failed(e)),
        Ok(Some(newer)) => {
            steps.start(newer.step());
            styles::apply(fetch, &sources.styles, cache_dir, newer)
        }
    };
    Updated { pack, pack_outcome, styles, offline }
}

/// Numbers the downloads. A step the check didn't foresee (the lists, for an augment the stats
/// brought) adds one to the total.
struct Steps<'a> {
    planned: Vec<Step>,
    started: u32,
    unplanned: u32,
    report: &'a mut dyn FnMut(Progress),
}

impl Steps<'_> {
    fn start(&mut self, step: Step) {
        self.started += 1;
        if !self.planned.contains(&step) {
            self.unplanned += 1;
        }
        let m = self.planned.len() as u32 + self.unplanned;
        (self.report)(Progress::Step { what: step.what(), n: self.started, m });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons::sample_icons;
    use crate::pack::sample_pack;
    use crate::refresh::tests::{network, sources};
    use crate::styles::sample_styles;
    use crate::testkit::{FakeFetch, temp_dir};

    fn heard(fetch: &FakeFetch, pack: DataPack, list: &StylePack, dir: &Path) -> (Updated, Vec<Progress>) {
        let mut heard = Vec::new();
        let updated = run(fetch, &sources(), dir, pack, list, &mut |p| heard.push(p));
        (updated, heard)
    }

    fn step(what: &str, n: u32, m: u32) -> Progress {
        Progress::Step { what: what.into(), n, m }
    }

    #[test]
    fn nothing_new_only_checks() {
        let dir = temp_dir("update-nothing");
        let net = network(18, "16.22").with("GH/styles.json", &sample_styles(4).to_json());
        let (u, heard) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking]);
        assert_eq!(
            (u.pack_outcome, u.styles.outcome, u.offline),
            (Outcome::Unchanged, Outcome::Unchanged, false)
        );
        assert!(!net.was_asked("GH/icons.bin"));
    }

    #[test]
    fn a_new_patch_and_a_new_list_are_three_steps() {
        let dir = temp_dir("update-three");
        let mut current = sample_pack();
        current.tiers.clear(); // no champion-count guard to trip
        let net = network(19, "16.23")
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let (u, heard) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            heard,
            vec![
                Progress::Checking,
                step("tier stats for patch 16.23", 1, 3),
                step("the augment and champion lists", 2, 3),
                step("play styles v5", 3, 3),
            ]
        );
        assert_eq!(
            (u.pack_outcome, u.styles.outcome, u.offline),
            (Outcome::Updated, Outcome::Updated, false)
        );
        assert_eq!(u.pack.patch, "16.23");
        assert_eq!(u.styles.styles.version, 5);
    }

    #[test]
    fn neither_source_answering_is_offline() {
        let dir = temp_dir("update-offline");
        let (u, heard) = heard(&FakeFetch::new(), sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking]);
        assert!(u.offline);
        assert_eq!(u.pack, sample_pack());
        assert_eq!(u.styles.styles, sample_styles(4));
    }

    #[test]
    fn one_source_failing_is_not_offline() {
        let dir = temp_dir("update-partial");
        let net = FakeFetch::new()
            .with("GH/styles.json", &sample_styles(5).to_json())
            .with_bytes("GH/icons.bin", sample_icons(5).encode());
        let (u, heard) = heard(&net, sample_pack(), &sample_styles(4), &dir);
        assert_eq!(heard, vec![Progress::Checking, step("play styles v5", 1, 1)]);
        assert!(!u.offline);
        assert!(matches!(u.pack_outcome, Outcome::Failed(ref e) if e.contains("404")));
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
        let (_, heard) = heard(&net, current, &sample_styles(4), &dir);
        assert_eq!(
            heard,
            vec![
                Progress::Checking,
                step("tier stats for patch 16.22", 1, 1),
                step("the augment and champion lists", 2, 2),
            ]
        );
    }
}
