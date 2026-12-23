//! The spells window: in a Mayhem champion select, the spells for your champion in a window of its
//! own beside the League client, or in a strip above it, below it or over its corner. It's on top,
//! takes clicks and never takes the focus. A click on a pair asks the game loop to set those spells
//! (`Shared.spell_clicks`); the loop's answer comes back in `Lobby.set`. Its HWND is found and kept
//! like the overlay's (`win::overlay`), without the capture exclusion: champion select isn't read.
//! Windows only; where it goes and how its rows look are pure (`augur_ui::shell`). Use it on the UI
//! thread only.

use crate::win::overlay::OverlayWindow;
use augur_ui::lobby;
use augur_ui::overlay::ItemIcons;
use augur_ui::shell::{
    InFlight, OverlayStep, RowPress, SPELLS_TITLE, Shared, overlay_steps, row_at, row_cursor, row_states,
    spells_id, spells_rect, spells_where,
};
use eframe::egui::{self, PointerButton, UiBuilder};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// How long eframe has to make the window, from the first look for it.
const WAIT: Duration = Duration::from_secs(5);

pub struct SpellsWindow {
    window: Option<OverlayWindow>,
    /// The first look for the window.
    since: Option<Instant>,
    /// It has to stay hidden: Windows can't keep it from the focus.
    unfit: bool,
    /// Said already: the window never came; a placement failed.
    missing_said: bool,
    place_said: bool,
    /// The rows' rects as last painted, for the pointer, and the pair each showed.
    rows: Vec<egui::Rect>,
    painted: Vec<[i64; 2]>,
    /// The primary button on the rows.
    press: RowPress,
    /// The click waiting for the game loop to handle it.
    in_flight: InFlight,
    /// To augur.log, through the game loop.
    log: mpsc::Sender<String>,
}

impl SpellsWindow {
    pub fn new(log: mpsc::Sender<String>) -> SpellsWindow {
        SpellsWindow {
            window: None,
            since: None,
            unfit: false,
            missing_said: false,
            place_said: false,
            rows: Vec::new(),
            painted: Vec::new(),
            press: RowPress::default(),
            in_flight: InFlight::default(),
            log,
        }
    }

    /// The window is gone with the lobby (egui closes a viewport a pass leaves out): forget it, so
    /// the next champion select finds its new one.
    pub fn forget(&mut self) {
        if self.since.is_some() {
            *self = SpellsWindow::new(self.log.clone());
        }
    }

