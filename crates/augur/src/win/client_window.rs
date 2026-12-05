//! The League client's window: where it is, and the work area and scale of the monitor it is on.

use crate::run::ClientWindow;
use augur_core::geometry::Rect;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetForegroundWindow, GetWindowRect, IsIconic, IsWindowVisible,
};
use windows::core::w;

/// The standard DPI, where the scale is 1.0.
const BASE_DPI: f32 = 96.0;

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right.saturating_sub(r.left), h: r.bottom.saturating_sub(r.top) }
}

/// The League client window, or `None` while there is none or it isn't visible. The client has no
/// frame from Windows, so its window rect is what shows. All in physical pixels: the process is
/// per-monitor DPI aware.
pub fn client_window() -> Option<ClientWindow> {
    unsafe {
        let hwnd = FindWindowW(w!("RCLIENT"), w!("League of Legends")).ok()?;
        if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).ok()?;
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        // The monitor's scale, not the client's: the overlay window takes the monitor's once it's
        // placed there, whatever DPI awareness the client runs with, and the panel is sized by it.
        let (mut dpi, mut unused) = (0u32, 0u32);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused).is_err() || dpi == 0 {
            dpi = GetDpiForWindow(hwnd);
        }
        Some(ClientWindow {
            rect: rect(r),
            work: rect(info.rcWork),
            scale: if dpi == 0 { 1.0 } else { dpi as f32 / BASE_DPI },
            minimized: IsIconic(hwnd).as_bool(),
            foreground: GetForegroundWindow() == hwnd,
        })
    }
}
