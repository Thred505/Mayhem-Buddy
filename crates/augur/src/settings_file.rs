//! The player's options on disk: `settings.json` in Augur's own folder, beside `app`, `data` and
//! `logs`, so neither an update nor Clear logs touches it. Read once at startup (`load`), before
//! any thread; written by a thread of its own (`Saver`), so the UI thread never waits on the disk.
//!
//! What the file holds, and how a value this app can't take is handled, is `augur_core::settings`.
//! Here:
//! - a damaged file is kept as `settings.bad.json` (one copy, replacing an older one), and the
//!   defaults are used;
//! - a file that can't be opened is left as it is, and isn't written over until a read works: each
//!   save reads it first;
//! - a save goes to `settings.json.tmp`, to the disk, then over the file in one rename, retried
//!   while Windows refuses it; a cut-off save leaves the old file whole.
//!
//! Its lines for augur.log never name the folder.

use augur_core::settings::{Choice, MAX_BYTES, Parsed, Settings, parse};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The file; its kept copy when it was damaged; the copy a save writes before its rename.
pub const FILE: &str = "settings.json";
pub const BAD_FILE: &str = "settings.bad.json";
pub const TMP_FILE: &str = "settings.json.tmp";

/// Where the options are kept: `%LOCALAPPDATA%\Augur\settings.json` (`~/.cache/augur` elsewhere).
pub fn path() -> PathBuf {
    crate::paths::app_dir().join(FILE)
}

/// What the startup read found.
#[derive(Debug)]
pub struct Loaded {
    /// The options to start with: the file's, or the defaults.
    pub settings: Settings,
    /// For augur.log: each value that couldn't be taken, or why the file couldn't be.
    pub lines: Vec<String>,
    /// The file is there but couldn't be read: it's left alone, and read again before each save.
    pub unreadable: bool,
}

/// What a read of the file found.
enum Found {
    /// Its settings (the defaults with no file, or with a damaged one kept aside), and lines for
    /// augur.log.
    Read(Settings, Vec<String>),
    /// It couldn't be read, or it was damaged and couldn't be kept aside: it's left as it is. Why,
    /// as "couldn't be opened (…)".
    Left(String),
}

/// Read the file at `path`, once, at startup. Never panics and never writes it; a damaged one is
/// renamed aside.
pub fn load(path: &Path) -> Loaded {
    match read(path) {
        Found::Read(settings, lines) => Loaded { settings, lines, unreadable: false },
        Found::Left(why) => Loaded {
            settings: Settings::default(),
            lines: vec![format!(
                "Options: settings.json {why}; using the defaults for this run. It's left as it is."
            )],
            unreadable: true,
        },
    }
}

fn read(path: &Path) -> Found {
    let mut bytes = Vec::new();
    // One byte past the most a settings file holds is enough to know it's too big.
    let read = fs::File::open(path).and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes));
    match read {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Found::Read(Settings::default(), Vec::new()),
        Err(e) => return Found::Left(format!("couldn't be opened ({e})")),
        Ok(_) => {}
    }
    match parse(&bytes) {
        Parsed::Read(settings, lines) => Found::Read(settings, lines),
        // `rename` replaces an older kept copy, on Windows too.
        Parsed::Damaged(why) => match fs::rename(path, path.with_file_name(BAD_FILE)) {
            Ok(()) => Found::Read(
                Settings::default(),
                vec![format!(
                    "Options: settings.json couldn't be read ({why}); using the defaults. It's kept as settings.bad.json."
                )],
            ),
            Err(e) => Found::Left(format!("couldn't be read ({why}) or kept as settings.bad.json ({e})")),
        },
    }
}

/// When the saver writes, and how it retries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// A change is written this long after the last one, so a drag or a slide makes one write.
    pub debounce: Duration,
    /// A refused rename (a scanner holding the file) is tried this often, this far apart, as the
    /// launcher's `retry` does.
    pub tries: u32,
    pub pause: Duration,
}

impl Timing {
    pub const REAL: Timing =
        Timing { debounce: Duration::from_secs(1), tries: 5, pause: Duration::from_millis(200) };
}

