//! What the app holds of Windows' resources at a game's end. Games played one after another in one
//! run show whether anything grows: a leak shows as a count that climbs game after game.

use augur_core::reader::{Renew, WARM_LIMIT};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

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

/// A time in whole ms, as every line shows it.
fn ms(time: Duration) -> u128 {
    (time.as_micros() + 500) / 1000
}

/// Private memory in whole MB, as every line shows it.
fn mb(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

/// "Memory at the game's start: 104 MB of private memory (+0 MB since the last game's end); the most
/// so far 152 MB". `last_end` is the last game's end as it was left, after its trims.
pub fn start_line(now: &Resources, last_end: Option<&Resources>) -> String {
    let private = mb(now.private);
    let change = match last_end {
        None => "no game before it this run".to_string(),
        Some(end) => format!("{:+} MB since the last game's end", private as i64 - mb(end.private) as i64),
    };
    format!(
        "Memory at the game's start: {private} MB of private memory ({change}); the most so far {} MB",
        mb(now.private_most)
    )
}

/// What a game's end trims gave back: private memory before them, after a new OCR engine and after
/// the heaps' caches were trimmed. An after that the system didn't say is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trim {
    pub before: u64,
    pub ocr: Renew,
    /// After a new engine went in (`Renew::Renewed` only).
    pub after_ocr: Option<u64>,
    /// How long the heaps' trim took, or why it failed.
    pub heaps: Result<Duration, String>,
    pub after_heaps: Option<u64>,
    /// The trim's steps and the reads after them: the game's end waits this long for them.
    pub took: Duration,
}

impl Trim {
    /// "Trim at the game's end: 140 MB of private memory; 120 MB after a new OCR engine (made in 60
    /// ms, warmed in 25 ms); 111 MB after the heaps' caches were trimmed (6 ms); 97 ms in all".
    pub fn line(&self) -> String {
        let after = |bytes: Option<u64>| bytes.map_or(String::new(), |b| format!("{} MB after ", mb(b)));
        let mut parts = vec![format!("{} MB of private memory", mb(self.before))];
        match self.ocr {
            Renew::Renewed { made, warmed } => parts.push(format!(
                "{}a new OCR engine (made in {} ms, warmed in {} ms)",
                after(self.after_ocr),
                ms(made),
                ms(warmed)
            )),
            Renew::Busy => parts.push("the OCR engine was still busy, so it was kept".into()),
            Renew::Failed => parts.push("a new OCR engine couldn't be made, so the old one was kept".into()),
            Renew::WarmFailed => {
                parts.push("a new OCR engine failed its warm-up, so the old one was kept".into())
            }
            Renew::WarmSlow(took) => parts.push(format!(
                "a new OCR engine took {} ms to warm up, {} or more, so the old one was kept",
                ms(took),
                ms(WARM_LIMIT)
            )),
            Renew::NotNeeded => {}
        }
        parts.push(match &self.heaps {
            Ok(took) => {
                format!("{}the heaps' caches were trimmed ({} ms)", after(self.after_heaps), ms(*took))
            }
            Err(why) => format!("trimming the heaps' caches failed: {}", why.replace(['\r', '\n'], " ")),
        });
        parts.push(format!("{} ms in all", ms(self.took)));
        format!("Trim at the game's end: {}", parts.join("; "))
    }
}

/// A private region this big or bigger counts as a big block.
pub const BIG: u64 = 4 << 20;

/// What private memory is made of after a game's end trims, by views that overlap: they are compared
/// game against game, never added up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// Committed private bytes in this process's address space, by a walk of it.
    pub private: u64,
    /// The largest committed private regions (five at most), biggest first.
    pub largest: Vec<u64>,
    /// How many committed private regions are `BIG` or more.
    pub big: u32,
    /// The process heap: bytes in use and bytes it holds committed. `None` when Windows can't say.
    pub heap: Option<(u64, u64)>,
    /// Heaps in the process; 0 when Windows can't say.
    pub heaps: u32,
    /// Handles the process holds; 0 when Windows can't say.
    pub handles: u32,
    /// The font atlas, as the overlay window last saw it; `None` before its first pass.
    pub atlas: Option<(u32, u32)>,
    /// How long the reading took.
    pub read: Duration,
}

