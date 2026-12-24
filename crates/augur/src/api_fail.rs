//! Why the League client's or the Live Client's answers stopped being usable: the kind of each failed
//! read, and one run of them per API, said once it has lasted, once for each new kind in it, and once
//! when the API answers again. The words are a status, Augur's own, or an error as `localapi` made it
//! (port and path, never the password); never an answer's body.

use augur_core::localapi::{NO_CONNECT, REFUSED, Response, TIMED_OUT, TLS};
use augur_core::riot::{LiveProblem, live_problem};
use std::fmt::{self, Write as _};
use std::time::{Duration, Instant};

/// A run with real failures is said this long after its first one, with at least `SAY_READS` of them.
const SAY_AFTER: Duration = Duration::from_secs(10);
const SAY_READS: u32 = 3;
/// A run of a loading game's answers only waits this long: the loading screen can take minutes, and
/// with the client closed the watcher ends the game at its 150th miss (about 298 s).
const LOADING_SAY_AFTER: Duration = Duration::from_secs(240);
/// Lines about one API between two game starts.
const LINES_A_GAME: u32 = 10;

/// What went wrong with one read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An answer with a status the read doesn't take.
    Status(u16),
    /// Nothing listens on the port.
    Refused,
    /// The connect ran out its share of the deadline (Windows retries a refused one past it).
    NoConnect,
    /// The request ran out its deadline.
    Timeout,
    /// The TLS handshake failed: a certificate not from Riot's root, or a bad signature.
    Tls,
    /// A 200 whose body Augur can't read.
    Shape,
    /// Any other error.
    Other,
}

impl Kind {
    fn bit(self) -> u8 {
        match self {
            Kind::Status(_) => 1,
            Kind::Refused => 2,
            Kind::NoConnect => 4,
            Kind::Timeout => 8,
            Kind::Tls => 16,
            Kind::Shape => 32,
            Kind::Other => 64,
        }
    }
}

/// The words a failure is said in; a Live answer's are found only when they're said.
#[derive(Clone, Copy, Debug)]
pub enum Words<'a> {
    Error(&'a str),
    Status(u16),
    NotJson,
    Live(&'a str),
}

const NOT_JSON: &str = "an answer that isn't JSON";

impl fmt::Display for Words<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Words::Error(e) => f.write_str(e),
            Words::Status(code) => write!(f, "error status {code}"),
            Words::NotJson => f.write_str(NOT_JSON),
            Words::Live(text) => f.write_str(match live_problem(text) {
                LiveProblem::NotJson => NOT_JSON,
                LiveProblem::ErrorObject => "an error object",
                LiveProblem::NoActivePlayer => "an answer without activePlayer",
                LiveProblem::NoLevel => "an answer without activePlayer.level",
            }),
        }
    }
}

/// One failed read: its kind, whether a loading game answers so, and its words.
#[derive(Clone, Copy, Debug)]
pub struct Failure<'a> {
    pub kind: Kind,
    pub loading: bool,
    pub words: Words<'a>,
}

fn error_failure(e: &str) -> Failure<'_> {
    let kind = if e.ends_with(REFUSED) {
        Kind::Refused
    } else if e.contains(TLS) {
        Kind::Tls
    } else if e.contains(NO_CONNECT) {
        Kind::NoConnect
    } else if e.contains(TIMED_OUT) {
        Kind::Timeout
    } else {
        Kind::Other
    };
    Failure { kind, loading: false, words: Words::Error(e) }
}

/// A gameflow session read that gave no session: an error, a status but 200 or 404, or a body that
/// isn't JSON.
pub fn session_failure(answer: &Result<Response, String>) -> Failure<'_> {
    match answer {
        Err(e) => error_failure(e),
        Ok(r) if r.status != 200 => {
            Failure { kind: Kind::Status(r.status), loading: false, words: Words::Status(r.status) }
        }
        Ok(_) => Failure { kind: Kind::Shape, loading: false, words: Words::NotJson },
    }
}

