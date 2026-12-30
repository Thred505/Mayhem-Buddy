//! What the app holds of Windows' resources, read at a game's start and end, a second after the end
//! and after a Mayhem champion select, at an idle spell's marks, and at startup. Games played one
//! after another in one run show whether anything grows: a leak shows as a count that climbs game
//! after game.

use augur_core::reader::{Ready, Warm};
use std::sync::OnceLock;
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
pub(crate) fn ms(time: Duration) -> u128 {
    (time.as_micros() + 500) / 1000
}

/// Private memory in whole MB, as every line shows it.
pub(crate) fn mb(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

/// "Memory at the game's start: 104 MB of private memory (+0 MB since the last game's end); the most so far
/// 152 MB", then with `walk` what memory is made of (`Memory::parts`) and its read time: the one reading taken at
/// the same point of every game. `last_end` is the last game's end as it was left, after its trims.
pub fn start_line(now: &Resources, last_end: Option<&Resources>, walk: Option<&Memory>) -> String {
    let private = mb(now.private);
    let change = match last_end {
        None => "no game before it this run".to_string(),
        Some(end) => format!("{:+} MB since the last game's end", private as i64 - mb(end.private) as i64),
    };
    let head = format!(
        "Memory at the game's start: {private} MB of private memory ({change}); the most so far {} MB",
        mb(now.private_most)
    );
    match walk {
        None => head,
        Some(m) => {
            let mut parts = vec![head];
            parts.extend(m.parts(true));
            parts.push(format!("read in {} ms", ms(m.read)));
            parts.join("; ")
        }
    }
}

/// "<head>: 98 MB of private memory; …what memory is made of; read in 3 ms": a walk a second after a game's end
/// or after a Mayhem champion select, once the overlay or the spells window has gone. `held` is the system's
/// figure.
pub fn walk_line(head: &str, held: &Resources, m: &Memory) -> String {
    let mut parts = vec![format!("{} MB of private memory", mb(held.private))];
    parts.extend(m.parts(true));
    parts.push(format!("read in {} ms", ms(m.read)));
    format!("{head}: {}", parts.join("; "))
}

/// What the trims gave back: private memory before them, after the OCR engine was let go and after
/// the heaps' caches were trimmed. An after that the system didn't say is `None`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trim {
    pub before: u64,
    /// An OCR engine was let go (`Ocr::release`).
    pub released: bool,
    /// The OCR engine was kept on purpose: the game's session was lost, and the same game may
    /// start again.
    pub kept: bool,
    /// After it went (`released` only).
    pub after_ocr: Option<u64>,
    /// How long the heaps' trim took, or why it failed.
    pub heaps: Result<Duration, String>,
    pub after_heaps: Option<u64>,
    /// The trim's steps and the reads after them: the caller waits this long for them.
    pub took: Duration,
}

impl Trim {
    /// "140 MB of private memory", "120 MB after the OCR engine was let go", "111 MB after the heaps'
    /// caches were trimmed (6 ms)", "7 ms in all": what the game's end and an idle spell say.
    pub fn steps(&self) -> Vec<String> {
        let after = |bytes: Option<u64>| bytes.map_or(String::new(), |b| format!("{} MB after ", mb(b)));
        let mut parts = vec![format!("{} MB of private memory", mb(self.before))];
        if self.released {
            parts.push(format!("{}the OCR engine was let go", after(self.after_ocr)));
        }
        if self.kept {
            parts.push("the OCR engine kept, as the same game may start again".to_string());
        }
        parts.push(match &self.heaps {
            Ok(took) => {
                format!("{}the heaps' caches were trimmed ({} ms)", after(self.after_heaps), ms(*took))
            }
            Err(why) => format!("trimming the heaps' caches failed: {}", why.replace(['\r', '\n'], " ")),
        });
        parts.push(format!("{} ms in all", ms(self.took)));
        parts
    }

