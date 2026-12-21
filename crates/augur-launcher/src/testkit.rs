//! Stand-ins for tests: GitHub serving releases signed with a test key, and temp folders.

use crate::check::{MANIFEST_URL, app_url, sig_url};
use crate::net::{Net, STOPPED};
use augur_sign::key::{self, KeyPair};
use augur_sign::manifest::CONTEXT;
use augur_sign::{Manifest, Version};
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

pub fn v(text: &str) -> Version {
    Version::parse(text).unwrap()
}

/// GitHub as the launcher sees it: files by URL, and a record of what was asked.
pub struct FakeNet {
    files: HashMap<String, Vec<u8>>,
    asked: Mutex<Vec<String>>,
}

impl FakeNet {
    pub fn new() -> FakeNet {
        FakeNet { files: HashMap::new(), asked: Mutex::new(Vec::new()) }
    }

    pub fn with(mut self, url: &str, body: impl Into<Vec<u8>>) -> FakeNet {
        self.files.insert(url.to_string(), body.into());
        self
    }

    /// GitHub with this release as the latest one: its manifest, signature and app.
    pub fn release(pair: &KeyPair, version: &str, app: &[u8]) -> FakeNet {
        let (manifest, sig) = signed(pair, version, app);
        FakeNet::new()
            .with(MANIFEST_URL, manifest)
            .with(&sig_url(v(version)), sig)
            .with(&app_url(v(version)), app.to_vec())
    }

    pub fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn body(&self, url: &str, cap: u64) -> Result<Vec<u8>, String> {
        self.asked.lock().unwrap().push(url.to_string());
        let body = self.files.get(url).cloned().ok_or_else(|| format!("{url}: 404"))?;
        if body.len() as u64 > cap { Err(format!("{url}: over {cap} bytes")) } else { Ok(body) }
    }
}

impl Net for FakeNet {
    fn get(&self, url: &str, cap: u64) -> Result<Vec<u8>, String> {
        self.body(url, cap)
    }

    /// Writes the body 4 bytes at a time, so progress and stopping can be seen.
    fn download(
        &self,
        url: &str,
        cap: u64,
        out: &mut dyn Write,
        progress: &mut dyn FnMut(u64) -> bool,
    ) -> Result<u64, String> {
        let body = self.body(url, cap)?;
        let mut total = 0;
        for piece in body.chunks(4) {
            out.write_all(piece).map_err(|e| e.to_string())?;
            total += piece.len() as u64;
            if !progress(total) {
                return Err(STOPPED.into());
            }
        }
        Ok(total)
    }
}

/// A release of `app` as `version`, signed by `pair`: (the manifest file, its .sig text).
pub fn signed(pair: &KeyPair, version: &str, app: &[u8]) -> (Vec<u8>, String) {
    let manifest = Manifest::for_app(app, v(version)).to_json().into_bytes();
    let sig = key::sign(&pair.private, CONTEXT, &manifest).unwrap();
    (manifest, augur_sign::manifest::signature_text(&sig))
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
    let dir = std::env::temp_dir().join(format!("augur-launcher-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
}

/// Set `path`'s modified time to `at` (Unix seconds).
pub fn written_at(path: &std::path::Path, at: u64) {
    let file = std::fs::File::options().write(true).open(path).unwrap();
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(at)).unwrap();
}

/// The time now, in Unix seconds, as `System::now` gives it.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_temp_dir_goes_when_its_test_ends_and_when_it_fails() {
        let dir = temp_dir("testkit-ends");
        std::fs::write(dir.join("x"), "1").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists(), "left behind: {path:?}");
        // A failing test unwinds through the guard: its folder goes too.
        let failed = std::panic::catch_unwind(|| {
            let dir = temp_dir("testkit-fails");
            std::fs::create_dir_all(dir.join("logs")).unwrap();
            std::panic::resume_unwind(Box::new("the test fails here"));
        });
        assert!(failed.is_err());
        let path =
            std::env::temp_dir().join(format!("augur-launcher-test-testkit-fails-{}", std::process::id()));
        assert!(!path.exists(), "left behind: {path:?}");
    }
}
