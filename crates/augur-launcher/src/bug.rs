//! What launcher.log says about a panic, and whether this thread is in the update's work, whose
//! panic the launcher catches and goes on from.

use crate::log::Log;
use std::cell::Cell;
use std::marker::PhantomData;
use std::path::PathBuf;

thread_local! {
    /// True while this thread runs the update's work (`flow`'s `update`).
    static IN_UPDATE: Cell<bool> = const { Cell::new(false) };
}

/// While held, a panic on this thread is one the update catches. Dropping it, also in an unwind,
/// puts back what the flag was. Not `Send`: the flag is this thread's.
#[must_use = "the flag is set only while the guard is held"]
pub struct InUpdate {
    was: bool,
    _here: PhantomData<*const ()>,
}

impl InUpdate {
    /// Mark this thread as in the update's work until the guard drops.
    pub fn enter() -> InUpdate {
        InUpdate { was: IN_UPDATE.replace(true), _here: PhantomData }
    }
}

impl Drop for InUpdate {
    fn drop(&mut self) {
        IN_UPDATE.set(self.was);
    }
}

/// Whether a panic on this thread now is one the update catches.
pub fn in_update() -> bool {
    IN_UPDATE.get()
}

/// launcher.log's line for a panic at `at` (file, line) with `message`, in one line: "the update
/// hit a bug" when the update catches it, so the launcher goes on, else "the launcher stopped on a
/// bug".
pub fn line(caught: bool, at: Option<(&str, u32)>, message: Option<&str>) -> String {
    let what = if caught { "the update hit a bug" } else { "the launcher stopped on a bug" };
    let place = at.map_or_else(String::new, |(file, line)| format!(" at {file}:{line}"));
    let message = match message {
        Some(m) => m.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; "),
        None => "(no message)".to_string(),
    };
    format!("{what}{place}: {message}")
}

/// From now on, a panic on any thread adds its `line` to the log at `path`, `stamp` giving the
/// time. The launcher has no console, so without this a panic would go without a word. The log is
/// opened afresh for each, so a panic while the launcher's own `Log` is writing still gets its line.
pub fn log_panics(path: PathBuf, stamp: fn() -> String) {
    std::panic::set_hook(Box::new(move |info| {
        let at = info.location().map(|at| (at.file(), at.line()));
        Log::new(path.clone(), stamp).line(&line(in_update(), at, info.payload_as_str()));
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_whether_the_launcher_goes_on_in_one_line() {
        let at = Some(("crates/augur-launcher/src/install.rs", 123));
        assert_eq!(
            line(true, at, Some("index out of bounds")),
            "the update hit a bug at crates/augur-launcher/src/install.rs:123: index out of bounds"
        );
        assert_eq!(
            line(false, at, Some("index out of bounds")),
            "the launcher stopped on a bug at crates/augur-launcher/src/install.rs:123: index out of bounds"
        );
        // A message over several lines stays one log line; a payload that isn't text, and no
        // location, still make one.
        assert_eq!(line(true, None, Some("first\n  second\n\n")), "the update hit a bug: first; second");
        assert_eq!(line(false, None, None), "the launcher stopped on a bug: (no message)");
    }

    #[test]
    fn the_flag_is_set_while_the_guard_is_held_even_through_a_panic() {
        assert!(!in_update());
        {
            let _outer = InUpdate::enter();
            assert!(in_update());
            {
                let _inner = InUpdate::enter();
                assert!(in_update());
            }
            assert!(in_update(), "an inner guard puts back what it found");
        }
        assert!(!in_update());
        // A panic while held: the unwind drops the guard. Without the panic hook's message on stderr.
        let caught: std::thread::Result<()> = std::panic::catch_unwind(|| {
            let _held = InUpdate::enter();
            std::panic::resume_unwind(Box::new("a bug"));
        });
        assert!(caught.is_err());
        assert!(!in_update(), "cleared by the unwind");
    }

    #[test]
    fn the_hook_logs_a_caught_bug_as_the_update_s_and_any_other_as_the_launcher_stopping() {
        let dir = crate::testkit::temp_dir("panic-hook");
        // The logs folder isn't there yet: the log makes it.
        let path = dir.join("logs").join("launcher.log");
        // The hook in place, put back after.
        let harness = std::panic::take_hook();
        log_panics(path.clone(), || "T".into());
        // A bug the update catches, on a thread of its own as on Windows; then one nothing catches.
        let caught = std::thread::spawn(|| {
            let _in = InUpdate::enter();
            let r: std::thread::Result<()> = std::panic::catch_unwind(|| panic!("caught on purpose"));
            r.is_err()
        })
        .join();
        let uncaught = {
            // Marked on this thread, which starts it: the flag is each thread's own.
            let _here = InUpdate::enter();
            std::thread::spawn(|| panic!("not caught on purpose")).join()
        };
        // Ours goes, and the harness's comes back. A test panicking meanwhile adds its line to this
        // file too (and not to the test output), hence the search.
        std::panic::set_hook(harness);
        assert_eq!(caught.ok(), Some(true));
        assert!(uncaught.is_err());
        let text = std::fs::read_to_string(&path).unwrap();
        let at = format!(" at {}:", file!());
        let find = |start: &str, end: &str| {
            text.lines().position(|l| l.starts_with(start) && l.contains(&at) && l.ends_with(end))
        };
        let lines = (
            find("T the update hit a bug at ", ": caught on purpose"),
            find("T the launcher stopped on a bug at ", ": not caught on purpose"),
        );
        assert!(matches!(lines, (Some(a), Some(b)) if a < b), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
