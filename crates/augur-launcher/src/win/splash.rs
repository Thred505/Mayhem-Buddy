//! The splash window: a small borderless window in the startup window's colours, painted with GDI
//! from `augur_launcher::splash::lines`, read off the shared `Status` every 50 ms. It runs on the
//! calling thread until the update is over.

use augur_launcher::splash::{Closing, Lines, lines};
use augur_launcher::status::Status;
use std::cell::{Cell, RefCell};
use std::time::Instant;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FW_SEMIBOLD,
    FillRect, HDC, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, ScreenToClient,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT, UpdateWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetCursorPos, GetMessageW, GetWindowLongPtrW, IDC_ARROW, IDC_HAND, IsWindow, LoadCursorW, LoadIconW, MSG,
    PostQuitMessage, RegisterClassExW, SPI_GETWORKAREA, SW_SHOW, SWP_NOACTIVATE, SWP_NOZORDER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW,
    WS_POPUP,
};
use windows::core::{PCWSTR, w};

/// The startup window's palette (augur-ui's theme): BG, TEXT, SUB, the bar's track and fill.
const BG: COLORREF = rgb(0x0c, 0x11, 0x16);
const TEXT: COLORREF = rgb(0xf2, 0xed, 0xe8);
const SUB: COLORREF = rgb(0x9a, 0xa5, 0xab);
const TRACK: COLORREF = rgb(0x18, 0x21, 0x28);
const INK: COLORREF = rgb(0xff, 0x4a, 0x3d);

/// Sizes at 100 % scaling, in the startup window's proportions.
const WIDTH: i32 = 340;
const HEIGHT: i32 = 128;
const MARGIN_X: i32 = 28;

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(r as u32 | (g as u32) << 8 | (b as u32) << 16)
}

/// What the window keeps between messages. It lives on `show`'s stack, and the window always ends
/// before `show` returns; the window procedure only borrows it, so every field that changes is a
/// `Cell` (the procedure can be re-entered, from `BeginPaint` or `DestroyWindow`).
struct State<'a> {
    status: &'a Status,
    closing: RefCell<Closing>,
    /// Monitor scale: 1.0 at 96 DPI.
    scale: Cell<f32>,
    /// Where the button was last painted, to hit-test clicks.
    button: Cell<Option<RECT>>,
    /// A press began on the button: only a release on it too is a click.
    pressed: Cell<bool>,
}

/// Show the splash until `status` says the update is over (or the new app has had its time).
pub fn show(status: &Status) {
    let state = State {
        status,
        closing: RefCell::new(Closing::default()),
        scale: Cell::new(1.0),
        button: Cell::new(None),
        pressed: Cell::new(false),
    };
    unsafe {
        let Ok(module) = GetModuleHandleW(None) else { return };
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: module.into(),
            // The exe's icon (resource 1, from build.rs) for the taskbar.
            hIcon: LoadIconW(Some(module.into()), PCWSTR(1 as _)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("AugurLauncherSplash"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        // Made hidden on the primary monitor, then sized for its DPI, given Windows 11's corners and
        // no border, and shown.
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_APPWINDOW,
            w!("AugurLauncherSplash"),
            w!("Augur"),
            WS_POPUP,
            0,
            0,
            WIDTH,
            HEIGHT,
            None,
            None,
            Some(module.into()),
            Some(&raw const state as _),
        ) else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd);
        let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };
        state.scale.set(scale);
        let (w, h) = (px(WIDTH, scale), px(HEIGHT, scale));
        let mut work = RECT::default();
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some(&raw mut work as _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        let (x, y) = ((work.left + work.right - w) / 2, (work.top + work.bottom - h) / 2);
        let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        // Rounded corners and no outline where Windows 11 offers them; elsewhere these do nothing.
        let round = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &raw const round as _,
            std::mem::size_of_val(&round) as u32,
        );
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &raw const no_border as _,
            std::mem::size_of_val(&no_border) as u32,
        );
        // Without its timer the splash would never close.
        if SetTimer(Some(hwnd), 1, 50, None) == 0 {
            let _ = DestroyWindow(hwnd);
            return;
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, None, 0, 0).0 {
                0 | -1 => break,
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        // However the loop ended, the window goes before `state` does.
        if IsWindow(Some(hwnd)).as_bool() {
            let _ = DestroyWindow(hwnd);
        }
    }
}

