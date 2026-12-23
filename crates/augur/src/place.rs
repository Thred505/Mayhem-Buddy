//! Where the overlay window goes to cover a rect (League's client area, or the spells panel's),
//! and whether it's there. All in screen pixels, but for the region, which is in the window's own.

use augur_core::geometry::Rect;
use std::time::{Duration, Instant};

/// A window that drifted from where it was placed is placed again at most this often, so a
/// program that keeps moving it can't make the overlay fight it on every pass.
pub const PLACE_AGAIN_EVERY: Duration = Duration::from_secs(1);

/// The window rect whose client area starts at `client`'s corner and holds all of it. The window
/// has no frame, so egui asks winit for its drop shadow, and for that winit's WM_NCCALCSIZE moves
/// the client area 1 px down from the window rect, at the same height. So the window starts a
/// pixel higher and is a pixel taller; its client area's last row falls below it and is clipped.
pub fn window_for(client: Rect) -> Rect {
    Rect { y: client.y.saturating_sub(1), h: client.h.saturating_add(1), ..client }
}

/// The part of the window placed for `client` that stays visible: all but its top row, the
/// 1-px strip above the client area, which would show as a line over whatever is under it.
pub fn region_for(client: Rect) -> Rect {
    Rect { x: 0, y: 1, w: client.w, h: client.h }
}

/// Whether the overlay's client area `got` covers League's `client`: the same corner, and at
/// least its size.
pub fn covers(got: Rect, client: Rect) -> bool {
    (got.x, got.y) == (client.x, client.y) && got.w >= client.w && got.h >= client.h
}

/// Whether a window that drifted may be placed again at `now`, when a drift last had it placed
/// again at `last`. The first drift, as from a monitor's scale change, is put right at once.
pub fn may_place_again(last: Option<Instant>, now: Instant) -> bool {
    last.is_none_or(|at| now.saturating_duration_since(at) >= PLACE_AGAIN_EVERY)
}

/// The least wait before Windows is asked again after it refused a place or a show, and the most.
pub const RETRY_FIRST: Duration = Duration::from_secs(1);
pub const RETRY_MOST: Duration = Duration::from_secs(8);

/// When to ask Windows again to place or show a window that it refused. The same rect waits 1 s, then 2, 4, and
/// 8 s each time after; any other rect waits what's left of 1 s; a show starts over. A refusal hides and shrinks
/// the window, and that resize runs its pass at once: without the wait, that pass would ask again, and each
/// refusal would bring the next. The second for any rect stops the same when the target itself changes with the
/// refusal (a window left on a monitor with another scale).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlaceRetry {
    /// The rect refused, when, and how many times in a row.
    refused: Option<(Rect, Instant, u32)>,
}

impl PlaceRetry {
    /// How long `target` must still wait at `now`, or `None` when it may be asked for.
    pub fn left(&self, target: Rect, now: Instant) -> Option<Duration> {
        let (rect, at, n) = self.refused?;
        let wait = if rect == target { wait_after(n) } else { RETRY_FIRST };
        wait.checked_sub(now.saturating_duration_since(at)).filter(|left| !left.is_zero())
    }

    /// Windows refused `rect` at `now`: how long until it's asked for again.
    pub fn refused(&mut self, rect: Rect, now: Instant) -> Duration {
        let n = match self.refused {
            Some((last, _, n)) if last == rect => n.saturating_add(1),
            _ => 1,
        };
        self.refused = Some((rect, now, n));
        wait_after(n)
    }

    /// It showed: nothing waits, and the next refusal waits the least.
    pub fn shown(&mut self) {
        self.refused = None;
    }
}

