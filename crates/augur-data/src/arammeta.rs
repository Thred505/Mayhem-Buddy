//! AramMeta (github.com/Lanternko/arammeta; credit "Data: AramMeta"), read from GitHub only, never
//! arammeta.com, and lightly: one build reads main's commit from git's ref list, then
//! tier-list.json at that commit (`Repo::fetch`), and parses it once for every reader. Destiny's
//! reader (`Repo::destiny`) takes each champion's Weapon of Destiny pick: the item, the share of the
//! champion's Weapon of Destiny games that hold it and those games' win rate. Another reader adds its
//! files at `Repo::commit` (`file_url`), read only when it asks. The list keeps the chosen items and
//! the rates it shows; nothing else ships.

use crate::items::base_id;
use augur_core::fetch::Fetch;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub const REPO_URL: &str = "https://github.com/Lanternko/arammeta";
/// The repo's refs, as `git ls-remote` reads them. Not GitHub's REST API, whose limit of 60 calls
/// an hour without a login is shared by everyone behind the same address.
pub const REFS_URL: &str = "https://github.com/Lanternko/arammeta.git/info/refs?service=git-upload-pack";
pub const TIER_LIST: &str = "docs/api/tier-list.json";
/// Download caps: the ref list is 13 KB and tier-list.json 1.1 MB (2026-12-16).
pub const REFS_MAX_BYTES: u64 = 1024 * 1024;
pub const TIER_LIST_MAX_BYTES: u64 = 8 * 1024 * 1024;
/// A pick shows only when this share of the champion's Weapon of Destiny games hold it.
pub const MIN_BEST_PICK: f64 = 0.20;

/// A commit id: 40 lowercase hex digits.
pub fn is_commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// `path` in the repo at `commit`.
pub fn file_url(commit: &str, path: &str) -> String {
    format!("https://raw.githubusercontent.com/Lanternko/arammeta/{commit}/{path}")
}

/// `refs/heads/main`'s commit in git's ref list: lines of a length in 4 hex digits, a commit, a space
/// and the ref's name. The first ref's line also starts with a flush ("0000") and carries the
/// server's options after a NUL.
pub fn main_commit(refs: &[u8]) -> Result<String, String> {
    String::from_utf8_lossy(refs)
        .lines()
        .filter_map(|line| line.split('\0').next()?.split_once(' '))
        .find(|(_, name)| *name == "refs/heads/main")
        .and_then(|(left, _)| match left.len() {
            44 => left.get(4..),
            48 => left.get(8..),
            _ => None,
        })
        .filter(|sha| is_commit(sha))
        .map(str::to_string)
        .ok_or_else(|| "AramMeta's ref list names no main commit".to_string())
}

/// AramMeta at `commit`: tier-list.json, read and parsed once, for `patch` (its `patch_prefix`).
#[derive(Debug)]
pub struct Repo {
    pub commit: String,
    pub patch: String,
    tier_list: Value,
}

impl Repo {
    /// tier-list.json at `pin`, or at main's commit (one more small read).
    pub fn fetch(fetch: &dyn Fetch, pin: Option<&str>) -> Result<Repo, String> {
        let commit = match pin {
            Some(sha) if !is_commit(sha) => {
                return Err(format!("--arammeta-commit {sha:?} isn't a commit id"));
            }
            Some(sha) => sha.to_string(),
            None => main_commit(&fetch.get_capped(REFS_URL, REFS_MAX_BYTES)?)?,
        };
        let bytes = fetch.get_capped(&file_url(&commit, TIER_LIST), TIER_LIST_MAX_BYTES)?;
        Repo::read(commit, &bytes)
    }

    /// tier-list.json's `bytes`, at `commit`.
    pub fn read(commit: String, bytes: &[u8]) -> Result<Repo, String> {
        if !is_commit(&commit) {
            return Err(format!("AramMeta's commit {commit:?} isn't a commit id"));
        }
        let tier_list: Value =
            serde_json::from_slice(bytes).map_err(|e| format!("AramMeta {TIER_LIST}: {e}"))?;
        let patch = tier_list.get("patch_prefix").and_then(Value::as_str);
        let patch = patch.ok_or_else(|| format!("AramMeta's {TIER_LIST} has no patch"))?.to_string();
        Ok(Repo { commit, patch, tier_list })
    }

