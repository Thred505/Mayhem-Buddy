//! Where the overlay window goes to cover League's client area, and whether it's there. All in
//! screen pixels, but for the region, which is in the window's own.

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

/// Where the spells panel goes beside League's client window.
#[allow(dead_code, reason = "nothing draws the panel yet")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dock {
    /// The panel's rect, docked to the client's left edge.
    Left(Rect),
    /// The panel's rect, docked to the client's right edge.
    Right(Rect),
    /// No room beside the client: the panel goes in Augur's main window.
    Main,
}

/// Where a `panel` of that size (width, height) goes beside the `client` window, in screen pixels:
/// `gap` away from its left edge if it fits in `work`, the work area of the client's monitor,
/// else `gap` away from its right edge, else in the main window. It is level with the client's top,
/// moved to stay inside `work`. A panel taller than `work` fits nowhere.
#[allow(dead_code, reason = "nothing draws the panel yet")]
pub fn dock(client: Rect, work: Rect, panel: (i32, i32), gap: i32) -> Dock {
    let (w, h) = panel;
    let bottom = work.y.saturating_add(work.h);
    if h > work.h || w > work.w {
        return Dock::Main;
    }
    let y = client.y.clamp(work.y, bottom - h);
    let right = work.x.saturating_add(work.w);
    let left_x = client.x.saturating_sub(gap).saturating_sub(w);
    if left_x >= work.x {
        return Dock::Left(Rect { x: left_x, y, w, h });
    }
    let right_x = client.x.saturating_add(client.w).saturating_add(gap);
    if right_x.saturating_add(w) <= right {
        return Dock::Right(Rect { x: right_x, y, w, h });
    }
    Dock::Main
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

    const WORK: Rect = rect(0, 0, 1920, 1040);
    const PANEL: (i32, i32) = (300, 400);

    #[test]
    fn the_panel_goes_left_of_the_client_when_it_fits_there() {
        let client = rect(500, 100, 1280, 720);
        assert_eq!(dock(client, WORK, PANEL, 8), Dock::Left(rect(192, 100, 300, 400)));
        // Flush with the work area's edge still fits.
        assert_eq!(dock(rect(308, 100, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(0, 100, 300, 400)));
    }

    #[test]
    fn the_panel_goes_right_when_only_the_right_has_room() {
        // One pixel short on the left.
        assert_eq!(dock(rect(307, 100, 1280, 720), WORK, PANEL, 8), Dock::Right(rect(1595, 100, 300, 400)));
        assert_eq!(dock(rect(0, 100, 1280, 720), WORK, PANEL, 8), Dock::Right(rect(1288, 100, 300, 400)));
        // Flush with the work area's right edge still fits.
        assert_eq!(dock(rect(100, 0, 1512, 720), WORK, PANEL, 8), Dock::Right(rect(1620, 0, 300, 400)));
    }

    #[test]
    fn the_panel_goes_to_the_main_window_when_neither_side_has_room() {
        // A maximized client is the work area.
        assert_eq!(dock(WORK, WORK, PANEL, 8), Dock::Main);
        // One pixel short on the right, too.
        assert_eq!(dock(rect(307, 100, 1613, 720), WORK, PANEL, 8), Dock::Main);
    }

    #[test]
    fn a_client_partly_off_the_work_area_s_top_keeps_the_panel_inside_it() {
        assert_eq!(dock(rect(500, -30, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(192, 0, 300, 400)));
        // Near the bottom, the panel moves up to end at the work area's bottom.
        assert_eq!(dock(rect(500, 900, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(192, 640, 300, 400)));
        // A work area that doesn't start at 0.
        let work = rect(0, 30, 1920, 1010);
        assert_eq!(dock(rect(500, 0, 1280, 720), work, PANEL, 8), Dock::Left(rect(192, 30, 300, 400)));
    }

    #[test]
    fn a_monitor_at_negative_coordinates_works_the_same() {
        let work = rect(-1920, 0, 1920, 1040);
        assert_eq!(dock(rect(-1500, 50, 1280, 720), work, PANEL, 8), Dock::Left(rect(-1808, 50, 300, 400)));
        assert_eq!(dock(rect(-1920, 50, 1280, 720), work, PANEL, 8), Dock::Right(rect(-632, 50, 300, 400)));
        assert_eq!(dock(work, work, PANEL, 8), Dock::Main);
        // Above the main monitor too.
        let above = rect(0, -1080, 1920, 1040);
        assert_eq!(dock(rect(400, -1100, 1280, 720), above, PANEL, 8), Dock::Left(rect(92, -1080, 300, 400)));
    }

    #[test]
    fn a_panel_taller_than_the_work_area_fits_nowhere() {
        assert_eq!(dock(rect(500, 100, 1280, 720), WORK, (300, 1041), 8), Dock::Main);
        assert_eq!(dock(rect(500, 0, 1280, 720), WORK, (300, 1040), 8), Dock::Left(rect(192, 0, 300, 1040)));
    }

    #[test]
    fn a_scaled_client_is_docked_with_the_caller_s_bigger_pixel_sizes() {
        // At 150 %: a 1920x1080 client, a 450x600 panel and a 12-px gap, on a 3840x2160 monitor.
        let work = rect(0, 0, 3840, 2080);
        let client = rect(900, 150, 1920, 1080);
        assert_eq!(dock(client, work, (450, 600), 12), Dock::Left(rect(438, 150, 450, 600)));
        assert_eq!(
            dock(rect(450, 150, 1920, 1080), work, (450, 600), 12),
            Dock::Right(rect(2382, 150, 450, 600))
        );
    }
}
