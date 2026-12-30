//! Left clicks while the cards are up, from a low-level mouse hook (`WH_MOUSE_LL`). The hook only
//! records where the click was; it never blocks, changes or sends input. It lives on its own thread
//! with a message loop, from when the cards come up until they close, and through a hide until it
//! settles or ends.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostQuitMessage,
    PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_QUIT,
};

/// How many times the hook thread is asked to quit, this far apart, before it's not waited for.
const POST_TRIES: u32 = 5;
const POST_PAUSE: Duration = Duration::from_millis(20);

/// Mouse events the hook saw, and the most milliseconds any one reached it after it happened (by
/// the event's own time stamp; the clock's step is about 16 ms), since `take_stats`. Statics,
/// since the hook's callback has no state of its own. An old hook thread can count one last event
/// after a new one starts, which only adds one to the count.
static EVENTS: AtomicU64 = AtomicU64::new(0);
static SLOWEST: AtomicU32 = AtomicU32::new(0);

/// The counts since the last call, and start them again.
pub fn take_stats() -> (u64, u32) {
    (EVENTS.swap(0, Ordering::Relaxed), SLOWEST.swap(0, Ordering::Relaxed))
}

/// Mouse events counted since the last `take_stats`, left counting.
pub fn events() -> u64 {
    EVENTS.load(Ordering::Relaxed)
}

thread_local! {
    /// Where the hook thread's callback sends clicks.
    static CLICKS: RefCell<Option<Sender<(i32, i32)>>> = const { RefCell::new(None) };
    /// Set when the hook is dropped, for a thread whose quit couldn't be posted.
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // Dropped: the quit is asked for from here, on the hook's own thread. `PostQuitMessage` only
    // marks it as due, so a full queue can't refuse it, and the loop then ends and unhooks.
    if STOP.with(|s| s.borrow().as_ref().is_some_and(|stop| stop.load(Ordering::SeqCst))) {
        unsafe { PostQuitMessage(0) };
    }
    if code >= 0 {
        // Per-monitor aware screen pixels, the same as the capture's.
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        // Every message, moves too: count it, and how late it came. Two atomics and a clock read.
        EVENTS.fetch_add(1, Ordering::Relaxed);
        let late = unsafe { GetTickCount() }.wrapping_sub(info.time);
        if late < 60_000 {
            SLOWEST.fetch_max(late, Ordering::Relaxed);
        }
        if wparam.0 as u32 == WM_LBUTTONDOWN {
            CLICKS.with(|c| {
                if let Some(tx) = c.borrow().as_ref() {
                    let _ = tx.send((info.pt.x, info.pt.y));
                }
            });
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

pub struct MouseHook {
    thread: u32,
    join: Option<JoinHandle<()>>,
    clicks: Receiver<(i32, i32)>,
    stop: Arc<AtomicBool>,
    /// Set by the thread once its message loop has ended and the hook is off.
    ended: Arc<AtomicBool>,
}

impl MouseHook {
    /// `None` when Windows refused the hook.
    pub fn start() -> Option<MouseHook> {
        let (tx, clicks) = channel();
        let (ready_tx, ready) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let thread_ended = ended.clone();
        // No thread for the hook is a refused hook.
        let join = std::thread::Builder::new()
            .name("mouse hook".into())
            .spawn(move || unsafe {
                // A low-level hook that answers late stalls the mouse for the whole desktop (and
                // Windows drops a hook that takes too long), so this thread is first in line.
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                CLICKS.with(|c| *c.borrow_mut() = Some(tx));
                STOP.with(|s| *s.borrow_mut() = Some(thread_stop));
                let mut msg = MSG::default();
                // Make the thread's message queue before anyone posts to it.
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                let module = GetModuleHandleW(None).ok().map(|m| m.into());
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0);
                let _ = ready_tx.send(hook.is_ok().then(|| GetCurrentThreadId()));
                let Ok(hook) = hook else { return };
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(hook);
                thread_ended.store(true, Ordering::SeqCst);
            })
            .ok()?;
        match ready.recv() {
            Ok(Some(thread)) => Some(MouseHook { thread, join: Some(join), clicks, stop, ended }),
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

    /// The hook's thread is still in its message loop: it ends on a quit, or when Windows fails its
    /// messages.
    pub fn alive(&self) -> bool {
        !self.ended.load(Ordering::SeqCst)
    }
}

impl Drop for MouseHook {
    /// Ask the thread to quit, and wait for it to. A post Windows refuses (with a full queue, for
    /// one) is tried a few more times. If it still fails, the thread isn't waited for, as the wait
    /// could freeze the game loop that drops this for good. The stop flag, set first, still ends
    /// it: the hook's next mouse event asks for the quit itself, and the hook comes off. A thread
    /// that has already ended is only joined.
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let posted = !self.alive()
            || (0..POST_TRIES).any(|n| {
                if n > 0 {
                    std::thread::sleep(POST_PAUSE);
                }
                unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) }.is_ok()
            });
        // Without the post, the handle is dropped unjoined, which lets the thread go.
        if posted && let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}
