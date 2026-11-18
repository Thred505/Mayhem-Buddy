//! Where Augur keeps its files: `%LOCALAPPDATA%\Augur` on Windows, `~/.cache/augur` on Linux.

use std::path::PathBuf;

pub fn app_dir() -> PathBuf {
    match std::env::var_os("LOCALAPPDATA") {
        Some(dir) => PathBuf::from(dir).join("Augur"),
        None => std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".cache").join("augur"),
    }
}

pub fn data_dir() -> PathBuf {
    app_dir().join("data")
}

pub fn logs_dir() -> PathBuf {
    app_dir().join("logs")
}