    /// Champion id -> its Weapon of Destiny pick. An error when tier-list.json isn't this shape or has
    /// no pick that reads: the build then shows AramHex's item alone.
    pub fn destiny(&self) -> Result<Picks, String> {
        let champs = self.tier_list.get("champs").and_then(Value::as_object);
        let champs = champs.ok_or_else(|| format!("AramMeta's {TIER_LIST} has no champs"))?;
        let mut out = Picks::default();
        for (cid, c) in champs {
            let Some(d) = c.get("destinyItem").filter(|d| !d.is_null()) else { continue };
            let Ok(champion) = cid.parse::<i64>() else {
                out.unread += 1;
                continue;
            };
            if d.get("prev").and_then(Value::as_bool) == Some(true) {
                out.carried.insert(champion);
                continue;
            }
            let share = |key: &str| d.get(key).and_then(Value::as_f64).filter(|x| (0.0..=1.0).contains(x));
            match (d.get("id").and_then(Value::as_i64), share("pick"), share("wr")) {
                (Some(id), Some(pick), Some(wr)) => {
                    out.by_champion.insert(champion, Pick { item: base_id(id), pick, wr });
                }
                _ => out.unread += 1,
            }
        }
        if out.by_champion.is_empty() {
            return Err(format!("AramMeta's {TIER_LIST} has no pick that reads"));
        }
        Ok(out)
    }
}

/// A champion's pick: the item (by `base_id`, so copies and transformed items are the item you buy),
/// its share of the champion's Weapon of Destiny games, and those games' win rate (both 0..=1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub item: i64,
    pub pick: f64,
    pub wr: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub by_champion: BTreeMap<i64, Pick>,
    /// Champions whose pick AramMeta carried over from the patch before (`prev`): left out.
    pub carried: BTreeSet<i64>,
    /// Picks that don't read (no item id, a share or rate outside 0..=1): left out.
    pub unread: usize,
}

/// A share as basis points (0.6025 → 6025); `None` outside 0..=1.
pub fn rate_bp(share: f64) -> Option<u16> {
    (0.0..=1.0).contains(&share).then(|| (share * 10_000.0).round() as u16)
}

/// The picks Destiny uses from `repo` for the build's `patch`, and the review lines (each starts
/// "arammeta: "): none when it reads; otherwise empty picks and why, and the caller adds "; Destiny
/// shows AramHex's item alone". With `pinned` (a commit given to build a list again exactly), such a
/// line is an error instead: the build stops rather than make a different list.
pub fn picks_for(
    repo: &Result<Repo, String>,
    patch: &str,
    pinned: bool,
) -> Result<(Picks, Vec<String>), String> {
    let fail = |why: String| (Picks::default(), vec![format!("arammeta: {why}")]);
    let (picks, lines) = match repo {
        Err(e) => fail(e.clone()),
        Ok(r) if r.patch != patch => {
            fail(format!("its file is for patch {}, the build's is {patch}", r.patch))
        }
        Ok(r) => r.destiny().map_or_else(fail, |picks| (picks, vec![])),
    };
    if pinned && !lines.is_empty() {
        return Err(format!("{} (pinned with --arammeta-commit, so the build stops)", lines.join("; ")));
    }
    Ok((picks, lines))
}

