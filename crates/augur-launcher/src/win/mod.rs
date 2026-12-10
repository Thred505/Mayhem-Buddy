//! The launcher on Windows: its locks, the game check, starting and watching the app, a message
//! box, the console and the clock. The steps themselves are in `augur_launcher::flow`.

use augur_launcher::flow::{Child, Launcher, System, Watch};
use augur_launcher::layout::Layout;
use augur_launcher::log::Log;
use augur_launcher::net::Http;
use augur_launcher::status::Status;
use augur_sign::{Version, contract};
use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetWindowThreadProcessId, IsWindowVisible, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    MessageBoxW,
};
use windows::core::{HSTRING, w};

mod splash;

pub fn main() -> ExitCode {
    // DLLs loaded by name from here on come from System32 only. This doesn't cover augur.exe's own
    // imports: Windows loads those before this runs, looking in augur.exe's folder first.
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
    // As given: `env::args` would stop the launcher on an argument that isn't Unicode.
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let layout = Layout::from_env();
    let log = Log::new(layout.log(), stamp);
    // A panic would end the launcher without a word (it has no console), so it goes to the log.
    let log_path = layout.log();
    std::panic::set_hook(Box::new(move |info| {
        Log::new(log_path.clone(), stamp).line(&format!("the launcher stopped: {info}"));
    }));
    let net = Http::new();
    let launcher =
        Launcher { layout: &layout, net: &net, system: &Windows, keys: augur_sign::KEYS, log: &log };
    if !args.is_empty() {
        attach_console();
        return match launcher.pass_through(&args) {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    // A second double-click while the first launcher downloads: that one starts the app.
    if !first_launcher() {
        return ExitCode::SUCCESS;
    }
    if launcher.start() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

struct Windows;

impl System for Windows {
    fn app_running(&self) -> bool {
        // The app's own single-instance lock. Access denied means an elevated app holds it.
        let name = HSTRING::from(contract::APP_LOCK);
        match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name) } {
            Ok(lock) => {
                let _ = unsafe { CloseHandle(lock) };
                true
            }
            Err(e) => e.code() == ERROR_ACCESS_DENIED.to_hresult(),
        }
    }

    fn game_running(&self) -> bool {
        process_running("League of Legends.exe")
    }

    fn start(&self, app: &Path, updated_from: Option<Version>) -> Result<Box<dyn Child>, String> {
        let mut command = Command::new(app);
        if let Some(dir) = app.parent() {
            command.current_dir(dir);
        }
        match updated_from {
            Some(old) => command.env(contract::UPDATED_FROM, old.to_string()),
            // Not one the launcher itself was started with, either.
            None => command.env_remove(contract::UPDATED_FROM),
        };
        command.env(contract::LAUNCHER_VERSION, env!("CARGO_PKG_VERSION"));
        // A fresh exe can be held by an antivirus scan, and a scan can take seconds. A watched start
        // that fails is rolled back and its version skipped, so a good release must get this long.
        let mut tries = 1;
        loop {
            match command.spawn() {
                Ok(child) => return Ok(Box::new(AppProcess(child))),
                Err(_) if tries < SPAWN_TRIES => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(200));
                }
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    fn run_with_args(&self, app: &Path, args: &[OsString]) -> Result<i32, String> {
        let status = Command::new(app)
            .args(args)
            .env(contract::LAUNCHER_VERSION, env!("CARGO_PKG_VERSION"))
            .status()
            .map_err(|e| e.to_string())?;
        Ok(status.code().unwrap_or(1))
    }

    fn tell(&self, text: &str) {
        unsafe {
            MessageBoxW(None, &HSTRING::from(text), w!("Augur"), MB_OK | MB_ICONWARNING | MB_SETFOREGROUND);
        }
    }

    fn now(&self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }

    /// The work runs on its own thread; this one shows the splash until the work says it's over.
    /// Without a thread for it, the work runs here, with no splash.
    fn with_splash(&self, status: &Status, work: &mut (dyn FnMut() + Send)) {
        let spawned = std::thread::scope(|s| match std::thread::Builder::new().spawn_scoped(s, &mut *work) {
            Ok(_) => {
                splash::show(status);
                true
            }
            Err(_) => false,
        });
        if !spawned {
            work();
        }
    }
}

/// Starting the app is tried this often, 200 ms apart: about 5 s in all.
const SPAWN_TRIES: u32 = 25;

/// The started app.
struct AppProcess(std::process::Child);

impl Child for AppProcess {
    fn watch(&mut self, timeout: Duration) -> Watch {
        let pid = self.0.id();
        let since = Instant::now();
        loop {
            if shows_main_window(pid) {
                return Watch::Window;
            }
            match self.0.try_wait() {
                Ok(Some(status)) => return Watch::Exited(status.code().unwrap_or(-1)),
                Ok(None) => {}
                Err(_) => return Watch::StillStarting,
            }
            if since.elapsed() >= timeout {
                return Watch::StillStarting;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// At most this many windows with the app's class and title are looked through.
const LOOK_AT: usize = 16;

/// The app's main window (`contract::MAIN_CLASS` and `MAIN_TITLE`) is up and belongs to process `pid`.
/// The class matters: the app's error box has the same title, and a failed start must not count as a
/// start.
fn shows_main_window(pid: u32) -> bool {
    let class = HSTRING::from(contract::MAIN_CLASS);
    let title = HSTRING::from(contract::MAIN_TITLE);
    let mut after = None;
    for _ in 0..LOOK_AT {
        let Ok(hwnd) = (unsafe { FindWindowExW(None, after, &class, &title) }) else {
            return false;
        };
        if hwnd.is_invalid() {
            return false;
        }
        let mut owner = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut owner)) };
        if owner == pid && unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return true;
        }
        after = Some(hwnd);
    }
    false
}

fn process_running(exe: &str) -> bool {
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry =
            PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry).is_ok();
        while more && !found {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            found = String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case(exe);
            more = Process32NextW(snap, &mut entry).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// One launcher at a time. The handle is never closed: it is the lock, freed when the process ends.
fn first_launcher() -> bool {
    unsafe {
        match CreateMutexW(None, false, w!("Local\\Augur-Launcher")) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            // A launcher running elevated holds the lock, and a normal one is refused it. Any other
            // error lets this one go ahead rather than start nothing.
            Err(e) => e.code() != ERROR_ACCESS_DENIED.to_hresult(),
        }
    }
}

/// Print to the terminal the launcher was started from, if any; the app it runs attaches to the
/// same one.
fn attach_console() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(
            windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// The local time, for the log.
fn stamp() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, WINDOW_EX_STYLE, WNDCLASSW,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };
    use windows::core::PCWSTR;

    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    /// A top-level window of this process, of class `class`, titled `title`. A class is registered
    /// here unless it's a system one, such as the dialog class "#32770".
    fn window(class: &str, title: &str, visible: bool) -> HWND {
        let instance: HINSTANCE = unsafe { GetModuleHandleW(None) }.unwrap().into();
        let name = HSTRING::from(class);
        if !class.starts_with('#') {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: PCWSTR(name.as_ptr()),
                ..Default::default()
            };
            // 0 when it's registered already, which is fine.
            unsafe { RegisterClassW(&wc) };
        }
        let style = if visible { WS_OVERLAPPEDWINDOW | WS_VISIBLE } else { WS_OVERLAPPEDWINDOW };
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                &name,
                &HSTRING::from(title),
                style,
                0,
                0,
                100,
                100,
                None,
                None,
                Some(instance),
                None,
            )
        }
        .unwrap()
    }

    /// The app's lock, as the app takes it (`augur::win::first_instance`): running while it's held,
    /// not once it's let go.
    #[test]
    fn the_app_is_running_while_its_lock_is_held() {
        let lock = unsafe { CreateMutexW(None, false, &HSTRING::from(contract::APP_LOCK)) }.unwrap();
        assert!(Windows.app_running());
        unsafe { CloseHandle(lock) }.unwrap();
        assert!(!Windows.app_running());
    }

    /// One test, so no other test's window comes and goes meanwhile.
    #[test]
    fn the_main_window_is_found_by_its_class_title_and_process_and_the_error_box_is_not() {
        let pid = std::process::id();
        let made = [
            window(contract::MAIN_CLASS, "Not Augur", true),
            window(contract::MAIN_CLASS, contract::MAIN_TITLE, false),
            // The app's error box: a dialog titled "Augur", in the app's process.
            window("#32770", contract::MAIN_TITLE, true),
        ];
        assert!(
            !shows_main_window(pid),
            "another title, a hidden window or the error box isn't the main window"
        );
        let main = window(contract::MAIN_CLASS, contract::MAIN_TITLE, true);
        assert!(shows_main_window(pid));
        assert!(!shows_main_window(0), "another process");
        for w in made.into_iter().chain([main]) {
            let _ = unsafe { DestroyWindow(w) };
        }
    }
}
