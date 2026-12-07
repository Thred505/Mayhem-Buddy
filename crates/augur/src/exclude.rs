//! Whether Windows keeps the overlay window out of screen captures, when to ask it again, and
//! what to say in augur.log about each try. Pure: the Windows calls sit behind `Affinity`
//! (`win::overlay`).
//!
//! The overlay shows whether or not it's kept out, but for the one case at the end. While it isn't
//! kept out, the card reader blanks the overlay's own marks in every capture (`ink`), so the
//! overlay can never read itself. The tries are bounded and come only on the overlay window's
//! passes, which run on a change, never on a timer: one when the window is found (still hidden, so
//! it's kept out before it first shows), then only while it's shown, a second apart, five in all
//! for the window's life. After the fifth failure there are no more, and the reader blanks the
//! marks for the rest of the run. A window that reads back another affinity, or whose affinity
//! can't be read back, and that Windows won't set back to none could show black in captures
//! (`Exclusion::stuck`), so it stays hidden for the run (as before v0.4.1).

use std::time::{Duration, Instant};

/// Tries for the window's life, the first while it's still hidden.
pub const ATTEMPTS: u8 = 5;
/// The tries after the first wait for the window to be shown, and come at most this often. A
/// window kept out is checked at most this often too, while it's shown.
pub const RETRY_EVERY: Duration = Duration::from_secs(1);

/// What one try gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Kept out of captures: the window reads back WDA_EXCLUDEFROMCAPTURE.
    Excluded,
    /// Windows refused: the call's error code (like 0x80070008).
    Refused(String),
    /// The affinity couldn't be read back (the code); the window was set back to none, unless
    /// Windows refused that too (`reset` false).
    Unread { code: String, reset: bool },
    /// The call worked but the window reads back another `affinity` (`0x1`, WDA_MONITOR, on Windows
    /// before 10 version 2004), which would show it black in captures; it was set back to none,
    /// unless Windows refused that too (`reset` false). Asking again can't change that.
    Other { affinity: u32, reset: bool },
}

/// The overlay window, as far as its capture affinity goes.
pub trait Affinity {
    fn shown(&self) -> bool;
    /// Ask Windows to keep it out of screen captures: one SetWindowDisplayAffinity try.
    fn exclude(&self) -> Outcome;
    /// Whether it reads back WDA_EXCLUDEFROMCAPTURE now.
    fn kept_out(&self) -> bool;
    /// The Windows build and the window's extended styles, for augur.log.
    fn system(&self) -> String;
}

#[derive(Debug, Default)]
pub struct Exclusion {
    excluded: bool,
    stuck: bool,
    attempts: u8,
    last: Option<Instant>,
    checked: Option<Instant>,
}

impl Exclusion {
    /// Kept out of captures.
    pub fn excluded(&self) -> bool {
        self.excluded
    }

    /// The window may show black in captures and can't be set back: it must stay hidden.
    pub fn stuck(&self) -> bool {
        self.stuck
    }

    /// One pass of the overlay window at `now`: check a shown window that was kept out, and try
    /// when a try is due. The lines for augur.log.
    pub fn pass(&mut self, window: &dyn Affinity, now: Instant) -> Vec<String> {
        let shown = window.shown();
        let mut lines = Vec::new();
        if shown && self.excluded && self.checked.is_none_or(|at| since(at, now) >= RETRY_EVERY) {
            self.checked = Some(now);
            if !window.kept_out() {
                self.excluded = false;
                lines.push(
                    "The overlay is back in screen captures: Windows dropped its affinity. The card \
                     reader blanks the overlay's own marks again"
                        .to_string(),
                );
            }
        }
        if self.due(shown, now) {
            let outcome = window.exclude();
            lines.push(self.record(&outcome, shown, &window.system(), now));
        }
        lines
    }

    /// Whether to try at `now`, with the window `shown` or not: the first try at once, the rest
    /// only while it's shown, `RETRY_EVERY` apart, until it works or `ATTEMPTS` are used.
    fn due(&self, shown: bool, now: Instant) -> bool {
        if self.excluded || self.attempts >= ATTEMPTS {
            return false;
        }
        match self.last {
            None => true,
            Some(at) => shown && since(at, now) >= RETRY_EVERY,
        }
    }

