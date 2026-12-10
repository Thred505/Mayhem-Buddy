//! The names the launcher and the app both use. Launchers already installed have the same strings
//! compiled in (`LAUNCHER_VERSION` from the first launcher that sets it), and a launcher changes only
//! when someone downloads a new one, so a value here never changes.

/// The app's one-at-a-time lock, per login session. The launcher checks it: no update while the app
/// runs.
pub const APP_LOCK: &str = "Local\\Augur-MayhemBuddy";
/// The title of the app's main window. The launcher waits for it before it drops the old app.
pub const MAIN_TITLE: &str = "Augur";
/// The class of the app's main window: the window library's default, which the app can't set, so
/// every window the app makes has it (the overlay finds its own windows by it too). The class tells
/// the main window apart from the app's error box, which has the same title.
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

    /// The app can't set its windows' class (eframe doesn't pass it on), so it's winit's default, and
    /// launchers find the main window by it. A winit that names it otherwise, or an egui-winit that
    /// starts setting it, leaves every update unconfirmed. eframe and egui-winit are released
    /// together, so an eframe bump trips this too. By lines, since a Windows checkout has CRLF.
    #[test]
    fn the_window_crates_are_the_versions_whose_class_was_checked() {
        let lock: Vec<&str> = include_str!("../../../Cargo.lock").lines().collect();
        for (name, version, check) in [
            ("winit", "0.30.13", "its default Windows class name (platform_impl/windows/mod.rs, class_name)"),
            (
                "egui-winit",
                "0.38.0",
                "its Windows window attributes (src/lib.rs) still don't call with_class_name",
            ),
        ] {
            let at = lock.iter().position(|l| *l == format!("name = \"{name}\"")).expect(name);
            assert_eq!(
                lock[at + 1],
                format!("version = \"{version}\""),
                "{name} changed: check {check}, so the class is still {MAIN_CLASS:?} (the launcher's \
                 main-window check and the overlay's lookup use it), then put the new version here"
            );
        }
    }
}
