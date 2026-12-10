//! What the card reader cost in one game, by what set its pace: the lines the game's end logs, so
//! a later change to the reader's pace can be judged against them.

use augur_core::game::Pace;
use std::time::{Duration, Instant};

/// The paces, in the order the second line names them.
const PACES: [&str; 6] =
    ["a pick owed alive", "dead", "fast window", "nothing owed", "after the 4th pick", "cards up"];

/// Where `pace` is in `PACES`: a new pace doesn't build until it has a name.
fn index(pace: Pace) -> usize {
    match pace {
        Pace::Owed => 0,
        Pace::Dead => 1,
        Pace::Window => 2,
        Pace::Alive => 3,
        Pace::Finished => 4,
        Pace::Cards => 5,
    }
}

/// One game's looks: without and with an OCR read, the slowest, and per `Pace` how many and how long
/// the reader kept it.
#[derive(Debug, Default)]
pub struct ReaderLog {
    plain: (u32, Duration),
    read: (u32, Duration),
    slowest: Duration,
    /// Of all looks: the time their captures took, and the time the rest of them took.
    capture: Duration,
    check: Duration,
    /// In `Pace`'s order: looks, and time.
    waits: [(u32, Duration); PACES.len()],
    /// The reader's pace since when; `None` while the level isn't known.
    since: Option<(Pace, Instant)>,
}

impl ReaderLog {
    /// The reader keeps `pace` from `now` (`None`: no pace, the level isn't known). The time since
    /// the last call goes to the pace it kept then.
    pub fn at(&mut self, pace: Option<Pace>, now: Instant) {
        if let Some((p, from)) = self.since {
            self.waits[index(p)].1 += now.saturating_duration_since(from);
        }
        self.since = pace.map(|p| (p, now));
    }

    /// One look: its capture took `captured`, and the rest of it (blanking the marks, the check, any
    /// OCR read) `checked`; `read` when it ran the OCR. It counts for the pace the reader kept when
    /// it looked.
    pub fn look(&mut self, captured: Duration, checked: Duration, read: bool) {
        let took = captured + checked;
        let looks = if read { &mut self.read } else { &mut self.plain };
        (looks.0, looks.1) = (looks.0 + 1, looks.1 + took);
        self.slowest = self.slowest.max(took);
        (self.capture, self.check) = (self.capture + captured, self.check + checked);
        if let Some((p, _)) = self.since {
            self.waits[index(p)].0 += 1;
        }
    }

    /// How many looks ran the OCR.
    #[cfg(test)]
    pub fn reads(&self) -> u32 {
        self.read.0
    }

    /// "Card reader: 812 looks (3 ms on average), 9 of them read text (88 ms on average), the slowest
    /// 140 ms"; then, when the level was known for any time, the looks by the pace the reader kept
    /// over those minutes; then, when it looked at all, the capture's and the rest's average time a look.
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
        let total: Duration = self.waits.iter().map(|w| w.1).sum();
        if !total.is_zero() {
            let minutes = |t: Duration| t.as_secs_f64() / 60.0;
            let parts: Vec<String> = (PACES.iter().zip(self.waits))
                .enumerate()
                .map(|(k, (name, (n, t)))| {
                    let looks = match (k, n) {
                        (0, 1) => "1 look".to_string(),
                        (0, n) => format!("{n} looks"),
                        (_, n) => n.to_string(),
                    };
                    // Under a second gives no honest rate.
                    let rate = if t >= Duration::from_secs(1) {
                        format!(" ({:.0} a minute)", n as f64 / minutes(t))
                    } else {
                        String::new()
                    };
                    format!("{name} {looks} in {:.1} min{rate}", minutes(t))
                })
                .collect();
            lines.push(format!("Card reader in {:.1} min of game: {}", minutes(total), parts.join("; ")));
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
    fn each_pace_gets_its_looks_and_its_time() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut log = ReaderLog::default();
        // 30 s owed alive with 60 looks, the cards up for 30 s with 150 (one of them reads, 120 ms),
        // 20 s dead with 40, 18 s in fast windows with 36, 15 min with nothing owed with 600, then
        // 3 min 22 s after the 4th pick with 41.
        log.at(Some(Pace::Owed), at(0));
        (0..60).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.at(Some(Pace::Cards), at(30));
        (0..149).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.look(Duration::from_millis(2), Duration::from_millis(118), true);
        log.at(Some(Pace::Dead), at(60));
        (0..40).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.at(Some(Pace::Window), at(80));
        (0..36).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.at(Some(Pace::Alive), at(98));
        (0..600).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.at(Some(Pace::Finished), at(998));
        (0..41).for_each(|_| log.look(Duration::from_millis(2), Duration::from_millis(1), false));
        log.at(None, at(1200));
        // The level unknown: no time and no pace.
        log.look(Duration::from_millis(2), Duration::from_millis(1), false);
        log.at(None, at(1300));
        assert_eq!(
            log.lines(),
            [
                "Card reader: 928 looks (3 ms on average), 1 of them read text (120 ms on average), the \
                 slowest 120 ms",
                "Card reader in 20.0 min of game: a pick owed alive 60 looks in 0.5 min (120 a minute); dead \
                 40 in 0.3 min (120 a minute); fast window 36 in 0.3 min (120 a minute); nothing owed 600 in \
                 15.0 min (40 a minute); after the 4th pick 41 in 3.4 min (12 a minute); cards up 150 in 0.5 \
                 min (300 a minute)",
                "Card reader time: capture 2.0 ms, check 1.1 ms on average",
            ]
        );
    }

    #[test]
    fn a_pace_under_a_second_has_no_rate_and_no_time_has_no_second_line() {
        assert_eq!(
            ReaderLog::default().lines(),
            [
                "Card reader: 0 looks (0 ms on average), 0 of them read text (0 ms on average), the slowest 0 ms"
            ]
        );
        let t0 = Instant::now();
        let mut log = ReaderLog::default();
        log.at(Some(Pace::Owed), t0);
        log.look(Duration::from_millis(4), Duration::from_millis(1), false);
        log.at(None, t0 + Duration::from_millis(400));
        assert_eq!(
            log.lines()[1],
            "Card reader in 0.0 min of game: a pick owed alive 1 look in 0.0 min; dead 0 in 0.0 min; fast \
             window 0 in 0.0 min; nothing owed 0 in 0.0 min; after the 4th pick 0 in 0.0 min; cards up 0 in \
             0.0 min"
        );
    }

    #[test]
    fn the_third_line_splits_a_look_into_its_capture_and_its_check() {
        let us = Duration::from_micros;
        let mut log = ReaderLog::default();
        log.look(us(11_400), us(300), false);
        log.look(us(12_600), us(85_700), true);
        // No pace was kept, so there's no time line; the first is as it was.
        assert_eq!(
            log.lines(),
            [
                "Card reader: 2 looks (11 ms on average), 1 of them read text (98 ms on average), the slowest 98 ms",
                "Card reader time: capture 12.0 ms, check 43.0 ms on average",
            ]
        );
    }
}
