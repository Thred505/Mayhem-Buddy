//! The overlay window's HWND. eframe makes the window (`augur_ui::shell::overlay_viewport`); this
//! finds it, keeps it from ever taking the focus, asks Windows to keep it out of screen captures,
//! and places, shows and hides it, with no line, shadow or rounded corners around it. It remembers
//! what it did last, so asking again for the same costs nothing. Use it on the UI thread only, but
//! `seen`, which only reads.

use crate::exclude::{Affinity, Outcome};
use crate::place;
use augur_core::geometry::Rect;
use augur_ui::shell::OverlayAt;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};
use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{ClientToScreen, CreateRectRgn, DeleteObject, SetWindowRgn};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GWL_EXSTYLE, GetClientRect, GetWindowDisplayAffinity, GetWindowLongPtrW,
    GetWindowThreadProcessId, HWND_TOPMOST, IsWindowVisible, LWA_ALPHA, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
    SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos, ShowWindow, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
    WINDOW_EX_STYLE, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};
use windows::core::HSTRING;

/// Never activated by a click or by showing it, and no taskbar button or Alt+Tab entry. winit's
/// `WS_EX_TRANSPARENT | WS_EX_LAYERED` (mouse passthrough) stay as they are.
const KEPT: WINDOW_EX_STYLE = WINDOW_EX_STYLE(WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0);
/// At most this many windows with the overlay's class and title are looked through.
const LOOK_AT: usize = 16;

/// The overlay window's HWND, for the memory readings on the game loop's thread (`seen`); 0 until it's found.
static OVERLAY_HWND: AtomicIsize = AtomicIsize::new(0);

/// The overlay window now, from any thread: neither call sends it a message. `None` before it was found, or
/// when Windows can't say.
pub fn seen() -> Option<crate::resources::OverlaySeen> {
    let hwnd = HWND(OVERLAY_HWND.load(Ordering::Relaxed) as *mut _);
    if hwnd.0.is_null() {
        return None;
    }
    let mut size = RECT::default();
    unsafe { GetClientRect(hwnd, &raw mut size) }.ok()?;
    let shown = unsafe { IsWindowVisible(hwnd) }.as_bool();
    Some(crate::resources::OverlaySeen { shown, w: size.right - size.left, h: size.bottom - size.top })
}

pub struct OverlayWindow {
    /// The HWND, as a number: egui's callback that holds this has to be `Send`.
    hwnd: isize,
    /// The rect it was last placed over, in screen pixels: League's client area, or the spells
    /// panel's. Forgotten when it hides.
    placed: Option<Rect>,
    /// When a drift from that place last had it placed again.
    placed_again: Option<Instant>,
    shown: bool,
    /// It may be bigger than 1x1: placed or resized since it last shrank. eframe made it at a size of its own,
    /// so it starts so.
    sized: bool,
    /// When to ask Windows again for a place or a show it refused.
    retry: crate::place::PlaceRetry,
}