/// A Live Client read that gave no answer `parse_live` takes; `text` is a 200's body. A loading game
/// answers with a refused connect, one that runs out its share, a 404 or an error object.
pub fn live_failure<'a>(answer: &'a Result<Response, String>, text: Option<&'a str>) -> Failure<'a> {
    match answer {
        Err(e) => {
            let f = error_failure(e);
            Failure { loading: matches!(f.kind, Kind::Refused | Kind::NoConnect), ..f }
        }
        Ok(r) if r.status != 200 => {
            Failure { kind: Kind::Status(r.status), loading: r.status == 404, words: Words::Status(r.status) }
        }
        Ok(_) => {
            let text = text.unwrap_or("");
            Failure { kind: Kind::Shape, loading: text.contains("\"errorCode\""), words: Words::Live(text) }
        }
    }
}

/// One API's run of failed reads.
#[derive(Debug, Default)]
pub struct ApiFail {
    api: &'static str,
    /// When the run began, and when its first real failure (one a loading game doesn't give) came.
    since: Option<Instant>,
    real_since: Option<Instant>,
    /// The run's failed reads, and its real ones.
    reads: u32,
    real_reads: u32,
    /// The words and kind (`Kind::bit`) it's said with: its first real failure's, or its first one's.
    first: String,
    first_kind: u8,
    /// The kinds said in this run; 0 while it isn't said.
    said: u8,
    /// The API gave a good answer since the game started.
    answered: bool,
    /// Lines said between two game starts.
    lines: u32,
}

impl ApiFail {
    pub fn new(api: &'static str) -> ApiFail {
        ApiFail { api, ..ApiFail::default() }
    }

    /// A read that gave a usable answer: the line that says a said run ended.
    pub fn good(&mut self, now: Instant) -> Option<String> {
        self.answered = true;
        let since = self.since?;
        let (reads, said) = (self.reads, self.said);
        self.reset();
        if said == 0 {
            return None;
        }
        let secs = now.saturating_duration_since(since).as_secs();
        self.line(format!("{}: answering again after {secs} s ({reads} reads without one)", self.api))
    }

    /// A failed read: the line to say, when this read makes the run due or brings a kind not said in
    /// it yet.
    pub fn failed(&mut self, f: Failure<'_>, now: Instant) -> Option<String> {
        let real = !f.loading || self.answered;
        let since = *self.since.get_or_insert(now);
        self.reads = self.reads.saturating_add(1);
        if self.reads == 1 || (real && self.real_since.is_none()) {
            self.first = f.words.to_string();
            self.first_kind = f.kind.bit();
        }
        if real {
            self.real_since.get_or_insert(now);
            self.real_reads = self.real_reads.saturating_add(1);
        }
        // Real failures say the run 10 s after the first; a loading game's answers (with one stray
        // real read among them, say) only after 4 min.
        let real_due = self
            .real_since
            .is_some_and(|at| self.real_reads >= SAY_READS && now.saturating_duration_since(at) >= SAY_AFTER);
        let loading_due =
            self.reads >= SAY_READS && now.saturating_duration_since(since) >= LOADING_SAY_AFTER;
        // A run held back by the game's ten lines stays unsaid, so the next game opens it.
        if !(real_due || loading_due) || self.lines >= LINES_A_GAME {
            return None;
        }
        let bit = f.kind.bit();
        if self.said == 0 {
            self.said = self.first_kind | bit;
            let secs = now.saturating_duration_since(since).as_secs();
            let mut line = format!(
                "{}: couldn't read an answer for {secs} s ({} reads): {}",
                self.api, self.reads, self.first
            );
            if bit != self.first_kind {
                let _ = write!(line, "; now {}", f.words);
            }
            return self.line(line);
        }
        if self.said & bit != 0 {
            return None;
        }
        self.said |= bit;
        self.line(format!("{}: still no answer Augur can read: {}", self.api, f.words))
    }

    /// Drop the run without a line: the client closed or restarted, or a new game's Live Client.
    pub fn reset(&mut self) {
        (self.since, self.real_since, self.reads, self.real_reads) = (None, None, 0, 0);
        (self.first_kind, self.said) = (0, 0);
        self.first.clear();
    }