fn px(points: i32, scale: f32) -> i32 {
    (points as f32 * scale).round() as i32
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_NCCREATE {
            let create = lparam.0 as *const CREATESTRUCTW;
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const State;
        if state.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &*state;
        match msg {
            WM_TIMER => {
                let close = state.closing.borrow_mut().should_close(state.status.phase(), Instant::now());
                if close {
                    let _ = DestroyWindow(hwnd);
                } else {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                LRESULT(0)
            }
            WM_PAINT => {
                paint(hwnd, state);
                LRESULT(0)
            }
            // Everything is painted in WM_PAINT, so no flicker from an erase.
            WM_ERASEBKGND => LRESULT(1),
            WM_LBUTTONDOWN => {
                let on = on_button(state, client_point(lparam));
                state.pressed.set(on);
                if on {
                    SetCapture(hwnd);
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if state.pressed.replace(false) {
                    let _ = ReleaseCapture();
                    if on_button(state, client_point(lparam)) {
                        state.status.ask_skip();
                    }
                }
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let mut at = POINT::default();
                let over = GetCursorPos(&mut at).is_ok()
                    && ScreenToClient(hwnd, &mut at).as_bool()
                    && on_button(state, at);
                if over {
                    SetCursor(LoadCursorW(None, IDC_HAND).ok());
                    return LRESULT(1);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            // Esc and Alt+F4 are a Skip (or Cancel); the window closes when the work is done.
            WM_KEYDOWN if wparam.0 == usize::from(VK_ESCAPE.0) => {
                state.status.ask_skip();
                LRESULT(0)
            }
            WM_CLOSE => {
                state.status.ask_skip();
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            // `state` belongs to `show`; the window only lets go of it.
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// The client-area point of a mouse message.
fn client_point(lparam: LPARAM) -> POINT {
    POINT { x: (lparam.0 & 0xffff) as i16 as i32, y: ((lparam.0 >> 16) & 0xffff) as i16 as i32 }
}

fn on_button(state: &State, at: POINT) -> bool {
    state.button.get().is_some_and(|b| inside(&b, at))
}

fn inside(r: &RECT, p: POINT) -> bool {
    p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
}

/// Paint the splash off-screen, then copy it in one go.
fn paint(hwnd: HWND, state: &State) {
    let l: Lines = lines(state.status);
    let s = state.scale.get();
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let screen = BeginPaint(hwnd, &mut ps);
        let (w, h) = (px(WIDTH, s), px(HEIGHT, s));
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let old_bitmap = SelectObject(dc, bitmap.into());
        fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, BG);
        let _ = SetBkMode(dc, TRANSPARENT);
        let (left, right) = (px(MARGIN_X, s), w - px(MARGIN_X, s));

        let strong = font(18.0 * s, true);
        let ui = font(13.0 * s, false);
        let old_font = SelectObject(dc, strong.into());
        text(dc, &l.status, RECT { left, top: px(24, s), right, bottom: px(50, s) }, TEXT, DT_LEFT);
        SelectObject(dc, ui.into());
        text(dc, &l.detail, RECT { left, top: px(53, s), right, bottom: px(71, s) }, SUB, DT_LEFT);

        // The 3 px bar, as in the startup window.
        let track = RECT { left, top: px(82, s), right, bottom: px(82, s) + px(3, s).max(2) };
        fill(dc, track, TRACK);
        let filled = left + ((right - left) as f32 * l.bar).round() as i32;
        fill(dc, RECT { right: filled, ..track }, INK);

        state.button.set(None);
        if let Some(button) = l.button {
            let area = RECT { left: right - px(80, s), top: px(94, s), right, bottom: px(116, s) };
            text(dc, button, area, SUB, DT_RIGHT);
            state.button.set(Some(RECT { left: area.left - px(8, s), right: area.right + px(8, s), ..area }));
        }

        let _ = BitBlt(screen, 0, 0, w, h, Some(dc), 0, 0, SRCCOPY);
        SelectObject(dc, old_font);
        SelectObject(dc, old_bitmap);
        let _ = DeleteObject(strong.into());
        let _ = DeleteObject(ui.into());
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        let _ = EndPaint(hwnd, &ps);
    }
}

fn fill(dc: HDC, r: RECT, colour: COLORREF) {
    unsafe {
        let brush = CreateSolidBrush(colour);
        FillRect(dc, &r, brush);
        let _ = DeleteObject(brush.into());
    }
}

/// Segoe UI at `size` pixels: Semibold for the status, regular for the rest.
fn font(size: f32, strong: bool) -> HFONT {
    unsafe {
        CreateFontW(
            -(size.round() as i32),
            0,
            0,
            0,
            if strong { FW_SEMIBOLD.0 as i32 } else { FW_NORMAL.0 as i32 },
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            DEFAULT_PITCH.0 as u32,
            w!("Segoe UI"),
        )
    }
}

fn text(
    dc: HDC,
    s: &str,
    mut r: RECT,
    colour: COLORREF,
    align: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        SetTextColor(dc, colour);
        DrawTextW(dc, &mut wide, &mut r, align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
}