/// The AramMeta read of a build: `Repo::fetch` at `pin` (or main's commit), the line naming what was
/// read, then `picks_for`. A pinned build stops on any failure; an unpinned one returns no picks and
/// the review lines.
pub fn arammeta_picks(
    fetch: &dyn Fetch,
    pin: Option<&str>,
    patch: &str,
) -> Result<(Picks, Vec<String>), String> {
    let repo = Repo::fetch(fetch, pin);
    if let Ok(r) = &repo {
        println!("AramMeta {} ({}), patch {}", r.commit, REPO_URL, r.patch);
    }
    picks_for(&repo, patch, pin.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const TIER_LIST_JSON: &str = r#"{"patch_prefix": "16.24", "champs": {
      "13": {"name_en": "Ryze", "destinyItem": {"id": 3040, "lift": 0.176, "wr": 0.6025, "pick": 0.9534}},
      "777": {"destinyItem": {"id": 123430, "lift": 0.05, "wr": 0.55, "pick": 0.1084}},
      "43": {"destinyItem": {"id": 2530, "lift": 0.1, "wr": 0.58, "pick": 0.6, "prev": true}},
      "1": {"destinyItem": {"id": 4646, "wr": 1.7, "pick": 0.5}},
      "2": {"destinyItem": {"id": "x"}},
      "3": {"name_en": "no pick"}}}"#;
    const SHA: &str = "b534d04c0dc4cb9a4ace8c74d0958e07436c0888";
    const OTHER: &str = "0123456789abcdef0123456789abcdef01234567";

    /// GitHub's ref list as it comes (2026-12-16, cut short): HEAD with the capabilities, a branch whose
    /// name holds "main", then main.
    fn refs(sha: &str) -> Vec<u8> {
        format!(
            "001e# service=git-upload-pack\n00000159{sha} HEAD\0multi_ack thin-pack symref=HEAD:refs/heads/main\n\
             0046{OTHER} refs/heads/maintenance\n003f{sha} refs/heads/main\n003e{OTHER} refs/pull/1/head\n0000"
        )
        .into_bytes()
    }

    /// Serves `files` by URL, a 404 otherwise, and keeps each URL it was asked for.
    struct Served {
        files: BTreeMap<String, Vec<u8>>,
        asked: RefCell<Vec<String>>,
    }

    impl Served {
        fn new(files: &[(String, Vec<u8>)]) -> Served {
            Served { files: files.iter().cloned().collect(), asked: RefCell::new(vec![]) }
        }
    }

    impl Fetch for Served {
        fn get(&self, url: &str) -> Result<Vec<u8>, String> {
            self.asked.borrow_mut().push(url.to_string());
            self.files.get(url).cloned().ok_or_else(|| format!("{url}: http status: 404"))
        }
    }

    fn repo(tier_list: &str) -> Result<Repo, String> {
        Repo::read(SHA.into(), tier_list.as_bytes())
    }

    #[test]
    fn reads_each_champion_s_pick_by_the_id_the_list_knows() {
        let repo = repo(TIER_LIST_JSON).unwrap();
        assert_eq!((repo.commit.as_str(), repo.patch.as_str()), (SHA, "16.24"));
        let p = repo.destiny().unwrap();
        assert_eq!(
            p.by_champion[&13],
            Pick { item: 3003, pick: 0.9534, wr: 0.6025 },
            "Seraph's is Archangel's"
        );
        assert_eq!(p.by_champion[&777].item, 3430, "Rite of Ruin's Abyss copy");
        assert_eq!(p.by_champion.len(), 2);
        assert_eq!(
            (p.carried, p.unread),
            (BTreeSet::from([43]), 2),
            "Karma carried over; a rate past 1 and a bad id"
        );
    }

    #[test]
    fn main_s_commit_comes_from_git_s_ref_list() {
        assert_eq!(main_commit(&refs(SHA)).unwrap(), SHA);
        let first = format!("001e# service=git-upload-pack\n00000150{SHA} refs/heads/main\0multi_ack\n0000");
        assert_eq!(main_commit(first.as_bytes()).unwrap(), SHA, "main in the first packet, after the flush");
        let no_main = format!("001e# service=git-upload-pack\n0000003f{SHA} refs/heads/dev\n0000");
        assert!(main_commit(no_main.as_bytes()).unwrap_err().contains("main"));
        assert!(main_commit(b"003fnot-a-commit refs/heads/main\n").is_err());
        let sha256 = format!("0057{} refs/heads/main\n", "a".repeat(64));
        assert!(main_commit(sha256.as_bytes()).is_err(), "not a 40-digit commit");
        let not_hex = format!("003f{} refs/heads/main\n", "z".repeat(40));
        assert!(main_commit(not_hex.as_bytes()).is_err(), "not hex");
        assert!(main_commit(b"<html>rate limited</html>").is_err());
    }

    #[test]
    fn a_build_reads_two_files_and_a_pinned_one_reads_one() {
        let tier = |sha: &str| (file_url(sha, TIER_LIST), TIER_LIST_JSON.as_bytes().to_vec());
        let served = Served::new(&[(REFS_URL.to_string(), refs(SHA)), tier(SHA), tier(OTHER)]);
        let repo = Repo::fetch(&served, None).unwrap();
        assert_eq!(repo.commit, SHA);
        assert_eq!(*served.asked.borrow(), [REFS_URL.to_string(), file_url(SHA, TIER_LIST)]);
        let served = Served::new(&[(REFS_URL.to_string(), refs(SHA)), tier(OTHER)]);
        assert_eq!(Repo::fetch(&served, Some(OTHER)).unwrap().commit, OTHER);
        assert_eq!(*served.asked.borrow(), [file_url(OTHER, TIER_LIST)], "a pin never reads the ref list");
        assert_eq!(
            file_url(SHA, "docs/api/champions/13.json"),
            format!("https://raw.githubusercontent.com/Lanternko/arammeta/{SHA}/docs/api/champions/13.json"),
            "a second reader's file, at the same commit"
        );
    }

    #[test]
    fn a_bad_pin_a_missing_file_another_shape_or_an_oversized_file_is_an_error_the_build_falls_back_on() {
        let served = Served::new(&[]);
        assert!(Repo::fetch(&served, Some("nothex")).unwrap_err().contains("nothex"));
        assert!(served.asked.borrow().is_empty(), "a bad pin, before any read");
        assert!(Repo::fetch(&served, Some(OTHER)).unwrap_err().contains("404"), "a pin GitHub doesn't have");
        assert!(Repo::fetch(&served, None).unwrap_err().contains("404"), "no ref list");
        assert!(Repo::read("nothex".into(), TIER_LIST_JSON.as_bytes()).unwrap_err().contains("commit"));
        assert!(repo("not json").is_err());
        assert!(repo(r#"{"champs": {}}"#).unwrap_err().contains("patch"));
        assert!(repo(r#"{"patch_prefix": "16.24"}"#).unwrap().destiny().unwrap_err().contains("champs"));
        let empty = repo(r#"{"patch_prefix": "16.24", "champs": {"3": {}}}"#).unwrap();
        assert!(empty.destiny().unwrap_err().contains("no pick"));
        let big = vec![b' '; TIER_LIST_MAX_BYTES as usize + 1];
        let served = Served::new(&[(file_url(OTHER, TIER_LIST), big)]);
        assert!(Repo::fetch(&served, Some(OTHER)).unwrap_err().contains("cap"));
    }

    #[test]
    fn a_build_s_read_follows_its_pin() {
        let tier = |sha: &str| (file_url(sha, TIER_LIST), TIER_LIST_JSON.as_bytes().to_vec());
        // Pinned: the file at the pin alone, never the ref list.
        let served = Served::new(&[(REFS_URL.to_string(), refs(SHA)), tier(OTHER)]);
        let (picks, lines) = arammeta_picks(&served, Some(OTHER), "16.24").unwrap();
        assert_eq!((picks.by_champion.len(), lines), (2, vec![]));
        assert_eq!(*served.asked.borrow(), [file_url(OTHER, TIER_LIST)]);
        // Not pinned: the ref list, then the file at main's commit.
        let served = Served::new(&[(REFS_URL.to_string(), refs(SHA)), tier(SHA), tier(OTHER)]);
        let (picks, lines) = arammeta_picks(&served, None, "16.24").unwrap();
        assert_eq!((picks.by_champion.len(), lines), (2, vec![]));
        assert_eq!(*served.asked.borrow(), [REFS_URL.to_string(), file_url(SHA, TIER_LIST)]);
        // Pinned and the read fails: the build stops.
        let served = Served::new(&[]);
        let err = arammeta_picks(&served, Some(OTHER), "16.24").unwrap_err();
        assert!(err.contains("404") && err.contains("the build stops"), "{err}");
        // Not pinned and the read fails: no picks and one review line.
        let served = Served::new(&[]);
        let (picks, lines) = arammeta_picks(&served, None, "16.24").unwrap();
        assert!(picks.by_champion.is_empty());
        assert!(lines.len() == 1 && lines[0].starts_with("arammeta: "), "{lines:?}");
    }

    #[test]
    fn picks_for_falls_back_with_a_line_and_a_pinned_build_stops_instead() {
        let good = repo(TIER_LIST_JSON);
        let (picks, lines) = picks_for(&good, "16.24", false).unwrap();
        assert_eq!((picks.by_champion.len(), lines), (2, vec![]));
        assert_eq!(picks_for(&good, "16.24", true).unwrap().0.by_champion.len(), 2, "pinned, and it reads");
        let (picks, lines) = picks_for(&good, "16.25", false).unwrap();
        assert!(
            picks.by_champion.is_empty() && lines[0].contains("patch 16.24") && lines[0].contains("16.25"),
            "{lines:?}"
        );
        let gone: Result<Repo, String> = Err("https://github.com/…: http status: 429".into());
        let (picks, lines) = picks_for(&gone, "16.24", false).unwrap();
        assert!(
            picks.by_champion.is_empty() && lines == ["arammeta: https://github.com/…: http status: 429"],
            "{lines:?}"
        );
        let none = repo(r#"{"patch_prefix": "16.24", "champs": {}}"#);
        assert!(picks_for(&none, "16.24", false).unwrap().1[0].contains("no pick"));
        for (r, patch) in [(&gone, "16.24"), (&none, "16.24"), (&good, "16.25")] {
            let e = picks_for(r, patch, true).unwrap_err();
            assert!(e.starts_with("arammeta: ") && e.ends_with("so the build stops)"), "{e}");
        }
    }

    #[test]
    fn a_rate_is_a_share_in_basis_points() {
        assert_eq!((rate_bp(0.6025), rate_bp(0.0), rate_bp(1.0)), (Some(6025), Some(0), Some(10000)));
        assert_eq!((rate_bp(-0.1), rate_bp(1.01), rate_bp(f64::NAN)), (None, None, None));
    }
}
