//! One capped read and one safe save for every file in the data cache (pack, styles, icons and
//! reasons), and the whole-file write the settings file uses too. A cache is never trusted: it is
//! size-checked before it is read, and written so that a crash, a power cut or a second Augur
//! process can't leave half a file.

use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// A file as a log or an error names it: its name alone, since its folder can carry the account
/// name. A path with no name is written as it is.
pub fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// Read `path` if it is at most `max` bytes. The size is checked first so an oversized file is
/// never pulled into memory, and the read itself stops at `max + 1` so a file that grows in
/// between can't pass. A missing file is an error whose text says "missing".
pub fn read_capped(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let name = file_name(path);
    let over = || format!("cached {name} is over the {max}-byte cap");
    let file = std::fs::File::open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("cached {name} is missing"),
        _ => format!("cached {name} can't be read: {e}"),
    })?;
    let len = file.metadata().map_err(|e| format!("cached {name} can't be read: {e}"))?.len();
    if len > max as u64 {
        return Err(over());
    }
    let mut bytes = Vec::new();
    file.take(max as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("cached {name} can't be read: {e}"))?;
    if bytes.len() > max {
        return Err(over());
    }
    Ok(bytes)
}

/// The temporary's name: the process id keeps two Augur processes apart.
fn temp_name(name: &str) -> String {
    format!("{name}.{}.tmp", std::process::id())
}

/// How often a refused rename is tried, and how far apart: a scanner can hold a file for a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Retry {
    pub tries: u32,
    pub pause: Duration,
}

/// Five tries, 200 ms apart: a held file costs a save at most 0.8 s, on the thread that saves.
pub const RENAME: Retry = Retry { tries: 5, pause: Duration::from_millis(200) };

/// `step`, tried up to `how.tries` times, `how.pause` apart, until it works.
pub fn retry(how: Retry, mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match step() {
            Err(_) if tries < how.tries => {
                tries += 1;
                std::thread::sleep(how.pause);
            }
            other => return other,
        }
    }
}

/// `bytes` into `to`, whole or not at all: written to `tmp`, to the disk, then renamed over `to`,
/// the rename tried as `how` says. A `tmp` left by a save cut off is written over; one this save
/// made is removed when any step fails, so no half file stays.
pub fn write_whole(tmp: &Path, to: &Path, bytes: &[u8], how: Retry) -> io::Result<()> {
    let saved = write_synced(tmp, bytes).and_then(|()| retry(how, || std::fs::rename(tmp, to)));
    if saved.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    saved
}

/// `bytes` in a new `tmp`, on the disk.
fn write_synced(tmp: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = std::fs::File::create(tmp)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Write `dir/name` through a temporary file named for this process, so a crash never leaves half
/// a file and two Augur processes never share a temporary. Leftover `{name}.*.tmp` files (and the
/// old fixed `{name}.tmp`) are removed first. The temporary goes to the disk before the rename, the
/// rename is retried while it's refused (`RENAME`), and the temporary is removed when either fails.
pub fn save_file(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    save_with(dir, name, bytes, RENAME)
}

fn save_with(dir: &Path, name: &str, bytes: &[u8], how: Retry) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    sweep(dir, name);
    write_whole(&dir.join(temp_name(name)), &dir.join(name), bytes, how).map_err(|e| e.to_string())
}

/// A temporary this old is no save in progress: a save takes milliseconds.
pub const STALE_TMP: Duration = Duration::from_secs(60);

/// The files Augur keeps in its data folder: the only names whose temporaries the start sweeps.
pub const DATA_FILES: [&str; 5] = [
    crate::refresh::CACHE_FILE,
    crate::refresh::REFUSED_FILE,
    crate::styles::STYLES_FILE,
    crate::styles::ICONS_FILE,
    crate::reasons::REASONS_FILE,
];

