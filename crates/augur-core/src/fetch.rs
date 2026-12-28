//! Downloads sit behind a trait, so tests can stand in for the network.
//! Every download asks for gzip; a cap counts the unpacked bytes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub trait Fetch {
    /// The response body, or an error naming the URL. Non-2xx responses are errors.
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;

    /// The same, refusing a body over `max` bytes. `Http` stops reading at the cap; this default
    /// reads the body and then refuses it, which is all a stand-in for the network needs.
    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let body = self.get(url)?;
        if body.len() as u64 > max {
            return Err(format!("{url}: {} bytes, over the {max}-byte cap", body.len()));
        }
        Ok(body)
    }

    /// `get_capped`, given up after `within` however the server paces it. A stand-in for the network
    /// keeps no time, so the default is `get_capped`.
    fn get_capped_within(&self, url: &str, max: u64, _within: Duration) -> Result<Vec<u8>, String> {
        self.get_capped(url, max)
    }
}

/// Bodies above this are refused by `Http::get`, for a download that has no cap of its own.
const MAX_BODY: u64 = 64 * 1024 * 1024;

/// How long each stage of a download may take before it gives up.
#[derive(Clone, Copy, Debug)]
pub struct Timeouts {
    pub resolve: Duration,
    pub connect: Duration,
    /// Each wait for more bytes, so a server that goes quiet is dropped, however big the file.
    pub per_read: Duration,
    /// The whole download.
    pub global: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            resolve: Duration::from_secs(10),
            connect: Duration::from_secs(10),
            per_read: Duration::from_secs(30),
            global: Duration::from_secs(120),
        }
    }
}

pub struct Http {
    agent: ureq::Agent,
    /// `Timeouts.global`: no request is given longer.
    global: Duration,
}

impl Http {
    pub fn new() -> Http {
        Http::with_timeouts(Timeouts::default())
    }

    pub fn with_timeouts(timeouts: Timeouts) -> Http {
        Http::build(timeouts, true)
    }

    /// Plain HTTP, so a test can talk to a loopback socket. Never used outside tests.
    #[cfg(test)]
    fn unencrypted_for_tests(timeouts: Timeouts) -> Http {
        Http::build(timeouts, false)
    }

    fn build(timeouts: Timeouts, https_only: bool) -> Http {
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .timeout_resolve(Some(timeouts.resolve))
            .timeout_connect(Some(timeouts.connect))
            .timeout_per_read(Some(timeouts.per_read))
            .timeout_global(Some(timeouts.global))
            .user_agent(concat!("Augur/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Http { agent, global: timeouts.global }
    }
}

impl Default for Http {
    fn default() -> Self {
        Http::new()
    }
}

impl Fetch for Http {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.get_capped(url, MAX_BODY)
    }

    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        self.get_capped_within(url, max, self.global)
    }

    fn get_capped_within(&self, url: &str, max: u64, within: Duration) -> Result<Vec<u8>, String> {
        // The status is read here, not by ureq, so a 429's or 503's Retry-After isn't lost with the answer.
        let call = (self.agent.get(url).config())
            .timeout_global(Some(within.min(self.global)))
            .http_status_as_error(false)
            .build()
            .call();
        let mut res = call.map_err(|e| format!("{url}: {e}"))?;
        let status = res.status();
        if status.is_client_error() || status.is_server_error() {
            let wait = res.headers().get("retry-after").and_then(|v| v.to_str().ok());
            return Err(status_error(url, status.as_u16(), wait));
        }
        res.body_mut().with_config().limit(max).read_to_vec().map_err(|e| format!("{url}: {e}"))
    }
}

/// How near the limit a failed request counts as cut by it: a wait timer can end a tick early.
const CUT_MARGIN: Duration = Duration::from_millis(100);

/// A `Fetch` with one time limit for all its requests: one asked for at or after `until` fails at
/// once, and one under way is given up at `until`. `now` is its clock.
pub struct Deadline<'a> {
    fetch: &'a (dyn Fetch + Sync),
    until: Instant,
    now: &'a (dyn Fn() -> Instant + Sync),
    /// The limit refused or cut a request.
    ran_out: AtomicBool,
}

