//! `augur-data bump`: makes data/'s play-style list and card reasons win over what a commit
//! published. Augur takes a file only when its version is higher than the copy it has, so a
//! rollback (the last good files brought back at their old, lower versions) must also carry a
//! version above the bad one. After `git checkout <good> -- data`, `bump` reads the versions HEAD
//! published and raises each file whose content differs to one above; icons.bin is re-encoded at
//! the list's new version, because Augur refuses icons made for another version.

use crate::style_build::file_text;
use augur_core::icons::Icons;
use augur_core::reasons::Reasons;
use augur_core::styles::StylePack;
use std::path::Path;
use std::process::{Command, Output};

/// data/'s three versioned files as they are on disk.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    pub styles: String,
    pub icons: Vec<u8>,
    pub reasons: String,
}

/// The list and the reasons as a commit has them; `None` when it has no such file.
pub struct Published {
    pub styles: Option<String>,
    pub reasons: Option<String>,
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
    let old_styles = match &published.styles {
        Some(s) => Some(StylePack::from_json(s).map_err(|e| format!("{rev}:data/styles.json: {e}"))?.0),
        None => None,
    };
    let old_reasons = match &published.reasons {
        Some(s) => Some(Reasons::from_json_as_is(s).map_err(|e| format!("{rev}:data/reasons.json: {e}"))?),
        None => None,
    };

    let mut files = current.clone();
    let mut log = Vec::new();
    let mut moved = false;

    let over = old_styles.as_ref().map_or(0, |p| p.version);
    let same = old_styles.as_ref().is_some_and(|old| {
        let mut s = styles.clone();
        s.version = old.version;
        s == *old
    });
    if same {
        log.push(format!("data/styles.json matches {rev}: stays at v{}", styles.version));
    } else {
        let v = styles.version.max(over) + 1;
        log.push(format!(
            "data/styles.json v{} → v{v} (v{over} at {rev}); data/icons.bin re-encoded at v{v}",
            styles.version
        ));
        styles.version = v;
        icons.version = v;
        files.styles = file_text(&styles);
        files.icons = icons.encode();
        moved = true;
    }

    let over = old_reasons.as_ref().map_or(0, |r| r.version);
    let same = old_reasons.as_ref().is_some_and(|old| {
        let mut r = reasons.clone();
        r.version = old.version;
        r == *old
    });
    if same {
        log.push(format!("data/reasons.json matches {rev}: stays at v{}", reasons.version));
    } else {
        let v = reasons.version.max(over) + 1;
        log.push(format!("data/reasons.json v{} → v{v} (v{over} at {rev})", reasons.version));
        reasons.version = v;
        files.reasons = reasons.to_json() + "\n";
        moved = true;
    }

    if !moved {
        return Err(format!("nothing to bump: data/styles.json and data/reasons.json match {rev}"));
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

/// Bump rewrites a file through its type. That may change the layout (an older build's file
/// comes back in today's), but nothing the file says: a field the type doesn't know, or an entry
/// it would drop, is refused.
fn only_layout_differs(name: &str, text: &str, rewritten: &str) -> Result<(), String> {
    let value = |s: &str| serde_json::from_str::<serde_json::Value>(s).map_err(|e| format!("{name}: {e}"));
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

    fn shipped() -> Files {
        Files { styles: STYLES.into(), icons: ICONS.to_vec(), reasons: REASONS.into() }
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
        let published = Published { styles: Some(bad), reasons: Some(REASONS.into()) };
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
        };
        let out = bump(&shipped(), &published, "abc123").unwrap();
        assert_eq!(Reasons::from_json(&out.files.reasons).unwrap().version, now.version + 4);
        assert_eq!(out.files.styles, STYLES);
        assert_eq!(out.files.icons, ICONS);
        assert!(out.log.iter().any(|l| l.contains("matches abc123")), "{:?}", out.log);
    }

    #[test]
    fn a_published_file_with_a_line_no_app_can_show_is_still_bumped_over() {
        // The rollback after a bad data push: HEAD's file is read only for its version and content.
        let now = Reasons::from_json(REASONS).unwrap();
        let published = Published {
            styles: Some(STYLES.into()),
            reasons: Some(reasons_v(now.version + 3, "A bell\u{7}")),
        };
        let out = bump(&shipped(), &published, "abc123").unwrap();
        assert_eq!(Reasons::from_json(&out.files.reasons).unwrap().version, now.version + 4);
    }

    #[test]
    fn a_working_copy_already_above_what_was_published_still_goes_up_by_one() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let published = Published { styles: Some(styles_v(1, "old")), reasons: Some(REASONS.into()) };
        let out = bump(&shipped(), &published, "HEAD").unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 1);
    }

    #[test]
    fn a_file_the_commit_did_not_have_counts_as_version_zero() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let out =
            bump(&shipped(), &Published { styles: None, reasons: Some(REASONS.into()) }, "HEAD").unwrap();
        assert_eq!(version_of_styles(&out.files.styles), now.version + 1);
    }

    #[test]
    fn nothing_to_roll_back_is_an_error() {
        let published = Published { styles: Some(STYLES.into()), reasons: Some(REASONS.into()) };
        let e = bump(&shipped(), &published, "HEAD").err().unwrap();
        assert!(e.contains("nothing to bump"), "{e}");
    }

    #[test]
    fn a_file_in_another_layout_comes_back_in_the_builds() {
        let (now, _) = StylePack::from_json(STYLES).unwrap();
        let spaced = Files { styles: STYLES.replace("\n", "\n "), ..shipped() };
        let published = Published { styles: None, reasons: Some(REASONS.into()) };
        let out = bump(&spaced, &published, "HEAD").unwrap();
        let (mut back, _) = StylePack::from_json(&out.files.styles).unwrap();
        assert_eq!(file_text(&back), out.files.styles);
        back.version = now.version;
        assert_eq!(back, now);
    }

    #[test]
    fn a_file_bump_would_change_or_mismatched_icons_are_refused() {
        let published = Published { styles: None, reasons: None };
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
    }

    /// A throwaway repo with data/styles.json committed.
    fn repo(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("augur-data-bump-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("data/styles.json"), "first").unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&dir)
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
        std::fs::remove_dir_all(dir).unwrap();
    }
}
