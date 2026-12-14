//! Words for what the reader saw, and the evidence it keeps.

use augur_core::geometry::band_rows;
use augur_core::pack::DataPack;
use augur_core::reader::Reading;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// "BEES!!! · Critical Healing · Overextender (title band)".
pub fn describe(r: &Reading, pack: &DataPack) -> String {
    let names: Vec<&str> =
        r.cards.iter().map(|c| pack.augment(c.id).map_or("?", |a| a.name.as_str())).collect();
    let from = if r.from_band { "title band" } else { "whole capture" };
    format!("{} ({from})", names.join(" · "))
}

/// Save the title band of a capture (BGRA) as `band-<millis>.png` in `dir`, and keep only the
/// newest `keep` of them. Returns the saved path.
pub fn save_band(dir: &Path, bgra: &[u8], w: u32, h: u32, keep: usize) -> Result<PathBuf, String> {
    let (top, rows) = band_rows(h);
    let start = top as usize * w as usize * 4;
    let band = bgra.get(start..start + rows as usize * w as usize * 4).ok_or("capture too small")?;
    let rgba: Vec<u8> = band.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let img = image::RgbaImage::from_raw(w, rows, rgba).ok_or("bad band size")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("band-{}.png", stamp()));
    img.save(&path).map_err(|e| format!("{}: {e}", augur_core::cache::file_name(&path)))?;
    keep_newest(dir, "band-", ".png", keep)?;
    Ok(path)
}

/// Delete all but the newest `keep` files in `dir` named `<prefix>…<suffix>`. The names carry a
/// zero-padded time, so the newest sort last.
pub fn keep_newest(dir: &Path, prefix: &str, suffix: &str, keep: usize) -> Result<(), String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(suffix))
        })
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(keep);
    for old in &files[..extra] {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

/// The augur.log line for a panic: its thread, where it happened, and its message on one line.
pub fn panic_line(thread: Option<&str>, at: Option<(&str, u32)>, message: Option<&str>) -> String {
    let who = thread.map_or_else(|| "A thread".to_string(), |name| format!("The {name} thread"));
    let place = at.map_or_else(String::new, |(file, line)| format!(" at {file}:{line}"));
    let message = match message {
        Some(m) => m.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; "),
        None => "(no message)".to_string(),
    };
    format!("{who} panicked{place}: {message}")
}

/// From now on, a panic on any thread adds its `panic_line` to the log at `path`, then gives Rust's
/// own report. The log is opened by its path, so a panic on the game loop, whose `Runner` holds
/// augur.log, still reaches it. The folder is made if it's missing.
pub fn log_panics(path: PathBuf) {
    let rust_report = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let line = panic_line(
            std::thread::current().name(),
            info.location().map(|at| (at.file(), at.line())),
            info.payload_as_str(),
        );
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(mut log) = Log::at(&path, true, false) {
            log.say(&line);
        }
        rust_report(info);
    }));
}

/// Delete every saved title band (`band-*.png`) in `dir`. Returns how many went. A missing folder
/// has none.
pub fn clear_bands(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("band-") && n.ends_with(".png"))
        })
        .filter(|p| std::fs::remove_file(p).is_ok())
        .count()
}

/// What a clear took: how many files, and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cleared {
    pub files: usize,
    pub bytes: u64,
}

