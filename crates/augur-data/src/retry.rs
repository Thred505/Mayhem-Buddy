//! The data tool's downloads. One build makes about 500 requests over ten minutes, so each one is
//! tried up to three times, a few seconds apart, unless the server said no (a 4xx answer) or the
//! body was over its cap. The app tries once per start, on purpose (augur-core `update`).

use augur_core::fetch::{Fetch, Timeouts};
use std::time::Duration;

/// Tries per download.
pub const TRIES: u32 = 3;
/// The wait before the second and the third try.
pub const PAUSE: Duration = Duration::from_secs(5);

/// The app's limits, with ten minutes for a whole download: the string table is about 32 MiB.
/// The 30 s limit on each read still drops a server that goes quiet.
pub fn timeouts() -> Timeouts {
    Timeouts { global: Duration::from_secs(600), ..Timeouts::default() }
}

/// `inner`, tried again on errors that another try can fix.
pub struct Retry<'a> {
    inner: &'a dyn Fetch,
    pause: Duration,
}

impl<'a> Retry<'a> {
    pub fn new(inner: &'a dyn Fetch) -> Retry<'a> {
        Retry::with_pause(inner, PAUSE)
    }

    pub fn with_pause(inner: &'a dyn Fetch, pause: Duration) -> Retry<'a> {
        Retry { inner, pause }
    }

    fn tries(&self, once: impl Fn() -> Result<Vec<u8>, String>) -> Result<Vec<u8>, String> {
        let mut n = 1;
        loop {
            match once() {
                Err(e) if n < TRIES && !is_final(&e) => {
                    println!("  {e}; trying again in {} s", self.pause.as_secs());
                    std::thread::sleep(self.pause);
                    n += 1;
                }
                done => return done,
            }
        }
    }
}

impl Fetch for Retry<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.tries(|| self.inner.get(url))
    }

    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        self.tries(|| self.inner.get_capped(url, max))
    }
}

/// The server said no (a 4xx answer other than 408 or 429, which ask to come back later), or the
/// body was over its cap: another try won't change it.
pub fn is_final(e: &str) -> bool {
    let status = e.rsplit_once("http status: ").and_then(|(_, n)| n.trim().parse::<u16>().ok());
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
    use std::cell::Cell;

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
    }

    #[test]
    fn a_whole_download_may_take_ten_minutes_and_a_read_still_thirty_seconds() {
        let t = timeouts();
        assert_eq!((t.global, t.per_read), (Duration::from_secs(600), Duration::from_secs(30)));
    }
}
