//! What the app holds of Windows' resources at a game's end. Games played one after another in one
//! run show whether anything grows: a leak shows as a count that climbs game after game.

/// GDI and user objects, and private memory in bytes: now, and the most so far this run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Resources {
    pub gdi: u32,
    pub gdi_most: u32,
    pub user: u32,
    pub user_most: u32,
    pub private: u64,
    pub private_most: u64,
}

impl Resources {
    /// "Resources at the game's end: 52 GDI objects (+3 since the last game), 38 user objects (+0),
    /// 98 MB of private memory (+2 MB); the most so far 61 GDI, 40 user, 131 MB", the memory rounded
    /// to the MB. `last` is the last game's line this run; without one the changes are left out.
    pub fn line(&self, last: Option<&Resources>) -> String {
        let mb = |bytes: u64| (bytes + (1 << 19)) >> 20;
        let (gdi, user, private) = (self.gdi, self.user, mb(self.private));
        let now = match last {
            None => format!(
                "{gdi} GDI objects, {user} user objects, {private} MB of private memory (no game before it this run)"
            ),
            Some(last) => format!(
                "{gdi} GDI objects ({:+} since the last game), {user} user objects ({:+}), {private} MB of private memory ({:+} MB)",
                i64::from(gdi) - i64::from(last.gdi),
                i64::from(user) - i64::from(last.user),
                private as i64 - mb(last.private) as i64,
            ),
        };
        format!(
            "Resources at the game's end: {now}; the most so far {} GDI, {} user, {} MB",
            self.gdi_most,
            self.user_most,
            mb(self.private_most)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_gives_the_counts_the_memory_and_their_change_since_the_last_game() {
        let mb = 1 << 20;
        let last = Resources {
            gdi: 49,
            gdi_most: 60,
            user: 38,
            user_most: 40,
            private: 96 * mb + mb / 2 - 1,
            private_most: 130 * mb,
        };
        let now = Resources {
            gdi: 52,
            gdi_most: 61,
            user: 38,
            user_most: 40,
            private: 97 * mb + mb / 2,
            private_most: 131 * mb - 1,
        };
        assert_eq!(
            now.line(None),
            "Resources at the game's end: 52 GDI objects, 38 user objects, 98 MB of private memory (no game before it this run); the most so far 61 GDI, 40 user, 131 MB"
        );
        // 97.5 MB shows as 98 and 96.5 MB less a byte as 96: the change is the shown numbers'.
        assert_eq!(
            now.line(Some(&last)),
            "Resources at the game's end: 52 GDI objects (+3 since the last game), 38 user objects (+0), 98 MB of private memory (+2 MB); the most so far 61 GDI, 40 user, 131 MB"
        );
        // A fall is said too.
        assert_eq!(
            last.line(Some(&now)),
            "Resources at the game's end: 49 GDI objects (-3 since the last game), 38 user objects (+0), 96 MB of private memory (-2 MB); the most so far 60 GDI, 40 user, 130 MB"
        );
    }
}
