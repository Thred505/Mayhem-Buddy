//! Test helpers: a fake network and throwaway folders.

use crate::fetch::Fetch;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// Serves fixed bodies by URL and records every URL asked for. Unknown URLs fail like a 404. It
/// can be shared between threads, as the startup update's two checks do.
pub struct FakeFetch {
    bodies: HashMap<String, Vec<u8>>,
    pub asked: Mutex<Vec<String>>,
    /// Every ask with the cap it carried; `get` has none.
    asks: Mutex<Vec<(String, Option<u64>)>>,
}

impl FakeFetch {
    pub fn new() -> FakeFetch {
        FakeFetch { bodies: HashMap::new(), asked: Mutex::new(Vec::new()), asks: Mutex::new(Vec::new()) }
    }

    /// The same, without `url`: asking for it fails like a 404.
    pub fn without(mut self, url: &str) -> FakeFetch {
        self.bodies.remove(url);
        self
    }

    pub fn with(mut self, url: &str, body: &str) -> FakeFetch {
        self.bodies.insert(url.to_string(), body.as_bytes().to_vec());
        self
    }

    pub fn with_bytes(mut self, url: &str, body: Vec<u8>) -> FakeFetch {
        self.bodies.insert(url.to_string(), body);
        self
    }

    pub fn was_asked(&self, url: &str) -> bool {
        self.asked.lock().unwrap().iter().any(|u| u == url)
    }

    /// Every ask in order, with the cap it was made with (`None` for a plain `get`).
    pub fn asks(&self) -> Vec<(String, Option<u64>)> {
        self.asks.lock().unwrap().clone()
    }

    /// The cap `url` was first asked with, or `None` when it wasn't asked or was asked uncapped.
    pub fn cap_for(&self, url: &str) -> Option<u64> {
        self.asks.lock().unwrap().iter().find(|(u, _)| u == url).and_then(|(_, cap)| *cap)
    }

    fn serve(&self, url: &str, cap: Option<u64>) -> Result<Vec<u8>, String> {
        self.asked.lock().unwrap().push(url.to_string());
        self.asks.lock().unwrap().push((url.to_string(), cap));
        self.bodies.get(url).cloned().ok_or_else(|| format!("{url}: 404"))
    }
}

impl Fetch for FakeFetch {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.serve(url, None)
    }

    fn get_capped(&self, url: &str, max: u64) -> Result<Vec<u8>, String> {
        let body = self.serve(url, Some(max))?;
        if body.len() as u64 > max {
            return Err(format!("{url}: {} bytes, over the {max}-byte cap", body.len()));
        }
        Ok(body)
    }
}

/// An empty folder under the system temp dir, unique to this test name and process.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("augur-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `f`'s result when it returns within `limit`. It runs on a thread of its own, so a test can time a
/// check without waiting out a slow one: past `limit` this gives `None`, and the thread runs on
/// until the test binary ends. A panic in `f` gives `None` too, after the panic's own report.
pub fn within<T: Send + 'static>(
    limit: std::time::Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(limit).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fake_fetch_serves_bodies_records_urls_and_404s_the_rest() {
        let fake = FakeFetch::new().with("u1", "body");
        assert_eq!(fake.get("u1").unwrap(), b"body");
        assert!(fake.get("u2").unwrap_err().contains("404"));
        assert!(fake.was_asked("u1") && fake.was_asked("u2"));
    }

    #[test]
    fn fake_fetch_records_the_cap_each_url_was_asked_with() {
        let fake = FakeFetch::new().with("a", "x").with("b", "y");
        fake.get("a").unwrap();
        fake.get_capped("b", 7).unwrap();
        assert_eq!((fake.cap_for("a"), fake.cap_for("b"), fake.cap_for("c")), (None, Some(7), None));
        assert_eq!(fake.asks(), vec![("a".to_string(), None), ("b".to_string(), Some(7))]);
    }

    #[test]
    fn temp_dir_starts_empty() {
        let dir = temp_dir("testkit");
        std::fs::write(dir.join("x"), "1").unwrap();
        assert_eq!(std::fs::read_dir(temp_dir("testkit")).unwrap().count(), 0);
    }
}