/// `file` is a temporary a save of `name` makes (`{name}.{pid}.tmp`) or an older build made
/// (`{name}.tmp`).
fn temp_of(file: &str, name: &str) -> bool {
    let Some(rest) = file.strip_prefix(name) else { return false };
    rest == ".tmp"
        || rest
            .strip_prefix('.')
            .and_then(|r| r.strip_suffix(".tmp"))
            .is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// Remove the temporaries of `DATA_FILES` in `dir` (`temp_of`) last written `STALE_TMP` or more
/// before `now`: what a crash in a save left. Any other file stays, whatever its name. Younger
/// temporaries may be another Augur's save in progress, and one dated after `now` (the clock set
/// back) is left too. Best effort: a folder that can't be read, or a file that can't be removed,
/// stays as it is. How many went.
pub fn sweep_stale(dir: &Path, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    let stale = |e: &std::fs::DirEntry| {
        let file = e.file_name().to_string_lossy().into_owned();
        DATA_FILES.iter().any(|name| temp_of(&file, name))
            && e.metadata().is_ok_and(|m| {
                m.is_file()
                    && m.modified().is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age >= STALE_TMP))
            })
    };
    entries.flatten().filter(|e| stale(e) && std::fs::remove_file(e.path()).is_ok()).count()
}