impl<'a> Deadline<'a> {
    pub fn new(
        fetch: &'a (dyn Fetch + Sync),
        until: Instant,
        now: &'a (dyn Fn() -> Instant + Sync),
    ) -> Deadline<'a> {
        Deadline { fetch, until, now, ran_out: AtomicBool::new(false) }
    }

    /// Whether the limit refused or cut a request, so something didn't arrive because of it. All
    /// arriving just before the limit is not running out.
    pub fn ran_out(&self) -> bool {
        self.ran_out.load(Ordering::Relaxed)
    }
}

impl Fetch for Deadline<'_> {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.get_capped(url, MAX_BODY)
    }

    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let left = self.until.saturating_duration_since((self.now)());
        if left.is_zero() {
            self.ran_out.store(true, Ordering::Relaxed);
            return Err(format!("{url}: not asked, past the time limit"));
        }
        // ureq starts its own clock after `left` is read, so a request it gives up on ends at
        // `until`, or up to a timer's tick before it on the clock read here.
        self.fetch.get_capped_within(url, max, left).map_err(|e| {
            // One that failed at the limit was cut by it (the transport's own words say "timeout").
            if (self.now)() + CUT_MARGIN >= self.until {
                self.ran_out.store(true, Ordering::Relaxed);
                format!("{e} (past the time limit)")
            } else {
                e
            }
        })
    }
}

/// A 4xx or 5xx answer in ureq's own words ("<url>: http status: 503"), and for a 429 or a 503 the wait the
/// server asked for in whole seconds, when it gave one: "<url>: http status: 429 (retry after 30 s)". A date
/// isn't read.
pub fn status_error(url: &str, code: u16, retry_after: Option<&str>) -> String {
    let status = ureq::Error::StatusCode(code);
    let wait = matches!(code, 429 | 503).then(|| retry_after?.trim().parse::<u64>().ok()).flatten();
    match wait {
        Some(s) => format!("{url}: {status} (retry after {s} s)"),
        None => format!("{url}: {status}"),
    }
}

/// The wait `status_error` kept in an error text.
pub fn retry_after(error: &str) -> Option<Duration> {
    let (_, tail) = error.rsplit_once(" (retry after ")?;
    tail.strip_suffix(" s)")?.parse().ok().map(Duration::from_secs)
}