    /// "Trim at the game's end: 140 MB of private memory; 120 MB after the OCR engine was let go;
    /// 111 MB after the heaps' caches were trimmed (6 ms); 7 ms in all".
    pub fn line(&self) -> String {
        format!("Trim at the game's end: {}", self.steps().join("; "))
    }
}

/// What became of an engine a lost session's end kept, at this game's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// None was kept.
    No,
    /// The same game started again: it reads with the kept one.
    Reused,
    /// Another game: the kept one was let go before this one was made.
    LetGoFirst,
}

/// "OCR engine for this game: made in 0 ms, warmed in 11 ms; 99 MB of private memory with it (+2
/// MB)", from `Ocr::ready` and the reads `before` and `after` it. Said when an engine was made, when
/// none could be made, and when the same game reuses an engine a lost session's end kept ("the one
/// kept when its session was lost"); `None` otherwise (one was held with none kept, or no OCR this
/// run). `kept`: what became of an engine kept by a lost session's end.
pub fn ready_line(
    ready: Ready,
    kept: Kept,
    before: Option<&Resources>,
    after: Option<&Resources>,
) -> Option<String> {
    let let_go = "the engine kept from the last game was let go first";
    let mut parts = match ready {
        Ready::Already if kept == Kept::Reused => {
            return Some("OCR engine for this game: the one kept when its session was lost".to_string());
        }
        Ready::Already | Ready::NotNeeded => return None,
        Ready::Failed => {
            let every = augur_core::reader::RETRY.as_secs();
            let mut line =
                format!("OCR engine for this game: none could be made; a read tries again every {every} s");
            if kept == Kept::LetGoFirst {
                line.push_str(&format!("; {let_go}"));
            }
            return Some(line);
        }
        Ready::Made { made, warm } => {
            let later = "so the first cards may be read a moment later";
            vec![match warm {
                Warm::Done(took) => format!("made in {} ms, warmed in {} ms", ms(made), ms(took)),
                Warm::Failed => format!("made in {} ms; its warm-up failed, {later}", ms(made)),
                Warm::Slow(took) => format!(
                    "made in {} ms; its warm-up was still running after {} ms, so card reading waits until it answers",
                    ms(made),
                    ms(took)
                ),
            }]
        }
    };
    if let Some(after) = after {
        let change = before.map_or(String::new(), |b| {
            format!(" ({:+} MB)", mb(after.private) as i64 - mb(b.private) as i64)
        });
        parts.push(format!("{} MB of private memory with it{change}", mb(after.private)));
    }
    if kept == Kept::LetGoFirst {
        parts.push(let_go.to_string());
    }
    Some(format!("OCR engine for this game: {}", parts.join("; ")))
}

/// The overlay window as a reading found it: shown or hidden, and its client area in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlaySeen {
    pub shown: bool,
    pub w: i32,
    pub h: i32,
}

impl OverlaySeen {
    /// Up over the game: shown, and bigger than the 1x1 it hides at.
    pub fn is_up(&self) -> bool {
        self.shown && self.w > 1 && self.h > 1
    }
}

/// A private region this big or bigger counts as a big block.
pub const BIG: u64 = 4 << 20;

/// What private memory is made of after a trim (a game's end or an idle mark), at a game's start, a second after
/// its end and after a Mayhem champion select, or at startup, by views that overlap: they are compared game
/// against game, never added up.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    /// Committed private bytes in this process's address space, by a walk of it.
    pub private: u64,
    /// The largest committed private regions (five at most), biggest first.
    pub largest: Vec<u64>,
    /// How many committed private regions are `BIG` or more.
    pub big: u32,
    /// The private allocations followed (`walk::FOLLOWED_FROM` or more reserved), the most committed
    /// first, as the walk found them; `allocs::Allocs::see` takes them.
    pub found: Vec<crate::walk::Allocation>,
    /// Its largest allocations as named by `allocs::Allocs::see`; empty until then.
    pub shown: Vec<crate::allocs::Shown>,
    /// This run's counts when this was read (`counts::now`); `None` off Windows.
    pub counts: Option<crate::counts::Counts>,
    /// The process heap: bytes in use and bytes it holds committed. `None` when Windows can't say.
    pub heap: Option<(u64, u64)>,
    /// Heaps in the process; 0 when Windows can't say.
    pub heaps: u32,
    /// Handles the process holds; 0 when Windows can't say.
    pub handles: u32,
    /// The font atlas, as the overlay window last saw it; `None` before its first pass.
    pub atlas: Option<(u32, u32)>,
    /// The overlay window when this was read: `None` before it was found, when Windows couldn't say, and off
    /// Windows.
    pub overlay: Option<OverlaySeen>,
    /// This process's private memory in RAM: Task Manager's figure. `None` when Windows can't say.
    pub ram: Option<u64>,
    /// This process's working set now and at its peak, shared pages too: what the exe's mapped data
    /// adds shows here. `None` when Windows can't say.
    pub working: Option<(u64, u64)>,
    /// How long the reading took.
    pub read: Duration,
}