    /// Take a try's `outcome`, made at `now` with the window `shown` or not; `system` names the
    /// Windows build and the window's extended styles. The line for augur.log.
    fn record(&mut self, outcome: &Outcome, shown: bool, system: &str, now: Instant) -> String {
        self.attempts = self.attempts.saturating_add(1);
        self.last = Some(now);
        let n = self.attempts;
        let when = if shown { "shown" } else { "hidden" };
        let why = match outcome {
            Outcome::Excluded => {
                self.excluded = true;
                self.checked = Some(now);
                return format!(
                    "The overlay is kept out of screen captures (try {n} of {ATTEMPTS}, {when}; {system})"
                );
            }
            Outcome::Refused(code) => code.clone(),
            Outcome::Unread { code, reset: true } => format!("read back {code}"),
            Outcome::Unread { code, reset: false } => {
                (self.attempts, self.stuck) = (ATTEMPTS, true);
                format!("read back {code}, and Windows refused to set it back to none")
            }
            Outcome::Other { affinity, reset } => {
                self.attempts = ATTEMPTS;
                self.stuck = !*reset;
                let back =
                    if *reset { "set back to none" } else { "and Windows refused to set it back to none" };
                format!("it reads back affinity {affinity:#x}, {back}")
            }
        };
        if self.stuck {
            return format!(
                "Windows didn't keep the overlay out of screen captures (try {n} of {ATTEMPTS}, {when}: \
                 {why}; {system}). It could cover League's cards with black in the card reader's captures, \
                 so it stays hidden this run"
            );
        }
        let next =
            if self.attempts >= ATTEMPTS { "No more tries this run" } else { "Asking again once it's shown" };
        format!(
            "Windows didn't keep the overlay out of screen captures (try {n} of {ATTEMPTS}, {when}: \
             {why}; {system}). It shows anyway, and the card reader blanks the overlay's own marks. {next}"
        )
    }
}

