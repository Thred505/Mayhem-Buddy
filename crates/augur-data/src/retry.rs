//! The data tool's downloads. One build makes about 500 requests over ten minutes, so each one is
//! tried up to three times, a few seconds apart (or as long as a 429 or 503 asks, up to a minute),
//! unless the server said no (a 4xx answer) or the body was over its cap. A JSON file's body that
//! ends early is tried again too. The app tries once per
//! start, on purpose (augur-core `update`).

use augur_core::fetch::{Fetch, Timeouts};
use std::time::Duration;

/// Tries per download.
pub const TRIES: u32 = 3;
/// The wait before the second and the third try.
pub const PAUSE: Duration = Duration::from_secs(5);
/// The longest a server's Retry-After is waited for, so one file can't hold the build for long.
pub const MAX_WAIT: Duration = Duration::from_secs(60);

/// The app's limits, with ten minutes for a whole download: the string table is about 32 MiB.
/// The 30 s limit on each read still drops a server that goes quiet.
pub fn timeouts() -> Timeouts {
    Timeouts { global: Duration::from_secs(600), ..Timeouts::default() }
}

/// `inner`, tried again on errors that another try can fix.
pub struct Retry<'a> {
    inner: &'a dyn Fetch,
    pause: Duration,
    sleep: &'a dyn Fn(Duration),
}

impl<'a> Retry<'a> {
    pub fn new(inner: &'a dyn Fetch) -> Retry<'a> {
        Retry::with_pause(inner, PAUSE)
    }

    pub fn with_pause(inner: &'a dyn Fetch, pause: Duration) -> Retry<'a> {
        Retry::with_sleep(inner, pause, &std::thread::sleep)
    }

    /// `with_pause` with its own clock for the waits, for tests.
    pub fn with_sleep(inner: &'a dyn Fetch, pause: Duration, sleep: &'a dyn Fn(Duration)) -> Retry<'a> {
        Retry { inner, pause, sleep }
    }

    /// The wait before the next try: what a 429 or 503 asked for (`fetch::retry_after`), at most
    /// `MAX_WAIT`, and never less than the pause.
    fn wait_after(&self, e: &str) -> Duration {
        augur_core::fetch::retry_after(e).map_or(self.pause, |asked| asked.min(MAX_WAIT).max(self.pause))
    }

    fn tries(&self, url: &str, once: impl Fn() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        let mut n = 1;
        loop {
            match once().and_then(|body| cut_short(url, &body).map_or(Ok(body), Err)) {
                Err(e) if n < TRIES && !is_final(&e) => {
                    let wait = self.wait_after(&e);
                    println!("  {e}; trying again in {} s", wait.as_secs());
                    (self.sleep)(wait);
                    n += 1;
                }
                done => return done,
            }
        }
    }
}

impl Fetch for Retry<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.tries(url, || self.inner.get(url))
    }

    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        self.tries(url, || self.inner.get_capped(url, max))
    }
}

/// A JSON file's body that ends before its value does (a close-delimited body cut short, or an
/// empty one): an error another try can fix, naming the URL, so the Data workflow also reads it as
/// transient. Only the URL's path says a body is JSON; any other parse error is left to its reader,
/// which stops the build as a format change.
fn cut_short(url: &str, body: &[u8]) -> Option<String> {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    if !path.ends_with(".json") {
        return None;
    }
    match serde_json::from_slice::<serde::de::IgnoredAny>(body) {
        Err(e) if e.is_eof() => Some(format!("{url}: the body ends early ({e})")),
        _ => None,
    }
}

/// The server said no (a 4xx answer other than 408 or 429, which ask to come back later), or the
/// body was over its cap: another try won't change it.
pub fn is_final(e: &str) -> bool {
    let status = e.rsplit_once("http status: ").and_then(|(_, n)| n.get(..3)?.parse::<u16>().ok());
    matches!(status, Some(s) if (400..500).contains(&s) && s != 408 && s != 429)
        || e.contains("larger than request limit")
        || e.contains("-byte cap")
}

