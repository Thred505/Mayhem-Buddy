//! The League game window and GDI screen capture. Adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).

use augur_core::geometry::Rect;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClientRect};
use windows::core::w;

/// The screen rect of the League game's client area, or `None` without a game window (or while it
/// is minimized).
pub fn game_window() -> Option<Rect> {
    unsafe {
        let hwnd = FindWindowW(w!("RiotWindowClass"), w!("League of Legends (TM) Client")).ok()?;
        if hwnd.is_invalid() {
            return None;
        }
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_err() || r.right <= 0 || r.bottom <= 0 {
            return None;
        }
        let mut p = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut p);
        Some(Rect { x: p.x, y: p.y, w: r.right, h: r.bottom })
    }
}

/// Copy a screen rect as BGRA, top row first. `None` when the copy fails.
pub fn capture(r: Rect) -> Option<Vec<u8>> {
    let (w, h) = (r.w, r.h);
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen = GetDC(Some(HWND::default()));
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), r.x, r.y, SRCCOPY).is_ok();
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h; // top-down rows
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        info.bmiHeader.biCompression = BI_RGB.0;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        // GetDIBits needs the bitmap out of the DC first.
        SelectObject(mem, old);
        let lines = if ok {
            GetDIBits(mem, bmp, 0, h as u32, Some(buf.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS)
        } else {
            0
        };
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(Some(HWND::default()), screen);
        (lines == h).then_some(buf)
    }
}
