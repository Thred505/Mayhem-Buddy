//! What the game's data cost the game loop in one game. The requests the loop makes during a game,
//! to the League Client API and to the Live Client Data API, wait on its thread, so the game's end
//! says how long they took, how many ran out the deadline or couldn't connect within their share of
//! it, and, when there were some, how many were refused or answered with an error status. The match
//! history and the spells PATCH don't count: they come outside a game.

use augur_core::localapi::{REFUSED, Response, connect_share, no_connect_within, timed_out_after};
use std::fmt::Write as _;
use std::time::Duration;

/// An answer slower than an overlay tick: the pass that waited for it was late to follow League's
/// window.
const LATE: Duration = Duration::from_millis(100);

/// One game's requests: how many, their time, the late ones, the slowest, the ones that ran out
/// the deadline, the ones that couldn't connect, the refused ones and the error statuses.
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
    refused: u32,
    /// Answers with a status but 200 or 404 (the session's idle answer, a loading game's), and the
    /// first one's.
    statuses: u32,
    first_status: Option<u16>,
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
            refused: 0,
            statuses: 0,
            first_status: None,
        }
    }

    /// One request that took `took`, and its answer. Whether it ran out the deadline.
    pub fn answer(&mut self, took: Duration, answer: &Result<Response, String>) -> bool {
        let error = answer.as_ref().err().map(String::as_str);
        match answer {
            Ok(r) if r.status != 200 && r.status != 404 => {
                self.statuses += 1;
                self.first_status.get_or_insert(r.status);
            }
            Err(e) if e.ends_with(REFUSED) => self.refused += 1,
            _ => {}
        }
        let timed_out = self.timed_out(answer);
        self.requests += 1;
        self.waited += took;
        self.late += u32::from(took > LATE);
        self.slowest = self.slowest.max(took);
        self.timed_out += u32::from(timed_out);
        self.unconnected += u32::from(error.is_some_and(|e| e.contains(&self.unconnected_words)));
        timed_out
    }

    /// Whether `answer` ran out the deadline, as `answer` counts it; nothing is counted.
    pub fn timed_out(&self, answer: &Result<Response, String>) -> bool {
        answer.as_ref().err().is_some_and(|e| e.contains(&self.timed_out_words))
    }

    /// "Game data: 2412 requests (2.7 ms on average), 5 over 100 ms, the slowest 640 ms, 0 timed
    /// out at 750 ms, 0 couldn't connect within 250 ms", then ", 2 refused" and ", 1 with an error
    /// status (the first 503)" when there were some.
    pub fn line(&self) -> String {
        let average = if self.requests == 0 {
            0.0
        } else {
            self.waited.as_secs_f64() * 1000.0 / f64::from(self.requests)
        };
        let mut line = format!(
            "Game data: {} requests ({average:.1} ms on average), {} over {} ms, the slowest {} ms, {} timed out at {} ms, {} couldn't connect within {} ms",
            self.requests,
            self.late,
            LATE.as_millis(),
            self.slowest.as_millis(),
            self.timed_out,
            self.deadline.as_millis(),
            self.unconnected,
            connect_share(self.deadline).as_millis()
        );
        if self.refused > 0 {
            let _ = write!(line, ", {} refused", self.refused);
        }
        if let Some(first) = self.first_status {
            let _ = write!(line, ", {} with an error status (the first {first})", self.statuses);
        }
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::localapi::{REFUSED, Response, connect_share, no_connect_within, timed_out_after};

    fn ok(status: u16) -> Result<Response, String> {
        Ok(Response { status, body: Vec::new() })
    }

    #[test]
    fn the_line_counts_the_requests_the_late_ones_and_the_two_deadlines() {
        let ms = Duration::from_millis;
        let mut log = ApiLog::new(ms(750));
        let ran_out = Err(format!("127.0.0.1:2999/x: {}", timed_out_after(ms(750))));
        let unconnected = Err(format!("127.0.0.1:2999/x: {}", no_connect_within(connect_share(ms(750)))));
        assert!(!log.answer(ms(1), &ok(200)));
        // At the overlay tick is not over it.
        assert!(!log.answer(ms(100), &ok(200)));
        assert!(!log.answer(ms(101), &Err("127.0.0.1:2999/x: connection refused".into())));
        assert!(log.answer(ms(750), &ran_out));
        assert!(!log.answer(ms(250), &unconnected));
        assert_eq!(
            log.line(),
            "Game data: 5 requests (240.4 ms on average), 3 over 100 ms, the slowest 750 ms, 1 timed out at 750 ms, 1 couldn't connect within 250 ms, 1 refused"
        );
        assert_eq!(
            ApiLog::new(ms(750)).line(),
            "Game data: 0 requests (0.0 ms on average), 0 over 100 ms, the slowest 0 ms, 0 timed out at 750 ms, 0 couldn't connect within 250 ms"
        );
    }

    #[test]
    fn timed_out_says_what_answer_counts_and_counts_nothing() {
        let ms = Duration::from_millis;
        let mut log = ApiLog::new(ms(750));
        let ran_out = Err(format!("127.0.0.1:2999/x: {}", timed_out_after(ms(750))));
        let refused = Err(format!("127.0.0.1:2999/x: {REFUSED}"));
        for answer in [ran_out, refused, ok(200), ok(503)] {
            let said = log.timed_out(&answer);
            assert_eq!(said, log.answer(ms(5), &answer), "{answer:?}");
        }
        let before = log.line();
        assert!(log.timed_out(&Err(format!("x: {}", timed_out_after(ms(750))))));
        assert_eq!(log.line(), before);
    }

    #[test]
    fn the_line_adds_refused_reads_and_error_statuses_when_there_are_some() {
        let ms = Duration::from_millis;
        let mut log = ApiLog::new(ms(750));
        log.answer(ms(1), &ok(200));
        log.answer(ms(1), &ok(404));
        log.answer(ms(1), &ok(503));
        log.answer(ms(1), &ok(500));
        log.answer(ms(1), &Err(format!("127.0.0.1:2999/x: {REFUSED}")));
        assert!(
            log.line().ends_with(
                ", 0 couldn't connect within 250 ms, 1 refused, 2 with an error status (the first 503)"
            ),
            "{}",
            log.line()
        );
        let mut quiet = ApiLog::new(ms(750));
        quiet.answer(ms(1), &ok(404));
        assert!(quiet.line().ends_with(" couldn't connect within 250 ms"), "today's line: {}", quiet.line());
    }
}
