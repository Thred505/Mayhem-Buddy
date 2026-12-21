//! Test only: the tests' own folders under the system temp dir.

use std::path::PathBuf;

/// A test's own folder under the system temp dir, removed when this drops: when the test ends,
/// and when it fails too (the panic unwinds through the drop). It derefs to its path. A folder
/// that can't be removed (a file held open on Windows) stays, and the test isn't failed for it.
#[derive(Debug)]
#[must_use = "the folder goes when this drops"]
pub(crate) struct TempDir(PathBuf);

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

/// `augur-test-{name}-{pid}` under the system temp dir, an earlier run's removed, not made (the
/// code under test makes it, or the test does), gone when the guard drops.
pub(crate) fn fresh_dir(name: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("augur-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    TempDir(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_dir_goes_when_its_test_ends_and_when_it_fails() {
        let dir = fresh_dir("testkit-ends");
        std::fs::create_dir_all(&*dir).unwrap();
        std::fs::write(dir.join("x"), "1").unwrap();
        let path = dir.to_path_buf();
        drop(dir);
        assert!(!path.exists(), "left behind: {path:?}");
        // A failing test unwinds through the guard: its folder goes too. `resume_unwind` runs no
        // panic hook, so the panic-hook tests see no stray line.
        let failed = std::panic::catch_unwind(|| {
            let dir = fresh_dir("testkit-fails");
            std::fs::create_dir_all(dir.join("logs")).unwrap();
            std::panic::resume_unwind(Box::new("the test fails here"));
        });
        assert!(failed.is_err());
        let path = std::env::temp_dir().join(format!("augur-test-testkit-fails-{}", std::process::id()));
        assert!(!path.exists(), "left behind: {path:?}");
    }
}
