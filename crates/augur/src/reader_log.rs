//! What the card reader cost in one game, by what made it look: the lines the game's end logs, so
//! a later change to when it looks can be judged against them.

use augur_core::triggers::{ScanFor, Trigger};
use std::time::{Duration, Instant};

/// The parts the second line names: each trigger, then the cards up.
const PARTS: usize = Trigger::ALL.len() + 1;

/// Where `why` is in the second line.
fn index(why: ScanFor) -> usize {
    match why {
        ScanFor::By(t) => t as usize,
        ScanFor::Cards => Trigger::ALL.len(),
    }
}

/// One game's looks: without and with an OCR read, the slowest, how many each trigger and the cards up
/// made, the new screens each trigger found, and the time with the level known.
#[derive(Debug, Default)]
pub struct ReaderLog {
    plain: (u32, Duration),
    read: (u32, Duration),
    slowest: Duration,
    /// Of all looks: the time their captures took, and the time the rest of them took.
    capture: Duration,
    check: Duration,
    /// In `Trigger::ALL`'s order, then the cards up.
    looks: [u32; PARTS],
    /// In `Trigger::ALL`'s order: the new screens each found, the soonest and the latest after its cause.
    found: [(u32, Duration, Duration); Trigger::ALL.len()],
    /// The game's time with the level known.
    known: Duration,
    /// The last pass with the level known; `None` while it isn't.
    since: Option<Instant>,
}

impl ReaderLog {
    /// A pass with the level known: the time since the last such pass counts.
    pub fn known(&mut self, now: Instant) {
        self.count(now);
        self.since = Some(now);
    }

    /// A pass without it: the time since the last pass with it counts, and the clock stops.
    pub fn unknown(&mut self, now: Instant) {
        self.count(now);
        self.since = None;
    }

    fn count(&mut self, now: Instant) {
        if let Some(from) = self.since {
            self.known += now.saturating_duration_since(from);
        }
    }

    /// One look: its capture took `captured`, and the rest of it (blanking the marks, the check, any
    /// OCR read) `checked`; `read` when it ran the OCR. It counts for `why`, what made it, while the
    /// level is known.
    pub fn look(&mut self, captured: Duration, checked: Duration, read: bool, why: ScanFor) {
        let took = captured + checked;
        let looks = if read { &mut self.read } else { &mut self.plain };
        (looks.0, looks.1) = (looks.0 + 1, looks.1 + took);
        self.slowest = self.slowest.max(took);
        (self.capture, self.check) = (self.capture + captured, self.check + checked);
        if self.since.is_some() {
            self.looks[index(why)] += 1;
        }
    }

    /// A look held by `by` found a new screen, `after` its cause.
    pub fn cards(&mut self, by: Trigger, after: Duration) {
        let (n, soonest, latest) = &mut self.found[by as usize];
        (*soonest, *latest) =
            if *n == 0 { (after, after) } else { ((*soonest).min(after), (*latest).max(after)) };
        *n += 1;
    }

    /// How many looks ran the OCR.
    #[cfg(test)]
    pub fn reads(&self) -> u32 {
        self.read.0
    }

