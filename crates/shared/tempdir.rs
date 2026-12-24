//! Tests only: the guard of a test's own folder. augur-core's, the app's, the launcher's and the
//! signing tool's tests include this file with `#[path]`: the launcher and the signing tool don't
//! build on augur-core, and a test helper is no public API. Each names and makes its folders in its
//! own helper.

use std::path::{Path, PathBuf};

/// A test's own folder under the system temp dir, removed when this drops: when the test ends,
/// and when it fails too (the panic unwinds through the drop). It derefs to its path. A folder
/// that can't be removed (a file held open on Windows) stays, and the test isn't failed for it.
#[derive(Debug)]
#[must_use = "the folder goes when this drops"]
pub struct TempDir(pub(super) PathBuf);

impl std::ops::Deref for TempDir {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl AsRef<Path> for TempDir {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
