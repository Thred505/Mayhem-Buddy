//! The real `Env`: the League client and game on this PC, the screen, and the mouse hook.

use super::{capture, client, client_window, hook::MouseHook};
use crate::run::{ClientWindow, Env, Window};
use augur_core::geometry::Rect;
use augur_core::localapi::{LIVE_PORT, LocalApi, QUICK, Response, SLOW};
use augur_core::riot::Lockfile;

pub struct WinEnv {
    api: LocalApi,
    hook: Option<MouseHook>,
    /// The cursor and the hook's event count at the last `hook_hears`; nothing since the last start
    /// or stop.
    heard: crate::run::Hearing,
    capturer: capture::Capturer,
}

impl WinEnv {
    pub fn new() -> WinEnv {
        WinEnv {
            api: LocalApi::new(),
            hook: None,
            heard: Default::default(),
            capturer: capture::Capturer::default(),
        }
    }
}

impl Env for WinEnv {
    fn lockfile(&mut self) -> Option<Lockfile> {
        client::lockfile()
    }

    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
        crate::counts::connected();
        // A game's match history is big and read only after the game, so it gets the long
        // deadline. The other reads are small, and the game loop waits on each.
        let deadline = if path.starts_with("/lol-match-history/") { SLOW } else { QUICK };
        self.api.get(lock.port, path, Some(&lock.password), deadline)
    }

    fn lcu_patch(&mut self, lock: &Lockfile, path: &str, json: &str) -> Result<Response, String> {
        crate::counts::connected();
        self.api.patch(lock.port, path, Some(&lock.password), json, QUICK)
    }

    fn live(&mut self, path: &str) -> Result<Response, String> {
        crate::counts::connected();
        self.api.get(LIVE_PORT, path, None, QUICK)
    }

    fn game_window(&mut self) -> Option<Window> {
        capture::game_window().map(|g| Window { rect: g.rect, foreground: g.foreground })
    }

    fn client_window(&mut self) -> Option<ClientWindow> {
        client_window::client_window()
    }

    fn capture(&mut self, r: Rect, into: &mut Vec<u8>) -> bool {
        self.capturer.capture(r, into)
    }

    fn release_capture(&mut self) {
        self.capturer.release();
    }

    fn listen_clicks(&mut self, on: bool) -> bool {
        self.heard = Default::default();
        if !on {
            self.hook = None;
        } else if self.hook.is_none() {
            self.hook = MouseHook::start();
        }
        self.hook.is_some()
    }

    fn clicks(&mut self) -> Vec<(i32, i32)> {
        self.hook.as_ref().map_or_else(Vec::new, MouseHook::drain)
    }

    fn hook_stats(&mut self) -> (u64, u32) {
        crate::win::hook::take_stats()
    }

    fn hook_hears(&mut self) -> bool {
        let Some(hook) = &self.hook else { return true };
        // The cursor first: a hook hears a move before Windows moves the cursor, so a move it heard
        // is counted by the time the cursor shows it.
        let now = crate::win::cursor().map(|c| (c, crate::win::hook::events()));
        let heard = self.heard.ask(now);
        hook.alive() && heard
    }
    fn resources(&mut self) -> Option<crate::resources::Resources> {
        super::resources()
    }
    fn memory(&mut self) -> Option<crate::resources::Memory> {
        Some(super::memory())
    }
    fn counts(&mut self) -> Option<crate::counts::Counts> {
        Some(crate::counts::now())
    }
    fn allocation(&mut self, base: usize) -> Option<crate::walk::AllocRead> {
        Some(super::allocation(base))
    }
    fn overlay_shown(&mut self) -> Option<bool> {
        super::overlay::seen().map(|seen| seen.is_up())
    }
    fn trim_heaps(&mut self) -> Result<std::time::Duration, String> {
        super::trim_heaps()
    }
    fn holders(&mut self, span: Option<crate::holders::Span>) -> Option<crate::holders::Holders> {
        Some(super::holders::holders(span))
    }
    fn outside_dlls(&mut self) -> Option<(Vec<String>, std::time::Duration)> {
        super::holders::outside_dlls()
    }
}