    /// "Card reader: 812 looks (3 ms on average), 9 of them read text (88 ms on average), the slowest
    /// 140 ms"; then, when the level was known for any time, those minutes and the looks each trigger
    /// and the cards up made in them, with the screens each trigger found and how soon after its cause, in
    /// whole seconds ("death with a pick owed 4, cards 2× after 1–3 s"); then, when it looked at all, the
    /// capture's and the rest's average time a look.
    pub fn lines(&self) -> Vec<String> {
        let average = |(n, t): (u32, Duration)| if n == 0 { 0 } else { t.as_millis() / n as u128 };
        let (plain, read) = (self.plain, self.read);
        // Its first part is the line as it was before the slowest look joined it.
        let mut lines = vec![format!(
            "Card reader: {} looks ({} ms on average), {} of them read text ({} ms on average), the slowest {} ms",
            plain.0 + read.0,
            average(plain),
            read.0,
            average(read),
            self.slowest.as_millis()
        )];
        if !self.known.is_zero() {
            let names = Trigger::ALL.map(Trigger::name).into_iter().chain(["cards up"]);
            let whole = |t: Duration| t.as_secs_f64().round() as u64;
            let parts: Vec<String> = (names.zip(self.looks))
                .enumerate()
                .map(|(k, (name, n))| {
                    let looks = match (k, n) {
                        (0, 1) => format!("{name} 1 look"),
                        (0, n) => format!("{name} {n} looks"),
                        (_, n) => format!("{name} {n}"),
                    };
                    // The cards up have no screens of their own.
                    match self.found.get(k) {
                        Some(&(cards, soonest, latest)) if cards > 0 => {
                            let (a, b) = (whole(soonest), whole(latest));
                            let after = if a == b { format!("{a}") } else { format!("{a}–{b}") };
                            format!("{looks}, cards {cards}× after {after} s")
                        }
                        _ => looks,
                    }
                })
                .collect();
            let minutes = self.known.as_secs_f64() / 60.0;
            lines.push(format!("Card reader in {minutes:.1} min of game: {}", parts.join("; ")));
        }
        let looks = plain.0 + read.0;
        if looks > 0 {
            let average = |t: Duration| t.as_secs_f64() * 1000.0 / f64::from(looks);
            lines.push(format!(
                "Card reader time: capture {:.1} ms, check {:.1} ms on average",
                average(self.capture),
                average(self.check)
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_trigger_gets_its_looks_and_cards_times_and_the_minutes_count_passes_with_the_level_known() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let ms = Duration::from_millis;
        let s = Duration::from_secs;
        let mut log = ReaderLog::default();
        // The level known from 0 s to 18 min 12 s: each trigger's looks, and the cards up for 348 (one of them
        // reads, 120 ms). Then unknown to 20 min.
        log.known(at(0));
        for (t, n) in Trigger::ALL.into_iter().zip([8, 20, 4, 32, 18, 0, 0, 100, 0, 0]) {
            (0..n).for_each(|_| log.look(ms(2), ms(1), false, ScanFor::By(t)));
        }
        // The screens they found, each this long after its trigger's cause: to the nearest second, so 2.5 s
        // and 1.4 s say 1–3 s.
        log.cards(Trigger::Start, s(9));
        log.cards(Trigger::PickLevel, s(1));
        log.cards(Trigger::PickLevel, s(0));
        log.cards(Trigger::DeathOwed, ms(2_500));
        log.cards(Trigger::DeathOwed, ms(1_400));
        log.cards(Trigger::AfterPick, s(0));
        (0..347).for_each(|_| log.look(ms(2), ms(1), false, ScanFor::Cards));
        log.look(ms(2), ms(118), true, ScanFor::Cards);
        log.known(at(546));
        log.unknown(at(1_092));
        // The level unknown: a look counts in the first line only.
        log.look(ms(2), ms(1), false, ScanFor::Cards);
        log.unknown(at(1_200));
        assert_eq!(
            log.lines(),
            [
                "Card reader: 531 looks (3 ms on average), 1 of them read text (120 ms on average), the \
                 slowest 120 ms",
                "Card reader in 18.2 min of game: level 3 8 looks, cards 1× after 9 s; pick level 20, \
                 cards 2× after 0–1 s; death with a pick owed 4, cards 2× after 1–3 s; after a pick 32, \
                 cards 1× after 0 s; level-up while dead 18; after a missed look 0; hidden cards 0; death \
                 check 100; hidden cards with no pick owed 0; can't tell 0; cards up 348",
                "Card reader time: capture 2.0 ms, check 1.2 ms on average",
            ]
        );
    }

    #[test]
    fn no_time_with_the_level_known_has_no_second_line() {
        assert_eq!(
            ReaderLog::default().lines(),
            [
                "Card reader: 0 looks (0 ms on average), 0 of them read text (0 ms on average), the slowest 0 ms"
            ]
        );
        // One pass with the level known, and its look: no time with it.
        let t0 = Instant::now();
        let mut log = ReaderLog::default();
        log.known(t0);
        log.look(Duration::from_millis(4), Duration::from_millis(1), false, ScanFor::By(Trigger::Start));
        log.unknown(t0);
        assert_eq!(
            log.lines(),
            [
                "Card reader: 1 looks (5 ms on average), 0 of them read text (0 ms on average), the slowest 5 ms",
                "Card reader time: capture 4.0 ms, check 1.0 ms on average",
            ]
        );
    }

    #[test]
    fn the_third_line_splits_a_look_into_its_capture_and_its_check() {
        let us = Duration::from_micros;
        let mut log = ReaderLog::default();
        log.look(us(11_400), us(300), false, ScanFor::Cards);
        log.look(us(12_600), us(85_700), true, ScanFor::Cards);
        // No minute of game was counted, so there's no time line; the first is as it was.
        assert_eq!(
            log.lines(),
            [
                "Card reader: 2 looks (11 ms on average), 1 of them read text (98 ms on average), the slowest 98 ms",
                "Card reader time: capture 12.0 ms, check 43.0 ms on average",
            ]
        );
    }
}
