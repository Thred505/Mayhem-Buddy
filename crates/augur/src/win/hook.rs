//! Left clicks while the cards are up, from a low-level mouse hook (`WH_MOUSE_LL`). The hook only
//! records where the click was; it never blocks, changes or sends input. It lives on its own thread
//! with a message loop, from when the cards come up until they close.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_QUIT,
};

/// How many times the hook thread is asked to quit, this far apart, before it's let go.
const POST_TRIES: u32 = 5;
const POST_PAUSE: Duration = Duration::from_millis(20);

thread_local! {
    /// Where the hook thread's callback sends clicks.
    static CLICKS: RefCell<Option<Sender<(i32, i32)>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == WM_LBUTTONDOWN {
        // Per-monitor aware screen pixels, the same as the capture's.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        CLICKS.with(|c| {
            if let Some(tx) = c.borrow().as_ref() {
                let _ = tx.send((info.pt.x, info.pt.y));
            }
        });
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub struct MouseHook {
    thread: u32,
    join: Option<JoinHandle<()>>,
    clicks: Receiver<(i32, i32)>,
}

impl MouseHook {
    /// `None` when Windows refused the hook.
    pub fn start() -> Option<MouseHook> {
        let (tx, clicks) = channel();
        let (ready_tx, ready) = channel();
        let join = std::thread::spawn(move || unsafe {
            // A low-level hook that answers late stalls the mouse for the whole desktop (and
            // Windows drops a hook that takes too long), so this thread is first in line.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            CLICKS.with(|c| *c.borrow_mut() = Some(tx));
            let mut msg = MSG::default();
            // Make the thread's message queue before anyone posts to it.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
            let module = GetModuleHandleW(None).ok().map(|m| m.into());
            let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
            let _ = ready_tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
            let Ok(hook) = hook else { return };
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
            let _ = UnhookWindowsHookEx(hook);
        });
        match ready.recv() {
            Ok(Some(thread)) => Some(MouseHook { thread, join: Some(join), clicks }),
            _ => {
                let _ = join.join();
                None
            }
        }
    }

    /// The clicks since the last call.
    pub fn drain(&self) -> Vec<(i32, i32)> {
        self.clicks.try_iter().collect()
    }
}

impl Drop for MouseHook {
    /// Ask the thread to quit, and wait for it to. A post Windows refuses (with a full queue, for
    /// one) is tried a few more times. If it still fails, the thread is let go and not waited for:
    /// it would never quit, and the wait would freeze the game loop that drops this for good. Its
    /// hook then stays on, unheard, until Augur ends.
    fn drop(&mut self) {
        let posted = (0..POST_TRIES).any(|n| {
            if n > 0 {
                std::thread::sleep(POST_PAUSE);
            }
            unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok()
        });
        // Without the post, the handle is dropped unjoined, which lets the thread go.
        if let Some(join) = self.join.take()
            && posted
        {
            let _ = join.join();
        }
    }
}