impl OverlayWindow {
    /// This process's window titled `title` (the overlay's, the spells window's or the box
    /// window's), once eframe has made it.
    pub fn find(title: &str) -> Option<OverlayWindow> {
        let title = HSTRING::from(title);
        // winit's default class, which eframe gives every window it makes.
        let class = HSTRING::from(augur_sign::contract::MAIN_CLASS);
        let pid = unsafe { GetCurrentProcessId() };
        let mut after = None;
        for _ in 0..LOOK_AT {
            let hwnd = unsafe { FindWindowExW(None, after, &class, &title) }.ok()?;
            let mut owner = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut owner)) };
            if owner == pid {
                let shown = unsafe { IsWindowVisible(hwnd) }.as_bool();
                return Some(OverlayWindow {
                    hwnd: hwnd.0 as isize,
                    placed: None,
                    placed_again: None,
                    shown,
                    sized: true,
                    retry: Default::default(),
                });
            }
            after = Some(hwnd);
        }
        None
    }

    /// Where it is and whether it's shown, at `now`, and how long before `target` may be asked for, after
    /// Windows refused a place or a show. Windows or winit can move or resize it on their own (a monitor's
    /// scale change keeps its size in points), so the window itself is asked: a placement it no longer holds
    /// is forgotten, and the next `place` puts it back. That happens at most once a second, and meanwhile the
    /// window isn't asked.
    pub fn at(&mut self, target: Option<Rect>, now: Instant) -> OverlayAt {
        if let Some(client) = self.placed
            && place::may_place_again(self.placed_again, now)
            && !self.client().is_ok_and(|got| place::covers(got, client))
        {
            self.placed = None;
            self.placed_again = Some(now);
        }
        OverlayAt {
            placed: self.placed,
            shown: self.shown,
            sized: self.sized,
            wait: target.and_then(|t| self.retry.left(t, now)),
        }
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    /// This is the overlay window: the memory readings say whether it's shown, and its size (`seen`).
    pub fn keep_for_readings(&self) {
        OVERLAY_HWND.store(self.hwnd, Ordering::Relaxed);
    }

    /// Keep the window from ever taking League's focus, make it see-through, and ask for no shadow
    /// or rounded corners. On an error, the line to log: the window must then stay hidden. Keeping it
    /// out of screen captures comes after, from `exclude`.
    pub fn protect(&self) -> Result<(), String> {
        let hwnd = self.hwnd();
        let Some(style) = self.keep_styles() else {
            return Err("The overlay window can't be kept from taking the focus; it stays hidden".into());
        };
        // A layered window draws nothing until its layered attributes are set, and winit makes it
        // layered for mouse passthrough without setting them (egui issue 2537): it adds
        // WS_EX_LAYERED with SetWindowLong once the window exists. Fully opaque: the see-through
        // comes from the window's own alpha.
        if style.contains(WS_EX_LAYERED) {
            unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA) }.map_err(|e| {
                format!("The overlay window can't be made see-through; it stays hidden ({})", code(&e))
            })?;
        }
        // No drop shadow, and no rounded corners on Windows 11. Without them the overlay is still
        // safe, so a refusal is let go: Windows 10 has no corner setting and refuses it.
        unsafe {
            let policy = DWMNCRP_DISABLED;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_NCRENDERING_POLICY,
                (&raw const policy).cast(),
                size_of_val(&policy) as u32,
            );
            let corners = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corners).cast(),
                size_of_val(&corners) as u32,
            );
        }
        Ok(())
    }

    /// Add `KEPT` to the window's extended styles, and take winit's WS_EX_APPWINDOW off, which
    /// would put the tool window back on the taskbar. The styles after, or `None` when `KEPT`
    /// didn't take.
    fn keep_styles(&self) -> Option<WINDOW_EX_STYLE> {
        let hwnd = self.hwnd();
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32);
        let want = WINDOW_EX_STYLE((style.0 | KEPT.0) & !WS_EX_APPWINDOW.0);
        if want == style {
            return Some(style);
        }
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want.0 as isize);
            // Windows caches some styles until the frame is recalculated.
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
        }
        let style = WINDOW_EX_STYLE(unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32);
        style.contains(KEPT).then_some(style)
    }

    /// Cover `client` (League's client area, or the spells panel's rect), in screen pixels (the
    /// process is per-monitor DPI aware), on top of every window that isn't topmost. Nothing to do
    /// when it's already there.
    pub fn place(&mut self, client: Rect) -> Result<(), String> {
        if self.placed == Some(client) {
            return Ok(());
        }
        // From the first try on it may be resized, whether or not the place holds.
        self.sized = true;
        let hwnd = self.hwnd();
        // A pixel higher and taller than `client`, for winit's shift of the client area.
        let Rect { x, y, w, h } = place::window_for(client);
        let mut got = Rect::default();
        // Onto a monitor with another scale, winit resizes the window to keep its size in points.
        // The second try starts on that monitor, so it keeps.
        for _ in 0..2 {
            unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE) }
                .map_err(|e| code(&e))?;
            crate::counts::resized();
            got = self.client().map_err(|e| code(&e))?;
            if place::covers(got, client) {
                self.clip(client);
                self.placed = Some(client);
                return Ok(());
            }
        }
        Err(format!("it went to {}x{} at {},{}", got.w, got.h, got.x, got.y))
    }

    /// Its client area, in screen pixels.
    fn client(&self) -> windows::core::Result<Rect> {
        let hwnd = self.hwnd();
        let (mut corner, mut size) = (POINT::default(), RECT::default());
        unsafe {
            ClientToScreen(hwnd, &raw mut corner).ok()?;
            GetClientRect(hwnd, &raw mut size)?;
        }
        Ok(Rect { x: corner.x, y: corner.y, w: size.right - size.left, h: size.bottom - size.top })
    }

    /// Show only the part of the window over `client`. The 1-px strip above the client area would
    /// draw a line on what's above League: its frame in Windowed mode, or the bottom of a monitor
    /// above. Windows owns the region once it takes it; one it refuses is freed, and the overlay
    /// goes on without.
    fn clip(&self, client: Rect) {
        let Rect { x, y, w, h } = place::region_for(client);
        unsafe {
            let region = CreateRectRgn(x, y, x.saturating_add(w), y.saturating_add(h));
            if !region.is_invalid() && SetWindowRgn(self.hwnd(), Some(region), true) == 0 {
                let _ = DeleteObject(region.into());
            }
        }
    }

    /// Show it without activating it, and say whether it's shown. winit writes the styles whole
    /// whenever it changes one of its own, so they're checked first; without them it stays hidden.
    pub fn show(&mut self) -> bool {
        if !self.shown && self.keep_styles().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd(), SW_SHOWNOACTIVATE);
            }
            self.shown = true;
            self.retry.shown();
        }
        self.shown
    }

    /// Hide it, and shrink it to 1x1 where it is, so its GL and DWM surfaces give back their memory
    /// while it's hidden. Its place is forgotten: the next show places it first, which sets its
    /// size and region again. The resize makes eframe run the window's pass again, and that pass
    /// finds it hidden and not placed: with nothing to draw, it does nothing. A window that's shown,
    /// or may be big, is shrunk. A shrunk hidden one is left alone, so hiding can't feed itself a
    /// loop of resizes and passes.
    pub fn hide(&mut self) {
        if self.shown || self.sized {
            let hwnd = self.hwnd();
            let shrunk = unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
                SetWindowPos(hwnd, None, 0, 0, 1, 1, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE).is_ok()
            };
            if shrunk {
                crate::counts::resized();
            }
            (self.shown, self.placed) = (false, None);
            // A shrink that failed sent no resize: the next hide tries again.
            self.sized &= !shrunk;
        }
    }

    /// Windows wouldn't place it over `client`, or show it there: hide it, shrunk, and have that rect
    /// wait before it's asked for again (`PlaceRetry`). How long, for a pass at the wait's end.
    pub fn refused(&mut self, client: Rect, now: Instant) -> Duration {
        self.hide();
        self.retry.refused(client, now)
    }
}

