//! What the game's data cost the game loop in one game. The requests the loop makes during a game,
//! to the League Client API and to the Live Client Data API, wait on its thread, so the game's end
//! says how long they took, and how many ran out the deadline or couldn't connect within their
//! share of it. The match history and the spells PATCH don't count: they come outside a game.

use augur_core::localapi::{connect_share, no_connect_within, timed_out_after};
use std::time::Duration;

/// An answer slower than an overlay tick: the pass that waited for it was late to follow League's
/// window.
const LATE: Duration = Duration::from_millis(100);

/// One game's requests: how many, their time, the late ones, the slowest, the ones that ran out
/// the deadline and the ones that couldn't connect.
#[derive(Debug)]
pub struct ApiLog {
    deadline: Duration,
    /// The two errors' words, made once a game rather than at each request.
    timed_out_words: String,
    unconnected_words: String,
    requests: u32,
    waited: Duration,
    late: u32,
    slowest: Duration,
    timed_out: u32,
    unconnected: u32,
}

impl ApiLog {
    /// No requests yet, at `deadline`.
    pub fn new(deadline: Duration) -> ApiLog {
        ApiLog {
            deadline,
            timed_out_words: timed_out_after(deadline),
            unconnected_words: no_connect_within(connect_share(deadline)),
            requests: 0,
            waited: Duration::ZERO,
            late: 0,
            slowest: Duration::ZERO,
            timed_out: 0,
            unconnected: 0,
        }
    }

    /// One request that took `took`, and its error if it failed. Whether it ran out the deadline.
    pub fn answer(&mut self, took: Duration, error: Option<&str>) -> bool {
        let timed_out = error.is_some_and(|e| e.contains(&self.timed_out_words));
        self.requests += 1;
        self.waited += took;
        self.late += u32::from(took > LATE);
        self.slowest = self.slowest.max(took);
        self.timed_out += u32::from(timed_out);
        self.unconnected += u32::from(error.is_some_and(|e| e.contains(&self.unconnected_words)));
        timed_out
    }

    /// "Game data: 2412 requests (2.7 ms on average), 5 over 100 ms, the slowest 640 ms, 0 timed
    /// out at 750 ms, 0 couldn't connect within 250 ms".
    pub fn line(&self) -> String {
        let average = if self.requests == 0 {
            0.0
        } else {
            self.waited.as_secs_f64() * 1000.0 / f64::from(self.requests)
        };
        format!(
            "Game data: {} requests ({average:.1} ms on average), {} over {} ms, the slowest {} ms, {} timed out at {} ms, {} couldn't connect within {} ms",
            self.requests,
            self.late,
            LATE.as_millis(),
            self.slowest.as_millis(),
            self.timed_out,
            self.deadline.as_millis(),
            self.unconnected,
            connect_share(self.deadline).as_millis()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::localapi::{connect_share, no_connect_within, timed_out_after};

    #[test]
    fn the_line_counts_the_requests_the_late_ones_and_the_two_deadlines() {
        let ms = Duration::from_millis;
        let mut log = ApiLog::new(ms(750));
        let ran_out = format!("127.0.0.1:2999/x: {}", timed_out_after(ms(750)));
        let unconnected = format!("127.0.0.1:2999/x: {}", no_connect_within(connect_share(ms(750))));
        assert!(!log.answer(ms(1), None));
        // At the overlay tick is not over it.
        assert!(!log.answer(ms(100), None));
        assert!(!log.answer(ms(101), Some("127.0.0.1:2999/x: connection refused")));
        assert!(log.answer(ms(750), Some(&ran_out)));
        assert!(!log.answer(ms(250), Some(&unconnected)));
        assert_eq!(
            log.line(),
            "Game data: 5 requests (240.4 ms on average), 3 over 100 ms, the slowest 750 ms, 1 timed out at 750 ms, 1 couldn't connect within 250 ms"
        );
        assert_eq!(
            ApiLog::new(ms(750)).line(),
            "Game data: 0 requests (0.0 ms on average), 0 over 100 ms, the slowest 0 ms, 0 timed out at 750 ms, 0 couldn't connect within 250 ms"
        );
    }
}
