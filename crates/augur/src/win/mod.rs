//! Windows-only parts: process setup, the League window and client, screen capture, Windows OCR,
//! the mouse hook, and the console and error box.

pub mod capture;
pub mod client;
pub mod env;
pub mod hook;
pub mod ocr;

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
