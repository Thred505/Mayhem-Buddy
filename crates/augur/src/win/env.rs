//! The real `Env`: the League client and game on this PC, the screen, and the mouse hook.

use super::{capture, client, hook::MouseHook};
use crate::run::{Env, Window};
use augur_core::geometry::Rect;
use augur_core::localapi::{LIVE_PORT, LocalApi, Response};
use augur_core::riot::Lockfile;

pub struct WinEnv {
    api: LocalApi,
    hook: Option<MouseHook>,
}

impl WinEnv {
    pub fn new() -> WinEnv {
        WinEnv { api: LocalApi::new(), hook: None }
    }
}

impl Env for WinEnv {
    fn lockfile(&mut self) -> Option<Lockfile> {
        client::lockfile()
    }

    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
        self.api.get(lock.port, path, Some(&lock.password))
    }

    fn live(&mut self, path: &str) -> Result<Response, String> {
        self.api.get(LIVE_PORT, path, None)
    }

    fn game_window(&mut self) -> Option<Window> {
        capture::game_window().map(|g| Window { rect: g.rect, foreground: g.foreground })
    }

    fn capture(&mut self, r: Rect) -> Option<Vec<u8>> {
        capture::capture(r)
    }

    fn listen_clicks(&mut self, on: bool) -> bool {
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
}
