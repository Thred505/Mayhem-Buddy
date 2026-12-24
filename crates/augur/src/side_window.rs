//! A side window's HWND, for the spells window and the box window: found once eframe has made its
//! viewport, and kept from ever taking the focus, else hidden while that viewport lasts. Each failure
//! is said once a viewport. The Win32 calls go through `Hwnd` and the `find` closure, so the waiting
//! is tested without Windows. Use it on the UI thread only.

use std::time::{Duration, Instant};

/// How long eframe has to make the window, from the first look for it.
const WAIT: Duration = Duration::from_secs(5);
/// The soonest a pass that hasn't found the window asks for the next one.
const LOOK_GAP: Duration = Duration::from_millis(250);

/// What a side window needs of its HWND: `win::overlay::OverlayWindow`, or the tests' `FakeWindow`.
pub trait Hwnd {
    /// Keep the window from ever taking the focus; `Err` when Windows can't.
    fn protect(&self) -> Result<(), String>;
    fn hide(&mut self);
}

#[cfg(windows)]
impl Hwnd for crate::win::overlay::OverlayWindow {
    fn protect(&self) -> Result<(), String> {
        crate::win::overlay::OverlayWindow::protect(self)
    }
    fn hide(&mut self) {
        crate::win::overlay::OverlayWindow::hide(self)
    }
}

pub struct SideWindow<W> {
    /// Its HWND, once found and kept from the focus.
    pub window: Option<W>,
    /// The first look for the window.
    since: Option<Instant>,
    /// It has to stay hidden: Windows can't keep it from the focus.
    unfit: bool,
    /// Said already: the window never came.
    missing_said: bool,
    /// What it says when it can't be kept from the focus, and when it never came.
    unfit_line: &'static str,
    missing_line: &'static str,
}

impl<W: Hwnd> SideWindow<W> {
    pub fn new(unfit_line: &'static str, missing_line: &'static str) -> SideWindow<W> {
        SideWindow { window: None, since: None, unfit: false, missing_said: false, unfit_line, missing_line }
    }

    /// Looked for since it was made: a window gone with its viewport is forgotten only then.
    pub fn looked(&self) -> bool {
        self.since.is_some()
    }

    /// Until the window is found: look for it with `find`, and keep it from taking the focus. The
    /// line to say, when there is one.
    pub fn look(&mut self, now: Instant, find: impl FnOnce() -> Option<W>) -> Option<&'static str> {
        if self.window.is_some() || self.unfit {
            return None;
        }
        let since = *self.since.get_or_insert(now);
        match find() {
            Some(mut window) => match window.protect() {
                Ok(()) => {
                    self.window = Some(window);
                    None
                }
                // Not layered, so only the focus styles can fail.
                Err(_) => {
                    window.hide();
                    self.unfit = true;
                    Some(self.unfit_line)
                }
            },
            None if !self.missing_said && now.saturating_duration_since(since) >= WAIT => {
                self.missing_said = true;
                Some(self.missing_line)
            }
            None => None,
        }
    }

    /// The window isn't found yet: eframe may be making it in this pass.
    pub fn awaited(&self) -> bool {
        self.window.is_none() && !self.unfit && !self.missing_said
    }

    /// While the window is still awaited at `now`: when to look again, by the end of the wait, and no
    /// sooner than `LOOK_GAP`.
    pub fn look_again(&self, now: Instant) -> Option<Duration> {
        let since = self.since?;
        self.awaited().then(|| WAIT.saturating_sub(now.saturating_duration_since(since)).max(LOOK_GAP))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;

    /// A window that `protects` or not, and says when it's hidden.
    struct FakeWindow {
        protects: bool,
        hidden: Rc<Cell<bool>>,
    }

    impl Hwnd for FakeWindow {
        fn protect(&self) -> Result<(), String> {
            if self.protects { Ok(()) } else { Err("no".into()) }
        }
        fn hide(&mut self) {
            self.hidden.set(true);
        }
    }

    fn fake(protects: bool) -> (FakeWindow, Rc<Cell<bool>>) {
        let hidden = Rc::new(Cell::new(false));
        (FakeWindow { protects, hidden: hidden.clone() }, hidden)
    }
    fn side() -> SideWindow<FakeWindow> {
        SideWindow::new("can't be kept from the focus", "couldn't be created")
    }
    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn a_window_found_and_kept_from_the_focus_is_kept_and_says_nothing() {
        let t0 = Instant::now();
        let mut s = side();
        assert!(!s.looked() && s.awaited());
        let (window, hidden) = fake(true);
        assert_eq!(s.look(t0, || Some(window)), None);
        assert!(s.looked() && s.window.is_some() && !s.awaited() && !hidden.get());
        assert_eq!(s.look_again(t0), None);
        assert_eq!(s.look(at(t0, 100), || panic!("not looked for again")), None);
    }

    #[test]
    fn a_window_not_made_is_looked_for_until_the_wait_is_out_then_said_once_and_still_found() {
        let t0 = Instant::now();
        let mut s = side();
        assert_eq!(s.look(t0, || None), None);
        assert_eq!(s.look_again(t0), Some(Duration::from_secs(5)));
        assert_eq!(s.look_again(at(t0, 4_900)), Some(Duration::from_millis(250)), "never sooner than 250 ms");
        assert_eq!(s.look(at(t0, 4_999), || None), None);
        assert_eq!(s.look(at(t0, 5_000), || None), Some("couldn't be created"));
        assert!(!s.awaited());
        assert_eq!(s.look_again(at(t0, 5_000)), None);
        assert_eq!(s.look(at(t0, 6_000), || None), None, "said once");
        // A window that comes late is still found and kept.
        assert_eq!(s.look(at(t0, 7_000), || Some(fake(true).0)), None);
        assert!(s.window.is_some());
    }

    #[test]
    fn a_window_that_can_t_be_kept_from_the_focus_is_hidden_said_once_and_left() {
        let t0 = Instant::now();
        let mut s = side();
        let (window, hidden) = fake(false);
        assert_eq!(s.look(t0, || Some(window)), Some("can't be kept from the focus"));
        assert!(hidden.get(), "hidden");
        assert!(s.window.is_none() && !s.awaited());
        assert_eq!(s.look_again(t0), None);
        assert_eq!(s.look(at(t0, 10_000), || panic!("not looked for again")), None);
    }

    #[test]
    fn a_window_s_first_look_starts_the_wait() {
        let t0 = Instant::now();
        let mut s = side();
        assert_eq!(s.look_again(t0), None, "nothing to wait for before the first look");
        assert_eq!(s.look(at(t0, 1_000), || None), None);
        assert_eq!(s.look_again(at(t0, 2_000)), Some(Duration::from_secs(4)));
    }
}