impl Memory {
    /// The views, in the lines' order: the walk, its largest allocations, Task Manager's figure, the
    /// process heap, the counts, what the windows and requests have done so far, and with `ui` the font
    /// atlas and the overlay: the UI thread's.
    pub fn parts(&self, ui: bool) -> Vec<String> {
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
        if let Some(named) = crate::allocs::part(&self.shown) {
            parts.push(named);
        }
        if let Some(ram) = self.ram {
            parts.push(format!("Task Manager shows {} MB", mb(ram)));
        }
        if let Some((now, most)) = self.working {
            parts.push(format!("working set {} MB, at most {} MB so far", mb(now), mb(most)));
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
        if let Some(c) = &self.counts {
            parts.push(c.part());
        }
        if ui {
            parts.push(match self.atlas {
                Some((w, h)) => format!("font atlas {w}x{h}"),
                None => "font atlas not made yet".to_string(),
            });
            parts.push(match self.overlay {
                Some(OverlaySeen { shown, w, h }) => {
                    format!("overlay {}, {w}x{h}", if shown { "shown" } else { "hidden" })
                }
                None => "overlay not seen".to_string(),
            });
        }
        parts
    }

    /// "Memory after the trim: …". `last_ocr` is how long before the game's end the last OCR ran;
    /// `None` when none ran this game.
    pub fn line(&self, last_ocr: Option<Duration>) -> String {
        let mut parts = self.parts(true);
        parts.push(match last_ocr {
            Some(before) => format!("the last OCR run was {} s before the end", before.as_secs_f64().round()),
            None => "no OCR ran this game".to_string(),
        });
        parts.push(format!("read in {} ms", ms(self.read)));
        format!("Memory after the trim: {}", parts.join("; "))
    }

    /// "<head>: …": a startup walk's line. No atlas: it is the UI thread's, and these walks don't
    /// know it.
    pub fn line_as(&self, head: &str) -> String {
        let mut parts = self.parts(false);
        parts.push(format!("read in {} ms", ms(self.read)));
        format!("{head}: {}", parts.join("; "))
    }
}

/// "Windows OCR's library: +12 MB private in all; …the walk with it, read in 7 ms": the walk after
/// the library came in (its first engine let go) against the walk just before. `let_go`: its first
/// engine was let go, else (no language tag) it stays and is in the figure.
pub fn ocr_library_line(before: &Memory, with: &Memory, let_go: bool) -> String {
    let head = if let_go {
        "Windows OCR's library"
    } else {
        "Windows OCR's library with its engine (kept: Windows named no language)"
    };
    let change = mb(with.private) as i64 - mb(before.private) as i64;
    let mut parts = vec![format!("{change:+} MB private in all")];
    parts.extend(with.parts(false));
    parts.push(format!("read in {} ms", ms(with.read)));
    format!("{head}: {}", parts.join("; "))
}

/// The startup walks' lines, once a run and in this order: before the windows (when main read it),
/// with the windows drawn and before Windows' OCR library, and what the library added (only when
/// card reading is on, so the library came in).
pub fn startup_lines(
    before_windows: Option<&Memory>,
    before_ocr: &Memory,
    with_ocr: Option<&Memory>,
    let_go: bool,
) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(m) = before_windows {
        lines.push(m.line_as("Memory before the windows"));
    }
    lines.push(before_ocr.line_as("Memory before Windows OCR"));
    if let Some(with) = with_ocr {
        lines.push(ocr_library_line(before_ocr, with, let_go));
    }
    lines
}

