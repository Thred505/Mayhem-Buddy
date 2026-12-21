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

/// An empty folder under the system temp dir, unique to this tag and process, gone when the
/// guard drops.
pub(crate) fn temp_dir(tag: &str) -> TempDir {
    let dir = std::env::temp_dir().join(format!("augur-data-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    TempDir(dir)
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
            std::fs::create_dir_all(dir.join("data")).unwrap();
            std::panic::resume_unwind(Box::new("the test fails here"));
        });
        assert!(failed.is_err());
        let path = std::env::temp_dir().join(format!("augur-data-testkit-fails-{}", std::process::id()));
        assert!(!path.exists(), "left behind: {path:?}");
    }
}
