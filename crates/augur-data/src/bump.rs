//! `augur-data bump`: makes data/'s play-style list, card reasons and tier pack (starter.json) win
//! over what a commit published. Augur takes a file only when its version is higher than the copy
//! it has, so a rollback (the last good files brought back at their old, lower versions) must also
//! carry a version above the bad one. After `git checkout <good> -- data`, `bump` reads the versions
//! HEAD published and raises each file whose content differs to one above; icons.bin is re-encoded
//! at the list's new version, because Augur refuses icons made for another version. The published
//! list is read as it is, so a style or an entry no app loads still counts as a difference, and a
//! file that matches but sits below what was published goes above it as well.

use crate::style_build::file_text;
use augur_core::icons::Icons;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::styles::{SCHEMA, StylePack};
use serde_json::Value;
use std::path::Path;
use std::process::{Command, Output};

/// data/'s versioned files, and the icons that go with the list, as they are on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    pub styles: String,
    pub icons: Vec<u8>,
    pub reasons: String,
    pub starter: String,
}

/// The list, the reasons and the pack as a commit has them; `None` when it has no such file.
pub struct Published {
    pub styles: Option<String>,
    pub reasons: Option<String>,
    pub starter: Option<String>,
}

pub struct Bumped {
    pub files: Files,
    /// One line per file, for the terminal.
    pub log: Vec<String>,
}

pub fn bump(current: &Files, published: &Published, rev: &str) -> Result<Bumped, String> {
    let mut styles = own_styles(&current.styles)?;
    let mut icons = Icons::decode(&current.icons).map_err(|e| format!("data/icons.bin: {e}"))?;
    if icons.version != styles.version {
        return Err(format!(
            "data/icons.bin is for v{}, but data/styles.json is v{}: take both from the same commit",
            icons.version, styles.version
        ));
    }
    let mut reasons = own_reasons(&current.reasons)?;
    let mut pack = own_pack(&current.starter)?;
    let old_styles = match &published.styles {
        Some(s) => Some(as_is(s).map_err(|e| format!("{rev}:data/styles.json: {e}"))?),
        None => None,
    };
    let old_reasons = match &published.reasons {
        Some(s) => Some(Reasons::from_json_as_is(s).map_err(|e| format!("{rev}:data/reasons.json: {e}"))?),
        None => None,
    };
    // Not `from_json`, which checks the pack: a published one that fails is what a rollback is for.
    let old_pack = match &published.starter {
        Some(s) => {
            Some(serde_json::from_str::<DataPack>(s).map_err(|e| format!("{rev}:data/starter.json: {e}"))?)
        }
        None => None,
    };

    let mut files = current.clone();
    let mut log = Vec::new();
    let mut moved = false;

    // A match below what was published goes above it too, for every file: the next build counts on
    // from this file's version, and apps take nothing that isn't above the one they hold.
    let over = old_styles.as_ref().map_or(0, |(v, _)| *v);
    // As they are: what a published list holds that no app loads still counts.
    let matches = match &old_styles {
        Some((_, old)) => as_is(&current.styles).map_err(|e| format!("data/styles.json: {e}"))?.1 == *old,
        None => false,
    };
    if matches && over <= styles.version {
        log.push(format!("data/styles.json matches {rev}: stays at v{}", styles.version));
    } else {
        let v = above(styles.version, over, "data/styles.json")?;
        let why = moves("data/styles.json", styles.version, v, over, matches, rev);
        log.push(format!("{why}; data/icons.bin re-encoded at v{v}"));
        styles.version = v;
        icons.version = v;
        files.styles = file_text(&styles);
        files.icons = icons.encode();
        moved = true;
    }

    let over = old_reasons.as_ref().map_or(0, |r| r.version);
    let matches = old_reasons.as_ref().is_some_and(|old| {
        let mut r = reasons.clone();
        r.version = old.version;
        r == *old
    });
    if matches && over <= reasons.version {
        log.push(format!("data/reasons.json matches {rev}: stays at v{}", reasons.version));
    } else {
        let v = above(reasons.version, over, "data/reasons.json")?;
        log.push(moves("data/reasons.json", reasons.version, v, over, matches, rev));
        reasons.version = v;
        files.reasons = reasons.to_json() + "\n";
        moved = true;
    }

    let over = old_pack.as_ref().map_or(0, |p| p.version);
    let matches = old_pack.as_ref().is_some_and(|old| {
        let mut p = pack.clone();
        p.version = old.version;
        p == *old
    });
    if matches && over <= pack.version {
        log.push(format!("data/starter.json matches {rev}: stays at v{}", pack.version));
    } else {
        let v = above(pack.version, over, "data/starter.json")?;
        log.push(moves("data/starter.json", pack.version, v, over, matches, rev));
        pack.version = v;
        files.starter = pack.to_json() + "\n";
        moved = true;
    }

    if !moved {
        return Err(format!(
            "nothing to bump: data/styles.json, data/reasons.json and data/starter.json match {rev}"
        ));
    }
    Ok(Bumped { files, log })
}

