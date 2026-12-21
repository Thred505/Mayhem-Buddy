//! A start of the launcher, step by step: tidy, check, update, run, watch, and go back to the old
//! app if the new one won't start. The Windows parts sit behind `System`, so all of it is tested
//! here on Linux.

use crate::check::{self, Check};
use crate::install::{self, Skipped};
use crate::layout::Layout;
use crate::log::Log;
use crate::net::{Net, STOPPED};
use crate::status::Status;
use augur_sign::{Manifest, Version};
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a new app has to show its window before the launcher stops watching.
pub const WATCH: Duration = Duration::from_secs(60);

/// What became of a started app while it was watched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Watch {
    /// Its main window showed: it started.
    Window,
    /// It ended, with this exit code, before its window showed.
    Exited(i32),
    /// Neither, within the time.
    StillStarting,
}

/// A started app.
pub trait Child: Send {
    /// Waits up to `timeout` and says what became of the app.
    fn watch(&mut self, timeout: Duration) -> Watch;
}

/// What the launcher needs from Windows.
pub trait System: Sync {
    /// Augur's app is running (it holds its single-instance lock).
    fn app_running(&self) -> bool;
    /// A League game is running.
    fn game_running(&self) -> bool;
    /// Start the app. After an update, `updated_from` is the version it replaced.
    fn start(&self, app: &Path, updated_from: Option<Version>) -> Result<Box<dyn Child>, String>;
    /// Run the app with `args` in this console and wait: its exit code.
    fn run_with_args(&self, app: &Path, args: &[OsString]) -> Result<i32, String>;
    /// A message box.
    fn tell(&self, text: &str);
    /// Run `work` while the splash shows `status`; return once both are done.
    fn with_splash(&self, status: &Status, work: &mut (dyn FnMut() + Send));
    /// The time, in seconds since 1970 (UTC).
    fn now(&self) -> u64;
}

/// What `--check` and the like say when there is no app to run.
pub const NOT_INSTALLED: &str = "Augur isn't installed yet: start augur.exe once without arguments.";

/// One start of the launcher, with everything it touches passed in.
pub struct Launcher<'a> {
    /// Where the files are.
    pub layout: &'a Layout,
    /// GitHub.
    pub net: &'a dyn Net,
    /// Windows.
    pub system: &'a dyn System,
    /// The public keys a release may be signed with.
    pub keys: &'a [[u8; 32]],
    /// The launcher's log.
    pub log: &'a Log,
}

