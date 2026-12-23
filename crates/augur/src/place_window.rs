//! The box window: while Options places the tracker on screen ("Place on screen"), a plain box the
//! tracker's size on the Options window's monitor, dragged by the pointer. It's on top, takes clicks
//! and never takes the focus: Options keeps the keys. Made only while placing, so it never takes a
//! click otherwise. Its HWND is found and kept like the spells window's. Windows only; the box and its
//! drag are pure (`augur_ui::place_live`). Use it on the UI thread only.

use crate::app::OptionsState;
use crate::win::overlay::OverlayWindow;
use augur_core::geometry::Rect;
use augur_ui::options::{OPTIONS_TITLE, Options, box_shows, options_id};
use augur_ui::place_live::{Placer, box_rect};
use augur_ui::shell::{OverlayStep, PLACE_TITLE, Shared, overlay_steps, place_id};
use eframe::egui;
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// How long eframe has to make the window, from the first look for it.
const WAIT: Duration = Duration::from_secs(5);

pub struct PlaceWindow {
    window: Option<OverlayWindow>,
    /// The first look for the window.
    since: Option<Instant>,
    /// It has to stay hidden: Windows can't keep it from the focus.
    unfit: bool,
    /// Said already: the window never came.
    missing_said: bool,
    /// The monitor, read at this placing's first pass with the window: `Some(None)` when Windows
    /// didn't say.
    frame: Option<Option<Rect>>,
    /// Said already: no monitor; a placement failed.
    frame_said: bool,
    place_said: bool,
    /// The primary button on the box.
    placer: Placer,
    /// To augur.log, through the game loop.
    log: mpsc::Sender<String>,
}

impl PlaceWindow {
    pub fn new(log: mpsc::Sender<String>) -> PlaceWindow {
        PlaceWindow {
            window: None,
            since: None,
            unfit: false,
            missing_said: false,
            frame: None,
            frame_said: false,
            place_said: false,
            placer: Placer::default(),
            log,
        }
    }

    /// The window is gone with the placing (egui closes a viewport a pass leaves out): forget it,
    /// so the next placing finds its new one, on the monitor Options is on then.
    pub fn forget(&mut self) {
        if self.since.is_some() {
            *self = PlaceWindow::new(self.log.clone());
        }
    }

    /// Until the window is found: look for it, and keep it from taking the focus.
    fn look(&mut self, now: Instant) {
        if self.window.is_some() || self.unfit {
            return;
        }
        let since = *self.since.get_or_insert(now);
        match OverlayWindow::find(PLACE_TITLE) {
            Some(mut window) => match window.protect() {
                Ok(()) => self.window = Some(window),
                // Not layered, so only the focus styles can fail.
                Err(_) => {
                    window.hide();
                    self.unfit = true;
                    let _ = self.log.send(
                        "Place on screen: the box can't be kept from taking the focus; it stays hidden"
                            .into(),
                    );
                }
            },
            None if !self.missing_said && now.saturating_duration_since(since) >= WAIT => {
                self.missing_said = true;
                let _ = self.log.send("Place on screen: the box couldn't be created".into());
            }
            None => {}
        }
    }

    /// The window isn't found yet: eframe may be making it in this pass.
    pub fn awaited(&self) -> bool {
        self.window.is_none() && !self.unfit && !self.missing_said
    }

    /// While the window is still awaited at `now`: how long until it counts as never made.
    fn waiting(&self, now: Instant) -> Option<Duration> {
        let since = self.since?;
        self.awaited().then(|| WAIT.saturating_sub(now.saturating_duration_since(since)))
    }

    /// One pass: the box where the Options window's draft says, on that monitor, shown on the pass
    /// after a placement (as the spells window is); a drag on it moves the draft, and Options and the
    /// box draw again. Hidden while a game is on, whether or not the Options window's pass has run.
    pub fn pass(&mut self, ui: &mut egui::Ui, options: &Mutex<OptionsState>, shared: &Mutex<Shared>) {
        let now = Instant::now();
        self.look(now);
        if self.window.is_none() {
            // Looked for again by the end of the wait; after that, no more passes for it.
            if let Some(left) = self.waiting(now) {
                ui.ctx().request_repaint_after(left.max(Duration::from_millis(250)));
            }
            return;
        }
        let frame = *self.frame.get_or_insert_with(|| crate::win::monitor(OPTIONS_TITLE));
        if frame.is_none() && !self.frame_said {
            self.frame_said = true;
            let _ = self.log.send("Place on screen: no monitor to show the box on".into());
        }
        // Locks: this window's (held by the caller), then OptionsState, then Shared.
        let choice = {
            let options = lock(options);
            let placing = options.content.as_ref().is_some_and(Options::placing);
            let status = Shared::lock(shared).view.status;
            options.content.as_ref().filter(|_| box_shows(placing, status)).map(Options::choice)
        };
        let target = frame.zip(choice).and_then(|(f, c)| box_rect(f, &c));
        let Some(window) = self.window.as_mut() else { return };
        let mut paint = false;
        let at = window.at(target, now);
        // A rect Windows refused waits; every pass that waits asks for the one at the wait's end (eframe
        // keeps only the latest pass's request).
        if let Some(left) = at.wait {
            ui.ctx().request_repaint_after_for(left, place_id());
        }
        for step in overlay_steps(target, at) {
            match step {
                OverlayStep::Hide => window.hide(),
                OverlayStep::Place(rect) => {
                    if let Err(code) = window.place(rect) {
                        ui.ctx().request_repaint_after_for(window.refused(rect, now), place_id());
                        if !self.place_said {
                            self.place_said = true;
                            let _ = self
                                .log
                                .send(format!("Place on screen: the box couldn't be placed ({code})"));
                        }
                        return;
                    }
                    // The next pass shows it, at its new size.
                    ui.ctx().request_repaint_of(place_id());
                }
                OverlayStep::Show if !window.show() => {
                    if let Some(rect) = target {
                        ui.ctx().request_repaint_after_for(window.refused(rect, now), place_id());
                    }
                    return;
                }
                OverlayStep::Show => {}
                OverlayStep::Paint => paint = true,
            }
        }
        let (true, Some(frame), Some(choice)) = (paint, frame, choice) else { return };
        if let Some(at) = self.placer.pass(ui, frame, &choice, crate::win::cursor()) {
            if let Some(content) = lock(options).content.as_mut() {
                content.place_on_screen(at);
            }
            ui.ctx().request_repaint_of(options_id());
            ui.ctx().request_repaint_of(place_id());
        }
    }
}

/// The lock, even after a panic while it was held: the state is still good.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