impl Cleared {
    /// "Logs cleared: 12 files, 5.3 MB".
    pub fn line(&self) -> String {
        let files = if self.files == 1 { "file" } else { "files" };
        format!("Logs cleared: {} {files}, {:.1} MB", self.files, self.bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Delete the files Augur writes in its logs folder `dir`, except those in `keep`: the last run's
/// log, the game logs, the saved title bands, the Live Client field names, the watch logs and the
/// screenshots (`run::shots`; TEMPORARY (shots)), each with its rolled-over copy. augur.log is never
/// deleted (the game loop empties it). Nothing else is touched: not a name Augur doesn't make, not a
/// folder, not the launcher's log. A missing folder has nothing to clear, and a file that can't be
/// deleted stays and isn't counted.
pub fn clear_logs(dir: &Path, keep: &[PathBuf]) -> Cleared {
    let Ok(entries) = std::fs::read_dir(dir) else { return Cleared::default() };
    let mut cleared = Cleared::default();
    for entry in entries.filter_map(Result::ok) {
        let path = entry.path();
        let ours = path.file_name().and_then(|n| n.to_str()).is_some_and(augur_made);
        let file = entry.file_type().is_ok_and(|t| t.is_file());
        if !ours || !file || keep.contains(&path) {
            continue;
        }
        let bytes = entry.metadata().map_or(0, |m| m.len());
        if std::fs::remove_file(&path).is_ok() {
            cleared.files += 1;
            cleared.bytes += bytes;
        }
    }
    cleared
}

/// Whether `name` is one of the files Augur writes in its logs folder, other than augur.log, by its
/// exact pattern: a fixed name, or a prefix, the zero-padded time `stamp` makes, and a suffix.
fn augur_made(name: &str) -> bool {
    let stamped = |prefix: &str, suffix: &str| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|time| !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit()))
    };
    matches!(name, "augur.old.log" | "watch.log" | "watch.old.log")
        || stamped("game-", ".log")
        || stamped("game-", ".old.log")
        || stamped("band-", ".png")
        || stamped("live-fields-", ".txt")
        || crate::run::shots::ours(name) // TEMPORARY (shots)
}

/// Milliseconds since 1970, zero-padded, for file names that sort by time.
pub fn stamp() -> String {
    format!("{:015}", millis())
}

/// `stamp`, for a new file in `dir` named `<prefix><stamp>…`. When the clock is behind the newest
/// such file (it was set back since), one past that file's: the new file still sorts last, so
/// `keep_newest` never takes it for an old one.
pub fn stamp_after(dir: &Path, prefix: &str) -> String {
    let newest = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix(prefix)?.split('.').next()?.parse::<u128>().ok())
        .max();
    let now = millis();
    format!("{:015}", newest.map_or(now, |n| now.max(n.saturating_add(1))))
}

/// Milliseconds since 1970 on this machine's clock.
fn millis() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// Year, month, day, hour, minute, second.
type DateTime = (u32, u32, u32, u32, u32, u32);

/// `(2026, 12, 5, 21, 4, 9)` as `2026-12-05 21:04:09`.
fn format_time((year, month, day, hour, minute, second): DateTime) -> String {
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
}

/// The local date and time on this machine's clock.
#[cfg(windows)]
pub(crate) fn local_time() -> DateTime {
    crate::win::local_time()
}

/// Augur ships for Windows only; on other systems (tests, development runs) this is UTC.
#[cfg(not(windows))]
pub(crate) fn local_time() -> DateTime {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    utc_from_secs(secs as i64)
}

/// Seconds since 1970 as a UTC date and time.
#[cfg(any(test, not(windows)))]
fn utc_from_secs(secs: i64) -> DateTime {
    let (year, month, day) = civil_from_days(secs.div_euclid(86_400));
    let in_day = secs.rem_euclid(86_400) as u32;
    (year, month, day, in_day / 3600, in_day % 3600 / 60, in_day % 60)
}

/// The calendar date `days` days after 1970-01-01 (negative before), by Howard Hinnant's
/// `civil_from_days`.
#[cfg(any(test, not(windows)))]
fn civil_from_days(days: i64) -> (u32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted_month + 2) / 5 + 1) as u32;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 } as u32;
    let year = (year_of_era + era * 400) as u32 + u32::from(month <= 2);
    (year, month, day)
}

/// The size at which `augur.log`, each game log and `watch.log` are rolled over.
pub const LOG_CAP: u64 = 5 * 1024 * 1024;

/// A log looks for its file at most this often, and makes it and its folder again when they're
/// gone or a line couldn't be written.
const LOG_LOOK_EVERY: Duration = Duration::from_secs(5);

/// The first line of a full log that couldn't be moved to `<name>.old.log`.
const CLEARED: &str = "The previous log couldn't be moved aside, so it was cleared";

