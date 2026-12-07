//! What an update is doing, shared by the thread doing it and the splash window showing it.

use augur_sign::Version;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// Where the update is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// The app is downloading.
    Downloading,
    /// Installed; the new app is starting.
    Starting,
    /// Nothing more to show: the splash closes.
    Finished,
}

/// What an update is doing, shared between its thread and the splash.
pub struct Status {
    /// The version being installed.
    pub version: Version,
    /// No app was installed before, so the splash says "Installing" and offers "Cancel".
    pub first_install: bool,
    /// The download's size, from the manifest.
    pub total: u64,
    done: AtomicU64,
    phase: AtomicU8,
    skip: AtomicBool,
}

impl Status {
    /// A status at the start of a download of `total` bytes.
    pub fn new(version: Version, first_install: bool, total: u64) -> Status {
        Status {
            version,
            first_install,
            total,
            done: AtomicU64::new(0),
            phase: AtomicU8::new(0),
            skip: AtomicBool::new(false),
        }
    }

    /// Bytes downloaded so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::Relaxed)
    }

    /// Records the bytes downloaded so far.
    pub fn set_done(&self, bytes: u64) {
        self.done.store(bytes, Ordering::Relaxed);
    }

    /// Where the update is now.
    pub fn phase(&self) -> Phase {
        match self.phase.load(Ordering::Acquire) {
            0 => Phase::Downloading,
            1 => Phase::Starting,
            _ => Phase::Finished,
        }
    }

    /// The app is installed and starting.
    pub fn starting(&self) {
        self.phase.store(1, Ordering::Release);
    }

    /// The update is over, and the splash can go.
    pub fn finish(&self) {
        self.phase.store(2, Ordering::Release);
    }

    /// The splash's Skip (or Cancel) was clicked: the download stops.
    pub fn ask_skip(&self) {
        self.skip.store(true, Ordering::Relaxed);
    }

    /// Whether Skip (or Cancel) was clicked.
    pub fn skip_asked(&self) -> bool {
        self.skip.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_status_goes_from_downloading_to_starting_to_finished() {
        let s = Status::new(Version::parse("0.5.0").unwrap(), false, 100);
        assert_eq!((s.phase(), s.done(), s.skip_asked()), (Phase::Downloading, 0, false));
        s.set_done(40);
        assert_eq!(s.done(), 40);
        s.starting();
        assert_eq!(s.phase(), Phase::Starting);
        s.finish();
        assert_eq!(s.phase(), Phase::Finished);
        s.ask_skip();
        assert!(s.skip_asked());
    }
}
