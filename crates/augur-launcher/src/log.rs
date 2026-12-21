//! `launcher.log`: one line per event, for the user's tests. It never holds a key or the user's
//! folder, and it stays under 256 KB: past that, the older half goes.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

const CAP: u64 = 256 * 1024;

/// The launcher's log file.
pub struct Log {
    path: PathBuf,
    /// The local time, as the line's prefix.
    stamp: fn() -> String,
    lock: Mutex<()>,
}

impl Log {
    /// A log at `path`; `stamp` gives each line's time.
    pub fn new(path: PathBuf, stamp: fn() -> String) -> Log {
        Log { path, stamp, lock: Mutex::new(()) }
    }

    /// Add a line. A log that can't be written is no reason to stop, so errors are dropped.
    pub fn line(&self, text: &str) {
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if fs::metadata(&self.path).is_ok_and(|m| m.len() > CAP) {
            self.drop_older_half();
        }
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&self.path) {
            let _ = writeln!(file, "{} {text}", (self.stamp)());
        }
    }

    /// Keep the newer half, from the first whole line on.
    fn drop_older_half(&self) {
        let Ok(bytes) = fs::read(&self.path) else { return };
        let half = bytes.len() / 2;
        let start = bytes[half..].iter().position(|&b| b == b'\n').map_or(bytes.len(), |i| half + i + 1);
        let _ = fs::write(&self.path, &bytes[start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::temp_dir;

    #[test]
    fn lines_are_stamped_and_added_and_the_folder_is_made() {
        let dir = temp_dir("log");
        let path = dir.join("logs").join("launcher.log");
        let log = Log::new(path.clone(), || "2026-12-06 08:00:00".into());
        log.line("Launcher 0.5.0 starting");
        log.line("up to date");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "2026-12-06 08:00:00 Launcher 0.5.0 starting\n2026-12-06 08:00:00 up to date\n"
        );
    }

    #[test]
    fn past_the_cap_the_older_half_goes_at_a_line_boundary() {
        let dir = temp_dir("log-cap");
        let path = dir.join("launcher.log");
        let log = Log::new(path.clone(), || "T".into());
        let line = "x".repeat(99);
        for n in 0..3000 {
            log.line(&format!("{n:05} {line}"));
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.len() as u64 <= CAP + 200, "{}", text.len());
        assert!(text.starts_with("T "), "starts on a whole line");
        assert!(text.ends_with(&format!("02999 {line}\n")), "the newest line is kept");
        assert!(text.len() as u64 > CAP / 2, "the newer half stays: {}", text.len());
        assert!(!text.contains("T 00000 "), "the oldest lines went");
    }
}