/// Writes timestamped lines to a log file, and echoes them to the terminal when asked.
pub struct Log {
    path: PathBuf,
    /// `None` after a rollover that couldn't reopen the file, when each line tries again, and while
    /// the full file is held.
    file: Option<std::fs::File>,
    echo: bool,
    /// Bytes in the file: its size at open plus what was written since.
    size: u64,
    /// The size past which the file moves to `<name>.old.log`; `None` for no limit.
    cap: Option<u64>,
    /// When the file was last looked for; `None` before the first line.
    looked: Option<Instant>,
    /// When a full file could be neither moved aside nor cleared. Its lines are dropped until
    /// `LOG_LOOK_EVERY` later, when the rollover is tried again.
    held: Option<Instant>,
}

impl Log {
    /// `watch.log` in `dir`, appended to and echoed, rolled over at `LOG_CAP`.
    pub fn open(dir: &Path) -> Result<Log, String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Ok(Log::at(&dir.join("watch.log"), true, true)?.capped(LOG_CAP))
    }

    /// The log at `path`: appended to or started fresh, echoed or not. No size limit. Either way the
    /// file is written in append mode, so a line another handle adds (the panic hook's) is never
    /// written over.
    pub fn at(path: &Path, append: bool, echo: bool) -> Result<Log, String> {
        let failed = |e: std::io::Error| format!("{}: {e}", augur_core::cache::file_name(path));
        if !append {
            std::fs::File::create(path).map_err(failed)?;
        }
        let file = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(failed)?;
        let size = file.metadata().map_or(0, |m| m.len());
        Ok(Log {
            path: path.to_path_buf(),
            file: Some(file),
            echo,
            size,
            cap: None,
            looked: None,
            held: None,
        })
    }

    /// The log at `path`, started fresh, its last lines moved to `<name>.old.log` (replacing an
    /// older one). Lines that can't be moved are cleared. Echoed or not; no size limit.
    pub fn fresh(path: &Path, echo: bool) -> Result<Log, String> {
        // Once moved, the file is gone, so it's appended to: a line the panic hook adds in between
        // is kept. Only a file that stayed is cleared.
        let moved = std::fs::rename(path, old_path(path)).is_ok();
        Log::at(path, moved, echo)
    }

    /// Once the file passes `cap` bytes, the next line moves it to `<name>.old.log` (replacing an
    /// older one) and starts a fresh file. A file that can't be moved is cleared instead.
    pub fn capped(mut self, cap: u64) -> Log {
        self.cap = Some(cap);
        self
    }

    /// Where the log is written.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Empty the file in place, the way `roll_over` clears one. It's closed first, then cut to
    /// nothing through a handle of its own: on Windows one that only appends can't change the length,
    /// and one that doesn't append would go on writing at its old offset. Then it's opened again to
    /// append. Returns the bytes it held, once emptied; `None` when it couldn't be.
    pub fn clear(&mut self) -> Option<u64> {
        let held = std::fs::metadata(&self.path).map_or(0, |m| m.len());
        self.file = None;
        let cleared =
            std::fs::OpenOptions::new().write(true).open(&self.path).and_then(|f| f.set_len(0)).is_ok();
        self.held = None;
        self.reopen();
        cleared.then_some(held)
    }

    pub fn say(&mut self, line: &str) {
        self.say_at(line, Instant::now());
    }

    /// `say`, at `now`.
    fn say_at(&mut self, line: &str, now: Instant) {
        let when = format_time(local_time());
        if self.echo {
            let _ = writeln!(std::io::stdout(), "{line}");
        }
        if self.cap.is_some_and(|cap| self.size >= cap) && !self.roll_over(&when, now) {
            return;
        }
        if self.file.is_none() {
            self.reopen();
        }
        let text = format!("{when} {line}\n");
        let wrote = self.write(&text);
        if self.looked.is_some_and(|at| now.saturating_duration_since(at) < LOG_LOOK_EVERY) {
            return;
        }
        self.looked = Some(now);
        // A folder deleted while Augur runs (a user cleaning up) leaves the open file without a
        // name, so its lines go nowhere. Then, or after a failed write, the folder and the file are
        // made again, and the line goes to the new file.
        if (!wrote || !self.path.exists()) && self.remake() {
            self.write(&text);
        }
    }

    /// Write `text` to the open file, counting it. Whether it was written.
    fn write(&mut self, text: &str) -> bool {
        let wrote = self.file.as_mut().is_some_and(|f| f.write_all(text.as_bytes()).is_ok());
        if wrote {
            self.size += text.len() as u64;
        }
        wrote
    }

    /// Make the folder and the file again, appended to. Until that works, lines go to the file
    /// already open, if any. Whether the new file is open.
    fn remake(&mut self) -> bool {
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(file) = std::fs::OpenOptions::new().create(true).append(true).open(&self.path) else {
            return false;
        };
        self.size = file.metadata().map_or(0, |m| m.len());
        self.file = Some(file);
        true
    }

    /// Move the full file aside and start a new one. A file that can't be moved (another program
    /// holds it open) is cleared instead, its first line saying so at `when`, so it stays near the
    /// cap. One that can be neither is held: left as it is, with its lines dropped, and tried again
    /// `LOG_LOOK_EVERY` later. Without a new file, lines are dropped until one can be opened.
    /// Whether the line at `now` can be written: `false` while the file is held.
    fn roll_over(&mut self, when: &str, now: Instant) -> bool {
        if self.held.is_some_and(|at| now.saturating_duration_since(at) < LOG_LOOK_EVERY) {
            return false;
        }
        // Closed first: Windows won't move a file that is open without sharing.
        self.file = None;
        let moved = std::fs::rename(&self.path, old_path(&self.path)).is_ok();
        // Cleared through a handle of its own: on Windows, one that only appends can't change the
        // file's length.
        let cleared = !moved
            && std::fs::OpenOptions::new().write(true).open(&self.path).and_then(|f| f.set_len(0)).is_ok();
        // Appending to a file still there that could be neither would only make it grow. One that's
        // gone (its folder deleted) is made again as usual.
        self.held = (!moved && !cleared && self.path.exists()).then_some(now);
        if self.held.is_some() {
            return false;
        }
        self.reopen();
        if cleared {
            self.write(&format!("{when} {CLEARED}\n"));
        }
        true
    }

    /// Open the file again (a failed rollover leaves it closed), counting what is already in it.
    fn reopen(&mut self) {
        self.file = std::fs::OpenOptions::new().create(true).append(true).open(&self.path).ok();
        self.size = self.file.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len());
    }
}