/// What one save did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The file holds this run's options: the window's "Couldn't save" can go.
    pub saved: bool,
    /// For augur.log: the run's first failure, and what a late read of the file found.
    pub lines: Vec<String>,
}

enum Msg {
    Change(Choice),
    Now,
    Finish,
}

/// The thread that saves the options. Cheap to clone; every clone reaches the same thread.
#[derive(Clone)]
pub struct Saver {
    tx: mpsc::Sender<Msg>,
    /// Hears when the thread ends, however it ends: nothing is ever sent on it, and its sender goes
    /// with the thread.
    done: Arc<Mutex<mpsc::Receiver<()>>>,
}

impl Saver {
    /// Start saving `settings` (as `load` found them) to `path`. With `unreadable` (the file
    /// couldn't be read at startup), each save reads it first and, until a read works, never writes
    /// over it. `report` hears each save's outcome, on the saver's thread.
    pub fn start(
        path: PathBuf,
        settings: Settings,
        unreadable: bool,
        timing: Timing,
        report: impl FnMut(Outcome) + Send + 'static,
    ) -> Saver {
        let (tx, rx) = mpsc::channel();
        let (ended, done) = mpsc::channel();
        let shown = settings.choice();
        let mut disk =
            OnDisk { path, settings, shown, unreadable, timing, unsaved: false, failure_said: false };
        std::thread::Builder::new()
            .name("settings".into())
            .spawn(move || {
                // Locals go in reverse, on a panic too: `rx` before `ended`. So once `finish` hears
                // the end, `change` can only fail.
                let _ended = ended;
                let rx = rx;
                let mut report = report;
                disk.serve(&rx, &mut report);
            })
            .expect("a thread for saving the options");
        Saver { tx, done: Arc::new(Mutex::new(done)) }
    }

    /// The Options window's change: written `debounce` after the last one, the latest winning.
    /// Whether the saver took it: false once its thread has stopped (a panic, or `finish`), so the
    /// window can say the change won't be saved.
    pub fn change(&self, choice: Choice) -> bool {
        self.tx.send(Msg::Change(choice)).is_ok()
    }

    /// The Options window closed: what's waiting is written at once.
    pub fn now(&self) {
        let _ = self.tx.send(Msg::Now);
    }