/// The working copy's list. Bump writes it back in the build's layout, so it must read back whole.
fn own_styles(text: &str) -> Result<StylePack, String> {
    let (p, _) = StylePack::from_json(text).map_err(|e| format!("data/styles.json: {e}"))?;
    only_layout_differs("data/styles.json", text, &file_text(&p))?;
    Ok(p)
}

/// The working copy's card reasons, which bump also writes back.
fn own_reasons(text: &str) -> Result<Reasons, String> {
    let r = Reasons::from_json(text).map_err(|e| format!("data/reasons.json: {e}"))?;
    only_layout_differs("data/reasons.json", text, &r.to_json())?;
    Ok(r)
}

/// The working copy's pack, which bump also writes back. `to_json` always writes `version`; a copy from
/// before versions has none, so the comparison leaves it out of the rewrite for such a copy.
fn own_pack(text: &str) -> Result<DataPack, String> {
    let p = DataPack::from_json(text).map_err(|e| format!("data/starter.json: {e}"))?;
    let mut rewritten: Value = serde_json::from_str(&p.to_json()).expect("a pack serializes to JSON");
    let had = serde_json::from_str::<Value>(text).ok().is_some_and(|v| v.get("version").is_some());
    if !had {
        rewritten.as_object_mut().expect("an object").remove("version");
    }
    only_layout_differs("data/starter.json", text, &rewritten.to_string())?;
    Ok(p)
}

/// A list as it is, for its version and content: a JSON object with a schema this build reads and a
/// version, and everything else it holds, with the version taken out. Nothing is dropped, so a style,
/// a champion or an entry no app loads still makes a published list differ (`StylePack::from_json`
/// drops them, and a rollback over one would find nothing to bump).
fn as_is(text: &str) -> Result<(u64, Value), String> {
    let mut value: Value = serde_json::from_str(text).map_err(|e| format!("styles: {e}"))?;
    let top = value.as_object_mut().ok_or("styles: not an object")?;
    let schema = top.get("schema").and_then(Value::as_u64).ok_or("styles: no schema number")?;
    if schema == 0 || schema > u64::from(SCHEMA) {
        return Err(format!("styles: schema {schema} (this Augur reads up to {SCHEMA})"));
    }
    let version = top.remove("version").and_then(|v| v.as_u64()).ok_or("styles: no version number")?;
    Ok((version, value))
}

/// The line for a file going from `own` to `v`: what `rev` published (at `over`) differs, or it
/// matches but sits above this one.
fn moves(name: &str, own: u64, v: u64, over: u64, matches: bool, rev: &str) -> String {
    if matches {
        format!("{name} matches {rev}, but {rev}'s v{over} is above it: v{own} → v{v}")
    } else {
        format!("{name} v{own} → v{v} (v{over} at {rev})")
    }
}

/// One above both the working copy's version and the published one: apps take only a higher one.
fn above(own: u64, published: u64, name: &str) -> Result<u64, String> {
    let top = own.max(published);
    top.checked_add(1).ok_or_else(|| format!("{name}: v{top} can't go any higher"))
}

/// Bump rewrites a file through its type. That may change the layout (an older build's file
/// comes back in today's), but nothing the file says: a field the type doesn't know, or an entry
/// it would drop, is refused.
fn only_layout_differs(name: &str, text: &str, rewritten: &str) -> Result<(), String> {
    let value = |s: &str| serde_json::from_str::<Value>(s).map_err(|e| format!("{name}: {e}"));
    if value(text)? != value(rewritten)? {
        return Err(format!(
            "{name} holds something augur-data build doesn't write, so bump would change it"
        ));
    }
    Ok(())
}

