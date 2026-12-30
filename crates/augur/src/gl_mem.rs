//! The GL driver's memory: the allocation the driver reserves as the windows come (the largest
//! reservation that first shows at the windows' reading, `ARENA_FROM` or more), read as the windows
//! work. Each change is booked, with the time it took, to what the windows did since the last read:
//! a window made, resizes, passes alone, or nothing drawn. Of the time with nothing drawn, two parts
//! are booked too: with the overlay shown, and within `SOON` of drawing. A line at each game's start,
//! game's end and idle mark says the totals since the last. All on the game loop's thread, at its own
//! ticks.

use crate::counts::Counts;
use crate::walk::{AllocRead, Allocation};
use std::time::{Duration, Instant};

/// The smallest reservation taken for the driver's arena.
pub const ARENA_FROM: u64 = 128 << 20;
/// The soonest a read follows the last, once the windows worked.
pub const GAP: Duration = Duration::from_secs(1);
/// A read at least this often in a game or a champion select: a span booked to passes then holds
/// 2 s at most of time, so per-pass and per-minute growth read apart.
pub const EVERY_BUSY: Duration = Duration::from_secs(2);
/// And otherwise, so idle time is measured too.
pub const EVERY_IDLE: Duration = Duration::from_secs(30);
/// A span with nothing drawn that starts this soon after the last read that saw the windows work is
/// booked as soon after drawing: what the driver commits late for a frame lands there.
pub const SOON: Duration = Duration::from_secs(10);
pub const GONE_LINE: &str = "GL driver memory: the followed allocation is gone; no more readings";
pub const REMADE_LINE: &str =
    "GL driver memory: another allocation is where the followed one was; no more readings";
pub const TOO_MANY_LINE: &str =
    "GL driver memory: the followed allocation has too many parts to read quickly; no more readings";

const MB: f64 = (1u64 << 20) as f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Arena {
    pub base: usize,
    pub reserved: u64,
}

/// Bytes gained (or given back) over the spans booked to one kind of work, how much of that work,
/// and how long those spans took.
#[derive(Clone, Copy, Debug, Default)]
struct Booked {
    bytes: i64,
    events: u64,
    took: Duration,
}

impl Booked {
    fn add(&mut self, bytes: i64, events: u64, took: Duration) {
        self.bytes += bytes;
        self.events += events;
        self.took += took;
    }
}

#[derive(Debug, Default)]
pub struct GlFollow {
    arena: Option<Arena>,
    /// Said what's followed (or not), once a run.
    chose: bool,
    /// The last read: when, the bytes committed then, and the counts then.
    last: Option<(Instant, u64, Counts)>,
    windows: Booked,
    resizes: Booked,
    passes: Booked,
    nothing: Booked,
    /// Of `nothing`: the spans read with the overlay shown, and those that started within `SOON` of
    /// `worked_at`.
    shown: Booked,
    soon: Booked,
    /// The last read that saw the windows work. Kept across lines.
    worked_at: Option<Instant>,
    reads: u32,
    slowest: Duration,
}

/// The windows' work in `c`: what a read is booked by. Requests aren't it.
fn work(c: Counts) -> (u64, u64, u64) {
    (c.windows, c.resizes, c.passes)
}

/// "2 s", or "3.1 min" from a minute on.
fn span(d: Duration) -> String {
    if d < Duration::from_secs(60) {
        format!("{} s", d.as_secs_f64().round())
    } else {
        format!("{:.1} min", d.as_secs_f64() / 60.0)
    }
}

/// Signed whole KB, rounded: "+512 KB", "-2 KB", "+0 KB".
fn kb(bytes: f64) -> String {
    format!("{:+} KB", (bytes / 1024.0).round() as i64)
}

impl GlFollow {
    /// Pick the arena from the windows' reading's allocations (`seen_before`: a base an earlier
    /// reading had, so not the windows'), and say what's followed, once a run.
    pub fn choose(&mut self, found: &[Allocation], seen_before: impl Fn(usize) -> bool) -> Option<String> {
        if std::mem::replace(&mut self.chose, true) {
            return None;
        }
        let best = found
            .iter()
            .filter(|a| a.reserved >= ARENA_FROM && !seen_before(a.base))
            .max_by_key(|a| (a.reserved, a.committed));
        Some(match best {
            Some(a) => {
                self.arena = Some(Arena { base: a.base, reserved: a.reserved });
                format!(
                    "GL driver memory: followed in the {} MB allocation that came with the windows ({:.1} MB committed)",
                    a.reserved >> 20,
                    a.committed as f64 / MB
                )
            }
            None => format!(
                "GL driver memory: not followed (no allocation of {} MB or more came with the windows)",
                ARENA_FROM >> 20
            ),
        })
    }

