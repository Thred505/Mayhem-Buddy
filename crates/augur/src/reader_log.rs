//! What the card reader cost in one game, by what it was waiting for: the lines the game's end logs,
//! so a later change to the reader's pace can be judged against them.

use std::time::{Duration, Instant};

/// What the card reader was waiting for. Each sets one pace (`game::scan_pause`), except that
/// nothing owed slows from the heartbeat to its finished pace after the last pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waiting {
    /// A pick is owed and you're alive.
    Pick,
    /// A pick is owed and you're dead, as the Live Client says: the signal the tracker uses. A
    /// revive (an ally's, or an augment's) ends it as a respawn does: the next answer says alive.
    PickDead,
    /// Nothing is owed: the heartbeat, dead or alive.
    Nothing,
    /// The cards are up.
    Cards,
}

impl Waiting {
    /// The cards up win; then a pick owed, dead or alive; then nothing owed.
    pub fn of(cards_up: bool, dead: bool, owed: bool) -> Waiting {
        match (cards_up, owed, dead) {
            (true, _, _) => Waiting::Cards,
            (false, true, true) => Waiting::PickDead,
            (false, true, false) => Waiting::Pick,
            (false, false, _) => Waiting::Nothing,
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// One game's looks: without and with an OCR read, the slowest, and per `Waiting` how many and how
/// long the reader waited so.
#[derive(Debug, Default)]
pub struct ReaderLog {
    plain: (u32, Duration),
    read: (u32, Duration),
    slowest: Duration,
    /// In `Waiting`'s order: looks, and time.
    waits: [(u32, Duration); 4],
    /// What the reader waits for since when; `None` while the level isn't known.
    since: Option<(Waiting, Instant)>,
}

impl ReaderLog {
    /// The reader waits for `waiting` from `now` (`None`: not at all, the level isn't known). The
    /// time since the last call goes to what it waited for then.
    pub fn at(&mut self, waiting: Option<Waiting>, now: Instant) {
        if let Some((w, from)) = self.since {
            self.waits[w.index()].1 += now.saturating_duration_since(from);
        }
        self.since = waiting.map(|w| (w, now));
    }

    /// One look that took `took`; `read` when it ran the OCR. It counts for what the reader waited
    /// for when it looked.
    pub fn look(&mut self, took: Duration, read: bool) {
        let looks = if read { &mut self.read } else { &mut self.plain };
        (looks.0, looks.1) = (looks.0 + 1, looks.1 + took);
        self.slowest = self.slowest.max(took);
        if let Some((w, _)) = self.since {
            self.waits[w.index()].0 += 1;
        }
    }

    /// How many looks ran the OCR.
    #[cfg(test)]
    pub fn reads(&self) -> u32 {
        self.read.0
    }

    /// "Card reader: 812 looks (3 ms on average), 9 of them read text (88 ms on average), the slowest
    /// 140 ms"; then, when the level was known for any time, the looks by what the reader waited
    /// for over those minutes.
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
        if total.is_zero() {
            return lines;
        }
        let minutes = |t: Duration| t.as_secs_f64() / 60.0;
        let names = ["a pick owed alive", "a pick owed dead", "nothing owed", "cards up"];
        let parts: Vec<String> = (names.iter().zip(self.waits))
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
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cards_up_win_then_a_pick_owed_dead_or_alive() {
        assert_eq!(Waiting::of(true, true, true), Waiting::Cards);
        assert_eq!(Waiting::of(true, false, false), Waiting::Cards);
        assert_eq!(Waiting::of(false, true, true), Waiting::PickDead);
        assert_eq!(Waiting::of(false, false, true), Waiting::Pick);
        assert_eq!(Waiting::of(false, true, false), Waiting::Nothing, "dead with nothing owed");
        assert_eq!(Waiting::of(false, false, false), Waiting::Nothing);
    }

    #[test]
    fn each_wait_gets_its_looks_and_its_time() {
        let t0 = Instant::now();
        let at = |s: u64| t0 + Duration::from_secs(s);
        let mut log = ReaderLog::default();
        // 90 s owed alive with 180 looks, then 20 s owed dead with 40, then the cards up for 30 s
        // with 150 (one of them reads, 120 ms), then 18 min 40 s of heartbeat with 746.
        log.at(Some(Waiting::Pick), at(0));
        (0..180).for_each(|_| log.look(Duration::from_millis(3), false));
        log.at(Some(Waiting::PickDead), at(90));
        (0..40).for_each(|_| log.look(Duration::from_millis(3), false));
        log.at(Some(Waiting::Cards), at(110));
        (0..149).for_each(|_| log.look(Duration::from_millis(3), false));
        log.look(Duration::from_millis(120), true);
        log.at(Some(Waiting::Nothing), at(140));
        (0..746).for_each(|_| log.look(Duration::from_millis(3), false));
        log.at(None, at(1260));
        // The level unknown: no time and no wait.
        log.look(Duration::from_millis(3), false);
        log.at(None, at(1300));
        assert_eq!(
            log.lines(),
            [
                "Card reader: 1117 looks (3 ms on average), 1 of them read text (120 ms on average), the \
                 slowest 120 ms",
                "Card reader in 21.0 min of game: a pick owed alive 180 looks in 1.5 min (120 a minute); a \
                 pick owed dead 40 in 0.3 min (120 a minute); nothing owed 746 in 18.7 min (40 a minute); \
                 cards up 150 in 0.5 min (300 a minute)",
            ]
        );
    }

    #[test]
    fn a_wait_under_a_second_has_no_rate_and_no_time_has_no_second_line() {
        assert_eq!(
            ReaderLog::default().lines(),
            [
                "Card reader: 0 looks (0 ms on average), 0 of them read text (0 ms on average), the slowest 0 ms"
            ]
        );
        let t0 = Instant::now();
        let mut log = ReaderLog::default();
        log.at(Some(Waiting::Pick), t0);
        log.look(Duration::from_millis(5), false);
        log.at(None, t0 + Duration::from_millis(400));
        assert_eq!(
            log.lines()[1],
            "Card reader in 0.0 min of game: a pick owed alive 1 look in 0.0 min; a pick owed dead 0 in 0.0 \
             min; nothing owed 0 in 0.0 min; cards up 0 in 0.0 min"
        );
    }
}