impl Launcher<'_> {
    /// A start with no arguments. True when an app was started.
    pub fn start(&self) -> bool {
        self.log.line(&format!("launcher {} started", env!("CARGO_PKG_VERSION")));
        for line in install::tidy(self.layout) {
            self.log.line(&line);
        }
        let (installed, note) = install::installed_noted(self.layout);
        if let Some(note) = note {
            self.log.line(&note);
        }
        self.log
            .line(&format!("installed app: {}", installed.map_or("none".to_string(), |v| format!("v{v}"))));
        // With nothing installed yet there's nothing else to run, so these don't hold an install up.
        if installed.is_some() {
            if self.system.app_running() {
                self.log.line("Augur is already running, so no update check");
                return self.run_installed(None);
            }
            if self.system.game_running() {
                self.log.line("a game is running, so no update check");
                return self.run_installed(None);
            }
        }
        let skipped = installed.and(install::skipped(self.layout, self.system.now()));
        let skip = match skipped {
            Some(Skipped::Holds(v)) => Some(v),
            _ => None,
        };
        match check::check(self.net, installed, skip, self.keys) {
            Check::Newer { manifest, bytes } => {
                // A skip of this version that still held would have given `Skipped`.
                if skipped == Some(Skipped::Over(manifest.version)) {
                    self.log.line(&format!(
                        "v{} didn't start here a day or more ago, so it's tried again",
                        manifest.version
                    ));
                }
                self.update(installed, &manifest, &bytes)
            }
            Check::UpToDate(latest) => {
                self.log.line(&format!("up to date (the latest release is v{latest})"));
                self.run_installed(None)
            }
            Check::Skipped(latest) => {
                self.log.line(&format!(
                    "v{latest} didn't start here in the last day, so it isn't tried again yet"
                ));
                self.run_installed(None)
            }
            Check::Failed(e) => {
                self.log.line(&format!("couldn't check for an update: {e}"));
                self.run_installed(Some(couldnt_download(&e)))
            }
        }
    }

    /// `augur.exe --check` and the like: the app runs with the same arguments, and its exit code
    /// is ours. Never an update.
    pub fn pass_through(&self, args: &[OsString]) -> Result<i32, String> {
        self.log.line(&format!(
            "launcher {} started with arguments, so no update check",
            env!("CARGO_PKG_VERSION")
        ));
        let app = self.layout.app();
        if !app.is_file() {
            return Err(NOT_INSTALLED.into());
        }
        self.system.run_with_args(&app, args)
    }

    fn update(&self, installed: Option<Version>, manifest: &Manifest, bytes: &[u8]) -> bool {
        let status = Status::new(manifest.version, installed.is_none(), manifest.size);
        let mut started = None;
        self.system.with_splash(&status, &mut || {
            // However the work ends, even in a panic, the splash hears that it's over.
            let _over = Over(&status);
            // A bug in the work mustn't leave nothing running: see below.
            let work = || self.download_and_run(installed, manifest, bytes, &status);
            // The panic hook words its line by this: a bug here doesn't stop the launcher. Held here,
            // on whichever thread runs the work, not around `with_splash`.
            let _in_update = crate::bug::InUpdate::enter();
            started = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok();
        });
        started.unwrap_or_else(|| {
            // The panic hook has logged the bug itself. An app it had already started keeps running.
            self.log.line("the update stopped on a bug");
            if self.system.app_running() {
                return true;
            }
            // As after a launcher that was cut off: the half download goes, and an app a half swap
            // moved aside comes back.
            for line in install::tidy(self.layout) {
                self.log.line(&line);
            }
            self.run_installed(Some(couldnt_install("It stopped on a bug.")))
        })
    }

    fn download_and_run(
        &self,
        installed: Option<Version>,
        manifest: &Manifest,
        bytes: &[u8],
        status: &Status,
    ) -> bool {
        let version = manifest.version;
        self.log.line(&format!("downloading v{version} ({} bytes)", manifest.size));
        let began = Instant::now();
        let mut progress = |done| {
            status.set_done(done);
            !status.skip_asked()
        };
        if let Err(e) = install::download(self.net, self.layout, manifest, &mut progress) {
            // The splash goes before anything else is shown or watched.
            status.finish();
            // After a Skip, a download that fails before it notices is the Skip all the same.
            if e == STOPPED || status.skip_asked() {
                // A failure other than the Skip's own stop is worth keeping in the log.
                if e == STOPPED {
                    self.log.line("the update was skipped");
                } else {
                    self.log.line(&format!("the update was skipped ({e})"));
                }
                return self.run_installed(None);
            }
            self.log.line(&format!("the download failed: {e}"));
            return self.run_installed(Some(couldnt_download(&e)));
        }
        self.log.line(&format!(
            "downloaded {} bytes in {:.1} s",
            manifest.size,
            began.elapsed().as_secs_f32()
        ));
        if let Err(e) = install::swap(self.layout, bytes) {
            status.finish();
            self.log.line(&format!("couldn't install v{version}: {e}"));
            return self.run_installed(Some(couldnt_install(&e)));
        }
        self.log.line(&format!("installed v{version}"));
        status.starting();
        self.run(installed)
    }

    /// Run the installed app. With none, show `tell` when there's something to say (the user's own
    /// Cancel isn't).
    fn run_installed(&self, tell: Option<String>) -> bool {
        if self.layout.app().is_file() {
            return self.run(None);
        }
        if let Some(text) = tell {
            self.system.tell(&text);
        }
        false
    }

    /// Start the app; while an old app is kept (the current one hasn't started yet), watch it,
    /// and go back to the old one if it can't start or ends before its window shows.
    fn run(&self, updated_from: Option<Version>) -> bool {
        let watching = self.layout.old_app().exists();
        let version = install::installed(self.layout).unwrap_or(Version::ZERO);
        let mut child = match self.system.start(&self.layout.app(), updated_from) {
            Ok(child) => child,
            Err(e) => {
                self.log.line(&format!("couldn't start the app: {e}"));
                if watching {
                    return self.go_back(version);
                }
                self.system.tell(&format!("Augur couldn't start the app: {e}"));
                return false;
            }
        };
        self.log.line("started the app");
        if !watching {
            return true;
        }
        match child.watch(WATCH) {
            Watch::Window => {
                self.log.line(&format!("v{version} started, so the old app goes"));
                if let Err(e) = install::confirm(self.layout) {
                    self.log.line(&format!("couldn't remove the old app: {e}"));
                }
                true
            }
            Watch::Exited(0) | Watch::StillStarting => {
                self.log.line(&format!("can't tell yet whether v{version} starts; the old app stays"));
                true
            }
            Watch::Exited(code) => {
                self.log.line(&format!("v{version} ended (exit code {code}) before its window showed"));
                self.go_back(version)
            }
        }
    }

    /// `failed` didn't start: the old app takes its place and runs. No old app is kept after that,
    /// so this run isn't watched, and there's no loop.
    fn go_back(&self, failed: Version) -> bool {
        match install::roll_back(self.layout, failed) {
            Ok(()) => {
                self.log.line("went back to the old app");
                self.run(None)
            }
            Err(e) => {
                self.log.line(&format!("couldn't go back to the old app: {e}"));
                // The old app may be back all the same, with only the skip file missing.
                if self.layout.app().is_file() && !self.layout.old_app().exists() {
                    self.run(None)
                } else {
                    self.system
                        .tell(&format!("Augur couldn't start the app: {} Start Augur again.", full_stop(&e)));
                    false
                }
            }
        }
    }
}

/// `reason` as a sentence: a full stop after it unless it already ends one. A file error ends in its
/// code ("… (os error 5)"), and the launcher's own reasons may end in a stop.
fn full_stop(reason: &str) -> String {
    let reason = reason.trim();
    if reason.is_empty() || reason.ends_with(['.', '!', '?']) {
        reason.to_string()
    } else {
        format!("{reason}.")
    }
}

