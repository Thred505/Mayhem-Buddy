//! The League client's window: where it is, and the work area and scale of the monitor it is on.

use crate::run::ClientWindow;
use augur_core::geometry::Rect;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GA_ROOTOWNER, GetAncestor, GetClientRect, GetForegroundWindow, GetWindowRect, IsIconic,
    IsWindowVisible,
};
use windows::core::w;

/// The standard DPI, where the scale is 1.0.
const BASE_DPI: f32 = 96.0;
/// At most this many windows with the client's class and title are looked through.
const LOOK_AT: usize = 8;

fn rect(r: RECT) -> Rect {
    Rect { x: r.left, y: r.top, w: r.right.saturating_sub(r.left), h: r.bottom.saturating_sub(r.top) }
}

/// The first visible window with the League client's class and title: a hidden one can come first.
fn find() -> Option<HWND> {
    let mut after = None;
    for _ in 0..LOOK_AT {
        let hwnd = unsafe { FindWindowExW(None, after, w!("RCLIENT"), w!("League of Legends")) }.ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        if unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return Some(hwnd);
        }
        after = Some(hwnd);
    }
    None
}

/// What shows of `hwnd` on screen: its bounds as DWM draws them, without the invisible borders a
/// resizable frame has; its window rect when DWM doesn't say.
fn shown_rect(hwnd: HWND) -> Option<Rect> {
    let mut r = RECT::default();
    let size = size_of::<RECT>() as u32;
    let drawn =
        unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size) };
    if drawn.is_err() || r.right <= r.left || r.bottom <= r.top {
        unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
    }
    Some(rect(r))
}

/// `hwnd`'s client area on screen: `GetClientRect`'s size at `ClientToScreen`'s corner, as the
/// overlay window reads its own.
fn client_area(hwnd: HWND) -> windows::core::Result<Rect> {
    let (mut corner, mut size) = (POINT::default(), RECT::default());
    unsafe {
        ClientToScreen(hwnd, &raw mut corner).ok()?;
        GetClientRect(hwnd, &raw mut size)?;
    }
    Ok(Rect { x: corner.x, y: corner.y, w: size.right - size.left, h: size.bottom - size.top })
}

/// The League client window, or `None` while there is none or it isn't visible. All in physical
/// pixels: the process is per-monitor DPI aware. It is in front when the foreground window is it
/// or one of its own popups.
pub fn client_window() -> Option<ClientWindow> {
    let hwnd = find()?;
    let rect_shown = shown_rect(hwnd)?;
    unsafe {
        let fg = GetForegroundWindow();
        // In front when it is the foreground window, or when the foreground window shares its root
        // owner: one of its popups. The client window may itself have an owner, so its own root
        // owner is compared, not the window: with it in front, the foreground's root owner is that
        // owner.
        let foreground = fg == hwnd || GetAncestor(fg, GA_ROOTOWNER) == GetAncestor(hwnd, GA_ROOTOWNER);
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
            rect: rect_shown,
            // An area Windows doesn't give is empty: nothing is placed on it.
            area: client_area(hwnd).unwrap_or_default(),
            work: rect(info.rcWork),
            scale: if dpi == 0 { 1.0 } else { dpi as f32 / BASE_DPI },
            minimized: IsIconic(hwnd).as_bool(),
            foreground,
        })
    }
}