impl Affinity for OverlayWindow {
    fn shown(&self) -> bool {
        self.shown
    }

    /// Ask Windows to keep the window out of every screen capture, Augur's own reader included.
    /// Only after `protect`: a window made layered with SetWindowLong, as winit does, is refused
    /// with ERROR_NOT_ENOUGH_MEMORY (0x80070008) until its layered attributes are set (Microsoft's
    /// answer on the MSDN forum, 2019, "[Win32] SetWindowDisplayAffinity").
    fn exclude(&self) -> Outcome {
        let hwnd = self.hwnd();
        if let Err(e) = unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } {
            return Outcome::Refused(code(&e));
        }
        // Before Windows 10 version 2004 the call works but acts as WDA_MONITOR, which shows the
        // window black in captures: the reader would see black cards. Read back, and set any other
        // affinity back to none, so the window is captured as it is and its marks get blanked.
        let mut affinity = 0u32;
        let read = unsafe { GetWindowDisplayAffinity(hwnd, &raw mut affinity) };
        let kept = read.is_ok() && affinity == WDA_EXCLUDEFROMCAPTURE.0;
        let reset = kept || unsafe { SetWindowDisplayAffinity(hwnd, WDA_NONE) }.is_ok();
        match read {
            Err(e) => Outcome::Unread { code: code(&e), reset },
            Ok(()) if !kept => Outcome::Other { affinity, reset },
            Ok(()) => Outcome::Excluded,
        }
    }

    fn kept_out(&self) -> bool {
        let mut affinity = 0u32;
        unsafe { GetWindowDisplayAffinity(self.hwnd(), &raw mut affinity) }.is_ok()
            && affinity == WDA_EXCLUDEFROMCAPTURE.0
    }

    /// "Windows 10.0.19045, ex-style 0x080800a8".
    fn system(&self) -> String {
        let mut v =
            OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        let build = if unsafe { RtlGetVersion(&raw mut v) }.is_ok() {
            format!("Windows {}.{}.{}", v.dwMajorVersion, v.dwMinorVersion, v.dwBuildNumber)
        } else {
            "Windows build unknown".to_string()
        };
        let style = unsafe { GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE) } as u32;
        format!("{build}, ex-style {style:#010x}")
    }
}

/// The error's code, like 0x80070005.
fn code(e: &windows::core::Error) -> String {
    format!("{:#010x}", e.code().0)
}
