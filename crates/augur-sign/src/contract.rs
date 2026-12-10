//! The names the launcher and the app both use. Launchers already installed have the same strings
//! compiled in, and a launcher changes only when someone downloads a new one, so a value here never
//! changes.

/// The app's one-at-a-time lock, per login session. The launcher checks it: no update while the app
/// runs.
pub const APP_LOCK: &str = "Local\\Augur-MayhemBuddy";
/// The title of the app's main window. The launcher waits for it before it drops the old app.
pub const MAIN_TITLE: &str = "Augur";
/// The class of the app's main window: the window library's default, which the app can't set. The
/// class tells the main window apart from the app's error box, which has the same title.
pub const MAIN_CLASS: &str = "Window Class";
/// The app's file name, in the launcher's app folder.
pub const APP_EXE: &str = "augur-app.exe";
/// Beside the app: the version that failed to start here, on one line.
pub const SKIP_FILE: &str = "augur-app.skip";
/// Set by the launcher when it starts an app it has just updated: the version it replaced.
pub const UPDATED_FROM: &str = "AUGUR_UPDATED_FROM";
/// Set by the launcher whenever it starts the app: its own version.
pub const LAUNCHER_VERSION: &str = "AUGUR_LAUNCHER";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_never_change_because_installed_launchers_use_them() {
        assert_eq!(APP_LOCK, "Local\\Augur-MayhemBuddy");
        assert_eq!(MAIN_TITLE, "Augur");
        assert_eq!(MAIN_CLASS, "Window Class");
        assert_eq!(APP_EXE, "augur-app.exe");
        assert_eq!(SKIP_FILE, "augur-app.skip");
        assert_eq!(UPDATED_FROM, "AUGUR_UPDATED_FROM");
        assert_eq!(LAUNCHER_VERSION, "AUGUR_LAUNCHER");
    }

    /// The app can't set its window's class (eframe doesn't pass it on), so it's winit's default, and
    /// launchers find the main window by it. A winit that names it otherwise leaves every update
    /// unconfirmed. By lines, since a Windows checkout has CRLF.
    #[test]
    fn winit_is_the_version_whose_default_class_was_checked() {
        let lock: Vec<&str> = include_str!("../../../Cargo.lock").lines().collect();
        let at = lock.iter().position(|l| *l == "name = \"winit\"").expect("winit is in Cargo.lock");
        assert_eq!(
            lock[at + 1],
            "version = \"0.30.13\"",
            "winit changed: check that its default Windows class name (platform_impl/windows/mod.rs, \
             class_name) is still {MAIN_CLASS:?}, then put the new version here"
        );
    }
}
