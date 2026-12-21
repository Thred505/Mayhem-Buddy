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

/// A test's own folder under the system temp dir, removed when this drops: when the test ends,
/// and when it fails too (the panic unwinds through the drop). It derefs to its path. A folder
/// that can't be removed (a file held open on Windows) stays, and the test isn't failed for it.
#[derive(Debug)]
#[must_use = "the folder goes when this drops"]
pub struct TempDir(PathBuf);

impl std::ops::Deref for TempDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<std::path::Path> for TempDir {
    fn as_ref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An empty folder under the system temp dir, unique to this test name and process, gone when
/// the guard drops.
pub fn temp_dir(name: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("augur-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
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
        let again = temp_dir("testkit");
        assert_eq!(std::fs::read_dir(&again).unwrap().count(), 0);
        drop(dir);
    }

    #[test]
    fn a_temp_dir_goes_when_its_test_ends_and_when_it_fails() {
        let dir = temp_dir("testkit-ends");
        std::fs::write(dir.join("x"), "1").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists(), "left behind: {path:?}");
        // A failing test unwinds through the guard: its folder goes too. `resume_unwind` runs no
        // panic hook, so nothing is printed and no panic-hook test sees a stray line.
        let failed = std::panic::catch_unwind(|| {
            let dir = temp_dir("testkit-fails");
            std::fs::create_dir_all(dir.join("logs")).unwrap();
            std::panic::resume_unwind(Box::new("the test fails here"));
        });
        assert!(failed.is_err());
        let path = std::env::temp_dir().join(format!("augur-test-testkit-fails-{}", std::process::id()));
        assert!(!path.exists(), "left behind: {path:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_temp_dir_it_cannot_remove_is_left_without_a_panic() {
        // A panic in `Drop` while a failing test unwinds would abort the whole test binary.
        use std::os::unix::fs::PermissionsExt;
        /// Gives `locked` its write bit back when it drops: declared after the folder's guard, it
        /// drops first, so a failing assert can't leave a folder nobody can remove.
        struct Unlock(PathBuf);
        impl Drop for Unlock {
            fn drop(&mut self) {
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o700));
            }
        }
        let dir = temp_dir("testkit-stuck");
        let locked = dir.join("locked");
        std::fs::create_dir_all(locked.join("inner")).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        let unlock = Unlock(locked.clone());
        // Run as root, a read-only folder takes a file all the same: nothing to see here.
        if std::fs::write(locked.join("probe"), "x").is_ok() {
            eprintln!("a read-only folder takes a file (run as root?): skipped");
            return;
        }
        let path = dir.to_path_buf();
        drop(dir);
        let stuck = path.exists();
        drop(unlock);
        let _ = std::fs::remove_dir_all(&path);
        assert!(stuck, "the folder went, so the failing removal was never tried");
    }

    #[test]
    fn every_test_folder_in_the_temp_dir_comes_from_a_guard() {
        // Each crate makes its tests' folders in one helper that hands back a guard. A folder made
        // anywhere else, or a guard dropped at once, is left in the temp dir.
        const HELPERS: [&str; 5] = [
            "augur-core/src/testkit.rs",
            "augur-launcher/src/testkit.rs",
            "augur/src/testkit.rs",
            "augur-data/src/testkit.rs",
            "augur-sign/tests/cli.rs",
        ];
        // Paths under the temp dir that no test makes: named or compared, never written.
        const PATH_ONLY: [(&str, usize); 2] = [("augur-core/src/cache.rs", 1), ("augur/src/paths.rs", 2)];
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut files = Vec::new();
        let mut todo = vec![crates.clone()];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() && path.file_name().is_some_and(|n| n != "target") {
                    todo.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    files.push(path);
                }
            }
        }
        let mut wrong = Vec::new();
        for path in &files {
            let rel = path.strip_prefix(&crates).unwrap().to_string_lossy().replace('\\', "/");
            let text = std::fs::read_to_string(path).unwrap();
            // Without the parentheses: a `use std::env::temp_dir;` and a bare call count too.
            let uses = text.matches("env::temp_dir").count();
            let allowed = match PATH_ONLY.iter().find(|(f, _)| *f == rel) {
                _ if HELPERS.contains(&rel.as_str()) => usize::MAX,
                Some((_, n)) => *n,
                None => 0,
            };
            if uses > allowed {
                wrong.push(format!("{rel}: {uses} × temp_dir(), {allowed} allowed"));
            }
            for (n, line) in text.lines().enumerate() {
                if temporary_guard(line) {
                    wrong.push(format!("{rel}:{}: a guard dropped at once", n + 1));
                }
            }
        }
        assert!(wrong.is_empty(), "test folders left behind: {wrong:#?}");
        // The check is seen to work.
        let helper_texts: Vec<String> =
            HELPERS.iter().map(|h| std::fs::read_to_string(crates.join(h)).unwrap()).collect();
        assert!(
            helper_texts.iter().all(|t| t.contains("env::temp_dir")),
            "a helper no longer makes its folders"
        );
        let call = |name: &str, rest: &str| format!("let p = {name}(\"x\"){rest};");
        assert!(temporary_guard(&call("temp_dir", ".join(\"y\")")));
        assert!(temporary_guard(&call("logs_dir", ".join(\"y\")")));
        assert!(temporary_guard(&call("fresh_dir", ".join(\"y\")")));
        assert!(!temporary_guard(&call("temp_dir", "")));
        let inside = |outer: &str, name: &str| format!("let n = {outer}({name}(\"x\")).count();");
        assert!(temporary_guard(&inside("read_dir", "temp_dir")));
        assert!(temporary_guard(&inside("Layout::new", "crate::testkit::temp_dir")));
        assert!(!temporary_guard(&format!("let (dir, t0) = ({}(\"x\"), now());", "logs_dir")));
        // Lent to a call and dropped with the statement, or dropped as it's made.
        assert!(temporary_guard(&format!("let r = Runner::new(&ocr, &{}(\"x\"), t0);", "logs_dir")));
        assert!(temporary_guard(&format!("let r = Runner::new(&{}(\"x\"));", "logs_dir")));
        assert!(temporary_guard(&format!("let _ = {}(\"x\");", "temp_dir")));
        assert!(!temporary_guard(&format!("let dir = &{}(\"x\");", "temp_dir")));
        assert!(!temporary_guard("let base = std::env::temp_dir().join(\"an-account\");"));
    }

    /// Whether `line` calls a test-folder helper with a name and doesn't keep the guard: it goes
    /// straight on from the result (a `.join(…)` on it), hands or lends the guard to another call,
    /// or binds it to `_`. The guard drops at the end of that statement or call, and its folder
    /// with it, while the test goes on with the path. (This comment names no call: the scan reads
    /// it.)
    fn temporary_guard(line: &str) -> bool {
        ["temp_dir(", "logs_dir(", "fresh_dir("].iter().any(|call| {
            line.match_indices(call).any(|(at, _)| {
                let rest = &line[at + call.len()..];
                // `std::env::temp_dir()`, `paths::logs_dir()`: no name, no guard.
                if rest.starts_with(')') {
                    return false;
                }
                let before = line[..at].strip_suffix("crate::testkit::").unwrap_or(&line[..at]);
                if before.trim_end().ends_with("let _ =") {
                    return true;
                }
                // Lent to a call: a later argument, or the first as below.
                let lent = before.strip_suffix('&');
                let before = lent.unwrap_or(before);
                if lent.is_some() && before.ends_with(", ") {
                    return true;
                }
                // Straight inside another call's parentheses (a tuple's are no call).
                if let Some(head) = before.strip_suffix('(')
                    && head.ends_with(|c: char| c.is_alphanumeric() || c == '_')
                {
                    return true;
                }
                let mut depth = 1;
                for (i, c) in rest.char_indices() {
                    match c {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                return rest[i + 1..].starts_with('.');
                            }
                        }
                        _ => {}
                    }
                }
                false
            })
        })
    }
}
