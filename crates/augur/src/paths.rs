//! Where Augur keeps its files: `%LOCALAPPDATA%\Augur` on Windows, `~/.cache/augur` on Linux.

use std::path::{Path, PathBuf};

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

/// `path` as the logs write it: under `%LOCALAPPDATA%` (Windows) or `~` (elsewhere) by that name, so
/// a log someone pastes doesn't carry their account name. Any other path is written as it is.
// Used by the Windows app and --watch; on Linux by tests only.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn shown(path: &Path) -> String {
    [("LOCALAPPDATA", "%LOCALAPPDATA%"), ("HOME", "~")]
        .iter()
        .find_map(|(var, name)| {
            let base = std::env::var_os(var).filter(|b| !b.is_empty())?;
            shown_under(path, Path::new(&base), name)
        })
        .unwrap_or_else(|| path.display().to_string())
}

/// `path` with `base` written as `name`, when it is under `base`.
#[cfg_attr(not(windows), allow(dead_code))]
fn shown_under(path: &Path, base: &Path, name: &str) -> Option<String> {
    path.strip_prefix(base).ok().map(|rest| Path::new(name).join(rest).display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_under_the_account_s_folder_is_written_by_its_variable() {
        let base = std::env::temp_dir().join("an-account");
        let logs = base.join("Augur").join("logs");
        let by_name = Path::new("%LOCALAPPDATA%").join("Augur").join("logs");
        assert_eq!(shown_under(&logs, &base, "%LOCALAPPDATA%"), Some(by_name.display().to_string()));
        assert_eq!(shown_under(&std::env::temp_dir().join("elsewhere"), &base, "~"), None);
    }

    #[test]
    fn augur_s_logs_folder_is_written_without_the_account_s_folder() {
        // As `app_dir` finds it.
        let expected = match std::env::var_os("LOCALAPPDATA") {
            Some(_) => Path::new("%LOCALAPPDATA%").join("Augur").join("logs"),
            None => Path::new("~").join(".cache").join("augur").join("logs"),
        };
        assert_eq!(shown(&logs_dir()), expected.display().to_string());
    }
}