/// The wait after the `n`th refusal of one rect in a row: 1, 2, 4, then 8 s.
fn wait_after(n: u32) -> Duration {
    (RETRY_FIRST * (1 << n.saturating_sub(1).min(3))).min(RETRY_MOST)
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    #[test]
    fn the_window_starts_a_pixel_above_the_client_area_and_a_pixel_taller() {
        assert_eq!(window_for(rect(100, 50, 1920, 1080)), rect(100, 49, 1920, 1081));
        // At the top of the main monitor, the extra row is off-screen.
        assert_eq!(window_for(rect(0, 0, 2560, 1440)), rect(0, -1, 2560, 1441));
        // A monitor left of and above the main one.
        assert_eq!(window_for(rect(-1920, -300, 1920, 1080)), rect(-1920, -301, 1920, 1081));
    }

    #[test]
    fn the_region_leaves_out_the_window_s_top_row() {
        // In window coordinates: rows 1 to h, the ones over League's client area.
        assert_eq!(region_for(rect(100, 50, 1920, 1080)), rect(0, 1, 1920, 1080));
        assert_eq!(region_for(rect(-1920, 0, 1280, 720)), rect(0, 1, 1280, 720));
    }

    #[test]
    fn the_region_is_exactly_the_window_s_rows_over_league_s_client_area() {
        for client in [
            rect(100, 50, 1920, 1080),
            rect(0, 0, 2560, 1440),
            rect(-1920, -300, 1920, 1080),
            rect(-1280, 0, 1280, 720),
        ] {
            let (window, region) = (window_for(client), region_for(client));
            // All the window's columns, and its rows but the first: the client area winit moved 1 px
            // down, to the window's bottom edge.
            assert_eq!((region.x, region.w), (0, window.w), "{client:?}");
            assert_eq!((region.y, region.y + region.h), (1, window.h), "{client:?}");
            // On screen, that is League's client area.
            let on_screen = Rect { x: window.x + region.x, y: window.y + region.y, ..region };
            assert_eq!(on_screen, client);
        }
    }

    #[test]
    fn the_client_area_covers_league_s_from_its_corner() {
        let league = rect(100, 50, 1920, 1080);
        // As winit leaves it: one row taller, which falls below the window.
        assert!(covers(rect(100, 50, 1920, 1081), league));
        assert!(covers(league, league));
        // A pixel off, as when the client area isn't moved down.
        assert!(!covers(rect(100, 49, 1920, 1081), league));
        assert!(!covers(rect(101, 50, 1920, 1081), league));
        // Shrunk by a monitor scale change (150 % to 100 %).
        assert!(!covers(rect(100, 50, 1280, 720), league));
        assert!(!covers(rect(100, 50, 1919, 1081), league));
        assert!(!covers(rect(100, 50, 1920, 1079), league));
    }

    #[test]
    fn the_check_holds_at_negative_coordinates_and_at_the_top() {
        let left = rect(-1920, -300, 1920, 1080);
        assert!(covers(rect(-1920, -300, 1920, 1081), left));
        assert!(!covers(rect(-1920, -301, 1920, 1081), left));
        let top = rect(0, 0, 2560, 1440);
        assert!(covers(rect(0, 0, 2560, 1441), top));
        assert!(!covers(rect(0, -1, 2560, 1441), top));
    }

    #[test]
    fn a_window_that_drifts_is_placed_again_at_once_then_at_most_once_a_second() {
        let t0 = Instant::now();
        let after = |ms| t0 + Duration::from_millis(ms);
        // The first drift, as from a monitor's scale change.
        assert!(may_place_again(None, t0));
        // Drifting again soon after, as when another program keeps moving it.
        assert!(!may_place_again(Some(t0), t0));
        assert!(!may_place_again(Some(t0), after(999)));
        assert!(may_place_again(Some(t0), after(1000)));
        assert!(may_place_again(Some(t0), after(5000)));
        // A clock read before the last placement again counts as no time since.
        assert!(!may_place_again(Some(after(10)), t0));
    }

    #[test]
    fn a_refused_rect_waits_1_2_4_then_8_s_and_any_other_rect_what_is_left_of_1_s() {
        let (a, b) = (rect(0, 0, 1920, 1080), rect(0, 0, 2560, 1440));
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut retry = PlaceRetry::default();
        assert_eq!(retry.left(a, t0), None);
        assert_eq!(retry.refused(a, t0), RETRY_FIRST);
        assert_eq!(retry.left(a, at(999)), Some(Duration::from_millis(1)));
        assert_eq!(retry.left(a, at(1_000)), None);
        // Any other rect: what's left of the second after the refusal, then at once.
        assert_eq!(retry.left(b, at(400)), Some(Duration::from_millis(600)));
        assert_eq!(retry.left(b, at(1_000)), None);
        let waits: Vec<u64> = (0..5).map(|_| retry.refused(a, t0).as_secs()).collect();
        assert_eq!(waits, [2, 4, 8, 8, 8]);
        assert_eq!(RETRY_MOST, Duration::from_secs(8));
        assert_eq!(retry.left(a, at(7_000)), Some(Duration::from_secs(1)));
        assert_eq!(retry.left(b, at(1_000)), None, "another rect waits only the first second");
        // Another rect refused: its count starts at the least.
        assert_eq!(retry.refused(b, t0), RETRY_FIRST);
        // A show: nothing waits, and the next refusal waits the least again.
        retry.refused(b, t0);
        retry.shown();
        assert_eq!((retry.left(a, t0), retry.left(b, t0)), (None, None));
        assert_eq!(retry.refused(b, t0), RETRY_FIRST);
    }

    /// The asks for a window's place over 40 s while Windows refuses every one, with no publish after the first:
    /// as eframe runs these windows, a pass comes at once after a resize (each refusal shrinks the window), and
    /// otherwise only when the latest pass asked for one (eframe drops older requests). `target` gives each
    /// pass's target.
    fn refused_asks(target: impl Fn(usize) -> Rect) -> Vec<u64> {
        use augur_ui::shell::{OverlayAt, OverlayStep, overlay_steps};
        let t0 = Instant::now();
        let mut retry = PlaceRetry::default();
        let (mut asks, mut wake, mut resized) = (Vec::new(), Some(0u64), false);
        let mut now_ms = 0u64;
        for pass in 0.. {
            assert!(pass < 1_000, "a refusal fed itself passes");
            if !resized {
                match wake.take() {
                    Some(at) if at <= 40_000 => now_ms = at,
                    _ => break,
                }
            }
            resized = false;
            let now = t0 + Duration::from_millis(now_ms);
            let r = target(pass);
            let at = OverlayAt { wait: retry.left(r, now), ..OverlayAt::default() };
            // This pass's request replaces any before it.
            wake = at.wait.map(|left| now_ms + left.as_millis() as u64);
            for step in overlay_steps(Some(r), at) {
                if let OverlayStep::Place(rect) = step {
                    asks.push(now_ms);
                    wake = Some(now_ms + retry.refused(rect, now).as_millis() as u64);
                    resized = true;
                }
            }
        }
        asks
    }

    #[test]
    fn a_rect_windows_keeps_refusing_is_asked_for_on_its_own_at_its_waits_not_at_every_resize() {
        let r = rect(100, 50, 1920, 1080);
        assert_eq!(refused_asks(|_| r), [0, 1_000, 3_000, 7_000, 15_000, 23_000, 31_000, 39_000]);
    }

    #[test]
    fn a_target_that_flips_with_each_refusal_is_asked_for_at_most_once_a_second() {
        // A refused place left the window on a monitor with another scale, so the next pass's target differs.
        let (a, b) = (rect(100, 50, 300, 600), rect(100, 50, 450, 900));
        let asks = refused_asks(|pass| if pass % 2 == 0 { a } else { b });
        assert!(asks.len() >= 10, "it still tries: {asks:?}");
        assert!(asks.windows(2).all(|w| w[1] - w[0] >= 1_000), "{asks:?}");
    }
}