    /// A new game: its lines count again, and the API hasn't answered it yet.
    pub fn new_game(&mut self) {
        (self.lines, self.answered) = (0, false);
    }

    fn line(&mut self, line: String) -> Option<String> {
        if self.lines >= LINES_A_GAME {
            return None;
        }
        self.lines += 1;
        if self.lines == LINES_A_GAME {
            return Some(format!("{line}; no more lines about it until the next game"));
        }
        Some(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use augur_core::localapi::{REFUSED, Response, TLS};
    use std::time::{Duration, Instant};

    fn ok(status: u16, body: &str) -> Result<Response, String> {
        Ok(Response { status, body: body.as_bytes().to_vec() })
    }
    fn err(words: &str) -> Result<Response, String> {
        Err(format!("127.0.0.1:2999/liveclientdata/allgamedata: {words}"))
    }
    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }
    const AT: &str = "127.0.0.1:2999/liveclientdata/allgamedata: ";

    #[test]
    fn a_failed_read_is_sorted_into_its_kind_and_said_in_augur_s_words() {
        let kind = |a: &Result<Response, String>| session_failure(a).kind;
        assert_eq!(kind(&ok(503, "")), Kind::Status(503));
        assert_eq!(kind(&ok(200, "<html>")), Kind::Shape);
        assert_eq!(kind(&err(REFUSED)), Kind::Refused);
        let tls = format!("{TLS}unexpected error: the server's certificate isn't signed by Riot's root");
        assert_eq!(kind(&err(&tls)), Kind::Tls);
        assert_eq!(kind(&err("timed out after 750 ms")), Kind::Timeout);
        assert_eq!(kind(&err("couldn't connect within 250 ms")), Kind::NoConnect);
        assert_eq!(kind(&err("an existing connection was forcibly closed")), Kind::Other);
        assert!(!session_failure(&err(REFUSED)).loading, "the client has no loading screen");
        assert!(!session_failure(&err("couldn't connect within 250 ms")).loading);
        assert_eq!(session_failure(&ok(503, "secret body")).words.to_string(), "error status 503");
        assert_eq!(session_failure(&ok(200, "<html>")).words.to_string(), "an answer that isn't JSON");
        assert_eq!(session_failure(&err(REFUSED)).words.to_string(), format!("{AT}{REFUSED}"));
        // The Live Client: what a loading game answers, and the real failures.
        let live = |a: &Result<Response, String>, text: Option<&str>| {
            let f = live_failure(a, text);
            (f.kind, f.loading, f.words.to_string())
        };
        assert_eq!(live(&err(REFUSED), None), (Kind::Refused, true, format!("{AT}{REFUSED}")));
        assert!(
            live(&err("couldn't connect within 250 ms"), None).1,
            "Windows: a closed port runs out the share"
        );
        assert!(!live(&err("timed out after 750 ms"), None).1);
        assert!(!live(&err(&tls), None).1);
        assert_eq!(live(&ok(404, "{}"), None), (Kind::Status(404), true, "error status 404".into()));
        assert_eq!(live(&ok(503, ""), None), (Kind::Status(503), false, "error status 503".into()));
        let loading = r#"{"errorCode":"RESOURCE_NOT_FOUND","httpStatus":404}"#;
        assert_eq!(live(&ok(200, loading), Some(loading)), (Kind::Shape, true, "an error object".into()));
        assert_eq!(
            live(&ok(200, "{}"), Some("{}")),
            (Kind::Shape, false, "an answer without activePlayer".into())
        );
        let no_level = r#"{"activePlayer":{"level":"7","riotId":"Me#1"}}"#;
        assert_eq!(
            live(&ok(200, no_level), Some(no_level)),
            (Kind::Shape, false, "an answer without activePlayer.level".into()),
            "never the body"
        );
        assert_eq!(live(&ok(200, "x"), Some("x")), (Kind::Shape, false, "an answer that isn't JSON".into()));
    }

    #[test]
    fn a_run_of_failures_is_said_after_ten_seconds_once_per_kind_and_its_end_once() {
        let t0 = Instant::now();
        let mut f = ApiFail::new("League client");
        let fail =
            |f: &mut ApiFail, a: &Result<Response, String>, ms| f.failed(session_failure(a), at(t0, ms));
        assert_eq!(f.good(t0), None, "no run: nothing");
        let (refused, status, tls) = (err(REFUSED), ok(503, ""), err(&format!("{TLS}bad")));
        for ms in (0..10_000).step_by(2_000) {
            assert_eq!(fail(&mut f, &refused, ms), None, "{ms} ms: under 10 s");
        }
        assert_eq!(
            fail(&mut f, &refused, 10_000).as_deref(),
            Some(&*format!("League client: couldn't read an answer for 10 s (6 reads): {AT}{REFUSED}"))
        );
        assert_eq!(fail(&mut f, &refused, 12_000), None, "that kind is said");
        assert_eq!(
            fail(&mut f, &status, 14_000).as_deref(),
            Some("League client: still no answer Augur can read: error status 503")
        );
        assert_eq!(fail(&mut f, &status, 16_000), None);
        assert_eq!(
            f.good(at(t0, 18_000)).as_deref(),
            Some("League client: answering again after 18 s (9 reads without one)")
        );
        assert_eq!(f.good(at(t0, 20_000)), None, "once");
        // The read that makes a run due is another kind: the first kind's words, then that one's.
        for ms in (30_000..40_000).step_by(2_000) {
            assert_eq!(fail(&mut f, &refused, ms), None);
        }
        assert_eq!(
            fail(&mut f, &status, 40_000).as_deref(),
            Some(&*format!(
                "League client: couldn't read an answer for 10 s (6 reads): {AT}{REFUSED}; now error status 503"
            ))
        );
        assert_eq!(fail(&mut f, &refused, 42_000), None);
        assert_eq!(fail(&mut f, &status, 44_000), None, "both are said");
        assert_eq!(
            fail(&mut f, &tls, 46_000).as_deref(),
            Some(&*format!("League client: still no answer Augur can read: {AT}{TLS}bad"))
        );
        assert!(f.good(at(t0, 48_000)).is_some());
        // A run under 10 s, then its end: nothing.
        for ms in (50_000..58_000).step_by(2_000) {
            assert_eq!(fail(&mut f, &refused, ms), None);
        }
        assert_eq!(f.good(at(t0, 58_000)), None, "an unsaid run's end says nothing");
        // 15 s but 2 reads; then 3.
        assert_eq!(fail(&mut f, &refused, 60_000), None);
        assert_eq!(fail(&mut f, &refused, 75_000), None, "15 s but 2 reads");
        assert!(fail(&mut f, &refused, 77_000).is_some(), "3 reads");
        // Dropped (the client closed or restarted): its end says nothing, and the next run is said 10 s
        // after its own start.
        f.reset();
        assert_eq!(f.good(at(t0, 80_000)), None);
        for ms in (90_000..100_000).step_by(2_000) {
            assert_eq!(fail(&mut f, &refused, ms), None, "{ms}: a fresh run");
        }
        assert!(fail(&mut f, &refused, 100_000).is_some());
    }

    #[test]
    fn a_loading_screen_waits_four_minutes_and_a_real_failure_in_it_ten_seconds() {
        let t0 = Instant::now();
        let (refused, no_connect) = (err(REFUSED), err("couldn't connect within 250 ms"));
        let mut f = ApiFail::new("Live Client");
        let mut said = Vec::new();
        for ms in (0..=240_000).step_by(2_000) {
            let read = if ms % 4_000 == 0 { &no_connect } else { &refused };
            said.extend(f.failed(live_failure(read, None), at(t0, ms)).map(|l| (ms, l)));
        }
        assert_eq!(
            said,
            [(
                240_000,
                format!(
                    "Live Client: couldn't read an answer for 240 s (121 reads): {AT}couldn't connect within 250 ms"
                )
            )]
        );
        // A TLS failure in the loading screen is real: said 10 s after it, with its words.
        let mut f = ApiFail::new("Live Client");
        let tls = err(&format!("{TLS}bad"));
        for ms in (0..10_000).step_by(2_000) {
            assert_eq!(f.failed(live_failure(&refused, None), at(t0, ms)), None);
        }
        for ms in (10_000..20_000).step_by(2_000) {
            assert_eq!(
                f.failed(live_failure(&tls, None), at(t0, ms)),
                None,
                "{ms}: 10 s from the first real one"
            );
        }
        assert_eq!(
            f.failed(live_failure(&tls, None), at(t0, 20_000)).as_deref(),
            Some(&*format!("Live Client: couldn't read an answer for 20 s (11 reads): {AT}{TLS}bad"))
        );
        // One slow read in the loading screen isn't a run of real failures: still the 4-minute wait.
        let mut f = ApiFail::new("Live Client");
        assert_eq!(f.failed(live_failure(&err("timed out after 750 ms"), None), t0), None);
        for ms in (2_000..30_000).step_by(2_000) {
            assert_eq!(f.failed(live_failure(&refused, None), at(t0, ms)), None, "{ms}: one slow read");
        }
        // After the game's first good answer, a refused read is real.
        let mut f = ApiFail::new("Live Client");
        assert_eq!(f.good(t0), None);
        for ms in (2_000..12_000).step_by(2_000) {
            assert_eq!(f.failed(live_failure(&refused, None), at(t0, ms)), None);
        }
        assert!(
            f.failed(live_failure(&refused, None), at(t0, 12_000)).is_some(),
            "10 s after the first failure"
        );
        // A new game: not answered yet, so a loading game's answers wait again.
        f.reset();
        f.new_game();
        for ms in (20_000..60_000).step_by(2_000) {
            assert_eq!(
                f.failed(live_failure(&refused, None), at(t0, ms)),
                None,
                "{ms}: a new game's loading screen"
            );
        }
    }

    #[test]
    fn ten_lines_a_game_at_most() {
        let t0 = Instant::now();
        let mut f = ApiFail::new("League client");
        let refused = err(REFUSED);
        let mut lines = Vec::new();
        let mut ms = 0;
        for _ in 0..8 {
            for _ in 0..6 {
                lines.extend(f.failed(session_failure(&refused), at(t0, ms)));
                ms += 2_000;
            }
            lines.extend(f.good(at(t0, ms)));
            ms += 2_000;
        }
        assert_eq!(lines.len(), 10, "{lines:#?}");
        assert!(lines[9].ends_with("; no more lines about it until the next game"), "{}", lines[9]);
        f.new_game();
        for _ in 0..6 {
            lines.extend(f.failed(session_failure(&refused), at(t0, ms)));
            ms += 2_000;
        }
        assert_eq!(lines.len(), 11, "a new game says again");
    }

    #[test]
    fn a_run_past_the_cap_is_said_in_the_next_game_before_its_end() {
        let t0 = Instant::now();
        let mut f = ApiFail::new("League client");
        let refused = err(REFUSED);
        let mut ms = 0;
        for _ in 0..5 {
            for _ in 0..6 {
                f.failed(session_failure(&refused), at(t0, ms));
                ms += 2_000;
            }
            assert!(f.good(at(t0, ms)).is_some());
            ms += 2_000;
        }
        // Ten lines said: a run now is held back, and goes on past the next game's start (the League
        // client's run isn't dropped there).
        for _ in 0..6 {
            assert_eq!(f.failed(session_failure(&refused), at(t0, ms)), None);
            ms += 2_000;
        }
        f.new_game();
        let opening = f.failed(session_failure(&refused), at(t0, ms));
        assert!(
            opening.as_deref().is_some_and(|l| l.starts_with("League client: couldn't read an answer for 12 s (7 reads): ")),
            "{opening:?}"
        );
        assert!(f.good(at(t0, ms + 2_000)).is_some_and(|l| l.contains("answering again")));
    }
}