fn couldnt_download(problem: &str) -> String {
    format!(
        "Augur couldn't download the app. Check the internet connection and start Augur again.\n\n{problem}"
    )
}

fn couldnt_install(problem: &str) -> String {
    format!("Augur couldn't finish installing. Start Augur again.\n\n{problem}")
}

/// Tells the splash the update is over when dropped.
struct Over<'a>(&'a Status);

impl Drop for Over<'_> {
    fn drop(&mut self) {
        self.0.finish();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::install::{SKIP_FOR, Skipped};
    use crate::status::Phase;
    use crate::testkit::{FakeNet, TempDir, now_secs, signed, temp_dir, v, written_at};
    use augur_sign::key::{KeyPair, generate};
    use std::collections::VecDeque;
    use std::ffi::OsString;
    use std::fs;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

    /// Windows as the tests see it: what started, what was said, what the splash showed.
    #[derive(Default)]
    struct FakeSystem {
        app_running: bool,
        game_running: bool,
        /// How each started app fares, in order; then `Window`.
        fates: Mutex<VecDeque<Watch>>,
        /// Clicks Skip on the splash before the download starts.
        skip: bool,
        /// This many starts fail before they work.
        fail_starts: AtomicUsize,
        /// (the app's bytes when it started, updated_from)
        started: Mutex<Vec<(Vec<u8>, Option<Version>)>>,
        with_args: Mutex<Vec<Vec<OsString>>>,
        told: Mutex<Vec<String>>,
        /// A folder is put on this path when an app starts, so a later rename onto it fails.
        block_on_start: Option<std::path::PathBuf>,
        /// (version, first install, the phase when the work ended)
        splashes: Mutex<Vec<(Version, bool, Phase)>>,
        /// The clock, in Unix seconds; 0 is the real one, which the skip file's time is written by.
        now: AtomicU64,
        /// Runs the work on a thread of its own, as Windows does while the splash shows, rather than
        /// on the caller's, as Windows does without a thread for it.
        threaded: bool,
    }

    struct FakeChild(Watch);

    impl Child for FakeChild {
        fn watch(&mut self, timeout: Duration) -> Watch {
            assert_eq!(timeout, WATCH);
            self.0
        }
    }

    impl System for FakeSystem {
        fn app_running(&self) -> bool {
            self.app_running
        }

        fn game_running(&self) -> bool {
            self.game_running
        }

        fn start(&self, app: &Path, updated_from: Option<Version>) -> Result<Box<dyn Child>, String> {
            if self.fail_starts.load(Ordering::Relaxed) > 0 {
                self.fail_starts.fetch_sub(1, Ordering::Relaxed);
                return Err("access denied".into());
            }
            self.started.lock().unwrap().push((fs::read(app).unwrap(), updated_from));
            if let Some(path) = &self.block_on_start {
                let _ = fs::remove_file(path);
                fs::create_dir_all(path.join("taken")).unwrap();
            }
            let fate = self.fates.lock().unwrap().pop_front().unwrap_or(Watch::Window);
            Ok(Box::new(FakeChild(fate)))
        }

        fn run_with_args(&self, _: &Path, args: &[OsString]) -> Result<i32, String> {
            self.with_args.lock().unwrap().push(args.to_vec());
            Ok(3)
        }

        fn tell(&self, text: &str) {
            self.told.lock().unwrap().push(text.to_string());
        }

        fn with_splash(&self, status: &Status, work: &mut (dyn FnMut() + Send)) {
            if self.skip {
                status.ask_skip();
            }
            if self.threaded {
                std::thread::scope(|s| {
                    s.spawn(&mut *work);
                });
            } else {
                work();
            }
            self.splashes.lock().unwrap().push((status.version, status.first_install, status.phase()));
        }

        fn now(&self) -> u64 {
            match self.now.load(Ordering::Relaxed) {
                0 => now_secs(),
                t => t,
            }
        }
    }

    impl FakeSystem {
        fn started(&self) -> Vec<(Vec<u8>, Option<Version>)> {
            self.started.lock().unwrap().clone()
        }

        fn told(&self) -> Vec<String> {
            self.told.lock().unwrap().clone()
        }

        fn splashes(&self) -> Vec<(Version, bool, Phase)> {
            self.splashes.lock().unwrap().clone()
        }

        fn fates(self, fates: &[Watch]) -> FakeSystem {
            *self.fates.lock().unwrap() = fates.iter().copied().collect();
            self
        }
    }

    struct World {
        layout: Layout,
        log: Log,
        pair: KeyPair,
        keys: [[u8; 32]; 1],
        /// Last, so it drops last: the folder goes once nothing in here uses it.
        _dir: TempDir,
    }

    impl World {
        fn new(name: &str) -> World {
            let root = temp_dir(name);
            let pair = generate().unwrap();
            World {
                log: Log::new(root.join("logs").join("launcher.log"), || "T".into()),
                layout: Layout::new(root.to_path_buf()),
                keys: [pair.public],
                pair,
                _dir: root,
            }
        }

        /// The app as installed by `version`'s release.
        fn install(&self, version: &str, app: &[u8]) -> &World {
            fs::create_dir_all(self.layout.app_dir()).unwrap();
            fs::write(self.layout.app(), app).unwrap();
            fs::write(self.layout.manifest(), Manifest::for_app(app, v(version)).to_json()).unwrap();
            self
        }

        /// An old app kept from an update whose app hasn't started yet.
        fn keep_old(&self, version: &str, app: &[u8]) -> &World {
            fs::write(self.layout.old_app(), app).unwrap();
            fs::write(self.layout.old_manifest(), Manifest::for_app(app, v(version)).to_json()).unwrap();
            self
        }

        fn github(&self, version: &str, app: &[u8]) -> FakeNet {
            FakeNet::release(&self.pair, version, app)
        }

        fn launcher<'a>(&'a self, net: &'a FakeNet, system: &'a dyn System) -> Launcher<'a> {
            Launcher { layout: &self.layout, net, system, keys: &self.keys, log: &self.log }
        }

        fn start(&self, net: &FakeNet, system: &FakeSystem) -> bool {
            self.launcher(net, system).start()
        }

        fn app(&self) -> Vec<u8> {
            fs::read(self.layout.app()).unwrap()
        }

        fn log_text(&self) -> String {
            fs::read_to_string(self.layout.log()).unwrap_or_default()
        }
    }

    #[test]
    fn a_first_install_downloads_shows_installing_and_starts_the_app() {
        let w = World::new("flow-first");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(w.app(), b"MZ app 0.5.0");
        assert_eq!(system.splashes(), [(v("0.5.0"), true, Phase::Finished)]);
        // Nothing to go back to, so it isn't watched, and "Updated to" isn't said.
        assert_eq!(system.started(), [(b"MZ app 0.5.0".to_vec(), None)]);
        assert!(system.told().is_empty());
        assert!(w.log_text().contains("installed v0.5.0"), "{}", w.log_text());
    }

    /// GitHub whose app download hits a bug.
    struct BuggyDownload(FakeNet);

    impl Net for BuggyDownload {
        fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>, String> {
            self.0.get(url, cap)
        }

        fn download(
            &self,
            _url: &str,
            _cap: u64,
            _out: &mut dyn std::io::Write,
            _progress: &mut dyn FnMut(u64) -> bool,
        ) -> Result<u64, String> {
            // A panic without the panic hook's message on stderr.
            std::panic::resume_unwind(Box::new("a bug in the download"));
        }
    }

    /// GitHub whose app download hits a bug, noting where each call ran: in the update's work or
    /// not.
    struct NotedBug(FakeNet, Mutex<Vec<(&'static str, bool)>>);

    impl Net for NotedBug {
        fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>, String> {
            self.1.lock().unwrap().push(("get", crate::bug::in_update()));
            self.0.get(url, cap)
        }

        fn download(
            &self,
            _url: &str,
            _cap: u64,
            _out: &mut dyn std::io::Write,
            _progress: &mut dyn FnMut(u64) -> bool,
        ) -> Result<u64, String> {
            self.1.lock().unwrap().push(("download", crate::bug::in_update()));
            // A panic without the panic hook's message on stderr.
            std::panic::resume_unwind(Box::new("a bug in the download"));
        }
    }

    #[test]
    fn a_bug_in_the_update_s_work_is_one_the_panic_hook_calls_caught() {
        // On the work's own thread, as Windows runs it while the splash shows, and on the caller's,
        // as without a thread for it.
        for threaded in [true, false] {
            let w = World::new(&format!("flow-update-bug-noted-{threaded}"));
            w.install("0.5.0", b"MZ app 0.5.0");
            let net = NotedBug(w.github("0.6.0", b"MZ app 0.6.0"), Mutex::new(Vec::new()));
            let system = FakeSystem { threaded, ..FakeSystem::default() };
            let launcher =
                Launcher { layout: &w.layout, net: &net, system: &system, keys: &w.keys, log: &w.log };
            assert!(launcher.start());
            let calls = net.1.lock().unwrap().clone();
            // The update check runs before the work, on the launcher's own thread: a bug there ends
            // the launcher.
            let gets: Vec<bool> = calls.iter().filter(|(what, _)| *what == "get").map(|(_, c)| *c).collect();
            assert!(!gets.is_empty() && gets.iter().all(|c| !c), "threaded {threaded}: {calls:?}");
            let downloads: Vec<_> = calls.iter().filter(|(what, _)| *what == "download").copied().collect();
            assert_eq!(downloads, [("download", true)], "threaded {threaded}");
            // Inline, the mark came off this thread when update's work closure returned; threaded,
            // this thread never had it.
            assert!(!crate::bug::in_update());
            assert_eq!(system.started(), vec![(b"MZ app 0.5.0".to_vec(), None)]);
        }
    }

    #[test]
    fn a_bug_in_the_update_still_starts_the_installed_app() {
        let w = World::new("flow-update-bug");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = BuggyDownload(w.github("0.6.0", b"MZ app 0.6.0"));
        let system = FakeSystem::default();
        let started =
            Launcher { layout: &w.layout, net: &net, system: &system, keys: &w.keys, log: &w.log }.start();
        assert!(started);
        assert_eq!(system.started(), vec![(b"MZ app 0.5.0".to_vec(), None)]);
        let log = w.log_text();
        assert!(log.contains("the update stopped on a bug\n"), "{log}");
        assert!(log.contains("removed a leftover download"), "{log}");
        assert!(!w.layout.download().exists(), "the half download is tidied away");
        assert!(system.told().is_empty());
        assert_eq!(w.app(), b"MZ app 0.5.0");
    }

    #[test]
    fn a_bug_in_a_first_install_says_it_couldnt_finish() {
        let w = World::new("flow-first-bug");
        let net = BuggyDownload(w.github("0.6.0", b"MZ app 0.6.0"));
        let system = FakeSystem::default();
        let started =
            Launcher { layout: &w.layout, net: &net, system: &system, keys: &w.keys, log: &w.log }.start();
        assert!(!started);
        assert!(system.started().is_empty());
        let told = system.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0], "Augur couldn't finish installing. Start Augur again.\n\nIt stopped on a bug.");
    }

    #[test]
    fn a_bug_after_the_app_started_starts_no_second_one() {
        let w = World::new("flow-bug-running");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = BuggyDownload(w.github("0.6.0", b"MZ app 0.6.0"));
        let Check::Newer { manifest, bytes } = check::check(&net, Some(v("0.5.0")), None, &w.keys) else {
            panic!("a newer release");
        };
        // As if the bug came after the app had started.
        let system = FakeSystem { app_running: true, ..FakeSystem::default() };
        let launcher = Launcher { layout: &w.layout, net: &net, system: &system, keys: &w.keys, log: &w.log };
        assert!(launcher.update(Some(v("0.5.0")), &manifest, &bytes));
        assert!(system.started().is_empty(), "no second start");
    }

    #[test]
    fn a_cut_short_app_is_downloaded_again_even_at_the_latest_version() {
        let w = World::new("flow-cut-short");
        w.install("0.5.0", b"MZ app 0.5.0");
        fs::write(w.layout.app(), b"MZ ap").unwrap();
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(w.app(), b"MZ app 0.5.0");
        assert_eq!(system.started()[0].0, b"MZ app 0.5.0".to_vec());
        assert!(
            w.log_text().contains("the installed app is 5 bytes, not the 12 its manifest says"),
            "{}",
            w.log_text()
        );
    }

    #[test]
    fn up_to_date_starts_the_app_at_once_without_a_splash() {
        let w = World::new("flow-up-to-date");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert!(system.splashes().is_empty());
        assert_eq!(system.started(), [(b"MZ app 0.5.0".to_vec(), None)]);
        assert_eq!(net.asked().len(), 1);
    }

    #[test]
    fn an_update_replaces_the_app_says_from_what_and_drops_the_old_one_once_it_shows() {
        let w = World::new("flow-update");
        w.install("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(system.splashes(), [(v("0.5.0"), false, Phase::Finished)]);
        assert_eq!(system.started(), [(b"MZ app 0.5.0".to_vec(), Some(v("0.4.1")))]);
        assert_eq!(install::installed(&w.layout), Some(v("0.5.0")));
        assert!(!w.layout.old_app().exists(), "it started, so the old app went");
    }

    #[test]
    fn a_new_app_that_ends_before_its_window_is_replaced_by_the_old_one() {
        let w = World::new("flow-rollback");
        w.install("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.5.0", b"MZ broken 0.5.0");
        let system = FakeSystem::default().fates(&[Watch::Exited(101)]);
        assert!(w.start(&net, &system));
        assert_eq!(
            system.started(),
            [(b"MZ broken 0.5.0".to_vec(), Some(v("0.4.1"))), (b"MZ app 0.4.1".to_vec(), None)]
        );
        assert_eq!(w.app(), b"MZ app 0.4.1");
        assert_eq!(install::skipped(&w.layout, now_secs()).map(Skipped::version), Some(v("0.5.0")));
        assert!(w.log_text().contains("exit code 101"));

        // The next start doesn't offer it again.
        let again = FakeSystem::default();
        assert!(w.start(&net, &again));
        assert!(again.splashes().is_empty());
        assert_eq!(again.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
    }

    #[test]
    fn a_version_that_failed_to_start_is_left_alone_for_a_day_then_tried_again() {
        let w = World::new("flow-skip-day");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = w.github("0.5.1", b"MZ app 0.5.1");
        let system = FakeSystem::default().fates(&[Watch::Exited(101)]);
        assert!(w.start(&net, &system));
        assert_eq!(w.app(), b"MZ app 0.5.0");
        assert_eq!(
            fs::read_to_string(w.layout.skip()).unwrap(),
            "0.5.1\n",
            "the format older launchers read"
        );
        let t = 1_000_000;
        written_at(&w.layout.skip(), t);

        // An hour later: not tried, and no download.
        system.now.store(t + 3_600, Ordering::Relaxed);
        let asked = net.asked().len();
        assert!(w.start(&net, &system));
        assert_eq!(net.asked().len(), asked + 1, "only the manifest");
        assert!(
            w.log_text().contains("v0.5.1 didn't start here in the last day, so it isn't tried again yet"),
            "{}",
            w.log_text()
        );

        // A day later: tried again; it starts this time, and the skip goes.
        system.now.store(t + SKIP_FOR, Ordering::Relaxed);
        assert!(w.start(&net, &system));
        assert_eq!(w.app(), b"MZ app 0.5.1");
        assert!(!w.layout.skip().exists());
        assert!(
            w.log_text().contains("v0.5.1 didn't start here a day or more ago, so it's tried again"),
            "{}",
            w.log_text()
        );
    }

    #[test]
    fn an_install_that_fails_says_so_not_that_the_download_failed() {
        let w = World::new("flow-install-fails");
        // The app's and the old app's places are both taken by folders, so the download can't move in.
        fs::create_dir_all(w.layout.app().join("taken")).unwrap();
        fs::create_dir_all(w.layout.old_app().join("taken")).unwrap();
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem::default();
        assert!(!w.start(&net, &system));
        let told = system.told();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].starts_with("Augur couldn't finish installing. Start Augur again.\n\n"), "{told:?}");
        assert!(w.log_text().contains("couldn't install v0.5.0: "), "{}", w.log_text());
    }

    #[test]
    fn a_reason_gets_a_full_stop_unless_it_has_one() {
        assert_eq!(full_stop("Permission denied (os error 13)"), "Permission denied (os error 13).");
        assert_eq!(full_stop("Access is denied."), "Access is denied.");
        assert_eq!(full_stop("is it running?"), "is it running?");
        assert_eq!(full_stop("  "), "");
    }

    #[test]
    fn a_rollback_that_fails_tells_the_user_and_the_next_start_skips_the_broken_version() {
        let w = World::new("flow-rollback-blocked");
        w.install("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.5.0", b"MZ broken 0.5.0");
        let system = FakeSystem { block_on_start: Some(w.layout.manifest()), ..FakeSystem::default() }
            .fates(&[Watch::Exited(101)]);
        assert!(!w.start(&net, &system));
        assert_eq!(system.told().len(), 1, "{:?}", system.told());
        // The reason ends in a full stop before the advice: "… (os error 21). Start Augur again."
        assert!(system.told()[0].ends_with(". Start Augur again."), "{:?}", system.told());
        assert!(!system.told()[0].contains(") Start"), "{:?}", system.told());
        assert_eq!(install::skipped(&w.layout, now_secs()).map(Skipped::version), Some(v("0.5.0")));

        // With the block gone, the next start puts the old app back and doesn't try 0.5.0 again.
        fs::remove_dir_all(w.layout.manifest()).unwrap();
        let again = FakeSystem::default();
        assert!(w.start(&net, &again));
        assert!(again.splashes().is_empty());
        assert_eq!(again.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
    }

    #[test]
    fn a_signed_manifest_with_a_field_added_later_still_installs() {
        let w = World::new("flow-extra-field");
        w.install("0.4.1", b"MZ app 0.4.1");
        let app = b"MZ app 0.5.0";
        let json = Manifest::for_app(app, v("0.5.0"))
            .to_json()
            .replace(r#""format":1,"#, r#""format":1,"note":"x","#);
        assert!(json.contains(r#""note":"x""#));
        let sig = augur_sign::manifest::signature_text(
            &augur_sign::key::sign(&w.pair.private, augur_sign::manifest::CONTEXT, json.as_bytes()).unwrap(),
        );
        let net = FakeNet::new()
            .with(check::MANIFEST_URL, json)
            .with(&check::sig_url(v("0.5.0")), sig)
            .with(&check::app_url(v("0.5.0")), app.to_vec());
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(w.app(), app);
        assert_eq!(install::installed(&w.layout), Some(v("0.5.0")));
        assert_eq!(system.started(), [(app.to_vec(), Some(v("0.4.1")))]);
    }

    #[test]
    fn exit_0_or_no_window_yet_keeps_the_old_app_and_the_next_start_watches_again() {
        for fate in [Watch::Exited(0), Watch::StillStarting] {
            let w = World::new("flow-unsure");
            w.install("0.4.1", b"MZ app 0.4.1");
            let net = w.github("0.5.0", b"MZ app 0.5.0");
            assert!(w.start(&net, &FakeSystem::default().fates(&[fate])));
            assert!(w.layout.old_app().exists(), "{fate:?}");
            assert_eq!(install::skipped(&w.layout, now_secs()).map(Skipped::version), None);

            // Up to date now; still watched, and this time its window shows.
            let next = FakeSystem::default();
            assert!(w.start(&net, &next));
            assert_eq!(next.started(), [(b"MZ app 0.5.0".to_vec(), None)]);
            assert!(!w.layout.old_app().exists(), "{fate:?}");
        }
    }

    #[test]
    fn with_augur_or_a_game_running_nothing_is_asked_of_github() {
        for system in [
            FakeSystem { app_running: true, ..Default::default() },
            FakeSystem { game_running: true, ..Default::default() },
        ] {
            let w = World::new("flow-busy");
            w.install("0.4.1", b"MZ app 0.4.1");
            let net = w.github("0.5.0", b"MZ app 0.5.0");
            assert!(w.start(&net, &system));
            assert!(net.asked().is_empty());
            assert_eq!(system.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
        }
    }

    #[test]
    fn offline_runs_the_installed_app_or_says_why_there_is_none() {
        let w = World::new("flow-offline");
        w.install("0.4.1", b"MZ app 0.4.1");
        let system = FakeSystem::default();
        assert!(w.start(&FakeNet::new(), &system));
        assert_eq!(system.started().len(), 1);
        assert!(system.told().is_empty());

        let empty = World::new("flow-offline-first");
        let system = FakeSystem::default();
        assert!(!empty.start(&FakeNet::new(), &system));
        assert!(system.started().is_empty());
        let told = system.told();
        assert_eq!(told.len(), 1);
        assert!(told[0].starts_with("Augur couldn't download the app."), "{told:?}");
        assert!(told[0].contains("404"));
    }

    #[test]
    fn skip_runs_the_installed_app_and_cancel_on_a_first_install_says_nothing() {
        let w = World::new("flow-skip");
        w.install("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem { skip: true, ..Default::default() };
        assert!(w.start(&net, &system));
        assert_eq!(system.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
        assert_eq!(install::installed(&w.layout), Some(v("0.4.1")));
        assert!(!w.layout.download().exists());
        let log = w.log_text();
        assert!(log.contains("the update was skipped") && !log.contains("skipped ("), "{log}");

        let empty = World::new("flow-cancel");
        let net = empty.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem { skip: true, ..Default::default() };
        assert!(!empty.start(&net, &system));
        assert!(system.started().is_empty() && system.told().is_empty());
    }

    #[test]
    fn a_bad_download_runs_the_installed_app() {
        let w = World::new("flow-bad-download");
        w.install("0.4.1", b"MZ app 0.4.1");
        // The signed manifest names one app, and GitHub serves another of the same size.
        let (manifest, sig) = signed(&w.pair, "0.5.0", b"MZ app 0.5.0");
        let net = FakeNet::new()
            .with(check::MANIFEST_URL, manifest)
            .with(&check::sig_url(v("0.5.0")), sig)
            .with(&check::app_url(v("0.5.0")), b"MZ evil!!!!!".to_vec());
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(system.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
        assert!(w.log_text().contains("doesn't match"));
    }

    #[test]
    fn a_cut_off_update_is_repaired_before_the_check() {
        let w = World::new("flow-repair");
        fs::create_dir_all(w.layout.app_dir()).unwrap();
        w.keep_old("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.4.1", b"MZ app 0.4.1");
        let system = FakeSystem::default();
        assert!(w.start(&net, &system));
        assert_eq!(system.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
        assert!(w.log_text().contains("put the old app back"));
    }

    #[test]
    fn an_app_that_won_t_start_is_reported() {
        let w = World::new("flow-start-fails");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem { fail_starts: AtomicUsize::new(usize::MAX), ..Default::default() };
        assert!(!w.start(&net, &system));
        assert_eq!(system.told(), ["Augur couldn't start the app: access denied"]);
    }

    #[test]
    fn arguments_that_aren_t_unicode_go_to_the_app_as_they_are() {
        #[cfg(unix)]
        let odd = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![b'f', 0xff])
        };
        #[cfg(windows)]
        let odd = {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[u16::from(b'f'), 0xD800])
        };
        assert!(odd.to_str().is_none());
        let w = World::new("flow-args-odd");
        w.install("0.5.0", b"MZ app 0.5.0");
        let net = FakeNet::new();
        let system = FakeSystem::default();
        let args = vec![OsString::from("--check"), odd];
        assert_eq!(w.launcher(&net, &system).pass_through(&args), Ok(3));
        assert_eq!(*system.with_args.lock().unwrap(), [args]);
    }

    #[test]
    fn arguments_go_to_the_app_and_its_exit_code_comes_back() {
        let w = World::new("flow-args");
        let net = FakeNet::new();
        let system = FakeSystem::default();
        let launcher = w.launcher(&net, &system);
        let args = vec![OsString::from("--check")];
        assert_eq!(launcher.pass_through(&args), Err(NOT_INSTALLED.into()));
        w.install("0.5.0", b"MZ app 0.5.0");
        assert_eq!(launcher.pass_through(&args), Ok(3));
        assert_eq!(*system.with_args.lock().unwrap(), [args]);
        assert!(net.asked().is_empty(), "never an update");
    }

    #[test]
    fn a_first_install_goes_ahead_while_a_game_or_an_old_augur_runs() {
        for system in [
            FakeSystem { app_running: true, ..Default::default() },
            FakeSystem { game_running: true, ..Default::default() },
        ] {
            let w = World::new("flow-first-busy");
            let net = w.github("0.5.0", b"MZ app 0.5.0");
            assert!(w.start(&net, &system));
            assert_eq!(system.started(), [(b"MZ app 0.5.0".to_vec(), None)]);
        }
    }

    #[test]
    fn a_skip_file_without_an_app_doesn_t_stop_an_install() {
        let w = World::new("flow-first-skip");
        fs::create_dir_all(w.layout.app_dir()).unwrap();
        fs::write(w.layout.skip(), "0.5.0\n").unwrap();
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        assert!(w.start(&net, &FakeSystem::default()));
        assert_eq!(w.app(), b"MZ app 0.5.0");
    }

    #[test]
    fn a_new_app_that_can_t_be_started_is_replaced_by_the_old_one() {
        let w = World::new("flow-cant-start");
        w.install("0.4.1", b"MZ app 0.4.1");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let system = FakeSystem { fail_starts: AtomicUsize::new(1), ..Default::default() };
        assert!(w.start(&net, &system));
        assert_eq!(system.started(), [(b"MZ app 0.4.1".to_vec(), None)]);
        assert_eq!(w.app(), b"MZ app 0.4.1");
        assert_eq!(install::skipped(&w.layout, now_secs()).map(Skipped::version), Some(v("0.5.0")));
        assert!(system.told().is_empty());
    }

    /// Notes the splash's phase each time the flow shows a message or starts the app.
    struct Observer<'a> {
        status: &'a Status,
        seen: Mutex<Vec<(&'static str, Phase)>>,
    }

    impl System for Observer<'_> {
        fn app_running(&self) -> bool {
            false
        }

        fn game_running(&self) -> bool {
            false
        }

        fn start(&self, _: &Path, _: Option<Version>) -> Result<Box<dyn Child>, String> {
            self.seen.lock().unwrap().push(("start", self.status.phase()));
            Ok(Box::new(FakeChild(Watch::StillStarting)))
        }

        fn run_with_args(&self, _: &Path, _: &[OsString]) -> Result<i32, String> {
            Ok(0)
        }

        fn tell(&self, _: &str) {
            self.seen.lock().unwrap().push(("tell", self.status.phase()));
        }

        fn with_splash(&self, _: &Status, work: &mut (dyn FnMut() + Send)) {
            work();
        }

        fn now(&self) -> u64 {
            now_secs()
        }
    }

    #[test]
    fn the_splash_is_over_before_a_fallback_message_or_app() {
        let manifest = Manifest::for_app(b"MZ app 0.5.0", v("0.5.0"));
        // A first install that can't download: its message comes once the splash is over.
        let w = World::new("flow-fallback-first");
        let status = Status::new(v("0.5.0"), true, manifest.size);
        let system = Observer { status: &status, seen: Mutex::new(Vec::new()) };
        assert!(!w.launcher(&FakeNet::new(), &system).download_and_run(None, &manifest, b"{}", &status));
        assert_eq!(*system.seen.lock().unwrap(), [("tell", Phase::Finished)]);

        // A skipped update with a kept old app: the installed app is started, and watched, after it.
        let w = World::new("flow-fallback-skip");
        w.install("0.4.1", b"MZ app 0.4.1").keep_old("0.4.0", b"MZ app 0.4.0");
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        let status = Status::new(v("0.5.0"), false, manifest.size);
        status.ask_skip();
        let system = Observer { status: &status, seen: Mutex::new(Vec::new()) };
        assert!(w.launcher(&net, &system).download_and_run(Some(v("0.4.1")), &manifest, b"{}", &status));
        assert_eq!(*system.seen.lock().unwrap(), [("start", Phase::Finished)]);
    }

    #[test]
    fn a_cancel_whose_download_then_fails_says_nothing() {
        // Cancel on a first install while the download hangs: it then fails (here a 404) rather
        // than stopping, and that's the Cancel, not a reason for a message.
        let manifest = Manifest::for_app(b"MZ app 0.5.0", v("0.5.0"));
        let w = World::new("flow-cancel-then-fail");
        let status = Status::new(v("0.5.0"), true, manifest.size);
        status.ask_skip();
        let system = Observer { status: &status, seen: Mutex::new(Vec::new()) };
        assert!(!w.launcher(&FakeNet::new(), &system).download_and_run(None, &manifest, b"{}", &status));
        assert!(system.seen.lock().unwrap().is_empty());
        // The error is kept in the log, though the user is told nothing.
        let log = w.log_text();
        assert!(log.contains("the update was skipped (") && log.contains("404"), "{log}");
    }

    #[test]
    fn the_splash_hears_the_work_is_over_even_after_a_panic() {
        let status = Status::new(v("0.5.0"), false, 1);
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _over = Over(&status);
            // A panic without the panic hook's message on stderr.
            std::panic::resume_unwind(Box::new("the work broke"));
        }));
        assert!(ended.is_err());
        assert_eq!(status.phase(), Phase::Finished);
    }

    #[test]
    fn the_log_says_when_each_start_began_and_how_the_download_went() {
        let w = World::new("flow-log");
        fs::create_dir_all(w.layout.app_dir()).unwrap();
        fs::write(w.layout.download(), b"half").unwrap();
        let net = w.github("0.5.0", b"MZ app 0.5.0");
        assert!(w.start(&net, &FakeSystem::default()));
        let log = w.log_text();
        let lines: Vec<&str> = log.lines().collect();
        assert!(lines[0].ends_with(" started"), "{log}");
        assert_eq!(lines[1], "T removed a leftover download", "this start's tidying follows its first line");
        assert!(log.contains("downloaded 12 bytes in "), "{log}");
        w.launcher(&net, &FakeSystem::default()).pass_through(&[OsString::from("--check")]).unwrap();
        assert!(w.log_text().contains("started with arguments, so no update check"));
    }
}
