//! Windows-only parts: process setup, the League window, screen capture and Windows OCR.

pub mod capture;
pub mod client;
pub mod ocr;

/// Physical pixels everywhere (scaled displays included), and WinRT for the OCR engine.
pub fn init() {
    unsafe {
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
        let _ =
            windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
    }
}
