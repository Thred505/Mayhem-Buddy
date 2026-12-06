//! augur.exe, the launcher people download once. At each start it checks for a newer signed app,
//! installs it in place, and runs `%LOCALAPPDATA%\Augur\app\augur-app.exe`. With arguments
//! (`augur.exe --check`) it runs the app with them and waits.

// No console window for a double-click run; the arguments' output goes to the terminal they came from.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    win::main()
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("augur.exe, the launcher, runs on Windows. Here, run the app itself: cargo run -p augur");
    std::process::ExitCode::FAILURE
}
