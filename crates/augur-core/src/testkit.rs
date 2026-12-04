//! Test helpers: a fake network and throwaway folders.

use crate::fetch::Fetch;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

/// Serves fixed bodies by URL and records every URL asked for. Unknown URLs fail like a 404.
pub struct FakeFetch {
    bodies: HashMap<String, Vec<u8>>,
    pub asked: RefCell<Vec<String>>,
}

impl FakeFetch {
    pub fn new() -> FakeFetch {
        FakeFetch { bodies: HashMap::new(), asked: RefCell::new(Vec::new()) }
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
        self.asked.borrow().iter().any(|u| u == url)
    }
}

impl Fetch for FakeFetch {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        self.asked.borrow_mut().push(url.to_string());
        self.bodies.get(url).cloned().ok_or_else(|| format!("{url}: 404"))
    }
}

/// An empty folder under the system temp dir, unique to this test name and process.
pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("augur-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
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
    fn temp_dir_starts_empty() {
        let dir = temp_dir("testkit");
        std::fs::write(dir.join("x"), "1").unwrap();
        assert_eq!(std::fs::read_dir(temp_dir("testkit")).unwrap().count(), 0);
    }
}