    /// At exit: write what's waiting at once and stop, waiting `wait` at most. Whether the thread
    /// has ended (in time, or before). Past that it's left to the process's end; a write it cuts off
    /// leaves the old file whole.
    pub fn finish(&self, wait: Duration) -> bool {
        let _ = self.tx.send(Msg::Finish);
        let done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        // Never `Ok`: the end is the sender dropped.
        !matches!(done.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
    }
}

/// The saver thread's own state.
struct OnDisk {
    path: PathBuf,
    /// What the file holds, or is to hold: as read, with this run's changes.
    settings: Settings,
    /// The Options window's last change, as it showed it: what the next one changed is set on
    /// `settings`, and nothing else.
    shown: Choice,
    unreadable: bool,
    timing: Timing,
    /// The last save failed: the next change tries again, even one that puts back what's saved.
    unsaved: bool,
    /// The run's first failure was said.
    failure_said: bool,
}

impl OnDisk {
    fn serve(&mut self, rx: &mpsc::Receiver<Msg>, report: &mut impl FnMut(Outcome)) {
        // The latest change, and when it's due.
        let mut waiting: Option<(Choice, Instant)> = None;
        loop {
            let msg = match waiting {
                Some((_, due)) => rx.recv_timeout(due.saturating_duration_since(Instant::now())),
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match msg {
                Ok(Msg::Change(choice)) => waiting = Some((choice, Instant::now() + self.timing.debounce)),
                Ok(Msg::Now) | Err(RecvTimeoutError::Timeout) => self.save_waiting(&mut waiting, report),
                Ok(Msg::Finish) | Err(RecvTimeoutError::Disconnected) => {
                    self.save_waiting(&mut waiting, report);
                    return;
                }
            }
        }
    }

    /// The change that waits; with none, a save that failed is tried again (the window closing, or
    /// the end), so a file that's free by then still gets this run's options.
    fn save_waiting(&mut self, waiting: &mut Option<(Choice, Instant)>, report: &mut impl FnMut(Outcome)) {
        match waiting.take() {
            Some((choice, _)) => self.save(choice, report),
            None if self.unsaved => self.save(self.shown, report),
            None => {}
        }
    }

    fn save(&mut self, choice: Choice, report: &mut impl FnMut(Outcome)) {
        let before = self.settings.choice();
        // Only what the window changed: after a late read, a value this run never changed stays
        // the file's, though the window shows today's.
        let next = changed(before, self.shown, choice);
        self.shown = choice;
        self.settings.set(next);
        if next == before && !self.unsaved {
            return;
        }
        let mut lines = Vec::new();
        if self.unreadable {
            match read(&self.path) {
                Found::Read(fresh, said) => {
                    lines.extend(said);
                    self.settings = self.settings.rebase(fresh);
                    self.unreadable = false;
                }
                Found::Left(why) => {
                    return self.failed(&format!("it {why}, so it's left as it is"), lines, report);
                }
            }
        }
        match write(&self.path, &self.settings.to_json(), self.timing) {
            Ok(()) => {
                self.unsaved = false;
                report(Outcome { saved: true, lines });
            }
            Err(e) => self.failed(&e.to_string(), lines, report),
        }
    }

    fn failed(&mut self, why: &str, mut lines: Vec<String>, report: &mut impl FnMut(Outcome)) {
        self.unsaved = true;
        if !self.failure_said {
            self.failure_said = true;
            lines.push(format!("Options: couldn't save settings.json: {why}"));
        }
        report(Outcome { saved: false, lines });
    }
}

/// `onto`, with each setting that differs between `from` and `to` taken from `to`.
fn changed(onto: Choice, from: Choice, to: Choice) -> Choice {
    let mut c = onto;
    if from.tracker_size != to.tracker_size {
        c.tracker_size = to.tracker_size;
    }
    if from.tracker_at != to.tracker_at {
        c.tracker_at = to.tracker_at;
    }
    if from.card_size != to.card_size {
        c.card_size = to.card_size;
    }
    if from.card_look != to.card_look {
        c.card_look = to.card_look;
    }
    c
}

/// `json` into `path`, whole or not at all: written to `TMP_FILE` beside it and to the disk, then
/// renamed over it, retried as `timing` says. A copy left by a cut-off save is written over.
fn write(path: &Path, json: &str, timing: Timing) -> io::Result<()> {
    let tmp = path.with_file_name(TMP_FILE);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut file = fs::File::create(&tmp)?;
    file.write_all(json.as_bytes())?;
    file.sync_all()?;
    drop(file);
    retry(timing, || fs::rename(&tmp, path))
}

/// `step`, tried up to `timing.tries` times, `timing.pause` apart, until it works: the launcher's
/// `retry`, on the saver's thread.
fn retry(timing: Timing, mut step: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    let mut tries = 1;
    loop {
        match step() {
            Err(_) if tries < timing.tries => {
                tries += 1;
                std::thread::sleep(timing.pause);
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::settings::CardLook;
    use std::sync::mpsc::Receiver;

    /// A fresh folder for one test.
    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("augur-test-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The options in the file at `path`.
    fn on_disk(path: &Path) -> Choice {
        match parse(&fs::read(path).expect("the file is there")) {
            Parsed::Read(s, _) => s.choice(),
            Parsed::Damaged(why) => panic!("damaged: {why}"),
        }
    }

    /// The app's steps, shorter.
    const QUICK: Timing =
        Timing { debounce: Duration::from_millis(200), tries: 5, pause: Duration::from_millis(10) };
    /// Never by the clock: only `now` and `finish` write.
    const NEVER: Timing = Timing { debounce: Duration::from_secs(600), ..QUICK };

    const CLEAN_80: Choice =
        Choice { tracker_size: 100, tracker_at: None, card_size: 80, card_look: CardLook::Clean };

    /// A saver of the file at `path`, and its outcomes as they come, each with when it came.
    fn start(
        path: &Path,
        settings: Settings,
        unreadable: bool,
        timing: Timing,
    ) -> (Saver, Receiver<(Instant, Outcome)>) {
        let (tx, rx) = mpsc::channel();
        let saver = Saver::start(path.to_path_buf(), settings, unreadable, timing, move |o| {
            let _ = tx.send((Instant::now(), o));
        });
        (saver, rx)
    }

    /// The next outcome, within 5 s.
    fn next(outcomes: &Receiver<(Instant, Outcome)>) -> Outcome {
        outcomes.recv_timeout(Duration::from_secs(5)).expect("an outcome").1
    }

    #[test]
    fn no_file_is_today_s_options_and_a_read_never_writes() {
        let dir = folder("none");
        let path = dir.join(FILE);
        let l = load(&path);
        assert_eq!((l.settings.choice(), l.lines.len(), l.unreadable), (Choice::default(), 0, false));
        assert!(!path.exists() && !dir.join(BAD_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_is_read_past_its_byte_order_mark_with_a_line_for_each_value_it_can_t_take() {
        let dir = folder("good");
        let path = dir.join(FILE);
        let text = r#"{"version":1,"tracker":{"size":87,"at":[0.836,0.22]},"card_notes":{"size":85,"look":"clean"}}"#;
        let bytes = [b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat();
        fs::write(&path, &bytes).unwrap();
        let l = load(&path);
        let want = Choice {
            tracker_size: 85,
            tracker_at: Some([0.836, 0.22]),
            card_size: 85,
            card_look: CardLook::Clean,
        };
        assert_eq!(l.settings.choice(), want);
        assert_eq!(l.lines, ["Options: tracker size 87 % isn't on a 5 % step; using 85 %"]);
        assert!(!l.unreadable);
        assert_eq!(fs::read(&path).unwrap(), bytes, "left as it was");
        assert!(!dir.join(BAD_FILE).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_gives_the_defaults_and_is_kept_as_settings_bad_json_over_an_older_one() {
        let dir = folder("damaged");
        let (path, bad) = (dir.join(FILE), dir.join(BAD_FILE));
        let big = format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_BYTES));
        let cases: [(&[u8], &str); 5] = [
            (b"", "empty"),
            (b"[1, 2]", "not an object"),
            (b"{\"tracker\":", "not JSON: "),
            (b"\xff\xfe{}", "not UTF-8"),
            (big.as_bytes(), "over 64 KB"),
        ];
        for (bytes, why) in cases {
            fs::write(&bad, "an older one").unwrap();
            fs::write(&path, bytes).unwrap();
            let l = load(&path);
            assert_eq!((l.settings.choice(), l.unreadable), (Choice::default(), false), "{why}");
            assert_eq!(l.lines.len(), 1, "{why}: {:?}", l.lines);
            let line = &l.lines[0];
            assert!(line.starts_with(&format!("Options: settings.json couldn't be read ({why}")), "{line}");
            assert!(line.ends_with("); using the defaults. It's kept as settings.bad.json."), "{line}");
            assert!(!path.exists(), "{why}: moved aside");
            assert_eq!(fs::read(&bad).unwrap(), bytes, "{why}: the kept copy is the file itself");
        }
        fs::write(&path, "[1, 2]").unwrap();
        assert_eq!(
            load(&path).lines,
            [
                "Options: settings.json couldn't be read (not an object); using the defaults. It's kept as settings.bad.json."
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_can_t_be_opened_gives_the_defaults_for_this_run_and_is_left_alone() {
        let dir = folder("unopened");
        let path = dir.join(FILE);
        // A folder by the file's name: it can't be read as a file, on Windows or here.
        fs::create_dir_all(path.join("inside")).unwrap();
        let l = load(&path);
        assert_eq!((l.settings.choice(), l.unreadable), (Choice::default(), true));
        assert_eq!(l.lines.len(), 1, "{:?}", l.lines);
        let line = &l.lines[0];
        assert!(line.starts_with("Options: settings.json couldn't be opened ("), "{line}");
        assert!(line.ends_with("); using the defaults for this run. It's left as it is."), "{line}");
        assert!(!line.contains(dir.to_str().unwrap()), "no folder in the log: {line}");
        assert!(path.join("inside").is_dir() && !dir.join(BAD_FILE).exists(), "left alone");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg_attr(
        debug_assertions,
        ignore = "a timing: cargo test -p augur --release settings_file::tests::the_startup_read"
    )]
    fn the_startup_read_takes_under_five_milliseconds() {
        let dir = folder("timed");
        let typical = dir.join("typical.json");
        let text = r#"{ "version": 1, "tracker": { "size": 120, "at": [0.836, 0.22] }, "card_notes": { "size": 85, "look": "clean" } }"#;
        fs::write(&typical, text).unwrap();
        // As big as a file can be and still be read: 64 KB exactly.
        let most = dir.join("most.json");
        fs::write(&most, format!("{{\"pad\":\"{}\"}}", "x".repeat(MAX_BYTES - 10))).unwrap();
        assert_eq!(fs::metadata(&most).unwrap().len(), MAX_BYTES as u64);
        let missing = dir.join("missing.json");
        for (name, path) in [("typical", &typical), ("missing", &missing), ("64 KB", &most)] {
            let mut times: Vec<Duration> = (0..20)
                .map(|_| {
                    let t = Instant::now();
                    let _loaded = std::hint::black_box(load(path));
                    t.elapsed()
                })
                .collect();
            times.sort();
            let median = times[10];
            eprintln!("load, {name}: median {median:?} of 20");
            assert!(median < Duration::from_millis(5), "{name}: {median:?}");
            let l = load(path);
            assert!(!l.unreadable && l.lines.is_empty(), "{name}: {:?}", l.lines);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_is_saved_once_a_moment_after_the_last_one_and_the_latest_wins() {
        let dir = folder("debounce");
        let path = dir.join(FILE);
        let (saver, outcomes) = start(&path, Settings::default(), false, QUICK);
        // The first, then two more a moment later: the wait runs from the last one, not the first.
        saver.change(Choice { card_size: 95, ..Choice::default() });
        std::thread::sleep(Duration::from_millis(50));
        let mut last = Instant::now();
        // Back to back, so a busy machine can't split them across the wait.
        for size in [90, 85] {
            // Taken before the send: the saver hears it later.
            last = Instant::now();
            saver.change(Choice { card_size: size, ..Choice::default() });
        }
        let (at, o) = outcomes.recv_timeout(Duration::from_secs(5)).expect("one save");
        assert_eq!(o, Outcome { saved: true, lines: vec![] });
        assert!(at >= last + QUICK.debounce, "not before the wait: {:?} after the last change", at - last);
        assert_eq!(on_disk(&path).card_size, 85, "the latest");
        assert!(outcomes.recv_timeout(QUICK.debounce * 2).is_err(), "one write for the three");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains('\n') && text.len() < 300, "pretty, and small: {text}");
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_written_while_idle_or_for_changes_that_end_where_they_began() {
        let dir = folder("idle");
        let path = dir.join(FILE);
        let (saver, outcomes) = start(&path, Settings::default(), false, QUICK);
        std::thread::sleep(QUICK.debounce * 2);
        saver.change(Choice { card_size: 90, ..Choice::default() });
        saver.change(Choice::default());
        assert!(outcomes.recv_timeout(QUICK.debounce * 3).is_err(), "nothing changed in the end");
        assert!(saver.finish(Duration::from_secs(1)));
        assert!(!path.exists() && !dir.join(TMP_FILE).exists(), "no file, not even at the end");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_back_to_where_the_run_began_is_saved() {
        let dir = folder("back");
        let path = dir.join(FILE);
        let (saver, outcomes) = start(&path, Settings::default(), false, NEVER);
        saver.change(CLEAN_80);
        saver.now();
        assert!(next(&outcomes).saved);
        // The window's Reset: back to today's, in a later save.
        saver.change(Choice::default());
        saver.now();
        assert_eq!(next(&outcomes), Outcome { saved: true, lines: vec![] });
        assert_eq!(on_disk(&path), Choice::default());
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn closing_the_window_saves_at_once_and_the_end_saves_what_waits() {
        let dir = folder("now");
        let path = dir.join(FILE);
        let (saver, outcomes) = start(&path, Settings::default(), false, NEVER);
        let asked = Instant::now();
        saver.change(CLEAN_80);
        saver.now();
        let (at, o) = outcomes.recv_timeout(Duration::from_secs(5)).expect("saved at once");
        assert!(o.saved && at - asked < Duration::from_secs(2), "{:?}", at - asked);
        assert_eq!(on_disk(&path), CLEAN_80);
        // At the end: what's waiting is saved before `finish` returns.
        let later = Choice { tracker_size: 120, ..CLEAN_80 };
        saver.change(later);
        let t = Instant::now();
        assert!(saver.finish(Duration::from_secs(2)), "done within its wait");
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(on_disk(&path), later);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_end_waits_at_most_its_wait_for_a_slow_save() {
        let dir = folder("slow");
        let path = dir.join(FILE);
        // A folder in the file's place refuses every rename: five tries take 600 ms.
        fs::create_dir_all(path.join("inside")).unwrap();
        let slow = Timing { pause: Duration::from_millis(150), ..NEVER };
        let (saver, _outcomes) = start(&path, Settings::default(), false, slow);
        saver.change(CLEAN_80);
        let t = Instant::now();
        assert!(!saver.finish(Duration::from_millis(100)), "it gave up waiting");
        let waited = t.elapsed();
        assert!(waited >= Duration::from_millis(100) && waited < Duration::from_millis(550), "{waited:?}");
        // The thread's own end, before its folder goes.
        std::thread::sleep(Duration::from_secs(1));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_rename_is_tried_five_times_and_a_failed_save_says_so_once_a_run() {
        let dir = folder("refused");
        let path = dir.join(FILE);
        fs::create_dir_all(path.join("inside")).unwrap();
        let timing = Timing { pause: Duration::from_millis(30), ..NEVER };
        let (saver, outcomes) = start(&path, Settings::default(), false, timing);
        let t = Instant::now();
        saver.change(CLEAN_80);
        saver.now();
        let (at, o) = outcomes.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!o.saved);
        assert!(at - t >= timing.pause * 4, "four pauses between five tries: {:?}", at - t);
        assert_eq!(o.lines.len(), 1, "{:?}", o.lines);
        assert!(o.lines[0].starts_with("Options: couldn't save settings.json: "), "{:?}", o.lines);
        assert!(!o.lines[0].contains(dir.to_str().unwrap()), "no folder in the log: {:?}", o.lines);
        // The next change tries again, with no second line.
        saver.change(Choice { card_size: 75, ..CLEAN_80 });
        saver.now();
        assert_eq!(next(&outcomes), Outcome { saved: false, lines: vec![] });
        // Free again: the window closing tries the failed save again with no new change, and the
        // window's "Couldn't save" can go.
        fs::remove_dir_all(&path).unwrap();
        saver.now();
        assert_eq!(next(&outcomes), Outcome { saved: true, lines: vec![] });
        assert_eq!(on_disk(&path).card_size, 75);
        // And the next change is saved as ever.
        saver.change(Choice { card_size: 70, ..CLEAN_80 });
        saver.now();
        assert_eq!(next(&outcomes), Outcome { saved: true, lines: vec![] });
        assert_eq!(on_disk(&path).card_size, 70);
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_end_tries_a_failed_save_again() {
        let dir = folder("retried-at-end");
        let path = dir.join(FILE);
        fs::create_dir_all(path.join("inside")).unwrap();
        let (saver, outcomes) = start(&path, Settings::default(), false, NEVER);
        saver.change(CLEAN_80);
        saver.now();
        assert!(!next(&outcomes).saved);
        fs::remove_dir_all(&path).unwrap();
        assert!(saver.finish(Duration::from_secs(2)));
        assert!(next(&outcomes).saved, "the end saves what didn't save");
        assert_eq!(on_disk(&path), CLEAN_80);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_that_can_t_be_moved_aside_is_left_and_read_again_before_a_save() {
        let dir = folder("damaged-stuck");
        let path = dir.join(FILE);
        fs::write(&path, "not json").unwrap();
        // A folder named settings.bad.json, with something in it: the rename aside fails.
        fs::create_dir_all(dir.join(BAD_FILE).join("inside")).unwrap();
        let l = load(&path);
        assert!(l.unreadable && l.lines.len() == 1, "{:?}", l.lines);
        assert!(l.lines[0].contains("or kept as settings.bad.json"), "{:?}", l.lines);
        assert_eq!(fs::read_to_string(&path).unwrap(), "not json", "left as it is");
        // Once it can be moved aside, the next save does that, then writes.
        fs::remove_dir_all(dir.join(BAD_FILE)).unwrap();
        let (saver, outcomes) = start(&path, l.settings, l.unreadable, NEVER);
        saver.change(CLEAN_80);
        saver.now();
        assert!(next(&outcomes).saved);
        assert_eq!(fs::read_to_string(dir.join(BAD_FILE)).unwrap(), "not json");
        assert_eq!(on_disk(&path), CLEAN_80);
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_step_is_tried_five_times_200_ms_apart_as_the_launcher_does() {
        let real = Timing::REAL;
        assert_eq!(
            (real.debounce, real.tries, real.pause),
            (Duration::from_secs(1), 5, Duration::from_millis(200))
        );
        let quick = Timing { pause: Duration::from_millis(1), ..real };
        let mut calls = 0;
        let r = retry(quick, || {
            calls += 1;
            if calls < 3 { Err(io::Error::other("held")) } else { Ok(()) }
        });
        assert!(r.is_ok() && calls == 3, "it stops once a try works: {calls}");
        let mut calls = 0;
        let r = retry(quick, || {
            calls += 1;
            Err(io::Error::other("held"))
        });
        assert_eq!((calls, r.unwrap_err().to_string()), (5, "held".to_string()));
    }

    #[test]
    fn a_leftover_copy_is_written_over_and_a_save_cut_off_leaves_the_old_file_whole() {
        let dir = folder("atomic");
        let (path, tmp) = (dir.join(FILE), dir.join(TMP_FILE));
        fs::write(&tmp, "half a file, from a save cut off").unwrap();
        let (saver, outcomes) = start(&path, Settings::default(), false, NEVER);
        saver.change(CLEAN_80);
        saver.now();
        assert!(next(&outcomes).saved);
        assert_eq!(on_disk(&path), CLEAN_80);
        assert!(!tmp.exists(), "renamed into place");
        // A save that can't write its new copy never touches the file.
        let before = fs::read(&path).unwrap();
        fs::create_dir_all(tmp.join("inside")).unwrap();
        saver.change(Choice { card_size: 70, ..CLEAN_80 });
        saver.now();
        assert!(!next(&outcomes).saved);
        assert_eq!(fs::read(&path).unwrap(), before, "the old file, whole");
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn while_the_file_couldn_t_be_read_each_save_reads_it_first_and_never_writes_over_it() {
        let dir = folder("late-read");
        let path = dir.join(FILE);
        fs::create_dir_all(path.join("inside")).unwrap();
        let l = load(&path);
        assert!(l.unreadable);
        let (saver, outcomes) = start(&path, l.settings, l.unreadable, NEVER);
        saver.change(CLEAN_80);
        saver.now();
        let o = next(&outcomes);
        assert!(!o.saved && o.lines.len() == 1, "{o:?}");
        let line = &o.lines[0];
        assert!(line.starts_with("Options: couldn't save settings.json: it couldn't be opened ("), "{line}");
        assert!(line.ends_with("), so it's left as it is"), "{line}");
        assert!(path.join("inside").is_dir(), "not written over");
        // It can be read now: what it holds, with this run's changes on top.
        fs::remove_dir_all(&path).unwrap();
        fs::write(
            &path,
            r#"{"tracker":{"size":120,"at":null},"card_notes":{"size":100,"look":"minimal"},"x":1}"#,
        )
        .unwrap();
        saver.change(Choice { card_size: 85, ..CLEAN_80 });
        saver.now();
        assert_eq!(next(&outcomes), Outcome { saved: true, lines: vec![] });
        let saved = on_disk(&path);
        assert_eq!(saved.tracker_size, 120, "the file's own: this run never changed it");
        assert_eq!((saved.card_size, saved.card_look), (85, CardLook::Clean), "this run's");
        assert!(fs::read_to_string(&path).unwrap().contains("\"x\": 1"), "a key this app doesn't know stays");
        // Once a read worked, it isn't read again; and a later change writes only what it changed,
        // though the window, from the defaults, shows the tracker at 100 %.
        fs::write(&path, r#"{"y":2}"#).unwrap();
        saver.change(Choice { card_size: 90, ..CLEAN_80 });
        saver.now();
        assert!(next(&outcomes).saved);
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("\"y\"") && text.contains("\"x\": 1"), "{text}");
        assert_eq!((on_disk(&path).tracker_size, on_disk(&path).card_size), (120, 90), "{text}");
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_late_read_that_finds_the_file_damaged_keeps_it_as_settings_bad_json_and_saves() {
        let dir = folder("late-damaged");
        let path = dir.join(FILE);
        fs::create_dir_all(path.join("inside")).unwrap();
        let l = load(&path);
        let (saver, outcomes) = start(&path, l.settings, l.unreadable, NEVER);
        fs::remove_dir_all(&path).unwrap();
        fs::write(&path, "{").unwrap();
        saver.change(CLEAN_80);
        saver.now();
        let o = next(&outcomes);
        assert!(o.saved && o.lines.len() == 1, "{o:?}");
        assert!(o.lines[0].ends_with("It's kept as settings.bad.json."), "{:?}", o.lines);
        assert_eq!(fs::read(dir.join(BAD_FILE)).unwrap(), b"{");
        assert_eq!(on_disk(&path), CLEAN_80);
        assert!(saver.finish(Duration::from_secs(1)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_saver_whose_thread_stopped_says_so_at_the_next_change() {
        let dir = folder("stopped");
        let path = dir.join(FILE);
        // A bug in the outcome's handling ends the thread, as a panic in a save would. Unwound
        // without the panic hook, so the test's output stays clean.
        let saver = Saver::start(path.clone(), Settings::default(), false, NEVER, |_| {
            std::panic::resume_unwind(Box::new("a bug after a save"))
        });
        assert!(saver.change(CLEAN_80), "taken while the thread runs");
        saver.now();
        assert!(saver.finish(Duration::from_secs(2)), "the thread is gone");
        assert!(!saver.change(Choice { card_size: 70, ..CLEAN_80 }), "a change it can't save says so");
        // A saver that was finished at exit is the same: nothing more is taken.
        let (done, _outcomes) = start(&dir.join("other.json"), Settings::default(), false, NEVER);
        assert!(done.finish(Duration::from_secs(1)));
        assert!(!done.change(CLEAN_80));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_late_read_keeps_the_file_s_value_for_each_option_this_run_never_changed() {
        // Each of the four options in turn: this run changes it alone, while the file can't be read;
        // the file read late has its own value for all four.
        let file = Choice {
            tracker_size: 120,
            tracker_at: Some([0.25, 0.5]),
            card_size: 70,
            card_look: CardLook::Minimal,
        };
        let text = r#"{"version":1,"tracker":{"size":120,"at":[0.25,0.5]},"card_notes":{"size":70,"look":"minimal"}}"#;
        let changes = [
            Choice { tracker_size: 90, ..Choice::default() },
            Choice { tracker_at: Some([0.75, 0.125]), ..Choice::default() },
            Choice { card_size: 85, ..Choice::default() },
            Choice { card_look: CardLook::Clean, ..Choice::default() },
        ];
        let wants = [
            Choice { tracker_size: 90, ..file },
            Choice { tracker_at: Some([0.75, 0.125]), ..file },
            Choice { card_size: 85, ..file },
            Choice { card_look: CardLook::Clean, ..file },
        ];
        for (k, (change, want)) in changes.into_iter().zip(wants).enumerate() {
            let dir = folder(&format!("late-each-{k}"));
            let path = dir.join(FILE);
            fs::create_dir_all(path.join("inside")).unwrap();
            let l = load(&path);
            assert!(l.unreadable);
            let (saver, outcomes) = start(&path, l.settings, l.unreadable, NEVER);
            fs::remove_dir_all(&path).unwrap();
            fs::write(&path, text).unwrap();
            saver.change(change);
            saver.now();
            assert!(next(&outcomes).saved, "option {k}");
            assert_eq!(on_disk(&path), want, "option {k}: this run's, and the file's other three");
            assert!(saver.finish(Duration::from_secs(1)));
            let _ = fs::remove_dir_all(&dir);
        }
    }
}
