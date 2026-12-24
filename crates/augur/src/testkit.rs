//! Test only: the tests' own folders under the system temp dir.

#[path = "../../shared/tempdir.rs"]
mod tempdir;
pub(crate) use tempdir::TempDir;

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
