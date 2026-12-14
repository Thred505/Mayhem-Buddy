//! TEMPORARY (shots): a copy of the whole monitor League is on, on the shot's own thread.

use super::{Grab, fits};
use crate::win::capture::Capturer;
use augur_core::geometry::Rect;
use std::time::Instant;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

/// The standard DPI, where the scale is 1.0.
const BASE_DPI: f32 = 96.0;

/// The monitor with the most of `near` on it (the nearest when none is), copied whole at its real
/// pixels, with its scale. The copy runs at the thread's normal priority, so it never sits
/// preempted with the screen while the card reader's next look waits; then the thread goes below
/// normal, so the PNG gives way to League.
pub fn grab(near: Rect) -> Result<Grab, String> {
    let r = RECT {
        left: near.x,
        top: near.y,
        right: near.x.saturating_add(near.w),
        bottom: near.y.saturating_add(near.h),
    };
    let monitor = unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..MONITORINFO::default() };
    if !unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
        return Err("Windows didn't say where the monitor is".into());
    }
    let m = info.rcMonitor;
    let screen = Rect { x: m.left, y: m.top, w: m.right - m.left, h: m.bottom - m.top };
    fits(screen)?;
    let (mut dpi, mut unused) = (0u32, 0u32);
    let read = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut unused) };
    let scale = if read.is_ok() && dpi > 0 { dpi as f32 / BASE_DPI } else { 0.0 };
    let started = Instant::now();
    let mut bgra = Vec::new();
    // A capturer of its own, dropped at once: its DC and bitmap go with it.
    let copied = Capturer::default().capture(screen, &mut bgra);
    let took = started.elapsed();
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
    if !copied {
        return Err("the screen copy failed".into());
    }
    Ok(Grab { bgra, w: screen.w as u32, h: screen.h as u32, monitor: screen, scale, took })
}