/// "Idle for 5 min: 92 MB of private memory; 84 MB after the heaps' caches were trimmed (1 ms);
/// 1 ms in all; …what memory is made of, read in 7 ms": `idle` (whole minutes) with no game and
/// no champion select, the trims (`Trim::steps`) and the walk after them.
pub fn idle_line(idle: Duration, trim: &Trim, memory: Option<&Memory>) -> String {
    let mut parts = trim.steps();
    if let Some(m) = memory {
        parts.extend(m.parts(true));
        parts.push(format!("read in {} ms", ms(m.read)));
    }
    format!("Idle for {} min: {}", idle.as_secs() / 60, parts.join("; "))
}

/// The walk `main` made before the windows, for the game loop to say.
static BEFORE_WINDOWS: OnceLock<Memory> = OnceLock::new();

/// Keep `m` as what memory held before the windows: the first one kept stays.
pub fn keep_before_windows(m: Memory) {
    let _ = BEFORE_WINDOWS.set(m);
}

/// What memory held before the windows, if `main` kept it.
pub fn before_windows() -> Option<Memory> {
    BEFORE_WINDOWS.get().cloned()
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
            found: vec![],
            shown: vec![],
            counts: None,
            heap: Some((61 * MB, 70 * MB)),
            heaps: 3,
            handles: 412,
            atlas: Some((16384, 64)),
            overlay: Some(OverlaySeen { shown: false, w: 1, h: 1 }),
            ram: None,
            working: None,
            read: Duration::from_micros(3_400),
        }
    }

    #[test]
    fn the_startup_lines_come_in_order_and_only_for_what_was_read() {
        let (before, with) = (memory(), memory());
        assert_eq!(
            startup_lines(Some(&before), &before, Some(&with), true),
            vec![
                before.line_as("Memory before the windows"),
                before.line_as("Memory before Windows OCR"),
                ocr_library_line(&before, &with, true),
            ]
        );
        // Main kept no walk and card reading is off: only the walk before Windows' OCR library.
        assert_eq!(
            startup_lines(None, &before, None, true),
            vec![before.line_as("Memory before Windows OCR")]
        );
    }

    #[test]
    fn the_memory_line_gives_every_view_and_the_last_ocr_run() {
        assert_eq!(
            memory().line(Some(Duration::from_millis(14_400))),
            "Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; overlay hidden, 1x1; the last OCR run was 14 s before the end; read in 3 ms"
        );
    }

    #[test]
    fn the_memory_line_leaves_out_what_windows_couldn_t_say() {
        let m = Memory { heap: None, heaps: 0, handles: 0, ..memory() };
        assert_eq!(
            m.line(Some(Duration::from_secs(2))),
            "Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); font atlas 16384x64; overlay hidden, 1x1; the last OCR run was 2 s before the end; read in 3 ms"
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
        assert!(
            line.contains(
                "; font atlas not made yet; overlay hidden, 1x1; no OCR ran this game; read in 3 ms"
            ),
            "{line}"
        );
    }

    #[test]
    fn the_start_line_gives_the_change_since_the_last_game_s_end() {
        let at = |private, most| Resources { private, private_most: most, ..Resources::default() };
        assert_eq!(
            start_line(&at(98 * MB, 141 * MB), None, None),
            "Memory at the game's start: 98 MB of private memory (no game before it this run); the most so far 141 MB"
        );
        // As the Resources line rounds: the change is the shown numbers'.
        assert_eq!(
            start_line(&at(104 * MB + MB / 2, 152 * MB), Some(&at(104 * MB - 1, 150 * MB)), None),
            "Memory at the game's start: 105 MB of private memory (+1 MB since the last game's end); the most so far 152 MB"
        );
        assert!(
            start_line(&at(90 * MB, 152 * MB), Some(&at(104 * MB, 150 * MB)), None).contains("(-14 MB since")
        );
    }

    #[test]
    fn the_overlay_is_up_only_shown_and_bigger_than_1x1() {
        let seen = |shown, w, h| OverlaySeen { shown, w, h }.is_up();
        assert!(seen(true, 1920, 1081));
        assert!(!seen(true, 1, 1), "shown at 1x1: as hidden");
        assert!(!seen(true, 1920, 1), "1 pixel high");
        assert!(!seen(true, 1, 1081), "1 pixel wide");
        assert!(!seen(false, 1920, 1081), "hidden at the game's size");
    }

    #[test]
    fn every_reading_after_a_game_says_whether_the_overlay_was_shown_and_its_size() {
        let shown = Memory { overlay: Some(OverlaySeen { shown: true, w: 1920, h: 1081 }), ..memory() };
        assert!(
            shown.line(None).contains("; font atlas 16384x64; overlay shown, 1920x1081; no OCR ran"),
            "{}",
            shown.line(None)
        );
        let unseen = Memory { overlay: None, ..memory() };
        assert!(
            unseen.line(None).contains("; font atlas 16384x64; overlay not seen; no OCR ran"),
            "{}",
            unseen.line(None)
        );
        // The idle line says it too; the startup walks don't know the overlay.
        assert!(
            idle_line(Duration::from_secs(300), &trim(false), Some(&shown))
                .contains("; overlay shown, 1920x1081; read in 3 ms")
        );
        assert!(!shown.line_as("Memory before the windows").contains("overlay"));
    }

    #[test]
    fn the_start_line_gives_the_walk_after_the_change() {
        let at = Resources { private: 98 * MB, private_most: 141 * MB, ..Resources::default() };
        let m = Memory { ram: Some(62 * MB), ..memory() };
        assert_eq!(
            start_line(&at, None, Some(&m)),
            "Memory at the game's start: 98 MB of private memory (no game before it this run); the most so far 141 MB; 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); Task Manager shows 62 MB; the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; overlay hidden, 1x1; read in 3 ms"
        );
    }

    #[test]
    fn a_walk_line_gives_the_private_memory_then_the_views() {
        let held = Resources { private: 98 * MB, ..Resources::default() };
        assert_eq!(
            walk_line("Memory a second after the game's end", &held, &memory()),
            "Memory a second after the game's end: 98 MB of private memory; 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; overlay hidden, 1x1; read in 3 ms"
        );
    }

    fn trim(released: bool) -> Trim {
        Trim {
            before: 140 * MB,
            released,
            kept: false,
            after_ocr: released.then_some(120 * MB),
            heaps: Ok(Duration::from_micros(6_400)),
            after_heaps: Some(111 * MB),
            took: Duration::from_micros(6_600),
        }
    }

    #[test]
    fn the_trim_line_gives_each_step_s_memory_and_time() {
        assert_eq!(
            trim(true).line(),
            "Trim at the game's end: 140 MB of private memory; 120 MB after the OCR engine was let go; 111 MB after the heaps' caches were trimmed (6 ms); 7 ms in all"
        );
        let unsaid = Trim { after_ocr: None, after_heaps: None, ..trim(true) };
        assert_eq!(
            unsaid.line(),
            "Trim at the game's end: 140 MB of private memory; the OCR engine was let go; the heaps' caches were trimmed (6 ms); 7 ms in all"
        );
        // No engine held (card reading off, or none was made): nothing said of it.
        assert_eq!(
            trim(false).line(),
            "Trim at the game's end: 140 MB of private memory; 111 MB after the heaps' caches were trimmed (6 ms); 7 ms in all"
        );
    }

    #[test]
    fn task_manager_s_figure_follows_the_walk() {
        let m = Memory { ram: Some(62 * MB), ..memory() };
        assert!(
            m.line(None).starts_with("Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); Task Manager shows 62 MB; the heap uses 61 MB"),
            "{}",
            m.line(None)
        );
    }

    #[test]
    fn a_memory_line_gives_the_working_set_and_its_peak() {
        let m = Memory { ram: Some(62 * MB), working: Some((80 * MB, 95 * MB)), ..memory() };
        let line = m.line_as("Memory before the windows");
        assert!(
            line.contains(
                "; Task Manager shows 62 MB; working set 80 MB, at most 95 MB so far; the heap uses"
            ),
            "{line}"
        );
        let none = Memory { working: None, ..memory() };
        assert!(!none.line_as("x").contains("working set"));
    }

    #[test]
    fn a_startup_walk_s_line_has_no_atlas_and_no_ocr_run() {
        let m = Memory { ram: Some(20 * MB), atlas: None, ..memory() };
        assert_eq!(
            m.line_as("Memory before the windows"),
            "Memory before the windows: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); Task Manager shows 20 MB; the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; read in 3 ms"
        );
    }

    #[test]
    fn the_ocr_library_line_gives_its_share_then_the_walk_with_it() {
        let before = Memory { private: 99 * MB, ..memory() };
        assert_eq!(
            ocr_library_line(&before, &memory(), true),
            "Windows OCR's library: +12 MB private in all; 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; read in 3 ms"
        );
    }

    #[test]
    fn the_library_line_says_when_its_engine_stayed() {
        let before = Memory { private: 99 * MB, ..memory() };
        let with = Memory { private: 111 * MB, ..memory() };
        let line = ocr_library_line(&before, &with, false);
        assert!(
            line.starts_with("Windows OCR's library with its engine (kept: Windows named no language): +12 MB private in all; "),
            "{line}"
        );
        let lines = startup_lines(None, &before, Some(&with), false);
        assert_eq!(lines.last(), Some(&line));
    }

    #[test]
    fn the_idle_line_gives_its_minutes_the_trim_then_what_is_held() {
        let trim = Trim {
            released: false,
            after_ocr: None,
            after_heaps: Some(84 * MB),
            before: 92 * MB,
            ..trim(false)
        };
        let m = Memory { ram: Some(61 * MB), ..memory() };
        assert_eq!(
            idle_line(Duration::from_secs(300) + Duration::from_millis(4_900), &trim, Some(&m)),
            "Idle for 5 min: 92 MB of private memory; 84 MB after the heaps' caches were trimmed (6 ms); 7 ms in all; 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); Task Manager shows 61 MB; the heap uses 61 MB and holds 70 MB; 3 heaps, 412 handles; font atlas 16384x64; overlay hidden, 1x1; read in 3 ms"
        );
        // Without the walk: the trim alone; the minutes are whole minutes idle.
        assert_eq!(
            idle_line(Duration::from_secs(7_859), &trim, None),
            "Idle for 130 min: 92 MB of private memory; 84 MB after the heaps' caches were trimmed (6 ms); 7 ms in all"
        );
    }

    #[test]
    fn what_memory_held_before_the_windows_is_kept_once() {
        // One test owns the static, so no other test races it.
        assert_eq!(before_windows(), None);
        keep_before_windows(Memory { private: 24 * MB, ..Memory::default() });
        keep_before_windows(Memory { private: 99 * MB, ..Memory::default() });
        assert_eq!(before_windows().map(|m| m.private), Some(24 * MB), "the first one");
    }

    #[test]
    fn the_ready_line_says_how_the_engine_was_made_and_what_it_holds() {
        let at = |private| Resources { private, ..Resources::default() };
        let made = |warm| Ready::Made { made: Duration::from_micros(400), warm };
        let line = |ready, before: Option<u64>, after: Option<u64>| {
            ready_line(ready, Kept::No, before.map(at).as_ref(), after.map(at).as_ref())
        };
        let kept = |kept, ready| ready_line(ready, kept, Some(&at(97 * MB)), Some(&at(99 * MB)));
        assert_eq!(
            line(made(Warm::Done(Duration::from_micros(10_600))), Some(97 * MB), Some(99 * MB)).as_deref(),
            Some(
                "OCR engine for this game: made in 0 ms, warmed in 11 ms; 99 MB of private memory with it (+2 MB)"
            )
        );
        assert_eq!(
            line(made(Warm::Failed), None, Some(99 * MB)).as_deref(),
            Some(
                "OCR engine for this game: made in 0 ms; its warm-up failed, so the first cards may be read a moment later; 99 MB of private memory with it"
            )
        );
        assert_eq!(
            line(made(Warm::Slow(Duration::from_millis(1_002))), Some(97 * MB), None).as_deref(),
            Some(
                "OCR engine for this game: made in 0 ms; its warm-up was still running after 1002 ms, so card reading waits until it answers"
            )
        );
        assert_eq!(
            line(Ready::Failed, Some(97 * MB), None).as_deref(),
            Some("OCR engine for this game: none could be made; a read tries again every 5 s")
        );
        assert_eq!(line(Ready::Already, Some(97 * MB), Some(97 * MB)), None);
        assert_eq!(line(Ready::NotNeeded, Some(97 * MB), Some(97 * MB)), None);
        // An engine a lost session's end kept: the same game reads with it; another game lets it
        // go first, whether its own engine is made or fails.
        assert_eq!(
            kept(Kept::Reused, Ready::Already).as_deref(),
            Some("OCR engine for this game: the one kept when its session was lost")
        );
        assert_eq!(kept(Kept::No, Ready::Already), None);
        assert_eq!(
            kept(Kept::LetGoFirst, made(Warm::Done(Duration::from_micros(10_600)))).as_deref(),
            Some(
                "OCR engine for this game: made in 0 ms, warmed in 11 ms; 99 MB of private memory with it (+2 MB); the engine kept from the last game was let go first"
            )
        );
        assert_eq!(
            kept(Kept::LetGoFirst, Ready::Failed).as_deref(),
            Some(
                "OCR engine for this game: none could be made; a read tries again every 5 s; the engine kept from the last game was let go first"
            )
        );
    }

    #[test]
    fn the_trim_line_says_when_the_heaps_trim_failed() {
        let failed = Trim {
            heaps: Err("The parameter is incorrect. (0x80070057)".into()),
            after_heaps: None,
            ..trim(false)
        };
        assert_eq!(
            failed.line(),
            "Trim at the game's end: 140 MB of private memory; trimming the heaps' caches failed: The parameter is incorrect. (0x80070057); 7 ms in all"
        );
        // A reason over more than one line stays on the trim's one line.
        let lines = Trim { heaps: Err("Not enough memory.\r\nTry again.\n".into()), ..failed };
        assert!(
            lines.line().contains("failed: Not enough memory.  Try again. ; 7 ms in all"),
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

    #[test]
    fn the_allocations_follow_the_walk_part_and_are_left_out_without_any() {
        use crate::allocs::{ReadAt, Shown};
        let shown = vec![Shown { committed: 38 * MB, reserved: 64 * MB, heap: None, since: ReadAt::Windows }];
        let m = Memory { shown, ..memory() };
        assert!(m.line(None).starts_with(
            "Memory after the trim: 111 MB private in all, the largest blocks 20, 8, 4, 2 and 2 MB (3 of 4 MB or more); the largest allocation 38 of 64 MB (since the windows); the heap uses 61 MB"
        ), "{}", m.line(None));
        assert!(!memory().line(None).contains("allocation"));
    }

    #[test]
    fn the_counts_come_after_the_heaps_and_handles() {
        let counts = crate::counts::Counts { windows: 3, resizes: 120, passes: 4000, connections: 300 };
        let m = Memory { counts: Some(counts), ..memory() };
        assert!(m.line(None).contains("; 3 heaps, 412 handles; so far 3 windows made, 120 resizes, 4000 passes drawn and 300 connections; font atlas"), "{}", m.line(None));
        assert!(m.line_as("Memory before Windows OCR").contains("; so far 3 windows made"));
    }
}
