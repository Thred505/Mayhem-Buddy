//! Coverage counts and same-route candidates for the data in COVER_DATA, against the list in COVER_BEFORE.
//! Ignored by default; the data refresh runs it:
//!
//!   COVER_DATA=<dir> COVER_BEFORE=<dir> COVER_OUT=<file> cargo test --locked -p augur-data --test coverage -- --ignored
//!
//! The `COVER` lines and their rows go to COVER_OUT, or to stdout when it is unset.

use augur_core::notes::{Note, Scene};
use augur_core::pack::{DataPack, Tier};
use augur_core::reasons::Reasons;
use augur_core::styles::{Source, StylePack};
use std::collections::BTreeMap;

// Fill Scene's fields as its own tests do.
fn scene<'a>(
    pack: &'a DataPack,
    styles: &'a StylePack,
    reasons: &'a Reasons,
    c: i64,
    picks: &'a [i64],
) -> Scene<'a> {
    Scene { pack, styles, champion: Some(c), picks, build: None, reasons }
}

#[test]
#[ignore]
fn coverage_of_the_rebuilt_list() {
    let dir = std::env::var("COVER_DATA").expect("COVER_DATA");
    let before = std::env::var("COVER_BEFORE").expect("COVER_BEFORE");
    let read = |d: &str, f: &str| std::fs::read_to_string(format!("{d}/{f}")).unwrap();
    let (list, _) = StylePack::from_json(&read(&dir, "styles.json")).unwrap();
    let (old, _) = StylePack::from_json(&read(&before, "styles.json")).unwrap();
    let pack = DataPack::from_json(&read(&dir, "starter.json")).unwrap();
    let reasons = Reasons::from_json(&read(&dir, "reasons.json")).unwrap();
    let old_members: BTreeMap<&str, (&Vec<i64>, &Vec<i64>)> =
        old.styles.iter().map(|s| (s.id.as_str(), (&s.core, &s.support))).collect();
    let (mut never, mut overlaps, mut invisible, mut sharing) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let none: &[i64] = &[];
    for c in &pack.champions {
        let at = scene(&pack, &list, &reasons, c.id, none);
        let offered = |k: i64| pack.tier(c.id, k) != Tier::NoData;
        // "Can start": the style suits the champion and one of its core cards is offered.
        let stars: Vec<_> = list
            .styles
            .iter()
            .filter(|s| s.fun && at.suits(s) && s.core.iter().any(|k| offered(*k)))
            .collect();
        for (i, a) in stars.iter().enumerate() {
            for b in &stars[i + 1..] {
                if a.core.iter().any(|k| b.core.contains(k) && offered(*k)) {
                    overlaps.push(format!("{}: {} x {}", c.name, a.id, b.id));
                }
            }
        }
        for s in &stars {
            let unlocks =
                s.core.iter().filter(|k| offered(**k)).any(
                    |k| matches!(at.note(*k), Some(Note::Unlocks { ref style, .. }) if *style == s.name),
                );
            let taken: Vec<i64> = s.core.iter().copied().filter(|k| offered(*k)).collect();
            let after = scene(&pack, &list, &reasons, c.id, &taken);
            let active = after.active().is_some_and(|a| a.id == s.id);
            let builds =
                s.support.iter().filter(|k| offered(**k)).any(
                    |k| matches!(after.note(*k), Some(Note::Builds { ref style, .. }) if *style == s.name),
                );
            if !unlocks {
                never.push(format!("{}: {}", c.name, s.id));
            }
            if !unlocks && !active && !builds {
                invisible.push(format!("{}: {}", c.name, s.id));
            }
        }
        // An auto chain on this champion sharing two or more members with a hand style.
        let hands: Vec<_> = list
            .styles
            .iter()
            .filter(|s| s.source == Source::Hand && s.id != "archmage-loop" && at.suits(s))
            .collect();
        for a in list.styles.iter().filter(|s| s.source == Source::Auto && s.champions.contains(&c.id)) {
            let tag = match old_members.get(a.id.as_str()) {
                None => "NEW",
                Some((core, support)) if **core == a.core && **support == a.support => "kept",
                Some(_) => "CHANGED",
            };
            for h in &hands {
                let shared: Vec<String> = a
                    .core
                    .iter()
                    .filter(|m| h.core.contains(m) || h.support.contains(m))
                    .map(|m| pack.augment(*m).map_or(m.to_string(), |x| x.name.clone()))
                    .collect();
                if shared.len() >= 2 {
                    sharing.push(format!("{} [{tag}] {} ~ {}: {}", c.name, a.id, h.id, shared.join(", ")));
                }
            }
        }
    }
    let stars = list.styles.iter().filter(|s| s.fun).count();
    let mut out = String::new();
    let mut line = |l: String| {
        out.push_str(&l);
        out.push('\n');
    };
    line(format!("COVER list v{}: {} styles ({stars} with a star)", list.version, list.styles.len()));
    line(format!("COVER star x star start overlaps (must be 0): {}", overlaps.len()));
    overlaps.iter().for_each(|l| line(format!("  OVERLAP {l}")));
    line(format!("COVER invisible (must be 0; re-check each by hand): {}", invisible.len()));
    invisible.iter().for_each(|l| line(format!("  INVISIBLE {l}")));
    line(format!("COVER never star Unlocks: {}", never.len()));
    never.iter().for_each(|l| line(format!("  NEVER {l}")));
    line(format!("COVER auto x hand sharing 2+ members: {}", sharing.len()));
    sharing.iter().for_each(|l| line(format!("  SHARED {l}")));
    match std::env::var("COVER_OUT") {
        Ok(path) => std::fs::write(path, out).expect("write COVER_OUT"),
        Err(_) => print!("{out}"),
    }
}
