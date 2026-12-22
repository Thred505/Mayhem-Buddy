//! The League game window and GDI screen capture. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::geometry::Rect;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, HBITMAP, HDC, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
};
use windows::core::w;

/// The smallest client area taken for a game window.
const MIN_GAME: (i32, i32) = (640, 360);

/// The League game window: where its client area is on screen, whether it is the window in front,
/// and its handle.
pub struct GameWindow {
    pub rect: Rect,
    pub foreground: bool,
    /// Its handle (`process_of` gives the process that owns it).
    pub id: isize,
}

/// The League game window, or `None` without one, while it is hidden or minimized, or when its
/// client area is under 640x360.
pub fn game_window() -> Option<GameWindow> {
    unsafe {
        let hwnd = FindWindowW(w!("RiotWindowClass"), w!("League of Legends (TM) Client")).ok()?;
        if hwnd.is_invalid() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_err() || r.right < MIN_GAME.0 || r.bottom < MIN_GAME.1 {
            return None;
        }
        let mut p = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut p);
        Some(GameWindow {
            rect: Rect { x: p.x, y: p.y, w: r.right, h: r.bottom },
            foreground: GetForegroundWindow() == hwnd,
            id: hwnd.0 as isize,
        })
    }
}

/// The process that owns the window `id` (a `GameWindow`'s), or 0 when Windows can't say: the
/// window has closed since. A game may make a new window (a window-mode change may), but its
/// process lasts the game, and each game starts one of its own (`watch::Games`).
pub fn process_of(id: isize) -> u32 {
    let mut process = 0u32;
    // The call gives 0 when it fails; the process it wrote isn't to be trusted then.
    let thread = unsafe { GetWindowThreadProcessId(HWND(id as *mut _), Some(&raw mut process)) };
    if thread == 0 { 0 } else { process }
}

/// The memory DC and the bitmap a capture copies the screen into, kept from look to look while the
/// capture's size stays the same.
struct Kept {
    size: (i32, i32),
    mem: HDC,
    bmp: HBITMAP,
}

impl Drop for Kept {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.bmp.into());
            let _ = DeleteDC(self.mem);
        }
    }
}

/// Screen captures that keep their DC and bitmap while the size stays the same: a look makes and
/// frees no GDI objects. A failed copy or a new size lets them go; `release` too.
#[derive(Default)]
pub struct Capturer {
    kept: Option<Kept>,
}

impl Capturer {
    /// Copy a screen rect into `into` as BGRA, top row first. `false` when the copy fails.
    pub fn capture(&mut self, r: Rect, into: &mut Vec<u8>) -> bool {
        let ok = self.copy(r, into);
        if !ok {
            self.kept = None;
        }
        ok
    }

    /// Let go of the DC and the bitmap: the game is over.
    pub fn release(&mut self) {
        self.kept = None;
    }

    fn copy(&mut self, r: Rect, into: &mut Vec<u8>) -> bool {
        let (w, h) = (r.w, r.h);
        let Some(len) = crate::pixels::buffer_len(r) else { return false };
        unsafe {
            let screen = GetDC(Some(HWND::default()));
            if screen.is_invalid() {
                return false;
            }
            if self.kept.as_ref().is_none_or(|k| k.size != (w, h)) {
                // The old ones go first. Kept even when one failed, so `Drop` frees the other; the
                // copy below then fails.
                self.kept = None;
                let mem = CreateCompatibleDC(Some(screen));
                let bmp = CreateCompatibleBitmap(screen, w, h);
                self.kept = Some(Kept { size: (w, h), mem, bmp });
            }
            let Some(k) = self.kept.as_ref() else {
                ReleaseDC(Some(HWND::default()), screen);
                return false;
            };
            let old = SelectObject(k.mem, k.bmp.into());
            let ok = BitBlt(k.mem, 0, 0, w, h, Some(screen), r.x, r.y, SRCCOPY).is_ok();
            // GetDIBits needs the bitmap out of the DC first.
            SelectObject(k.mem, old);
            ReleaseDC(Some(HWND::default()), screen);
            if !ok {
                return false;
            }
            // Every byte is written below; a size that's the same leaves the buffer as it is.
            into.resize(len, 0);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // top-down rows
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB.0;
            let lines = GetDIBits(
                k.mem,
                k.bmp,
                0,
                h as u32,
                Some(into.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            lines == h
        }
    }
}