    pub fn arena(&self) -> Option<Arena> {
        self.arena
    }

    /// Whether a read is due now; `busy`: a game or a champion select is up.
    pub fn due(&self, now: Instant, counts: Counts, busy: bool) -> bool {
        if self.arena.is_none() {
            return false;
        }
        let Some((at, _, then)) = self.last else { return true };
        let since = now.saturating_duration_since(at);
        since >= if busy { EVERY_BUSY } else { EVERY_IDLE } || (since >= GAP && work(counts) != work(then))
    }

    /// Take a read; `shown`: the overlay is up now. The first read sets where counting starts. A gone,
    /// remade or unreadable arena stops the following, with its line once.
    ///
    /// A span with nothing drawn is booked as shown by the state at its read. The overlay is only
    /// shown or hidden inside a pass, so such a span had one state throughout. The exception is a pass
    /// that counts itself between the counts read and the `shown` read, then shows or hides: that one
    /// span (2 s at most in a game) is booked by the state after it.
    pub fn read(
        &mut self,
        now: Instant,
        counts: Counts,
        shown: bool,
        got: AllocRead,
        took: Duration,
    ) -> Option<&'static str> {
        let arena = self.arena?;
        let bytes = match got {
            AllocRead::Held { committed, reserved } if reserved == arena.reserved => committed,
            stop => {
                self.arena = None;
                return Some(match stop {
                    AllocRead::Gone => GONE_LINE,
                    AllocRead::TooMany => TOO_MANY_LINE,
                    AllocRead::Held { .. } => REMADE_LINE,
                });
            }
        };
        if let Some((at, before, then)) = self.last {
            let windows = counts.windows.saturating_sub(then.windows);
            let resizes = counts.resizes.saturating_sub(then.resizes);
            let passes = counts.passes.saturating_sub(then.passes);
            let (grew, span) = (bytes as i64 - before as i64, now.saturating_duration_since(at));
            if windows > 0 {
                self.windows.add(grew, windows, span);
            } else if resizes > 0 {
                self.resizes.add(grew, resizes, span);
            } else if passes > 0 {
                self.passes.add(grew, passes, span);
            } else {
                self.nothing.add(grew, 0, span);
                if shown {
                    self.shown.add(grew, 0, span);
                }
                if self.worked_at.is_some_and(|w| at.saturating_duration_since(w) < SOON) {
                    self.soon.add(grew, 0, span);
                }
            }
            if windows + resizes + passes > 0 {
                self.worked_at = Some(now);
            }
            self.reads += 1;
            self.slowest = self.slowest.max(took);
        }
        self.last = Some((now, bytes, counts));
        None
    }

    /// "GL driver memory, game 3: +2412 KB, 51.3 of 1024 MB now; …": the totals since the last line,
    /// then counting starts again. `None` with no read booked since.
    pub fn line(&mut self, span_name: &str) -> Option<String> {
        let (arena, (_, now, _)) = (self.arena?, self.last?);
        if self.reads == 0 {
            return None;
        }
        let all = self.windows.bytes + self.resizes.bytes + self.passes.bytes + self.nothing.bytes;
        let p = self.passes;
        let passes = match p.events {
            0 => format!("0 passes in {}", span(p.took)),
            n => format!(
                "{n} pass{} in {}, {} each",
                if n == 1 { "" } else { "es" },
                span(p.took),
                kb(p.bytes as f64 / n as f64)
            ),
        };
        let line = format!(
            "GL driver memory, {span_name}: {}, {:.1} of {} MB now; with windows made {} ({} in {}), with \
             resizes {} ({} in {}), with passes alone {} ({passes}), with nothing drawn {} ({}), of that with \
             the overlay shown {} ({}) and within {} of drawing {} ({}); {} read{}, the slowest {:.1} ms",
            kb(all as f64),
            now as f64 / MB,
            arena.reserved >> 20,
            kb(self.windows.bytes as f64),
            self.windows.events,
            span(self.windows.took),
            kb(self.resizes.bytes as f64),
            self.resizes.events,
            span(self.resizes.took),
            kb(p.bytes as f64),
            kb(self.nothing.bytes as f64),
            span(self.nothing.took),
            kb(self.shown.bytes as f64),
            span(self.shown.took),
            span(SOON),
            kb(self.soon.bytes as f64),
            span(self.soon.took),
            self.reads,
            if self.reads == 1 { "" } else { "s" },
            self.slowest.as_secs_f64() * 1000.0,
        );
        let (arena, chose, last, worked_at) = (self.arena, self.chose, self.last, self.worked_at);
        *self = GlFollow { arena, chose, last, worked_at, ..GlFollow::default() };
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::counts::Counts;
    use crate::walk::{AllocRead, Allocation};
    use std::time::{Duration, Instant};

    const MB: u64 = 1 << 20;
    const KB: u64 = 1 << 10;

    fn alloc(base: usize, committed: u64, reserved: u64) -> Allocation {
        Allocation { base, committed, reserved, heap: None }
    }
    fn c(windows: u64, resizes: u64, passes: u64) -> Counts {
        Counts { windows, resizes, passes, connections: 0 }
    }
    fn held(committed: u64) -> AllocRead {
        AllocRead::Held { committed, reserved: 1024 * MB }
    }
    fn followed(t0: Instant) -> GlFollow {
        let mut g = GlFollow::default();
        g.choose(&[alloc(0x1000, 31 * MB, 1024 * MB), alloc(0x9000, 10 * MB, 32 * MB)], |_| false);
        g.read(t0, c(1, 1, 7), false, held(31 * MB), Duration::ZERO);
        g
    }

    #[test]
    fn the_arena_is_the_largest_reservation_that_came_with_the_windows_from_128_mb() {
        let mut g = GlFollow::default();
        let found = [
            alloc(0x9000, 10 * MB, 32 * MB),
            alloc(0x1000, 31 * MB, 1024 * MB),
            alloc(0x5000, MB, 2048 * MB),
        ];
        // 0x5000 was there before the windows: not the driver's.
        let line = g.choose(&found, |base| base == 0x5000);
        assert_eq!(g.arena(), Some(Arena { base: 0x1000, reserved: 1024 * MB }));
        assert_eq!(
            line.as_deref(),
            Some(
                "GL driver memory: followed in the 1024 MB allocation that came with the windows (31.0 MB committed)"
            )
        );
        assert_eq!(g.choose(&found, |_| false), None, "once a run");
        let mut none = GlFollow::default();
        let line = none.choose(&[alloc(0x9000, 10 * MB, 127 * MB)], |_| false);
        assert_eq!(none.arena(), None);
        assert_eq!(
            line.as_deref(),
            Some("GL driver memory: not followed (no allocation of 128 MB or more came with the windows)")
        );
    }

    #[test]
    fn a_read_is_due_after_a_gap_once_the_windows_worked_or_every_2_s_busy_and_30_s_idle() {
        let t0 = Instant::now();
        let g = followed(t0);
        let ms = Duration::from_millis;
        assert!(!g.due(t0 + ms(999), c(1, 1, 8), false), "inside the gap");
        assert!(g.due(t0 + ms(1_000), c(1, 1, 8), false), "a pass, past the gap");
        let talked = Counts { connections: 40, ..c(1, 1, 7) };
        assert!(!g.due(t0 + ms(1_500), talked, true), "requests aren't the windows' work");
        assert!(g.due(t0 + ms(2_000), c(1, 1, 7), true), "every 2 s in a game or champion select");
        assert!(!g.due(t0 + ms(29_999), c(1, 1, 7), false), "idle, nothing done");
        assert!(g.due(t0 + ms(30_000), c(1, 1, 7), false), "every 30 s idle");
        let none = GlFollow::default();
        assert!(!none.due(t0 + ms(60_000), c(9, 9, 9), true), "no arena: never");
    }

    #[test]
    fn each_change_is_booked_with_its_time_to_the_most_telling_work_since_the_last_read() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let s = Duration::from_secs;
        // A window made (with its resizes and passes): windows.
        g.read(t0 + s(2), c(2, 3, 20), false, held(31 * MB + 512 * KB), Duration::from_micros(300));
        // Resizes with passes: resizes.
        g.read(t0 + s(4), c(2, 5, 24), false, held(31 * MB + 612 * KB), Duration::from_micros(200));
        // Passes alone: passes, 15 KB each over 64.
        g.read(t0 + s(6), c(2, 5, 88), false, held(32 * MB + 548 * KB), Duration::from_micros(100));
        // Nothing done for 30 s: nothing drawn, and a give-back is booked as it comes.
        g.read(t0 + s(36), c(2, 5, 88), false, held(32 * MB + 448 * KB), Duration::from_micros(100));
        assert_eq!(
            g.line("before game 1").as_deref(),
            Some(
                "GL driver memory, before game 1: +1472 KB, 32.4 of 1024 MB now; with windows made +512 KB \
                 (1 in 2 s), with resizes +100 KB (2 in 2 s), with passes alone +960 KB (64 passes in 2 s, \
                 +15 KB each), with nothing drawn -100 KB (30 s), of that with the overlay shown +0 KB (0 s) \
                 and within 10 s of drawing -100 KB (30 s); 4 reads, the slowest 0.3 ms"
            )
        );
        // The next line counts from here; one pass alone over 90 s.
        g.read(t0 + s(126), c(2, 5, 89), false, held(32 * MB + 448 * KB - 1600), Duration::ZERO);
        assert_eq!(
            g.line("game 1").as_deref(),
            Some(
                "GL driver memory, game 1: -2 KB, 32.4 of 1024 MB now; with windows made +0 KB (0 in 0 s), \
                 with resizes +0 KB (0 in 0 s), with passes alone -2 KB (1 pass in 1.5 min, -2 KB each), \
                 with nothing drawn +0 KB (0 s), of that with the overlay shown +0 KB (0 s) and within 10 s of \
                 drawing +0 KB (0 s); 1 read, the slowest 0.0 ms"
            )
        );
        assert_eq!(g.line("game 2"), None, "no read since the last line");
    }

    /// The clause after "with nothing drawn …": what the line says of the two parts of that time.
    fn parts(line: &str) -> &str {
        let from = line.find(", of that ").expect("the clause") + 2;
        let to = from + line[from..].find("; ").expect("the reads after it");
        &line[from..to]
    }

    #[test]
    fn a_nothing_drawn_span_is_booked_to_shown_by_the_state_at_its_end() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let s = Duration::from_secs;
        // Shown when read 30 s on: that span was shown throughout (a show or hide is a pass).
        g.read(t0 + s(30), c(1, 1, 7), true, held(31 * MB + 128 * KB), Duration::ZERO);
        g.read(t0 + s(60), c(1, 1, 7), false, held(31 * MB + 192 * KB), Duration::ZERO);
        assert_eq!(
            g.line("idle").as_deref(),
            Some(
                "GL driver memory, idle: +192 KB, 31.2 of 1024 MB now; with windows made +0 KB (0 in 0 s), with \
                 resizes +0 KB (0 in 0 s), with passes alone +0 KB (0 passes in 0 s), with nothing drawn +192 KB \
                 (1.0 min), of that with the overlay shown +128 KB (30 s) and within 10 s of drawing +0 KB (0 s); \
                 2 reads, the slowest 0.0 ms"
            )
        );
    }

    #[test]
    fn a_shown_work_span_stays_out_of_shown_and_soon() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let s = Duration::from_secs;
        g.read(t0 + s(2), c(1, 1, 8), true, held(31 * MB + 64 * KB), Duration::ZERO);
        g.read(t0 + s(4), c(1, 2, 9), true, held(31 * MB + 128 * KB), Duration::ZERO);
        let line = g.line("game 1").expect("a line");
        assert!(line.contains("with passes alone +64 KB (1 pass in 2 s, +64 KB each)"), "{line}");
        assert_eq!(
            parts(&line),
            "of that with the overlay shown +0 KB (0 s) and within 10 s of drawing +0 KB (0 s)"
        );
    }

    /// Work read 2 s in, then nothing drawn, read at `ends` (ms from t0) with 64 KB more at the last:
    /// the line's two parts.
    fn soon_after(ends: &[u64]) -> String {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let ms = Duration::from_millis;
        g.read(t0 + ms(2_000), c(1, 1, 8), false, held(31 * MB), Duration::ZERO);
        for (i, &end) in ends.iter().enumerate() {
            let more = if i + 1 == ends.len() { 64 * KB } else { 0 };
            g.read(t0 + ms(end), c(1, 1, 8), false, held(31 * MB + more), Duration::ZERO);
        }
        parts(&g.line("game 1").expect("a line")).to_string()
    }

    #[test]
    fn soon_is_measured_from_the_span_start() {
        let and = |soon: &str| {
            format!("of that with the overlay shown +0 KB (0 s) and within 10 s of drawing {soon}")
        };
        // A span that starts 9.9 s after the work read is soon, whenever it ends.
        assert_eq!(soon_after(&[11_900, 13_900]), and("+64 KB (12 s)"));
        // One that starts 10 s after isn't.
        assert_eq!(soon_after(&[12_000, 14_000]), and("+0 KB (10 s)"));
        // Starting 9 s after and ending 11 s after: soon.
        assert_eq!(soon_after(&[11_000, 13_000]), and("+64 KB (11 s)"));
    }

    #[test]
    fn a_window_made_or_a_resize_alone_counts_as_drawing_for_soon() {
        for (work, after) in [("a window made", c(2, 1, 7)), ("a resize", c(1, 2, 7))] {
            let t0 = Instant::now();
            let mut g = followed(t0);
            let s = Duration::from_secs;
            g.read(t0 + s(2), after, false, held(31 * MB), Duration::ZERO);
            g.read(t0 + s(4), after, false, held(31 * MB + 64 * KB), Duration::ZERO);
            let line = g.line("game 1").expect("a line");
            assert_eq!(
                parts(&line),
                "of that with the overlay shown +0 KB (0 s) and within 10 s of drawing +64 KB (2 s)",
                "after {work}"
            );
        }
    }

    #[test]
    fn worked_at_carries_over_a_line() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let s = Duration::from_secs;
        g.read(t0 + s(2), c(1, 1, 8), false, held(31 * MB), Duration::ZERO);
        assert!(g.line("before game 1").is_some());
        g.read(t0 + s(6), c(1, 1, 8), false, held(31 * MB + 64 * KB), Duration::ZERO);
        let line = g.line("game 1").expect("a line");
        assert_eq!(
            parts(&line),
            "of that with the overlay shown +0 KB (0 s) and within 10 s of drawing +64 KB (4 s)"
        );
    }

    #[test]
    fn a_give_back_books_negative_in_its_subsets() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        let s = Duration::from_secs;
        g.read(t0 + s(2), c(1, 1, 8), false, held(31 * MB), Duration::ZERO);
        g.read(t0 + s(4), c(1, 1, 8), true, held(31 * MB - 128 * KB), Duration::ZERO);
        let line = g.line("game 1").expect("a line");
        assert!(line.contains("with nothing drawn -128 KB (2 s)"), "{line}");
        assert_eq!(
            parts(&line),
            "of that with the overlay shown -128 KB (2 s) and within 10 s of drawing -128 KB (2 s)"
        );
    }

    #[test]
    fn a_gone_remade_or_unreadable_arena_is_said_once_and_no_longer_read() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        for (got, said) in [
            (AllocRead::Gone, GONE_LINE),
            (AllocRead::Held { committed: 31 * MB, reserved: 64 * MB }, REMADE_LINE),
            (AllocRead::TooMany, TOO_MANY_LINE),
        ] {
            let mut g = followed(t0);
            assert_eq!(g.read(t0 + s(30), c(1, 1, 7), false, got, Duration::ZERO), Some(said));
            assert!(!g.due(t0 + s(90), c(5, 5, 5), true));
            assert_eq!(g.read(t0 + s(91), c(5, 5, 5), false, held(40 * MB), Duration::ZERO), None);
            assert_eq!(g.line("game 1"), None);
        }
    }

    #[test]
    fn the_first_read_only_sets_where_counting_starts() {
        let t0 = Instant::now();
        let mut g = GlFollow::default();
        g.choose(&[alloc(0x1000, 31 * MB, 1024 * MB)], |_| false);
        assert!(g.due(t0, c(0, 0, 0), false), "the first read is due at once");
        g.read(t0, c(1, 1, 7), false, held(31 * MB), Duration::ZERO);
        assert_eq!(g.line("before game 1"), None);
    }

    /// What a tick pays: `due`, and the read it finds due. Rounds are a second apart; the counts move
    /// every 4th round, so a read follows the work and another one 2 s later finds nothing drawn. Run
    /// it with `--ignored`; it prints ns a round (a debug build here).
    #[test]
    #[ignore]
    fn the_follower_costs_little_a_tick() {
        let t0 = Instant::now();
        let mut g = followed(t0);
        const ROUNDS: u64 = 1_000_000;
        let started = Instant::now();
        for i in 0..ROUNDS {
            let now = t0 + Duration::from_millis(1_000 * (i + 1));
            let counts = c(1, 1, 8 + i / 4);
            if g.due(now, counts, true) {
                g.read(now, counts, (i / 4) % 2 == 0, held(31 * MB + i * KB), Duration::ZERO);
            }
        }
        let each = started.elapsed().as_nanos() as f64 / ROUNDS as f64;
        println!("gl_mem: {each:.0} ns a round ({ROUNDS} rounds of due + read)");
        assert!(each <= 1_000.0, "{each:.0} ns a round");
    }
}
