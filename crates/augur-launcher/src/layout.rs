//! Where the launcher's files live: under `%LOCALAPPDATA%\Augur`, beside the app's data and logs
//! (elsewhere than Windows, `~/.cache/augur`, as the app does).

use std::path::PathBuf;

/// Where the launcher keeps its files.
pub struct Layout {
    root: PathBuf,
}

impl Layout {
    /// A layout under `root`.
    pub fn new(root: PathBuf) -> Layout {
        Layout { root }
    }

    /// The layout for this user, from `%LOCALAPPDATA%`.
    pub fn from_env() -> Layout {
        let root = match std::env::var_os("LOCALAPPDATA") {
            Some(dir) => PathBuf::from(dir).join("Augur"),
            None => {
                std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default().join(".cache").join("augur")
            }
        };
        Layout::new(root)
    }

    /// The folder holding the app and its files.
    pub fn app_dir(&self) -> PathBuf {
        self.root.join("app")
    }

    /// The app.
    pub fn app(&self) -> PathBuf {
        self.app_dir().join(augur_sign::contract::APP_EXE)
    }

    /// The verified manifest the app came with: its version.
    pub fn manifest(&self) -> PathBuf {
        self.app_dir().join("augur-app.json")
    }

    /// The app before the last update, kept until the new one has started once.
    pub fn old_app(&self) -> PathBuf {
        self.app_dir().join("augur-app.old.exe")
    }

    /// A manifest being written, renamed to `manifest` once it's whole.
    pub fn new_manifest(&self) -> PathBuf {
        self.app_dir().join("augur-app.json.new")
    }

    /// The manifest of the old app.
    pub fn old_manifest(&self) -> PathBuf {
        self.app_dir().join("augur-app.old.json")
    }

    /// A download in progress.
    pub fn download(&self) -> PathBuf {
        self.app_dir().join("augur-app.download")
    }

    /// A version that failed to start here, never installed again.
    pub fn skip(&self) -> PathBuf {
        self.app_dir().join(augur_sign::contract::SKIP_FILE)
    }

    /// The launcher's log file.
    pub fn log(&self) -> PathBuf {
        self.root.join("logs").join("launcher.log")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_and_its_files_sit_in_the_app_folder_and_the_log_with_the_logs() {
        let l = Layout::new(PathBuf::from("/x/Augur"));
        assert_eq!(l.app(), PathBuf::from("/x/Augur/app/augur-app.exe"));
        assert_eq!(l.manifest(), PathBuf::from("/x/Augur/app/augur-app.json"));
        assert_eq!(l.old_app(), PathBuf::from("/x/Augur/app/augur-app.old.exe"));
        assert_eq!(l.old_manifest(), PathBuf::from("/x/Augur/app/augur-app.old.json"));
        assert_eq!(l.download(), PathBuf::from("/x/Augur/app/augur-app.download"));
        assert_eq!(l.skip(), PathBuf::from("/x/Augur/app/augur-app.skip"));
        assert_eq!(l.log(), PathBuf::from("/x/Augur/logs/launcher.log"));
    }
}
