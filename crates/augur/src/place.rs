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
}