/// `augur.log` -> `augur.old.log`.
pub(crate) fn old_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("log");
    path.with_file_name(format!("{stem}.old.log"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::matcher::Card;

    #[test]
    fn describes_the_cards_in_order() {
        let pack = DataPack::from_json(crate::STARTER).unwrap();
        let card = |id| Card { id, x: 0.0, y: 0.0, h: 0.0 };
        let ids: Vec<i64> = pack.augments.iter().take(2).map(|a| a.id).collect();
        let r = Reading { cards: vec![card(ids[0]), card(ids[1])], from_band: true, ..Default::default() };
        let names = format!("{} · {}", pack.augments[0].name, pack.augments[1].name);
        assert_eq!(describe(&r, &pack), format!("{names} (title band)"));
    }

    #[test]
    fn keeps_only_the_newest_bands() {
        let dir = std::env::temp_dir().join(format!("augur-test-bands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (w, h) = (1536u32, 712u32);
        let bgra = vec![40u8; (w * h * 4) as usize];
        let mut saved = Vec::new();
        for _ in 0..4 {
            saved.push(save_band(&dir, &bgra, w, h, 3).unwrap());
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).collect();
        assert_eq!(left.len(), 3);
        assert!(!saved[0].exists() && saved[3].exists());
        let img = image::open(&saved[3]).unwrap();
        assert_eq!((img.width(), img.height()), (w, band_rows(h).1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_newest_game_logs_with_their_old_parts() {
        let dir = std::env::temp_dir().join(format!("augur-test-keep-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Games 3 and 5 passed the cap: each has an old part too.
        let games = ["001.log", "002.log", "003.old.log", "003.log", "004.log", "005.old.log", "005.log"];
        for name in games.iter().map(|n| format!("game-{n}")) {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        for name in ["augur.log", "augur.old.log"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        keep_newest(&dir, "game-", ".log", 3).unwrap();
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        // An old part counts as a file: the folder holds at most `keep` game files, the newest.
        assert_eq!(left, ["augur.log", "augur.old.log", "game-004.log", "game-005.log", "game-005.old.log"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clears_every_band_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("augur-test-clear-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["band-001.png", "band-002.png", "game-001.log", "augur.log", "band-notes.txt"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        assert_eq!(clear_bands(&dir), 2);
        let mut left: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, ["augur.log", "band-notes.txt", "game-001.log"]);
        assert_eq!(clear_bands(&dir), 0);
        assert_eq!(clear_bands(&dir.join("missing")), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_starts_fresh_or_appends() {
        let dir = std::env::temp_dir().join(format!("augur-test-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        Log::at(&path, false, false).unwrap().say("one");
        Log::at(&path, true, false).unwrap().say("two");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(" one\n") && text.ends_with(" two\n"), "{text}");
        Log::at(&path, false, false).unwrap().say("three");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("one") && text.ends_with(" three\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_another_handle_adds_is_never_written_over() {
        let dir = std::env::temp_dir().join(format!("augur-test-shared-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        std::fs::write(&path, "the last run\n").unwrap();
        let mut log = Log::at(&path, false, false).unwrap();
        log.say("one");
        // As the panic hook does: its own handle, appending.
        Log::at(&path, true, false).unwrap().say("two");
        log.say("three");
        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().map(|l| &l[20..]).collect();
        assert_eq!(lines, ["one", "two", "three"], "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_that_cant_be_opened_is_named_without_its_folder() {
        let dir = std::env::temp_dir().join(format!("augur-test-unopened-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let Err(e) = Log::at(&dir.join("a.log"), true, false) else {
            panic!("a log opened in a missing folder")
        };
        assert!(e.starts_with("a.log: ") && !e.contains(&dir.display().to_string()), "{e}");
    }

    #[test]
    fn a_panic_line_names_the_thread_and_the_place_on_one_line() {
        assert_eq!(
            panic_line(
                Some("game loop"),
                Some(("crates/augur/src/run/reader.rs", 120)),
                Some("index out of bounds")
            ),
            "The game loop thread panicked at crates/augur/src/run/reader.rs:120: index out of bounds"
        );
        assert_eq!(
            panic_line(None, Some(("x.rs", 3)), Some("assertion failed\n  left: 1\n right: 2")),
            "A thread panicked at x.rs:3: assertion failed; left: 1; right: 2"
        );
        assert_eq!(panic_line(Some("update"), None, None), "The update thread panicked: (no message)");
    }

    #[test]
    fn a_panic_on_any_thread_goes_to_the_log_by_its_path() {
        let dir = std::env::temp_dir().join(format!("augur-test-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // The logs folder isn't there yet: the hook makes it.
        let path = dir.join("logs").join("augur.log");
        // The test harness's own hook, to be put back after: `log_panics` takes it and calls it.
        let harness: std::sync::Arc<dyn Fn(&std::panic::PanicHookInfo<'_>) + Send + Sync> =
            std::panic::take_hook().into();
        // Counts the calls that reach it: Rust's own report, as `log_panics` sees it.
        let reports = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (again, counted) = (harness.clone(), reports.clone());
        std::panic::set_hook(Box::new(move |info| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            again(info)
        }));
        log_panics(path.clone());
        let panic_with = |message: &'static str| {
            std::thread::Builder::new().name("test".into()).spawn(move || panic!("{message}")).unwrap().join()
        };
        // The first makes the folder; the second adds its line after the first's.
        let (first, second) = (panic_with("on purpose"), panic_with("again"));
        // Ours goes, and the harness's comes back. A test panicking meanwhile adds its line to this
        // file too, hence the search.
        let _ = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| harness(info)));
        assert!(first.is_err() && second.is_err());
        // Rust's own report still ran, after each line.
        assert!(reports.load(std::sync::atomic::Ordering::SeqCst) >= 2);
        let text = std::fs::read_to_string(&path).unwrap();
        let line = format!(" The test thread panicked at {}:", file!());
        let at = |end: &str| text.lines().position(|l| l.contains(&line) && l.ends_with(end));
        assert!(matches!((at(": on purpose"), at(": again")), (Some(a), Some(b)) if a < b), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_past_its_cap_rolls_over_to_an_old_file() {
        let dir = std::env::temp_dir().join(format!("augur-test-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, false, false).unwrap().capped(100);
        for i in 0..40 {
            log.say(&format!("line number {i:02}"));
        }
        let len = |p: &Path| std::fs::metadata(p).unwrap().len();
        assert!(len(&path) < 200, "{} bytes", len(&path));
        assert!(len(&dir.join("a.old.log")) >= 100);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" line number 39\n"), "{text}");
        let old = std::fs::read_to_string(dir.join("a.old.log")).unwrap();
        assert!(!old.contains("line number 39") && old.contains("line number"), "{old}");
        // Only one old file is kept.
        let mut names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["a.log", "a.old.log"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_appended_log_counts_what_was_already_in_it() {
        let dir = std::env::temp_dir().join(format!("augur-test-capsize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        std::fs::write(&path, "x".repeat(500)).unwrap();
        Log::at(&path, true, false).unwrap().capped(100).say("fresh");
        let old = std::fs::read_to_string(dir.join("a.old.log")).unwrap();
        assert_eq!(old.len(), 500);
        assert!(std::fs::read_to_string(&path).unwrap().ends_with(" fresh\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Say 1,000 lines into a log capped at `cap` in `dir`, where a folder named `a.old.log` keeps
    /// the full file from moving. The file's largest size, how often it was cleared, and its text.
    fn say_with_the_old_file_blocked(dir: &Path, cap: u64) -> (u64, usize, String) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir.join("a.old.log")).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, false, false).unwrap().capped(cap);
        let (mut most, mut clears, mut last) = (0, 0, 0);
        for i in 0..1000 {
            log.say(&format!("line number {i:03}"));
            let size = std::fs::metadata(&path).unwrap().len();
            (most, clears, last) = (most.max(size), clears + usize::from(size < last), size);
        }
        (most, clears, std::fs::read_to_string(&path).unwrap())
    }

    #[test]
    fn a_full_log_that_cant_be_moved_aside_is_cleared_in_place() {
        let dir = std::env::temp_dir().join(format!("augur-test-cant-move-{}", std::process::id()));
        let one_line = "2026-12-05 21:04:09 line number 999\n".len() as u64;
        let (most, _, text) = say_with_the_old_file_blocked(&dir, 100);
        assert!(most <= 2 * 100 + one_line, "{most} bytes");
        assert!(text.ends_with(" line number 999\n"), "{text}");
        assert_eq!(text.matches(&format!(" {CLEARED}\n")).count(), 1, "{text}");
        assert!(dir.join("a.old.log").is_dir());
        // With room for about 25 lines after its first, it's cleared about once in 25 lines.
        let (most, clears, _) = say_with_the_old_file_blocked(&dir, 1000);
        assert!(most <= 2 * 1000 + one_line && clears <= 50, "{most} bytes, cleared {clears} times");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_full_log_that_can_be_neither_moved_nor_cleared_is_tried_again_only_now_and_then() {
        let dir = std::env::temp_dir().join(format!("augur-test-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (path, old) = (dir.join("a.log"), dir.join("a.old.log"));
        // A folder in the old file's place: the full file can't be moved there.
        std::fs::create_dir_all(&old).unwrap();
        let mut log = Log::at(&path, false, false).unwrap().capped(100);
        let t0 = Instant::now();
        for i in 0..3 {
            log.say_at(&format!("line number {i}"), t0);
        }
        let full = std::fs::read_to_string(&path).unwrap();
        // Read-only, so it can't be cleared either.
        let writable = std::fs::metadata(&path).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&path, read_only).unwrap();
        let can_write = std::fs::OpenOptions::new().write(true).open(&path).is_ok();
        assert!(!can_write, "a read-only file opens for writing: run the tests as a user other than root");
        log.say_at("dropped", t0);
        // Tried again at the next look, still in vain; lines are dropped until the look after.
        log.say_at("dropped too", t0 + LOG_LOOK_EVERY);
        std::fs::set_permissions(&path, writable).unwrap();
        std::fs::remove_dir(&old).unwrap();
        log.say_at("too soon", t0 + LOG_LOOK_EVERY * 2 - Duration::from_millis(1));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), full, "the full file was left alone");
        assert!(!old.exists(), "moved before the next look");
        log.say_at("moved", t0 + LOG_LOOK_EVERY * 2);
        assert_eq!(std::fs::read_to_string(&old).unwrap(), full);
        let text = std::fs::read_to_string(&path).unwrap();
        // Each line past its date and time.
        let lines: Vec<&str> = text.lines().map(|l| &l[20..]).collect();
        assert_eq!(lines, ["moved"], "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_without_a_cap_keeps_growing() {
        let dir = std::env::temp_dir().join(format!("augur-test-nocap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, false, false).unwrap();
        for _ in 0..40 {
            log.say("a line that is long enough");
        }
        assert!(std::fs::metadata(&path).unwrap().len() > 1000);
        assert!(!dir.join("a.old.log").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_whose_rollover_failed_writes_again_once_it_can() {
        let dir = std::env::temp_dir().join(format!("augur-test-reopen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, false, false).unwrap().capped(50);
        log.say("a line that is long enough to pass the cap");
        std::fs::remove_dir_all(&dir).unwrap();
        log.say("lost: the folder is gone");
        std::fs::create_dir_all(&dir).unwrap();
        log.say("back again");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with(" back again\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_log_whose_folder_was_deleted_makes_it_again() {
        let root = std::env::temp_dir().join(format!("augur-test-remake-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("logs");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, true, false).unwrap().capped(LOG_CAP);
        let t0 = Instant::now();
        log.say_at("one", t0);
        // A user cleaning up.
        std::fs::remove_dir_all(&root).unwrap();
        log.say_at("two", t0 + LOG_LOOK_EVERY);
        log.say_at("three", t0 + LOG_LOOK_EVERY + Duration::from_millis(1));
        let text = std::fs::read_to_string(&path).unwrap();
        // Each line past its date and time.
        let lines: Vec<&str> = text.lines().map(|l| &l[20..]).collect();
        assert_eq!(lines, ["two", "three"], "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_log_whose_folder_cant_be_made_again_tries_only_now_and_then() {
        let root = std::env::temp_dir().join(format!("augur-test-remake-blocked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("logs");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        let mut log = Log::at(&path, false, false).unwrap();
        let t0 = Instant::now();
        log.say_at("one", t0);
        // A regular file where the folder was: the folder can't be made.
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&dir, "not a folder").unwrap();
        log.say_at("lost", t0 + LOG_LOOK_EVERY);
        log.say_at("lost too", t0 + LOG_LOOK_EVERY + Duration::from_millis(1));
        // The way is clear again, but a line before the next look leaves the folder unmade.
        std::fs::remove_file(&dir).unwrap();
        log.say_at("too soon", t0 + LOG_LOOK_EVERY * 2 - Duration::from_millis(1));
        assert!(!dir.exists(), "made again before the next look");
        log.say_at("back", t0 + LOG_LOOK_EVERY * 2);
        let text = std::fs::read_to_string(&path).unwrap();
        // Each line past its date and time.
        let lines: Vec<&str> = text.lines().map(|l| &l[20..]).collect();
        assert_eq!(lines, ["back"], "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn formats_a_date_and_time() {
        assert_eq!(format_time((2026, 12, 5, 21, 4, 9)), "2026-12-05 21:04:09");
        assert_eq!(format_time((1970, 1, 1, 0, 0, 0)), "1970-01-01 00:00:00");
    }

    #[test]
    fn turns_days_since_1970_into_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_792), (2026, 12, 5));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
    }

    #[test]
    fn splits_seconds_since_1970_into_a_date_and_time() {
        assert_eq!(utc_from_secs(0), (1970, 1, 1, 0, 0, 0));
        // One second before midnight, and the second after.
        assert_eq!(utc_from_secs(20_792 * 86_400 + 86_399), (2026, 12, 5, 23, 59, 59));
        assert_eq!(utc_from_secs(20_793 * 86_400), (2026, 12, 6, 0, 0, 0));
    }

    #[test]
    fn a_log_line_starts_with_the_date_and_time() {
        let dir = std::env::temp_dir().join(format!("augur-test-linetime-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.log");
        Log::at(&path, false, false).unwrap().say("text");
        let text = std::fs::read_to_string(&path).unwrap();
        let line = text.strip_suffix('\n').unwrap();
        let b = line.as_bytes();
        // YYYY-MM-DD HH:MM:SS text
        assert_eq!(b.len(), "2026-12-05 21:04:09 text".len(), "{line}");
        for (i, c) in b[..19].iter().enumerate() {
            match i {
                4 | 7 => assert_eq!(*c, b'-', "{line}"),
                10 => assert_eq!(*c, b' ', "{line}"),
                13 | 16 => assert_eq!(*c, b':', "{line}"),
                _ => assert!(c.is_ascii_digit(), "{line}"),
            }
        }
        assert_eq!(&line[19..], " text");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clearing_takes_only_the_files_augur_makes_and_keeps_the_ones_asked() {
        let dir = std::env::temp_dir().join(format!("augur-test-clear-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A folder with a log's name is never deleted.
        std::fs::create_dir_all(dir.join("game-000000000000009.log")).unwrap();
        let gone = [
            "augur.old.log",
            "watch.log",
            "watch.old.log",
            "game-000000000000001.log",
            "game-000000000000001.old.log",
            "band-000000000000002.png",
            "live-fields-000000000000003.txt",
        ];
        let stay = [
            "augur.log",
            "launcher.log",
            "game-notes.log",
            "band-.png",
            "band-12a.png",
            "live-fields-1.txt.bak",
            "notes.txt",
            "game-000000000000004.log",
            "game-000000000000004.old.log",
        ];
        for (i, name) in gone.iter().chain(stay.iter()).enumerate() {
            std::fs::write(dir.join(name), vec![b'x'; 10 * (i + 1)]).unwrap();
        }
        let keep = [dir.join("game-000000000000004.log"), dir.join("game-000000000000004.old.log")];
        let cleared = clear_logs(&dir, &keep);
        let bytes: u64 = (1..=gone.len() as u64).map(|i| 10 * i).sum();
        assert_eq!(cleared, Cleared { files: gone.len(), bytes });
        for name in gone {
            assert!(!dir.join(name).exists(), "{name} is one of Augur's, so it goes");
        }
        for name in stay {
            assert!(dir.join(name).exists(), "{name} stays");
        }
        assert!(dir.join("game-000000000000009.log").is_dir());
        assert_eq!(clear_logs(&dir.join("missing"), &[]), Cleared::default(), "no folder, nothing to clear");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cleared_line() {
        assert_eq!(Cleared { files: 1, bytes: 0 }.line(), "Logs cleared: 1 file, 0.0 MB");
        assert_eq!(
            Cleared { files: 12, bytes: 5 * 1024 * 1024 + 300_000 }.line(),
            "Logs cleared: 12 files, 5.3 MB"
        );
    }

    #[test]
    fn clearing_a_log_empties_it_and_its_next_line_starts_the_file() {
        let dir = std::env::temp_dir().join(format!("augur-test-clear-one-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("augur.log");
        // Started fresh, as the game loop starts augur.log.
        let mut log = Log::fresh(&path, false).unwrap().capped(LOG_CAP);
        log.say("one");
        log.say("two");
        let held = std::fs::metadata(&path).unwrap().len();
        assert_eq!(log.clear(), Some(held));
        assert_eq!(log.path(), path.as_path());
        log.say("three");
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), 1, "{text:?}");
        assert!(
            text.ends_with(" three\n") && !text.contains('\0'),
            "no gap where the old lines were: {text:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