impl Memory {
    /// "Memory after the trim: …". `last_ocr` is how long before the game's end the last OCR ran;
    /// `None` when none ran this game.
    pub fn line(&self, last_ocr: Option<Duration>) -> String {
        let mut parts = Vec::new();
        // The walk: nothing when it found nothing.
        if self.private > 0 || !self.largest.is_empty() {
            let mut walk = format!("{} MB private in all", mb(self.private));
            if !self.largest.is_empty() {
                let sizes: Vec<String> = self.largest.iter().map(|&b| mb(b).to_string()).collect();
                let (last, rest) = sizes.split_last().expect("not empty");
                let (s, list) = if rest.is_empty() {
                    ("", last.clone())
                } else {
                    ("s", format!("{} and {last}", rest.join(", ")))
                };
                let big = match self.big {
                    0 => "none".to_string(),
                    n => n.to_string(),
                };
                walk += &format!(", the largest block{s} {list} MB ({big} of {} MB or more)", mb(BIG));
            }
            parts.push(walk);
        }
        if let Some((used, held)) = self.heap {
            parts.push(format!("the heap uses {} MB and holds {} MB", mb(used), mb(held)));
        }
        let plural = |n: u32, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let counts: Vec<String> = [(self.heaps, "heap"), (self.handles, "handle")]
            .into_iter()
            .filter(|&(n, _)| n > 0)
            .map(|(n, one)| plural(n, one))
            .collect();
        if !counts.is_empty() {
            parts.push(counts.join(", "));
        }
        parts.push(match self.atlas {
            Some((w, h)) => format!("font atlas {w}x{h}"),
            None => "font atlas not made yet".to_string(),
        });
        parts.push(match last_ocr {
            Some(before) => format!("the last OCR run was {} s before the end", before.as_secs_f64().round()),
            None => "no OCR ran this game".to_string(),
        });
        parts.push(format!("read in {} ms", ms(self.read)));
        format!("Memory after the trim: {}", parts.join("; "))
    }
}

/// The font atlas's size as the overlay window last saw it: 0 before its first pass, else width in
/// the high half and height in the low.
static FONT_ATLAS: AtomicU64 = AtomicU64::new(0);

/// Called from the overlay window's pass with `font_image_resolution`.
pub fn set_atlas(size: [usize; 2]) {
    let side = |n: usize| u32::try_from(n).unwrap_or(u32::MAX) as u64;
    FONT_ATLAS.store(side(size[0]) << 32 | side(size[1]), Ordering::Relaxed);
}

