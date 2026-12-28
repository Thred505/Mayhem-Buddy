//! What the app's windows and requests have done this run, counted where it happens: passes drawn,
//! windows made and window resizes on the UI thread, connections to League's local APIs on the game
//! loop's. The memory lines read them, so a reading's growth can be set against each.

use std::sync::atomic::{AtomicU64, Ordering};

static WINDOWS: AtomicU64 = AtomicU64::new(0);
static RESIZES: AtomicU64 = AtomicU64::new(0);
static PASSES: AtomicU64 = AtomicU64::new(0);
static CONNECTIONS: AtomicU64 = AtomicU64::new(0);

/// A window (the overlay, the spells window, the Options window, the box window) was made.
pub fn window_made() {
    WINDOWS.fetch_add(1, Ordering::Relaxed);
}
/// A window was given a new size (placed over League, or shrunk as it hid).
pub fn resized() {
    RESIZES.fetch_add(1, Ordering::Relaxed);
}
/// A window's pass ran: a frame drawn.
pub fn passed() {
    PASSES.fetch_add(1, Ordering::Relaxed);
}
/// A request to League's local APIs: one connection each.
pub fn connected() {
    CONNECTIONS.fetch_add(1, Ordering::Relaxed);
}

/// The counts so far this run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub windows: u64,
    pub resizes: u64,
    pub passes: u64,
    pub connections: u64,
}

pub fn now() -> Counts {
    Counts {
        windows: WINDOWS.load(Ordering::Relaxed),
        resizes: RESIZES.load(Ordering::Relaxed),
        passes: PASSES.load(Ordering::Relaxed),
        connections: CONNECTIONS.load(Ordering::Relaxed),
    }
}

impl Counts {
    /// "so far 41 windows made, 812 resizes, 18201 passes drawn and 39950 connections".
    pub fn part(&self) -> String {
        let n = |n: u64, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        format!(
            "so far {}, {}, {} and {}",
            n(self.windows, "window made", "windows made"),
            n(self.resizes, "resize", "resizes"),
            n(self.passes, "pass drawn", "passes drawn"),
            n(self.connections, "connection", "connections")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_part_counts_each_with_its_own_plural() {
        let c = Counts { windows: 41, resizes: 812, passes: 18201, connections: 39950 };
        assert_eq!(c.part(), "so far 41 windows made, 812 resizes, 18201 passes drawn and 39950 connections");
        let one = Counts { windows: 1, resizes: 1, passes: 1, connections: 1 };
        assert_eq!(one.part(), "so far 1 window made, 1 resize, 1 pass drawn and 1 connection");
    }

    #[test]
    fn each_count_climbs_by_its_own_calls() {
        // Only the Windows app counts: on Linux this test is the only caller.
        let before = now();
        window_made();
        (0..2).for_each(|_| resized());
        (0..3).for_each(|_| passed());
        (0..4).for_each(|_| connected());
        let after = now();
        let moved = (
            after.windows - before.windows,
            after.resizes - before.resizes,
            after.passes - before.passes,
            after.connections - before.connections,
        );
        assert_eq!(moved, (1, 2, 3, 4));
    }
}