/// The server has no such file.
pub fn is_not_found(e: &str) -> bool {
    e.ends_with("http status: 404")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// Fails `fails` times with `error`, then serves "ok".
    struct Flaky {
        fails: Cell<u32>,
        asked: Cell<u32>,
        error: &'static str,
    }

    impl Flaky {
        fn new(fails: u32, error: &'static str) -> Flaky {
            Flaky { fails: Cell::new(fails), asked: Cell::new(0), error }
        }
    }

    impl Fetch for Flaky {
        fn get(&self, _url: &str) -> Result<Vec<u8>, String> {
            self.asked.set(self.asked.get() + 1);
            if self.fails.get() > 0 {
                self.fails.set(self.fails.get() - 1);
                return Err(self.error.to_string());
            }
            Ok(b"ok".to_vec())
        }
    }

    #[test]
    fn two_failures_then_the_body_on_the_third_try() {
        let net = Flaky::new(2, "u: io: connection reset");
        let got = Retry::with_pause(&net, Duration::ZERO).get_capped("u", 10).unwrap();
        assert_eq!((got, net.asked.get()), (b"ok".to_vec(), 3));
    }

    #[test]
    fn three_failures_give_the_last_error() {
        let net = Flaky::new(3, "u: timeout: global");
        let err = Retry::with_pause(&net, Duration::ZERO).get("u").unwrap_err();
        assert_eq!((err.as_str(), net.asked.get()), ("u: timeout: global", TRIES));
    }

    #[test]
    fn a_4xx_answer_or_a_body_over_its_cap_is_not_tried_again() {
        for error in [
            "u: http status: 404",
            "u: http status: 403",
            "u: the response body is larger than request limit: 10",
            "u: 11 bytes, over the 10-byte cap",
        ] {
            let net = Flaky::new(1, error);
            assert_eq!(Retry::with_pause(&net, Duration::ZERO).get("u").unwrap_err(), error);
            assert_eq!(net.asked.get(), 1, "{error}");
        }
        for later in ["u: http status: 503", "u: http status: 429", "u: http status: 408"] {
            let server = Flaky::new(1, later);
            assert!(Retry::with_pause(&server, Duration::ZERO).get("u").is_ok(), "{later} is tried again");
        }
    }

    #[test]
    fn the_texts_it_reads_are_ureqs_own() {
        assert_eq!(ureq::Error::StatusCode(404).to_string(), "http status: 404");
        assert!(is_not_found(&format!("u: {}", ureq::Error::StatusCode(404))));
        assert!(!is_not_found("u: http status: 403"));
        assert!(is_final(&format!("u: {}", ureq::Error::BodyExceedsLimit(10))));
        assert!(!is_final(&format!("u: {}", ureq::Error::HostNotFound)));
        let kept = augur_core::fetch::status_error("u", 429, Some("9"));
        assert_eq!(augur_core::fetch::retry_after(&kept), Some(Duration::from_secs(9)));
    }

    #[test]
    fn a_429_or_503_waits_what_the_server_asked_up_to_a_minute_and_never_less_than_the_pause() {
        for (error, waited) in [
            ("u: http status: 429 (retry after 30 s)", 30),
            ("u: http status: 503 (retry after 600 s)", 60),
            ("u: http status: 503 (retry after 1 s)", 5),
            ("u: http status: 503", 5),
            ("u: io: connection reset", 5),
        ] {
            let waits = RefCell::new(Vec::new());
            let sleep = |d: Duration| waits.borrow_mut().push(d);
            let net = Flaky::new(1, error);
            assert!(Retry::with_sleep(&net, PAUSE, &sleep).get("u").is_ok(), "{error}");
            assert_eq!(*waits.borrow(), [Duration::from_secs(waited)], "{error}");
        }
    }

    #[test]
    fn a_final_status_is_read_from_its_three_digits() {
        assert!(is_final("u: http status: 404"));
        assert!(is_final("u: http status: 404 (retry after 3 s)"));
        assert!(!is_final("u: http status: 429 (retry after 30 s)"));
        assert!(!is_final("u: http status: 503 (retry after 30 s)"));
    }

    /// Serves `bodies` in turn.
    struct Bodies(RefCell<Vec<&'static str>>, Cell<u32>);

    impl Fetch for Bodies {
        fn get(&self, _url: &str) -> Result<Vec<u8>, String> {
            self.1.set(self.1.get() + 1);
            Ok(self.0.borrow_mut().remove(0).as_bytes().to_vec())
        }
    }

    #[test]
    fn a_json_body_cut_short_is_tried_again_and_its_last_error_names_the_url() {
        let u = "https://x.org/a/b.json?raw=1";
        let quiet = |_: Duration| {};
        let net = Bodies(RefCell::new(vec![r#"{"a": [1, 2"#, "", r#"{"a": [1, 2]}"#]), Cell::new(0));
        assert_eq!(Retry::with_sleep(&net, PAUSE, &quiet).get(u).unwrap(), br#"{"a": [1, 2]}"#);
        assert_eq!(net.1.get(), 3);
        let net = Bodies(RefCell::new(vec![r#"{"a""#; 3]), Cell::new(0));
        let err = Retry::with_sleep(&net, PAUSE, &quiet).get_capped(u, 100).unwrap_err();
        assert!(err.starts_with(&format!("{u}: the body ends early (")), "{err}");
        assert!(!is_final(&err));
    }

    #[test]
    fn only_a_json_files_end_is_checked_and_other_parse_errors_pass_as_they_came() {
        let quiet = |_: Duration| {};
        for (u, body) in [
            ("https://x.org/a.json", "<html>not json</html>"), // a format change: its reader says so
            ("https://x.org/a.json", r#"{"a": 1} trailing"#),
            ("https://x.org/refs?service=git-upload-pack", "001e# service"),
            ("https://x.org/i.png", ""), // empty, but not JSON: its reader says what it is
        ] {
            let net = Bodies(RefCell::new(vec![body]), Cell::new(0));
            assert_eq!(Retry::with_sleep(&net, PAUSE, &quiet).get(u).unwrap(), body.as_bytes(), "{u}");
            assert_eq!(net.1.get(), 1, "{u}");
        }
    }

    #[test]
    fn a_whole_download_may_take_ten_minutes_and_a_read_still_thirty_seconds() {
        let t = timeouts();
        assert_eq!((t.global, t.per_read), (Duration::from_secs(600), Duration::from_secs(30)));
    }
}