/// The atlas size last set, or `None` before any.
pub fn atlas() -> Option<(u32, u32)> {
    match FONT_ATLAS.load(Ordering::Relaxed) {
        0 => None,
        both => Some(((both >> 32) as u32, both as u32)),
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

    const MB: u64 = 1 << 20;

    fn memory() -> Memory {
        Memory {
            private: 111 * MB,
            largest: vec![20 * MB, 8 * MB, 4 * MB, 2 * MB, 2 * MB],
            big: 3,
            heap: Some((61 * MB, 70 * MB)),
            heaps: 3,
            handles: 412,
            atlas: Some((16384, 64)),
            read: Duration::from_micros(3_400),
        }
    }

    #[test]
    fn the_memory_line_gives_every_view_and_the_last_ocr_run() {
        assert_eq!(
            memory().line(Some(Duration::from_millis(14_400))),
            "Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; the last OCR run was 14 s before the end; read in 3 ms"
        );
    }

    #[test]
    fn the_memory_line_leaves_out_what_windows_couldn_t_say() {
        let m = Memory { heap: None, heaps: 0, handles: 0, ..memory() };
        assert_eq!(
            m.line(Some(Duration::from_secs(2))),
            "Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); font atlas 16384x64; the last OCR run was 2 s before the end; read in 3 ms"
        );
        let one = Memory { largest: vec![5 * MB], big: 1, heaps: 1, handles: 0, ..memory() };
        assert!(one.line(None).contains(
            "the largest block 5 MB (1 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 1 heap; "
        ));
        let none = Memory { largest: vec![3 * MB, MB], big: 0, ..memory() };
        assert!(none.line(None).contains("the largest blocks 3 and 1 MB (none of 4 MB or more)"));
        // A walk that found nothing is left out.
        let walk = Memory { private: 0, largest: vec![], big: 0, ..memory() };
        assert!(
            walk.line(None).starts_with("Memory after the trim: the heap uses 61 MB"),
            "{}",
            walk.line(None)
        );
    }

    #[test]
    fn the_memory_line_says_when_there_is_no_atlas_or_no_ocr_run() {
        let m = Memory { atlas: None, ..memory() };
        let line = m.line(None);
        assert!(line.contains("; font atlas not made yet; no OCR ran this game; read in 3 ms"), "{line}");
    }

    #[test]
    fn the_start_line_gives_the_change_since_the_last_game_s_end() {
        let at = |private, most| Resources { private, private_most: most, ..Resources::default() };
        assert_eq!(
            start_line(&at(98 * MB, 141 * MB), None),
            "Memory at the game's start: 98 MB of private memory (no game before it this run); the most so far 141 MB"
        );
        // As the Resources line rounds: the change is the shown numbers'.
        assert_eq!(
            start_line(&at(104 * MB + MB / 2, 152 * MB), Some(&at(104 * MB - 1, 150 * MB))),
            "Memory at the game's start: 105 MB of private memory (+1 MB since the last game's end); the most so far 152 MB"
        );
        assert!(start_line(&at(90 * MB, 152 * MB), Some(&at(104 * MB, 150 * MB))).contains("(-14 MB since"));
    }

    fn trim(ocr: Renew) -> Trim {
        Trim {
            before: 140 * MB,
            ocr,
            after_ocr: Some(120 * MB),
            heaps: Ok(Duration::from_micros(6_400)),
            after_heaps: Some(111 * MB),
            took: Duration::from_micros(96_600),
        }
    }

    #[test]
    fn the_trim_line_gives_each_step_s_memory_and_time() {
        let renewed =
            Renew::Renewed { made: Duration::from_millis(60), warmed: Duration::from_micros(24_600) };
        assert_eq!(
            trim(renewed).line(),
            "Trim at the game's end: 140 MB of private memory; 120 MB after a new OCR engine (made in 60 ms, warmed in 25 ms); 111 MB after the heaps' caches were trimmed (6 ms); 97 ms in all"
        );
        // An after the system didn't say: the step without its memory.
        let unsaid = Trim { after_ocr: None, after_heaps: None, ..trim(renewed) };
        assert_eq!(
            unsaid.line(),
            "Trim at the game's end: 140 MB of private memory; a new OCR engine (made in 60 ms, warmed in 25 ms); the heaps' caches were trimmed (6 ms); 97 ms in all"
        );
    }

    #[test]
    fn the_trim_line_says_when_the_old_ocr_engine_was_kept() {
        let kept = |ocr| {
            let line = trim(ocr).line();
            let rest = "; 111 MB after the heaps' caches were trimmed (6 ms); 97 ms in all";
            let line = line.strip_suffix(rest).unwrap_or_else(|| panic!("{line}")).to_string();
            line.strip_prefix("Trim at the game's end: 140 MB of private memory").unwrap().to_string()
        };
        assert_eq!(kept(Renew::Busy), "; the OCR engine was still busy, so it was kept");
        assert_eq!(kept(Renew::Failed), "; a new OCR engine couldn't be made, so the old one was kept");
        assert_eq!(kept(Renew::WarmFailed), "; a new OCR engine failed its warm-up, so the old one was kept");
        assert_eq!(
            kept(Renew::WarmSlow(Duration::from_millis(152))),
            "; a new OCR engine took 152 ms to warm up, 150 or more, so the old one was kept"
        );
        // Card reading off: no engine, nothing said of it.
        assert_eq!(kept(Renew::NotNeeded), "");
        assert_eq!(WARM_LIMIT, Duration::from_millis(150), "the line's 150");
    }

    #[test]
    fn the_trim_line_says_when_the_heaps_trim_failed() {
        let failed = Trim {
            heaps: Err("The parameter is incorrect. (0x80070057)".into()),
            after_heaps: None,
            ..trim(Renew::NotNeeded)
        };
        assert_eq!(
            failed.line(),
            "Trim at the game's end: 140 MB of private memory; trimming the heaps' caches failed: The parameter is incorrect. (0x80070057); 97 ms in all"
        );
        // A reason over more than one line stays on the trim's one line.
        let lines = Trim { heaps: Err("Not enough memory.\r\nTry again.\n".into()), ..failed };
        assert!(
            lines.line().contains("failed: Not enough memory.  Try again. ; 97 ms in all"),
            "{}",
            lines.line()
        );
        assert!(!lines.line().contains(['\r', '\n']));
    }

    #[test]
    fn the_atlas_is_none_until_set_then_its_last_size() {
        // One test owns the static, so no other test races it.
        assert_eq!(atlas(), None);
        set_atlas([16384, 64]);
        assert_eq!(atlas(), Some((16384, 64)));
        set_atlas([2048, 256]);
        assert_eq!(atlas(), Some((2048, 256)));
    }
}
