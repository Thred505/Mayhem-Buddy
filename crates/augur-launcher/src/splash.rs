//! The splash shown while an update downloads and the new app starts: its text, bar and button
//! for a moment, and when it closes. The window that paints it is Windows-only (`win/splash.rs`).

use crate::status::{Phase, Status};
use std::time::{Duration, Instant};

/// Once the new app is starting, the splash waits at most this long for its window.
pub const STARTING_SHOWN: Duration = Duration::from_secs(10);

/// The splash's text for one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    /// The bold first line.
    pub status: String,
    /// The smaller line under it.
    pub detail: String,
    /// The bar's fill, 0 to 1.
    pub bar: f32,
    /// "Skip" while an update downloads, "Cancel" while the first install does; none after.
    pub button: Option<&'static str>,
}

/// The splash's text for the update's state.
pub fn lines(status: &Status) -> Lines {
    let version = status.version;
    match status.phase() {
        // Skip (or Cancel) was asked: the download stops at its next piece, or when it times out.
        Phase::Downloading if status.skip_asked() => Lines {
            status: if status.first_install {
                "Cancelling…".into()
            } else {
                "Skipping the update…".into()
            },
            detail: format!("{} of {} MB", mb(status.done()), mb(status.total)),
            bar: (status.done() as f32 / status.total.max(1) as f32).clamp(0.0, 1.0),
            button: None,
        },
        Phase::Downloading => Lines {
            status: if status.first_install {
                format!("Installing Augur v{version}")
            } else {
                format!("Updating Augur to v{version}")
            },
            detail: format!("{} of {} MB", mb(status.done()), mb(status.total)),
            bar: (status.done() as f32 / status.total.max(1) as f32).clamp(0.0, 1.0),
            button: Some(if status.first_install { "Cancel" } else { "Skip" }),
        },
        Phase::Starting | Phase::Finished => Lines {
            status: "Starting Augur…".into(),
            detail: format!("v{version} is installed."),
            bar: 1.0,
            button: None,
        },
    }
}

/// Megabytes with one decimal, as in "4.2".
fn mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_000_000.0)
}

/// When the splash closes: once the update is over, or once the new app has had
/// `STARTING_SHOWN` to show its window.
#[derive(Default)]
pub struct Closing {
    starting_since: Option<Instant>,
}

impl Closing {
    /// Whether the splash closes now, given the phase and the time.
    pub fn should_close(&mut self, phase: Phase, now: Instant) -> bool {
        match phase {
            Phase::Downloading => false,
            Phase::Starting => now >= *self.starting_since.get_or_insert(now) + STARTING_SHOWN,
            Phase::Finished => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_sign::Version;

    fn status(first_install: bool) -> Status {
        Status::new(Version::parse("0.5.0").unwrap(), first_install, 11_134_976)
    }

    #[test]
    fn an_update_says_updating_with_the_megabytes_a_bar_and_skip() {
        let s = status(false);
        s.set_done(4_200_000);
        let l = lines(&s);
        assert_eq!(l.status, "Updating Augur to v0.5.0");
        assert_eq!(l.detail, "4.2 of 11.1 MB");
        assert!((l.bar - 0.377).abs() < 0.001, "{}", l.bar);
        assert_eq!(l.button, Some("Skip"));
    }

    #[test]
    fn a_first_install_says_installing_and_offers_cancel() {
        let l = lines(&status(true));
        assert_eq!(l.status, "Installing Augur v0.5.0");
        assert_eq!((l.detail.as_str(), l.bar, l.button), ("0.0 of 11.1 MB", 0.0, Some("Cancel")));
    }

    #[test]
    fn after_skip_or_cancel_it_says_so_and_the_button_goes() {
        let s = status(false);
        s.set_done(4_200_000);
        s.ask_skip();
        let l = lines(&s);
        assert_eq!(
            (l.status.as_str(), l.detail.as_str(), l.button),
            ("Skipping the update…", "4.2 of 11.1 MB", None)
        );
        let first = status(true);
        first.ask_skip();
        assert_eq!((lines(&first).status.as_str(), lines(&first).button), ("Cancelling…", None));
    }

    #[test]
    fn once_installed_it_says_starting_with_a_full_bar_and_no_button() {
        let s = status(false);
        s.starting();
        assert_eq!(
            lines(&s),
            Lines {
                status: "Starting Augur…".into(),
                detail: "v0.5.0 is installed.".into(),
                bar: 1.0,
                button: None
            }
        );
    }

    #[test]
    fn it_closes_when_the_update_is_over_or_10_s_after_the_app_starts() {
        let t = Instant::now();
        let mut c = Closing::default();
        assert!(!c.should_close(Phase::Downloading, t));
        assert!(!c.should_close(Phase::Starting, t + Duration::from_secs(30)), "the clock starts here");
        assert!(!c.should_close(Phase::Starting, t + Duration::from_secs(39)));
        assert!(c.should_close(Phase::Starting, t + Duration::from_secs(40)));
        assert!(Closing::default().should_close(Phase::Finished, t));
    }
}
