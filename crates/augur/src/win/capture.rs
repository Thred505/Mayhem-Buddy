//! The League game window and GDI screen capture. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::geometry::Rect;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClientRect, GetForegroundWindow, IsWindowVisible,
};
use windows::core::w;

/// The smallest client area taken for a game window.
const MIN_GAME: (i32, i32) = (640, 360);

/// The League game window: where its client area is on screen, and whether it is the window in
/// front.
pub struct GameWindow {
    pub rect: Rect,
    pub foreground: bool,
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
        })
    }
}

/// The bytes of a `w` by `h` BGRA bitmap, or `None` for a size that is empty or doesn't fit.
fn buffer_len(w: i32, h: i32) -> Option<usize> {
    let (w, h) = (usize::try_from(w).ok()?, usize::try_from(h).ok()?);
    if w == 0 || h == 0 {
        return None;
    }
    w.checked_mul(h)?.checked_mul(4)
}

/// Copy a screen rect as BGRA, top row first. `None` when the copy fails.
pub fn capture(r: Rect) -> Option<Vec<u8>> {
    let (w, h) = (r.w, r.h);
    let len = buffer_len(w, h)?;
    unsafe {
        let screen = GetDC(Some(HWND::default()));
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), r.x, r.y, SRCCOPY).is_ok();
        // GetDIBits needs the bitmap out of the DC first.
        SelectObject(mem, old);
        // The pixels are allocated only for a copy that worked, and only if the memory is there.
        let mut buf = Vec::new();
        let mut lines = 0;
        if ok && buf.try_reserve_exact(len).is_ok() {
            buf.resize(len, 0u8);
            let mut info = BITMAPINFO::default();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = w;
            info.bmiHeader.biHeight = -h; // top-down rows
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB.0;
            lines =
                GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        }
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(Some(HWND::default()), screen);
        (ok && lines == h).then_some(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buffer_size_is_checked() {
        assert_eq!(buffer_len(1920, 1080), Some(1920 * 1080 * 4));
        assert_eq!(buffer_len(0, 10), None);
        assert_eq!(buffer_len(-1, 10), None);
        assert_eq!(buffer_len(10, -1), None);
        if usize::BITS == 32 {
            assert_eq!(buffer_len(i32::MAX, i32::MAX), None);
        }
    }
}