fn since(at: Instant, now: Instant) -> Duration {
    now.saturating_duration_since(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;

    const SYSTEM: &str = "Windows 10.0.19045, ex-style 0x080800a8";
    const TEN_MINUTES: u64 = 600_000;

    /// A window whose tries give `outcomes` in turn (then the last one again), counting the calls.
    struct FakeWindow {
        shown: Cell<bool>,
        outcomes: RefCell<VecDeque<Outcome>>,
        kept: Cell<bool>,
        tries: Cell<u32>,
        checks: Cell<u32>,
    }

    impl FakeWindow {
        fn new(outcomes: &[Outcome]) -> FakeWindow {
            FakeWindow {
                shown: Cell::new(false),
                outcomes: RefCell::new(outcomes.iter().cloned().collect()),
                kept: Cell::new(false),
                tries: Cell::new(0),
                checks: Cell::new(0),
            }
        }
    }

    impl Affinity for FakeWindow {
        fn shown(&self) -> bool {
            self.shown.get()
        }
        fn exclude(&self) -> Outcome {
            self.tries.set(self.tries.get() + 1);
            let mut outcomes = self.outcomes.borrow_mut();
            let outcome = if outcomes.len() > 1 { outcomes.pop_front() } else { outcomes.front().cloned() };
            let outcome = outcome.expect("an outcome");
            self.kept.set(outcome == Outcome::Excluded);
            outcome
        }
        fn kept_out(&self) -> bool {
            self.checks.set(self.checks.get() + 1);
            self.kept.get()
        }
        fn system(&self) -> String {
            SYSTEM.into()
        }
    }

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    fn refused() -> Outcome {
        Outcome::Refused("0x80070008".into())
    }

    /// A pass every 100 ms from `from` to `to` (ms after `t0`), the lines said.
    fn passes(e: &mut Exclusion, w: &FakeWindow, t0: Instant, from: u64, to: u64) -> Vec<String> {
        (from..to).step_by(100).flat_map(|ms| e.pass(w, at(t0, ms))).collect()
    }

    #[test]
    fn kept_out_on_the_first_try_is_one_call_and_one_line() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[Outcome::Excluded]));
        assert!(!e.excluded(), "in captures until Windows says otherwise");
        let lines = e.pass(&w, t0);
        assert_eq!(
            lines,
            vec![
                "The overlay is kept out of screen captures (try 1 of 5, hidden; Windows 10.0.19045, \
                 ex-style 0x080800a8)"
            ]
        );
        assert!(e.excluded());
        w.shown.set(true);
        let later = passes(&mut e, &w, t0, 100, TEN_MINUTES);
        assert!(later.is_empty(), "{later:?}");
        assert_eq!(w.tries.get(), 1, "one call");
        assert!(w.checks.get() <= 600, "a shown window is checked at most once a second: {}", w.checks.get());
        assert!(e.excluded());
    }

    #[test]
    fn five_refusals_are_exactly_five_calls_then_none_for_ten_minutes() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[refused()]));
        let first = e.pass(&w, t0);
        assert_eq!(
            first,
            vec![
                "Windows didn't keep the overlay out of screen captures (try 1 of 5, hidden: 0x80070008; \
                 Windows 10.0.19045, ex-style 0x080800a8). It shows anyway, and the card reader blanks the \
                 overlay's own marks. Asking again once it's shown"
            ]
        );
        w.shown.set(true);
        // The fifth try comes 4 s in; then ten minutes more.
        let lines = passes(&mut e, &w, t0, 100, 4_100 + TEN_MINUTES);
        assert_eq!(w.tries.get(), 5, "exactly five calls");
        assert_eq!(lines.len(), 4, "one line per try: {lines:?}");
        assert!(lines[0].contains("(try 2 of 5, shown: 0x80070008;"), "{}", lines[0]);
        assert!(lines[2].ends_with("Asking again once it's shown"), "{}", lines[2]);
        assert!(lines[3].contains("(try 5 of 5, shown:"), "{}", lines[3]);
        assert!(lines[3].ends_with("No more tries this run"), "{}", lines[3]);
        assert!(!e.excluded(), "the reader blanks the marks for good");
        assert_eq!(w.checks.get(), 0, "nothing to check on a window never kept out");
    }

    #[test]
    fn the_tries_come_a_second_apart_while_shown() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[refused()]));
        e.pass(&w, t0);
        w.shown.set(true);
        passes(&mut e, &w, t0, 100, 1_000);
        assert_eq!(w.tries.get(), 1, "under a second after the first");
        e.pass(&w, at(t0, 1_000));
        assert_eq!(w.tries.get(), 2);
        passes(&mut e, &w, t0, 1_100, 2_000);
        assert_eq!(w.tries.get(), 2);
    }

    #[test]
    fn a_hidden_window_is_never_tried_again_or_checked() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[refused()]));
        e.pass(&w, t0);
        let lines = passes(&mut e, &w, t0, 100, TEN_MINUTES);
        assert!(lines.is_empty(), "{lines:?}");
        assert_eq!((w.tries.get(), w.checks.get()), (1, 0), "the one try when it's found");
        // Kept out, then hidden: not checked either.
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[Outcome::Excluded]));
        e.pass(&w, t0);
        passes(&mut e, &w, t0, 100, TEN_MINUTES);
        assert_eq!((w.tries.get(), w.checks.get()), (1, 0));
    }

    #[test]
    fn a_later_try_that_works_ends_the_tries() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[refused(), refused(), Outcome::Excluded]));
        e.pass(&w, t0);
        w.shown.set(true);
        let lines = passes(&mut e, &w, t0, 100, TEN_MINUTES);
        assert_eq!(w.tries.get(), 3);
        assert!(e.excluded());
        assert!(
            lines
                .last()
                .unwrap()
                .starts_with("The overlay is kept out of screen captures (try 3 of 5, shown;"),
            "{lines:?}"
        );
    }

    #[test]
    fn a_window_that_loses_its_affinity_is_back_in_captures_and_tried_again_within_the_five() {
        let t0 = Instant::now();
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[Outcome::Excluded]));
        e.pass(&w, t0);
        w.shown.set(true);
        e.pass(&w, at(t0, 1_000));
        assert_eq!(w.checks.get(), 1);
        w.kept.set(false);
        let lines = e.pass(&w, at(t0, 2_000));
        assert_eq!(
            lines[0],
            "The overlay is back in screen captures: Windows dropped its affinity. The card reader \
             blanks the overlay's own marks again"
        );
        assert!(
            lines[1].starts_with("The overlay is kept out of screen captures (try 2 of 5, shown;"),
            "{lines:?}"
        );
        assert!(e.excluded());
        // Lost every time: the five tries still bound it.
        let (mut e, w) = (Exclusion::default(), FakeWindow::new(&[Outcome::Excluded]));
        w.shown.set(true);
        for k in 0..6000 {
            w.kept.set(false);
            e.pass(&w, at(t0, k * 100));
        }
        assert_eq!(w.tries.get(), 5, "five tries for the window's life");
        assert!(!e.excluded());
    }

    #[test]
    fn the_line_says_when_the_affinity_couldn_t_be_set_back_or_read_back() {
        let t0 = Instant::now();
        let (mut e, w) =
            (Exclusion::default(), FakeWindow::new(&[Outcome::Other { affinity: 1, reset: false }]));
        let lines = e.pass(&w, t0);
        assert!(
            lines[0].contains(
                "(try 1 of 5, hidden: it reads back affinity 0x1, and Windows refused to set it back to none;"
            ),
            "{lines:?}"
        );
        let (mut e, w) = (
            Exclusion::default(),
            FakeWindow::new(&[Outcome::Unread { code: "0x80070005".into(), reset: true }]),
        );
        let lines = e.pass(&w, t0);
        assert!(lines[0].contains("(try 1 of 5, hidden: read back 0x80070005;"), "{lines:?}");
        let (mut e, w) = (
            Exclusion::default(),
            FakeWindow::new(&[Outcome::Unread { code: "0x80070005".into(), reset: false }]),
        );
        let lines = e.pass(&w, t0);
        assert_eq!(
            lines,
            vec![
                "Windows didn't keep the overlay out of screen captures (try 1 of 5, hidden: read back \
                 0x80070005, and Windows refused to set it back to none; Windows 10.0.19045, ex-style \
                 0x080800a8). It could cover League's cards with black in the card reader's captures, so \
                 it stays hidden this run"
            ]
        );
    }

    #[test]
    fn a_window_left_black_in_captures_stays_hidden_and_is_said_once() {
        for outcome in [
            Outcome::Other { affinity: 1, reset: false },
            Outcome::Unread { code: "0x80070005".into(), reset: false },
        ] {
            let w = FakeWindow::new(std::slice::from_ref(&outcome));
            let mut e = Exclusion::default();
            let t0 = Instant::now();
            let lines = e.pass(&w, t0);
            assert!(e.stuck(), "{outcome:?}");
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].contains(SYSTEM) && lines[0].contains("stays hidden"), "{}", lines[0]);
            assert!(!lines[0].contains("It shows anyway"), "{}", lines[0]);
            // No more tries, and nothing more said.
            w.shown.set(true);
            for s in 1..10 {
                assert!(e.pass(&w, t0 + Duration::from_secs(s)).is_empty());
            }
            assert_eq!(w.tries.get(), 1);
        }
    }

    #[test]
    fn a_read_back_that_failed_but_was_reset_is_tried_again_as_before() {
        let t0 = Instant::now();
        let w = FakeWindow::new(&[Outcome::Unread { code: "0x80070005".into(), reset: true }]);
        let mut e = Exclusion::default();
        let lines = e.pass(&w, t0);
        assert!(!e.stuck());
        assert!(
            lines[0].contains("read back 0x80070005") && lines[0].contains("Asking again"),
            "{}",
            lines[0]
        );
        // Shown, it's asked again a second later.
        w.shown.set(true);
        let lines = e.pass(&w, at(t0, 1_000));
        assert_eq!(w.tries.get(), 2);
        assert!(lines[0].contains("(try 2 of 5, shown: read back 0x80070005;"), "{lines:?}");
    }

    #[test]
    fn a_window_set_back_to_none_shows_anyway() {
        let w = FakeWindow::new(&[Outcome::Other { affinity: 1, reset: true }]);
        let mut e = Exclusion::default();
        let lines = e.pass(&w, Instant::now());
        assert!(!e.stuck() && lines[0].contains("It shows anyway"), "{lines:?}");
    }

    #[test]
    fn another_affinity_read_back_ends_the_tries_at_once() {
        let t0 = Instant::now();
        let (mut e, w) =
            (Exclusion::default(), FakeWindow::new(&[Outcome::Other { affinity: 1, reset: true }]));
        let lines = e.pass(&w, t0);
        assert!(
            lines[0].contains("(try 1 of 5, hidden: it reads back affinity 0x1, set back to none;"),
            "{lines:?}"
        );
        assert!(lines[0].ends_with("No more tries this run"), "{lines:?}");
        w.shown.set(true);
        passes(&mut e, &w, t0, 100, TEN_MINUTES);
        assert_eq!(w.tries.get(), 1);
        assert!(!e.excluded());
    }
}