/// `data/<name>` as commit `rev` has it, or `None` when that commit has no such file.
pub fn git_show(data_dir: &Path, rev: &str, name: &str) -> Result<Option<String>, String> {
    let git = |args: &[&str]| -> Result<Output, String> {
        Command::new("git").arg("-C").arg(data_dir).args(args).output().map_err(|e| format!("git: {e}"))
    };
    let commit = format!("{rev}^{{commit}}");
    if rev.starts_with('-') || !git(&["rev-parse", "--verify", "--quiet", &commit])?.status.success() {
        return Err(format!("{rev} isn't a commit"));
    }
    let path = format!("{rev}:./{name}");
    if !git(&["cat-file", "-e", &path])?.status.success() {
        return Ok(None);
    }
    let out = git(&["show", &path])?;
    if !out.status.success() {
        return Err(format!("git show {path}: {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map(Some).map_err(|e| format!("{path}: not UTF-8: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: &str = include_str!("../../../data/styles.json");
    const ICONS: &[u8] = include_bytes!("../../../data/icons.bin");
    const REASONS: &str = include_str!("../../../data/reasons.json");
    const STARTER: &str = include_str!("../../../data/starter.json");

    fn shipped() -> Files {
        Files {
            styles: STYLES.into(),
            icons: ICONS.to_vec(),
            reasons: REASONS.into(),
            starter: STARTER.into(),
        }
    }

    /// The shipped pack at `version`, `seq_up` AramHex seqs on.
    fn starter_v(version: u64, seq_up: u64) -> String {
        let mut p = DataPack::from_json(STARTER).unwrap();
        p.version = version;
        p.aramhex_seq += seq_up;
        p.to_json() + "\n"
    }

    fn styles_v(version: u64, play: &str) -> String {
        let (mut p, _) = StylePack::from_json(STYLES).unwrap();
        p.version = version;
        p.styles[0].play = play.into();
        file_text(&p)
    }

    fn reasons_v(version: u64, extra: &str) -> String {
        let mut r = Reasons::from_json(REASONS).unwrap();
        r.version = version;
        r.strings.push(extra.into());
        r.to_json() + "\n"
    }

    fn version_of_styles(s: &str) -> u64 {
        StylePack::from_json(s).unwrap().0.version
    }

    #[test]
    fn a_reverted_list_goes_one_above_what_was_published() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let bad = styles_v(now.version + 1, "a bad play line");
        let published =
            Published { styles: Some(bad), reasons: Some(REASONS.into()), starter: Some(STARTER.into()) };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 2);
        let icons = Icons::decode(&out.files.icons).unwrap();
        assert_eq!(icons.version, now.version + 2, "icons follow the list");
        assert_eq!(icons.png, Icons::decode(ICONS).unwrap().png, "only the version changes");
        assert_eq!(out.files.reasons, REASONS, "reasons match HEAD, so they stay");
        let (mut back, _) = StylePack::from_json(&out.files.styles).unwrap();
        assert_eq!(file_text(&back), out.files.styles, "the bumped list is as the build writes it");
        back.version = now.version;
        assert_eq!(back, now, "the content is the reverted one");
        assert!(out.log[0].contains(&format!("v{} → v{}", now.version, now.version + 2)), "{:?}", out.log);
    }

    #[test]
    fn reverted_reasons_go_one_above_and_leave_the_list_alone() {
        let now = Reasons::from_json(REASONS).unwrap();
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(reasons_v(now.version + 3, "a bad line")),
            starter: Some(STARTER.into()),
        };
        let out = bump(&shipped(), &published, "abc123").unwrap();
        assert_eq!(Reasons::from_json(&out.files.reasons).unwrap().version, now.version + 4);
        assert_eq!(out.files.styles, STYLES);
        assert_eq!(out.files.icons, ICONS);
        assert!(out.log.iter().any(|l| l.contains("matches abc123")), "{:?}", out.log);
    }

    #[test]
    fn a_matching_pack_moves_only_when_it_is_below_what_was_published() {
        // The same content at another version: below what was published it goes above it, and at
        // or above it the file stays.
        let at = |version| starter_v(version, 0);
        let published = |v| Published {
            styles: Some(STYLES.into()),
            reasons: Some(reasons_v(Reasons::from_json(REASONS).unwrap().version + 1, "x")),
            starter: Some(at(v)),
        };
        let out = bump(&Files { starter: at(2), ..shipped() }, &published(5), "HEAD").unwrap();
        assert_eq!(DataPack::from_json(&out.files.starter).unwrap().version, 6);
        let says = "data/starter.json matches HEAD, but HEAD's v5 is above it: v2 → v6";
        assert!(out.log.iter().any(|l| l == says), "{:?}", out.log);
        let out = bump(&Files { starter: at(7), ..shipped() }, &published(5), "HEAD").unwrap();
        assert_eq!(out.files.starter, at(7));
    }

    #[test]
    fn a_reverted_pack_goes_one_above_what_was_published() {
        let now = DataPack::from_json(STARTER).unwrap();
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(REASONS.into()),
            starter: Some(starter_v(now.version + 3, 1)),
        };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        let back = DataPack::from_json(&out.files.starter).unwrap();
        assert_eq!(back.version, now.version + 4);
        assert_eq!(back.aramhex_seq, now.aramhex_seq, "the content is the reverted one");
        assert_eq!(out.files.styles, STYLES, "the list matches HEAD, so it stays");
        assert!(out.log.iter().any(|l| l.starts_with("data/starter.json v")), "{:?}", out.log);
        assert_eq!(out.files.starter, back.to_json() + "\n", "the bumped pack is as the build writes it");
    }

    #[test]
    fn a_published_pack_that_fails_its_checks_is_still_bumped_over() {
        // The rollback after a bad hand push: HEAD's pack parses, but no app would load it.
        let now = DataPack::from_json(STARTER).unwrap();
        let mut bad = now.clone();
        bad.version = now.version + 3;
        bad.augments.swap(0, 1);
        let bad = bad.to_json() + "\n";
        assert!(DataPack::from_json(&bad).is_err(), "apps refuse it");
        let published =
            Published { styles: Some(STYLES.into()), reasons: Some(REASONS.into()), starter: Some(bad) };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(DataPack::from_json(&out.files.starter).unwrap().version, now.version + 4);
    }

    #[test]
    fn a_pack_that_matches_what_was_published_stays() {
        let mut published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(REASONS.into()),
            starter: Some(STARTER.into()),
        };
        published.reasons = Some(reasons_v(Reasons::from_json(REASONS).unwrap().version + 1, "x"));
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(out.files.starter, STARTER);
        assert!(
            out.log.iter().any(|l| l.starts_with("data/starter.json matches HEAD: stays at v")),
            "{:?}",
            out.log
        );
    }

    #[test]
    fn a_pack_from_before_versions_bumps_to_one_above() {
        // A rollback to a commit from before the pack had a version brings back a file without one.
        let now = DataPack::from_json(STARTER).unwrap();
        let mut unversioned: Value = serde_json::from_str(STARTER).unwrap();
        unversioned.as_object_mut().unwrap().remove("version");
        let files = Files { starter: serde_json::to_string_pretty(&unversioned).unwrap(), ..shipped() };
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(REASONS.into()),
            starter: Some(starter_v(3, 1)),
        };
        let out = bump(&files, &published, "HEAD").unwrap();
        let written: Value = serde_json::from_str(&out.files.starter).unwrap();
        assert_eq!(written["version"], 4);
        let mut back = DataPack::from_json(&out.files.starter).unwrap();
        back.version = now.version;
        assert_eq!(back, now, "the content is the current one");
    }

    #[test]
    fn a_published_file_with_a_line_no_app_can_show_is_still_bumped_over() {
        // The rollback after a bad data push: HEAD's file is read only for its version and content.
        let now = Reasons::from_json(REASONS).unwrap();
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(reasons_v(now.version + 3, "A bell\u{7}")),
            starter: Some(STARTER.into()),
        };
        let out = bump(&shipped(), &published, "abc123").unwrap();
        assert_eq!(Reasons::from_json(&out.files.reasons).unwrap().version, now.version + 4);
    }

    #[test]
    fn a_working_copy_already_above_what_was_published_still_goes_up_by_one() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let published = Published {
            styles: Some(styles_v(1, "old")),
            reasons: Some(REASONS.into()),
            starter: Some(STARTER.into()),
        };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 1);
    }

    #[test]
    fn a_file_the_commit_did_not_have_counts_as_version_zero() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let out = bump(
            &shipped(),
            &Published { styles: None, reasons: Some(REASONS.into()), starter: Some(STARTER.into()) },
            "HEAD",
        )
        .unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 1);
    }

    #[test]
    fn nothing_to_roll_back_is_an_error() {
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(REASONS.into()),
            starter: Some(STARTER.into()),
        };
        let e = bump(&shipped(), &published, "HEAD").err().unwrap();
        assert_eq!(
            e,
            "nothing to bump: data/styles.json, data/reasons.json and data/starter.json match HEAD"
        );
    }

    #[test]
    fn a_file_in_another_layout_comes_back_in_the_builds() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let spaced = Files { styles: STYLES.replace("\n", "\n "), ..shipped() };
        let published =
            Published { styles: None, reasons: Some(REASONS.into()), starter: Some(STARTER.into()) };
        let out = bump(&spaced, &published, "HEAD").unwrap();
        let (mut back, _) = StylePack::from_json(&out.files.styles).unwrap();
        assert_eq!(file_text(&back), out.files.styles);
        back.version = now.version;
        assert_eq!(back, now);
    }

    #[test]
    fn a_file_bump_would_change_or_mismatched_icons_are_refused() {
        let published = Published { styles: None, reasons: None, starter: Some(STARTER.into()) };
        let extra = Files { styles: STYLES.replacen('{', "{\n  \"extra\": 1,", 1), ..shipped() };
        assert!(bump(&extra, &published, "HEAD").err().unwrap().contains("bump would change it"));
        let extra = Files { reasons: REASONS.replacen('{', "{\n  \"extra\": 1,", 1), ..shipped() };
        assert!(bump(&extra, &published, "HEAD").err().unwrap().contains("data/reasons.json holds"));
        let mut icons = Icons::decode(ICONS).unwrap();
        icons.version += 1;
        let off = Files { icons: icons.encode(), ..shipped() };
        assert!(bump(&off, &published, "HEAD").err().unwrap().contains("icons.bin is for"));
        let broken = Files { reasons: "{".into(), ..shipped() };
        assert!(bump(&broken, &published, "HEAD").err().unwrap().contains("data/reasons.json"));
        let extra = Files { starter: STARTER.replacen('{', "{\n  \"extra\": 1,", 1), ..shipped() };
        assert!(bump(&extra, &published, "HEAD").err().unwrap().contains("data/starter.json holds"));
        let published = Published { styles: None, reasons: None, starter: Some("{".into()) };
        assert!(bump(&shipped(), &published, "HEAD").err().unwrap().starts_with("HEAD:data/starter.json: "));
    }

    /// The shipped list at `version`, with `edit` made to it as plain JSON: what a bad push could
    /// publish, which no build would write.
    fn styles_edited(version: u64, edit: impl FnOnce(&mut Value)) -> String {
        let mut v: Value = serde_json::from_str(STYLES).unwrap();
        v["version"] = version.into();
        edit(&mut v);
        serde_json::to_string_pretty(&v).unwrap()
    }

    /// One more style: a copy of the first, with its id and `field` set.
    fn with_extra_style(v: &mut Value, id: &str, field: &str, text: &str) {
        let mut extra = v["styles"][0].clone();
        extra["id"] = id.into();
        extra[field] = text.into();
        v["styles"].as_array_mut().unwrap().push(extra);
    }

    /// An edit to a list as JSON. A fn pointer, so each closure's `&mut Value` is for any lifetime.
    type Edit = fn(&mut Value);

    #[test]
    fn a_published_list_with_something_no_app_loads_is_still_bumped_over() {
        // The rollback after a bad push that only added what apps drop: read through
        // StylePack::from_json the two lists matched, and there was "nothing to bump". Published at
        // the working copy's own version, so only the content can tell them apart.
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let edits: &[(&str, Edit)] = &[
            ("a style with a blank name", |v| with_extra_style(v, "blank-name", "name", "  ")),
            ("a style with a blank play", |v| with_extra_style(v, "blank-play", "play", " ")),
            ("a style named with a control character", |v| {
                with_extra_style(v, "a-bell", "name", "A bell\u{7}")
            }),
            ("a style with a why no app shows", |v| {
                // On a style with no why of its own, so that dropping the bad one leaves it as it was.
                let styles = v["styles"].as_array_mut().unwrap();
                let quiet = styles.iter_mut().find(|s| s.get("why").is_none()).expect("a style with no why");
                quiet["why"] = "Refunds\u{2029}it".into();
            }),
            ("a champion entry that doesn't parse", |v| v["champions"]["424242"] = "not a champion".into()),
            ("an unreadable build entry", |v| {
                v["champions"]["1"]["builds"].as_array_mut().unwrap().push("not a build".into())
            }),
        ];
        for &(what, edit) in edits {
            let (loaded, _) = StylePack::from_json(&styles_edited(now.version, edit)).unwrap();
            assert_eq!(loaded, now, "{what}: apps see today's list");
        }
        for &(what, edit) in edits {
            let published = Published {
                styles: Some(styles_edited(now.version, edit)),
                reasons: Some(REASONS.into()),
                starter: Some(STARTER.into()),
            };
            let out = bump(&shipped(), &published, "HEAD").unwrap_or_else(|e| panic!("{what}: {e}"));
            assert_eq!(version_of_styles(&out.files.styles), now.version + 1, "{what}");
            assert_eq!(Icons::decode(&out.files.icons).unwrap().version, now.version + 1, "{what}");
            assert_eq!(out.files.reasons, REASONS, "{what}: the reasons match, so they stay");
        }
    }

    #[test]
    fn a_published_list_no_app_could_read_is_bumped_over_and_one_without_a_version_is_refused() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let refused = styles_edited(now.version, |v| v["styles"] = "not a list".into());
        assert!(StylePack::from_json(&refused).is_err(), "apps refuse it whole");
        let published =
            Published { styles: Some(refused), reasons: Some(REASONS.into()), starter: Some(STARTER.into()) };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 1);
        // Without a version, a schema this build reads, or JSON at all, there's nothing to go above.
        let cases = [
            (
                styles_edited(1, |v| drop(v.as_object_mut().unwrap().remove("version"))),
                "HEAD:data/styles.json: styles: no version number",
            ),
            (
                styles_edited(1, |v| v["version"] = "14".into()),
                "HEAD:data/styles.json: styles: no version number",
            ),
            (
                styles_edited(1, |v| drop(v.as_object_mut().unwrap().remove("schema"))),
                "HEAD:data/styles.json: styles: no schema number",
            ),
            (
                styles_edited(1, |v| v["schema"] = 2.into()),
                "HEAD:data/styles.json: styles: schema 2 (this Augur reads up to 1)",
            ),
            (styles_edited(1, |v| v["schema"] = 0.into()), "HEAD:data/styles.json: styles: schema 0"),
            ("[1, 2]".to_string(), "HEAD:data/styles.json: styles: not an object"),
            ("{".to_string(), "HEAD:data/styles.json: styles: "),
        ];
        for (text, says) in cases {
            let published = Published {
                styles: Some(text),
                reasons: Some(REASONS.into()),
                starter: Some(STARTER.into()),
            };
            let e = bump(&shipped(), &published, "HEAD").err().unwrap();
            assert!(e.contains(says), "{says}: {e}");
        }
    }

    #[test]
    fn a_version_that_can_t_go_any_higher_is_refused() {
        let at_the_top = styles_edited(u64::MAX, |v| with_extra_style(v, "more", "name", "More"));
        let published = Published {
            styles: Some(at_the_top),
            reasons: Some(REASONS.into()),
            starter: Some(STARTER.into()),
        };
        let e = bump(&shipped(), &published, "HEAD").err().unwrap();
        assert_eq!(e, format!("data/styles.json: v{} can't go any higher", u64::MAX));
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(reasons_v(u64::MAX, "more")),
            starter: Some(STARTER.into()),
        };
        let e = bump(&shipped(), &published, "HEAD").err().unwrap();
        assert_eq!(e, format!("data/reasons.json: v{} can't go any higher", u64::MAX));
    }

    #[test]
    fn a_matching_file_below_what_was_published_still_goes_above_it() {
        // A rollback from an older commit than the one published: the content matches, but apps
        // hold the higher version, and the next build counts on from this file's. The new version
        // is above both, with the working copy at the shipped version or itself above it.
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let reasons = Reasons::from_json(REASONS).unwrap();
        for ahead in [0, 2] {
            let mut list = now.clone();
            list.version += ahead;
            let mut icons = Icons::decode(ICONS).unwrap();
            icons.version = list.version;
            let mut own = reasons.clone();
            own.version += ahead;
            let files = Files {
                styles: file_text(&list),
                icons: icons.encode(),
                reasons: own.to_json() + "\n",
                starter: STARTER.into(),
            };
            let pack_stays = format!(
                "data/starter.json matches HEAD: stays at v{}",
                DataPack::from_json(STARTER).unwrap().version
            );
            let at_own = Published {
                styles: Some(styles_edited(list.version, |_| {})),
                reasons: Some(REASONS.into()),
                starter: Some(STARTER.into()),
            };
            let e = bump(&files, &at_own, "HEAD").err().unwrap();
            assert!(e.contains("nothing to bump"), "ahead {ahead}: the content matches: {e}");

            let published = Published {
                styles: Some(styles_edited(now.version + 3, |_| {})),
                reasons: Some(REASONS.into()),
                starter: Some(STARTER.into()),
            };
            let out = bump(&files, &published, "HEAD").unwrap();
            let v = version_of_styles(&out.files.styles);
            assert!(v > now.version + 3 && v > list.version, "v{v}, ahead {ahead}");
            assert_eq!(v, now.version + 4);
            assert_eq!(Icons::decode(&out.files.icons).unwrap().version, v, "icons follow the list");
            assert_eq!(out.files.reasons, files.reasons, "the reasons aren't below what was published");
            // The line says why a list that matches still moves.
            let over = now.version + 3;
            let says = [
                format!(
                    "data/styles.json matches HEAD, but HEAD's v{over} is above it: v{} → v{v}; \
                     data/icons.bin re-encoded at v{v}",
                    list.version
                ),
                format!("data/reasons.json matches HEAD: stays at v{}", own.version),
                pack_stays.clone(),
            ];
            assert_eq!(out.log, says, "ahead {ahead}");

            let mut higher = reasons.clone();
            higher.version += 3;
            let published = Published {
                styles: Some(STYLES.into()),
                reasons: Some(higher.to_json() + "\n"),
                starter: Some(STARTER.into()),
            };
            let out = bump(&files, &published, "HEAD").unwrap();
            let v = Reasons::from_json(&out.files.reasons).unwrap().version;
            assert!(v > higher.version && v > own.version, "v{v}, ahead {ahead}");
            assert_eq!(v, reasons.version + 4);
            assert_eq!(out.files.styles, files.styles, "the list isn't below what was published");
            assert_eq!(out.files.icons, files.icons);
            let says = [
                format!("data/styles.json matches HEAD: stays at v{}", list.version),
                format!(
                    "data/reasons.json matches HEAD, but HEAD's v{} is above it: v{} → v{v}",
                    higher.version, own.version
                ),
                pack_stays,
            ];
            assert_eq!(out.log, says, "ahead {ahead}");
        }
    }

    #[test]
    fn the_same_list_in_another_layout_still_matches() {
        // Through a Value and back, the keys come out sorted (the build writes `schema` first) and
        // every list item on its own line; the indent changes on top. At the same version, nothing
        // moves.
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let relaid = styles_edited(now.version, |_| {}).replace('\n', "\n   ");
        assert_ne!(relaid.replace(char::is_whitespace, ""), STYLES.replace(char::is_whitespace, ""));
        let published =
            Published { styles: Some(relaid), reasons: Some(REASONS.into()), starter: Some(STARTER.into()) };
        let e = bump(&shipped(), &published, "HEAD").err().unwrap();
        assert!(e.contains("nothing to bump"), "{e}");
    }

    /// A throwaway repo with data/styles.json committed.
    fn repo(name: &str) -> crate::testkit::TempDir {
        let dir = crate::testkit::temp_dir(&format!("bump-{name}"));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/styles.json"), "first").unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&*dir)
                .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        git(&["add", "data"]);
        git(&["commit", "-q", "-m", "first"]);
        std::fs::write(dir.join("data/styles.json"), "working copy").unwrap();
        dir
    }

    #[test]
    fn git_show_reads_the_committed_file_not_the_working_copy() {
        let dir = repo("show");
        let data = dir.join("data");
        assert_eq!(git_show(&data, "HEAD", "styles.json").unwrap().as_deref(), Some("first"));
        assert_eq!(git_show(&data, "HEAD", "reasons.json").unwrap(), None);
        assert!(git_show(&data, "no-such-rev", "styles.json").unwrap_err().contains("isn't a commit"));
        assert!(git_show(&data, "--output=x", "styles.json").unwrap_err().contains("isn't a commit"));
    }
}