fn sweep(dir: &Path, name: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let old = format!("{name}.tmp");
    let prefix = format!("{name}.");
    for entry in entries.flatten() {
        let file = entry.file_name().to_string_lossy().into_owned();
        let stale = file == old || (file.starts_with(&prefix) && file.ends_with(".tmp"));
        if stale && entry.path().is_file() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::temp_dir;

    #[test]
    fn a_file_is_named_without_its_folder() {
        assert_eq!(file_name(&std::env::temp_dir().join("logs").join("band-1.png")), "band-1.png");
        // A path with no name is written as it is.
        assert_eq!(file_name(Path::new("..")), "..");
    }

    #[test]
    fn the_temporary_name_has_the_process_id_and_ends_tmp() {
        let n = temp_name("pack.json");
        assert!(n.contains(&std::process::id().to_string()), "{n}");
        assert!(n.starts_with("pack.json.") && n.ends_with(".tmp"), "{n}");
    }

    fn sparse(path: &Path, len: u64) {
        std::fs::File::create(path).unwrap().set_len(len).unwrap();
    }

    fn temps(dir: &Path) -> Vec<String> {
        let names =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned());
        names.filter(|n| n.ends_with(".tmp")).collect()
    }

    #[test]
    fn a_file_one_byte_over_the_cap_is_refused_without_reading() {
        let dir = temp_dir("cache-read-cap");
        let path = dir.join("big.json");
        sparse(&path, 1025);
        let err = read_capped(&path, 1024).unwrap_err();
        assert!(err.contains("cap") && err.contains("1024") && err.contains("big.json"), "{err}");
        sparse(&path, 1024);
        assert_eq!(read_capped(&path, 1024).unwrap().len(), 1024, "exactly at the cap is read");
    }

    #[test]
    fn a_missing_file_says_so() {
        let dir = temp_dir("cache-read-missing");
        assert!(read_capped(&dir.join("none.json"), 10).unwrap_err().contains("missing"));
    }

    #[test]
    fn save_leaves_no_temporary_and_sweeps_stale_ones() {
        let dir = temp_dir("cache-save-sweep");
        std::fs::write(dir.join("pack.json.123.tmp"), b"half").unwrap();
        std::fs::write(dir.join("pack.json.tmp"), b"half").unwrap();
        std::fs::write(dir.join("styles.json.123.tmp"), b"another file's").unwrap();
        save_file(&dir, "pack.json", b"{}").unwrap();
        assert_eq!(std::fs::read(dir.join("pack.json")).unwrap(), b"{}");
        assert_eq!(temps(&dir), vec!["styles.json.123.tmp".to_string()]);
    }

    #[test]
    fn a_failed_save_leaves_no_temporary_file() {
        let dir = temp_dir("cache-save-blocked");
        std::fs::create_dir_all(dir.join("styles.json")).unwrap(); // a folder where the file goes
        assert!(save_with(&dir, "styles.json", b"{}", QUICK).is_err());
        assert!(temps(&dir).is_empty());
        save_file(&dir, "icons.bin", b"x").unwrap();
        assert_eq!(std::fs::read(dir.join("icons.bin")).unwrap(), b"x");
    }

    /// A file at `path` last written `ago` before `now`.
    fn dated(path: &Path, now: std::time::SystemTime, ago: std::time::Duration) {
        std::fs::write(path, b"x").unwrap();
        let f = std::fs::File::options().write(true).open(path).unwrap();
        f.set_modified(now - ago).unwrap();
    }

    #[test]
    fn the_start_sweeps_only_augur_s_own_temporaries_older_than_a_minute() {
        let dir = temp_dir("cache-sweep-stale");
        let now = std::time::SystemTime::now();
        let min = std::time::Duration::from_secs(60);
        dated(&dir.join("pack.json.123.tmp"), now, min * 2); // a crash's leftover
        dated(&dir.join("icons.bin.9.tmp"), now, min); // exactly a minute: stale
        dated(&dir.join("reasons.json.tmp"), now, min * 3); // an older build's fixed temporary
        dated(&dir.join("styles.json.77.tmp"), now, std::time::Duration::from_secs(5)); // a save in progress
        // Not Augur's temporaries, however old: they stay.
        for other in ["pack.json", "notes.tmp", "pack.json.abc.tmp", "pack.json.bak", "other.json.12.tmp"] {
            dated(&dir.join(other), now, min * 10);
        }
        std::fs::create_dir_all(dir.join("old.tmp")).unwrap(); // a folder
        let ahead = dir.join("aramhex-refused.txt.5.tmp");
        std::fs::write(&ahead, b"x").unwrap();
        // The clock set back: written "after" now.
        std::fs::File::options().write(true).open(&ahead).unwrap().set_modified(now + min).unwrap();
        assert_eq!(sweep_stale(&dir, now), 3);
        let mut left = temps(&dir);
        left.sort();
        let kept = [
            "aramhex-refused.txt.5.tmp",
            "notes.tmp",
            "old.tmp",
            "other.json.12.tmp",
            "pack.json.abc.tmp",
            "styles.json.77.tmp",
        ];
        assert_eq!(left, kept);
        assert!(dir.join("pack.json").exists() && dir.join("pack.json.bak").exists());
        assert_eq!(sweep_stale(&dir.join("none"), now), 0, "no folder: nothing, no panic");
    }

    const QUICK: Retry = Retry { tries: 3, pause: std::time::Duration::from_millis(30) };

    #[test]
    fn a_step_is_tried_until_it_works_at_most_its_tries() {
        assert_eq!(RENAME, Retry { tries: 5, pause: std::time::Duration::from_millis(200) });
        let quick = Retry { pause: std::time::Duration::from_millis(1), ..RENAME };
        let mut calls = 0;
        let r = retry(quick, || {
            calls += 1;
            if calls < 3 { Err(std::io::Error::other("held")) } else { Ok(()) }
        });
        assert!(r.is_ok() && calls == 3, "it stops once a try works: {calls}");
        let mut calls = 0;
        let r = retry(quick, || {
            calls += 1;
            Err(std::io::Error::other("held"))
        });
        assert_eq!((calls, r.unwrap_err().to_string()), (5, "held".to_string()));
    }

    #[test]
    fn a_rename_refused_each_try_is_tried_as_its_retry_says_and_leaves_no_temporary() {
        let dir = temp_dir("cache-save-retry");
        std::fs::create_dir_all(dir.join("styles.json").join("inside")).unwrap(); // a folder where the file goes
        let t = std::time::Instant::now();
        assert!(save_with(&dir, "styles.json", b"{}", QUICK).is_err());
        assert!(t.elapsed() >= QUICK.pause * 2, "two pauses between three tries: {:?}", t.elapsed());
        assert!(temps(&dir).is_empty());
    }

    #[test]
    fn a_save_held_for_a_moment_lands_on_a_later_try() {
        // Plenty of tries: it ends as soon as the rename lands.
        let dir = temp_dir("cache-save-held");
        let (tmp, to) = (dir.join("pack.json.1.tmp"), dir.join("pack.json"));
        std::fs::create_dir_all(to.join("inside")).unwrap(); // held: a folder in its place
        let freed = std::thread::spawn({
            let to = to.clone();
            move || {
                std::thread::sleep(std::time::Duration::from_millis(40));
                std::fs::remove_dir_all(&to).unwrap(); // let go
            }
        });
        let how = Retry { tries: 50, pause: std::time::Duration::from_millis(20) };
        write_whole(&tmp, &to, b"{\"whole\":1}", how).unwrap();
        freed.join().unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"{\"whole\":1}");
        assert!(!tmp.exists());
    }

    #[test]
    fn another_process_mid_write_does_not_break_a_save() {
        let dir = temp_dir("cache-save-interleaved");
        // What a second Augur would leave while it writes: its own temporary, half full.
        std::fs::write(dir.join("pack.json.99999.tmp"), b"{\"half").unwrap();
        save_file(&dir, "pack.json", b"{\"whole\":1}").unwrap();
        assert_eq!(std::fs::read(dir.join("pack.json")).unwrap(), b"{\"whole\":1}");
        assert!(temps(&dir).is_empty());
    }
}
