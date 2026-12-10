//! Windows-only parts: process setup, the League window and client, screen capture, Windows OCR,
//! the mouse hook, the overlay window's HWND, and the console and error box.

pub mod capture;
pub mod client;
pub mod client_window;
pub mod env;
pub mod hook;
pub mod ocr;
pub mod overlay;

/// Take the one-Augur-at-a-time lock, named `Local\Augur-MayhemBuddy` (per login session). `false` when
/// another Augur holds it (even one running with more rights). The lock is held until the process
/// ends. If Windows can't make the lock at all, this says `true`: a second Augur is better than
/// none.
pub fn first_instance() -> bool {
    use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::core::HSTRING;
    // Made before the call, so nothing runs between the call and `GetLastError`.
    let name = HSTRING::from(augur_sign::contract::APP_LOCK);
    unsafe {
        // The handle is never closed: it is the lock, and Windows frees it when the process ends.
        if let Err(e) = CreateMutexW(None, false, &name) {
            // An Augur running elevated owns the lock, and a normal one is refused it.
            return e.code() != ERROR_ACCESS_DENIED.to_hresult();
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// The running Augur's main window, once it's shown: eframe makes it hidden and shows it after its
/// first frame. `None` before then.
pub fn running_window() -> Option<windows::Win32::Foundation::HWND> {
    use augur_sign::contract::{MAIN_CLASS, MAIN_TITLE};
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindowVisible};
    use windows::core::HSTRING;
    // The class is the window library's default; the title is the app's.
    let hwnd = unsafe { FindWindowW(&HSTRING::from(MAIN_CLASS), &HSTRING::from(MAIN_TITLE)) }.ok()?;
    unsafe { IsWindowVisible(hwnd) }.as_bool().then_some(hwnd)
}

/// Bring `window` to the front, restored if it was minimized. The restore is only asked for, not
/// waited on: `ShowWindow` on another process's window waits for its thread, and a hung Augur would
/// keep this one from ending.
pub fn raise(window: windows::Win32::Foundation::HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{
        IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
    };
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}

/// Physical pixels everywhere, scaled displays included.
pub fn init() {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
}

/// WinRT for the OCR engine, on the calling thread. Not on the window's thread: the window
/// library wants that one for itself.
pub fn init_winrt() {
    unsafe {
        let _ =
            windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
}

/// The local date and time: year, month, day, hour, minute, second.
pub fn local_time() -> (u32, u32, u32, u32, u32, u32) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear.into(), t.wMonth.into(), t.wDay.into(), t.wHour.into(), t.wMinute.into(), t.wSecond.into())
}

/// Print to the terminal Augur was started from, if any. The exe has no console of its own.
pub fn attach_console() {
    unsafe {
        let _ = windows::Win32::System::Console::AttachConsole(
            windows::Win32::System::Console::ATTACH_PARENT_PROCESS,
        );
    }
}

/// A plain error box, for a failure that stops Augur before or outside its window.
pub fn error_box(text: &str) {
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MessageBoxW};
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from("Augur"),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

/// This process's GDI and user objects and its private memory, now and the most so far. `None`
/// when the system doesn't say. Both calls are in user32 and kernel32, so no new DLL is loaded.
pub fn resources() -> Option<crate::resources::Resources> {
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
    };
    use windows::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_GDIOBJECTS_PEAK, GR_USEROBJECTS, GR_USEROBJECTS_PEAK, GetCurrentProcess,
        GetGuiResources,
    };
    unsafe {
        let me = GetCurrentProcess();
        let (gdi, user) = (GetGuiResources(me, GR_GDIOBJECTS), GetGuiResources(me, GR_USEROBJECTS));
        // A process with windows always holds some of each: 0 is the call failing.
        if gdi == 0 || user == 0 {
            return None;
        }
        let mut m = PROCESS_MEMORY_COUNTERS_EX {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let read = K32GetProcessMemoryInfo(me, (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>(), m.cb);
        read.as_bool().then(|| crate::resources::Resources {
            gdi,
            gdi_most: GetGuiResources(me, GR_GDIOBJECTS_PEAK),
            user,
            user_most: GetGuiResources(me, GR_USEROBJECTS_PEAK),
            private: m.PrivateUsage as u64,
            private_most: m.PeakPagefileUsage as u64,
        })
    }
}