pub fn text(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|e| format!("not UTF-8: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::FakeFetch;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Mutex, mpsc};
    use std::time::Instant;

    /// Only `get` is written, so `get_capped` is the trait's own.
    struct Plain(Vec<u8>);

    impl Fetch for Plain {
        fn get(&self, _url: &str) -> Result<Vec<u8>, String> {
            Ok(self.0.clone())
        }
    }

    #[test]
    fn get_capped_refuses_a_body_over_the_cap() {
        let err = Plain(vec![0; 11]).get_capped("u", 10).unwrap_err();
        assert_eq!(err, "u: 11 bytes, over the 10-byte cap");
        assert_eq!(Plain(vec![0; 10]).get_capped("u", 10).unwrap().len(), 10);
        let fake = FakeFetch::new().with("u", "12345678901");
        assert!(fake.get_capped("u", 10).unwrap_err().contains("over the 10-byte cap"));
        assert_eq!(fake.get_capped("u", 11).unwrap().len(), 11);
    }

    /// A loopback server that answers two requests with `body` and closes. Returns its URL.
    fn serve(body: Vec<u8>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let _ = s.read(&mut buf);
                let head =
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
        });
        (url, handle)
    }

    /// A loopback server that answers one request with `head` (a status line and headers, no body).
    fn answer(head: &'static str) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = s.read(&mut buf);
            let _ = s.write_all(head.as_bytes());
        });
        (url, handle)
    }

    #[test]
    fn an_error_status_reads_in_ureqs_words_and_a_429_or_503_keeps_its_wait() {
        let http = Http::unencrypted_for_tests(Timeouts::default());
        for (head, tail) in [
            ("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", "http status: 404"),
            (
                "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "http status: 503",
            ),
            (
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 30\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "http status: 429 (retry after 30 s)",
            ),
            (
                "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 7\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "http status: 503 (retry after 7 s)",
            ),
            // Only a 429 or a 503 asks to come back later, and a date isn't read.
            (
                "HTTP/1.1 500 Internal Server Error\r\nRetry-After: 30\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                "http status: 500",
            ),
            (
                "HTTP/1.1 429 Too Many Requests\r\nRetry-After: Wed, 21 Oct 2026 07:28:00 GMT\r\nContent-Length: 0\r\n\
                 Connection: close\r\n\r\n",
                "http status: 429",
            ),
        ] {
            let (url, server) = answer(head);
            assert_eq!(http.get(&url).unwrap_err(), format!("{url}: {tail}"));
            server.join().unwrap();
        }
    }

    #[test]
    fn the_wait_reads_back_from_the_error_text() {
        assert_eq!(retry_after(&status_error("u", 429, Some(" 30 "))), Some(Duration::from_secs(30)));
        assert_eq!(retry_after(&status_error("u", 503, Some("0"))), Some(Duration::ZERO));
        assert_eq!(retry_after(&status_error("u", 503, None)), None);
        assert_eq!(retry_after(&status_error("u", 404, Some("30"))), None);
        assert_eq!(retry_after("u: timeout: global"), None);
        assert_eq!(status_error("u", 404, None), format!("u: {}", ureq::Error::StatusCode(404)));
    }

    #[test]
    fn http_never_reads_past_the_cap() {
        let (url, server) = serve(vec![b'x'; 2000]);
        let http = Http::unencrypted_for_tests(Timeouts::default());
        let err = http.get_capped(&url, 1000).unwrap_err();
        assert!(err.starts_with(&url), "{err}");
        assert_eq!(http.get_capped(&url, 2000).unwrap().len(), 2000);
        server.join().unwrap();
    }

    #[test]
    fn a_request_given_a_time_gives_up_at_it_however_the_server_paces_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let (done, finished) = mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let _ = stream.read(&mut buf);
            // A head promising 100 bytes, one byte, then nothing until the test is done.
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\nConnection: close\r\n\r\nx");
            let _ = finished.recv();
        });
        // A read may wait 5 s, so only the time given can end it sooner.
        let timeouts = Timeouts { per_read: Duration::from_secs(5), ..Timeouts::default() };
        let http = Http::unencrypted_for_tests(timeouts);
        let began = Instant::now();
        let err = http.get_capped_within(&url, 1000, Duration::from_millis(300)).unwrap_err();
        let took = began.elapsed();
        done.send(()).unwrap();
        server.join().unwrap();
        assert!(err.starts_with(&url), "{err}");
        assert!(took < Duration::from_secs(3), "gave up after {took:?}");
    }

    #[test]
    fn a_deadline_passes_the_time_left_and_refuses_once_it_is_over() {
        /// Records the time each request was given.
        struct Timed(Mutex<Vec<Duration>>);
        impl Fetch for Timed {
            fn get(&self, _url: &str) -> Result<Vec<u8>, String> {
                Ok(b"ok".to_vec())
            }
            fn get_capped_within(&self, url: &str, max: u64, within: Duration) -> Result<Vec<u8>, String> {
                self.0.lock().unwrap().push(within);
                self.get_capped(url, max)
            }
        }
        let inner = Timed(Mutex::new(Vec::new()));
        let t0 = Instant::now();
        let clock = Mutex::new(t0);
        let now = || *clock.lock().unwrap();
        let deadline = Deadline::new(&inner, t0 + Duration::from_secs(60), &now);
        assert_eq!(deadline.get_capped("u", 10).unwrap(), b"ok");
        *clock.lock().unwrap() = t0 + Duration::from_secs(45);
        assert_eq!(deadline.get_capped("u", 10).unwrap(), b"ok");
        assert!(!deadline.ran_out());
        *clock.lock().unwrap() = t0 + Duration::from_secs(60);
        let err = deadline.get_capped("v", 10).unwrap_err();
        assert_eq!(err, "v: not asked, past the time limit");
        assert!(deadline.ran_out());
        assert_eq!(*inner.0.lock().unwrap(), [Duration::from_secs(60), Duration::from_secs(15)]);
    }

    #[test]
    fn a_request_the_limit_cut_says_so_and_one_that_failed_before_it_doesnt() {
        /// Fails every request, with the clock at `ends_at` when it does.
        struct Failing<'a> {
            clock: &'a Mutex<Instant>,
            ends_at: Instant,
            error: &'static str,
        }
        impl Fetch for Failing<'_> {
            fn get(&self, url: &str) -> Result<Vec<u8>, String> {
                *self.clock.lock().unwrap() = self.ends_at;
                Err(format!("{url}: {}", self.error))
            }
        }
        let t0 = Instant::now();
        let until = t0 + Duration::from_secs(60);
        let clock = Mutex::new(t0);
        let now = || *clock.lock().unwrap();
        let early = Failing { clock: &clock, ends_at: t0 + Duration::from_secs(5), error: "404" };
        let deadline = Deadline::new(&early, until, &now);
        assert_eq!(deadline.get_capped("u", 10).unwrap_err(), "u: 404");
        assert!(!deadline.ran_out());
        *clock.lock().unwrap() = t0;
        let cut = Failing { clock: &clock, ends_at: until, error: "timeout: global" };
        let deadline = Deadline::new(&cut, until, &now);
        assert_eq!(deadline.get_capped("u", 10).unwrap_err(), "u: timeout: global (past the time limit)");
        assert!(deadline.ran_out());
        // A wait timer can end a tick before the clock reaches the limit: that's the limit too.
        *clock.lock().unwrap() = t0;
        let early_tick =
            Failing { clock: &clock, ends_at: until - Duration::from_millis(10), error: "timeout: global" };
        let deadline = Deadline::new(&early_tick, until, &now);
        assert_eq!(deadline.get_capped("u", 10).unwrap_err(), "u: timeout: global (past the time limit)");
        assert!(deadline.ran_out());
    }

    /// 2000 'x' bytes, gzip-encoded (Python's `gzip.compress(b"x" * 2000, mtime=0)`).
    const GZIP_2000_X: [u8; 35] = [
        31, 139, 8, 0, 0, 0, 0, 0, 2, 3, 171, 168, 24, 5, 163, 96, 20, 140, 130, 81, 48, 10, 70, 193, 80, 7,
        0, 122, 101, 8, 41, 208, 7, 0, 0,
    ];

    /// A loopback server that answers two requests with `body` marked gzip-encoded, and returns
    /// each request's head, lowercased.
    fn serve_gzip(body: Vec<u8>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut heads = Vec::new();
            for _ in 0..2 {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = [0u8; 2048];
                let n = s.read(&mut buf).unwrap_or(0);
                heads.push(String::from_utf8_lossy(&buf[..n]).to_lowercase());
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
            }
            heads
        });
        (url, handle)
    }

    #[test]
    fn a_body_is_asked_for_gzipped_and_capped_on_its_unpacked_size() {
        let (url, server) = serve_gzip(GZIP_2000_X.to_vec());
        let http = Http::unencrypted_for_tests(Timeouts::default());
        assert_eq!(http.get_capped(&url, 2000).unwrap(), vec![b'x'; 2000]);
        let err = http.get_capped(&url, 1000).unwrap_err();
        assert!(err.starts_with(&url) && err.contains("larger than request limit"), "{err}");
        let heads = server.join().unwrap();
        assert!(heads.iter().all(|h| h.contains("accept-encoding: gzip")), "{heads:?}");
    }

    #[test]
    fn a_stalled_server_gives_up_within_the_read_timeout() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", listener.local_addr().unwrap());
        let (done, finished) = mpsc::channel::<()>();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let _ = finished.recv(); // holds the connection open, never answers
            drop(stream);
        });
        let timeouts = Timeouts { per_read: Duration::from_secs(1), ..Timeouts::default() };
        let http = Http::unencrypted_for_tests(timeouts);
        let start = Instant::now();
        assert!(http.get_capped(&url, 1000).is_err());
        assert!(start.elapsed() < Duration::from_secs(5), "took {:?}", start.elapsed());
        done.send(()).unwrap();
        server.join().unwrap();
    }

    #[test]
    fn the_default_timeouts_are_the_documented_ones() {
        let t = Timeouts::default();
        assert_eq!(
            (t.resolve.as_secs(), t.connect.as_secs(), t.per_read.as_secs(), t.global.as_secs()),
            (10, 10, 30, 120)
        );
    }
}