    /// Until the window is found: look for it, and keep it from taking the focus.
    fn look(&mut self, now: Instant) {
        if self.window.is_some() || self.unfit {
            return;
        }
        let since = *self.since.get_or_insert(now);
        match OverlayWindow::find(SPELLS_TITLE) {
            Some(mut window) => match window.protect() {
                Ok(()) => self.window = Some(window),
                // Not layered, so only the focus styles can fail.
                Err(_) => {
                    window.hide();
                    self.unfit = true;
                    let _ = self.log.send(
                        "The spells window can't be kept from taking the focus; it stays hidden".into(),
                    );
                }
            },
            None if !self.missing_said && now.saturating_duration_since(since) >= WAIT => {
                self.missing_said = true;
                let _ = self.log.send("The spells window couldn't be created".into());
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
        let awaited = self.window.is_none() && !self.unfit && !self.missing_said;
        awaited.then(|| WAIT.saturating_sub(now.saturating_duration_since(since)))
    }

    /// One pass of the window: hide it unless the League client is in front and not minimized;
    /// else place it where `spells_where` says, show it on the pass after a placement (as the
    /// overlay window does, so it shows at its new size), take the pointer and paint the rows.
    pub fn pass(&mut self, ui: &mut egui::Ui, shared: &Mutex<Shared>, icons: &Mutex<ItemIcons>) {
        let now = Instant::now();
        // The lock goes before any Win32 call or painting. New icons are taken by whichever of this
        // window and the overlay window passes first: both draw with them.
        let (lobby, new_icons) = {
            let mut shared = Shared::lock(shared);
            (shared.lobby.clone(), shared.icons.take())
        };
        if let Some(new_icons) = new_icons {
            *lock(icons) = ItemIcons::new(new_icons);
        }
        self.look(now);
        if self.window.is_none() {
            // Looked for again by the end of the wait; after that, no more passes for it.
            if let Some(left) = self.waiting(now) {
                ui.ctx().request_repaint_after(left.max(Duration::from_millis(250)));
            }
            return;
        }
        let client = lobby.as_ref().and_then(|l| l.client).filter(|c| c.foreground && !c.minimized);
        let (Some(lobby), Some(client), Some(window)) = (lobby, client, self.window.as_mut()) else {
            if let Some(window) = self.window.as_mut() {
                window.hide();
            }
            (self.press, self.rows, self.painted) = (RowPress::default(), Vec::new(), Vec::new());
            self.in_flight.clear();
            return;
        };
        let at = spells_where(&client, lobby::panel_size(&lobby.spells), lobby::STRIP_HEIGHT);
        let layout = at.layout();
        let size = lobby::size(ui.ctx(), &lobby.spells, layout);
        let rect = spells_rect(at, &client, size);
        let mut paint = false;
        let at = window.at(Some(rect), now);
        // A rect Windows refused waits; every pass that waits asks for the one at the wait's end (eframe
        // keeps only the latest pass's request).
        if let Some(left) = at.wait {
            ui.ctx().request_repaint_after_for(left, spells_id());
        }
        for step in overlay_steps(Some(rect), at) {
            match step {
                OverlayStep::Hide => window.hide(),
                OverlayStep::Place(rect) => {
                    if let Err(code) = window.place(rect) {
                        ui.ctx().request_repaint_after_for(window.refused(rect, now), spells_id());
                        if !self.place_said {
                            self.place_said = true;
                            let _ = self.log.send(format!(
                                "The spells window couldn't be placed beside the client ({code})"
                            ));
                        }
                        return;
                    }
                    // The next pass shows it, at its new size.
                    ui.ctx().request_repaint_of(spells_id());
                }
                OverlayStep::Show if !window.show() => {
                    ui.ctx().request_repaint_after_for(window.refused(rect, now), spells_id());
                    return;
                }
                OverlayStep::Show => {}
                OverlayStep::Paint => paint = true,
            }
        }
        if !paint {
            return;
        }
        // The pointer, against the rows as last painted: a click is a press and a release on the
        // same row, read from this pass's events so a quick one isn't missed.
        let (hover, events) = ui.input(|i| {
            let events: Vec<(egui::Pos2, bool)> = i
                .events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::PointerButton { pos, button: PointerButton::Primary, pressed, .. } => {
                        Some((*pos, *pressed))
                    }
                    _ => None,
                })
                .collect();
            (i.pointer.hover_pos(), events)
        });
        let hover = hover.and_then(|p| row_at(&self.rows, p));
        // The pair the clicked row showed, not this pass's: the spells may have changed since.
        if let Some(row) = self.press.take(&self.rows, &events)
            && let Some(pair) = self.painted.get(row).copied()
        {
            Shared::lock(shared).spell_clicks.push(pair);
            self.in_flight.start(pair, now, lobby.answered);
        }
        self.in_flight.update(lobby.answered, now);
        let flying =
            self.in_flight.pair().and_then(|pair| lobby.spells.pairs.iter().position(|p| p.spells == pair));
        // While a click is in flight, the mark from an earlier one is stale.
        let set = if flying.is_some() { None } else { lobby.set };
        // A row takes a click: the pointer says so.
        ui.ctx().set_cursor_icon(row_cursor(hover));
        let states = row_states(&lobby.spells, set, hover, flying.or(self.press.held()));
        let area = egui::Rect::from_min_size(ui.max_rect().min, size);
        self.rows = lobby::paint(
            &mut ui.new_child(UiBuilder::new().max_rect(area)),
            &lobby.spells,
            layout,
            &states,
            &mut lock(icons),
        );
        self.painted = lobby.spells.pairs.iter().map(|p| p.spells).collect();
        // A click waiting for its answer: come back when its time is up, if none comes.
        if let Some(left) = self.in_flight.left(now) {
            ui.ctx().request_repaint_after(left);
        }
    }
}

/// The lock, even after a panic while it was held: the state is still good.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
