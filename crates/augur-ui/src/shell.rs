//! The main window: the startup view first, then the main view. Worker threads write `Shared`;
//! each frame reads it, paints, and says what the window has to do: fit its content, gain its
//! title bar when the main view takes over, and keep its place on screen. Also the overlay
//! window's and the spells window's settings, which egui needs every pass, what the overlay covers
//! (the game's marks, or the bench's win rates over the League client in champion select), and where the spells window goes beside the League client.

use crate::lobby;
use crate::overlay::ItemIcons;
use crate::startup::{self, Startup};
use crate::status::{self, Action, View};
use crate::theme::{MAIN_WIDTH, STARTUP_WIDTH};
use augur_core::geometry::Rect;
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::overlay::Overlay;
use augur_core::settings::Choice;
use egui::{Pos2, Ui, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// While the startup view is up, it redraws this often, for its countdown and its minimum time.
pub const STARTUP_TICK: Duration = Duration::from_millis(250);

/// Turn egui's Ctrl and + / = / − / 0 zoom off. Augur's windows share one context, so a zoom keyed
/// in the main window or the Options window (the others never take the keyboard) would apply to all
/// of them: the spells window is sized from the monitor's scale alone, so its content would be cut
/// off, or a see-through part of it would take clicks.
pub fn no_keyboard_zoom(ctx: &egui::Context) {
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
}

/// Keep every window's title bar as the app sets it (dark). egui would otherwise send each window
/// the system's theme at the end of its first pass, after the app's own.
pub fn dark_title_bars(ctx: &egui::Context) {
    ctx.options_mut(|o| o.sync_window_theme = false);
}

/// The overlay window's title. Not "Augur": the one-Augur guard raises the window it finds by
/// that title, and that has to be the main one.
pub const OVERLAY_TITLE: &str = "Augur overlay";

/// The overlay's viewport id.
pub fn overlay_id() -> ViewportId {
    ViewportId::from_hash_of("augur-overlay")
}

/// A window of Augur's own on top of the others (the overlay, the spells window, the box window): no
/// frame, see-through, click-through when `passthrough`, always on top, never active, off the
/// taskbar, fixed in size, no drops. It starts hidden, 1x1 and off-screen; the app places and shows
/// it on its HWND. The same value every pass, so egui never sends the window a change.
fn side_viewport(title: &str, passthrough: bool) -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_mouse_passthrough(passthrough)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_taskbar(false)
        .with_active(false)
        .with_visible(false)
        .with_resizable(false)
        .with_drag_and_drop(false)
        .with_inner_size([1.0, 1.0])
        .with_position([-32000.0, -32000.0])
}

/// The overlay window: see-through, click-through, always on top, never active, and off the
/// taskbar (`side_viewport`). The app places and shows it on its HWND, in physical pixels.
pub fn overlay_viewport() -> ViewportBuilder {
    side_viewport(OVERLAY_TITLE, true)
}

/// The spells window's title: not "Augur" (the one-Augur guard), nor the overlay's.
pub const SPELLS_TITLE: &str = "Augur spells";

/// The spells window's viewport id.
pub fn spells_id() -> ViewportId {
    ViewportId::from_hash_of("augur-spells")
}

/// The spells window, made at the first Mayhem champion select and kept, hidden, between them
/// (`spells_kept`): see-through around its ground, clickable (not click-through), always on top,
/// never active, off the taskbar (`side_viewport`).
pub fn spells_viewport() -> ViewportBuilder {
    side_viewport(SPELLS_TITLE, false)
}

/// Whether the spells window's viewport is kept on this pass. It's made at the first Mayhem
/// champion select. Then it's kept, hidden at 1x1 between champion selects, while its window is
/// found and kept from the focus. One that never came, or that has to stay hidden, is left out
/// once its champion select ends (egui closes it), so the next champion select makes a new one.
pub fn spells_kept(lobby: bool, found: bool, kept: bool) -> bool {
    lobby || (kept && found)
}

/// The box window's title: not "Augur" (the one-Augur guard), nor another window's.
pub const PLACE_TITLE: &str = "Augur place";

/// The box window's viewport id.
pub fn place_id() -> ViewportId {
    ViewportId::from_hash_of("augur-place")
}

/// The box window, made only while Options places the tracker on screen: see-through around the
/// box, clickable (not click-through), always on top, never active, off the taskbar
/// (`side_viewport`).
pub fn place_viewport() -> ViewportBuilder {
    side_viewport(PLACE_TITLE, false)
}

/// Each pair's row state, in order: "Set" or "Couldn't set" for the pair in `set`, else pressed
/// for the row `pressed` (the pointer down on it, or its spells being set), else hover for the row
/// under the pointer (`hover`), else at rest. A `set` pair no longer shown marks nothing.
pub fn row_states(
    spells: &LobbySpells,
    set: Option<([i64; 2], bool)>,
    hover: Option<usize>,
    pressed: Option<usize>,
) -> Vec<lobby::RowState> {
    use lobby::RowState::{Failed, Hover, Pressed, Rest, Set};
    spells
        .pairs
        .iter()
        .enumerate()
        .map(|(i, pair)| match set {
            Some((set_pair, ok)) if set_pair == pair.spells => {
                if ok {
                    Set
                } else {
                    Failed
                }
            }
            _ if pressed == Some(i) => Pressed,
            _ if hover == Some(i) => Hover,
            _ => Rest,
        })
        .collect()
}

/// The row of `rows` (the painter's rects, in order) that holds `pos`; on an edge two rows share,
/// the lower one.
pub fn row_at(rows: &[egui::Rect], pos: Pos2) -> Option<usize> {
    rows.iter().rposition(|r| r.contains(pos))
}

/// A click on the spells window sent to the game loop and not yet handled: the pair, when it was
/// made, and the lobby's `answered` count then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InFlight(Option<([i64; 2], Instant, u32)>);

/// A click shows pressed until the game loop has handled it, or this long at most.
pub const IN_FLIGHT: Duration = Duration::from_secs(3);

impl InFlight {
    /// A click on `pair` at `now`, with the lobby's `answered` count as it is now.
    pub fn start(&mut self, pair: [i64; 2], now: Instant, answered: u32) {
        self.0 = Some((pair, now, answered));
    }

    /// This pass's lobby `answered` count at `now`: the click ends once the count moved, or
    /// after `IN_FLIGHT`.
    pub fn update(&mut self, answered: u32, now: Instant) {
        if self
            .0
            .is_some_and(|(_, at, then)| answered != then || now.saturating_duration_since(at) >= IN_FLIGHT)
        {
            self.0 = None;
        }
    }

    /// The pair in flight.
    pub fn pair(&self) -> Option<[i64; 2]> {
        self.0.map(|(pair, ..)| pair)
    }

    /// How long until the click counts as unanswered, while one is in flight.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        self.0.map(|(_, at, _)| IN_FLIGHT.saturating_sub(now.saturating_duration_since(at)))
    }

    /// The window hid: nothing is in flight for it.
    pub fn clear(&mut self) {
        self.0 = None;
    }
}

/// The pointer over the spells window: a hand over a row or strip cell, which takes a click, the
/// default anywhere else.
pub fn row_cursor(hover: Option<usize>) -> egui::CursorIcon {
    if hover.is_some() { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default }
}

/// The primary button on the spells window's rows, across passes: the row it went down on, if
/// any, while it's down.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RowPress {
    /// The button is down: on this row, or off the rows (`None`).
    down: Option<Option<usize>>,
}

impl RowPress {
    /// Take a pass's primary-button events, in order: where each was, and whether it pressed or
    /// released. The row clicked, if one was: a press and a release on the same row, even within
    /// one pass. A press off the rows clicks none, wherever it's released; a new press replaces one
    /// whose release never came.
    pub fn take(&mut self, rows: &[egui::Rect], events: &[(Pos2, bool)]) -> Option<usize> {
        let mut clicked = None;
        for &(pos, pressed) in events {
            let row = row_at(rows, pos);
            if pressed {
                self.down = Some(row);
            } else {
                if self.down.flatten().is_some_and(|down| row == Some(down)) {
                    clicked = row;
                }
                self.down = None;
            }
        }
        clicked
    }

    /// The row held down now, if the press was on one.
    pub fn held(&self) -> Option<usize> {
        self.down.flatten()
    }
}

/// Where the overlay window is, as its last pass left it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayAt {
    /// The rect its client area covers, in screen pixels: League's client area or the spells
    /// panel's.
    pub placed: Option<Rect>,
    pub shown: bool,
    /// It may be bigger than 1x1: placed or resized since it last shrank.
    pub sized: bool,
    /// How long before this pass's target may be asked for: Windows refused a place or a show a moment ago.
    pub wait: Option<std::time::Duration>,
}

/// One thing the overlay window does in a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayStep {
    Hide,
    /// Cover this rect, in screen pixels, then draw again at the new size.
    Place(Rect),
    Show,
    Paint,
}

/// What the overlay window does this pass, in order. With nothing to cover (`None`) a window that's shown or may
/// be big hides (which shrinks it, and forgets its place, so its next show places it again). Otherwise it covers
/// `target` when that moved, shows, and paints. A window placed while hidden shows on the next pass, so it never
/// shows at its old size. A hidden window doesn't ask for its place while Windows' last refusal says to wait
/// (`wait`), and shrinks meanwhile if it may be big.
pub fn overlay_steps(target: Option<Rect>, at: OverlayAt) -> Vec<OverlayStep> {
    // Built only when it's the answer: a shown window paints every pass.
    let shrink = || if at.shown || at.sized { vec![OverlayStep::Hide] } else { Vec::new() };
    let Some(target) = target else { return shrink() };
    if !at.shown && at.wait.is_some() {
        return shrink();
    }
    let mut steps = Vec::new();
    if at.placed != Some(target) {
        steps.push(OverlayStep::Place(target));
        if !at.shown {
            return steps;
        }
    }
    if !at.shown {
        steps.push(OverlayStep::Show);
    }
    steps.push(OverlayStep::Paint);
    steps
}

/// The League client window (not the game): where it is on screen and its client area, the work area
/// and the scale of its monitor (1.5 at 150 %), and whether it is minimized or in front. All in
/// physical pixels. The scale is the monitor's, whatever DPI awareness the client runs with: it is the one the overlay
/// window gets there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientAt {
    pub rect: Rect,
    /// Its client area: `GetClientRect`'s size at `ClientToScreen`'s corner. The bench's places are
    /// fractions of it. The same as `rect` for a client without a frame of Windows' own; empty when
    /// Windows doesn't say.
    pub area: Rect,
    pub work: Rect,
    pub scale: f32,
    pub minimized: bool,
    pub foreground: bool,
}

/// What a Mayhem champion select shows: the spells for the champion you hold, and the client
/// window the panel docks beside.
#[derive(Clone, Debug, PartialEq)]
pub struct Lobby {
    pub spells: LobbySpells,
    /// `None` while the client window isn't there or isn't visible.
    pub client: Option<ClientAt>,
    /// A pair just clicked, and whether the client took it: the row says "Set" or "Couldn't set"
    /// for a moment.
    pub set: Option<([i64; 2], bool)>,
    /// How many spell clicks the game loop has handled (set, refused, already held or ignored); a
    /// click in flight ends when it moves.
    pub answered: u32,
}

/// Where the spells window goes for the League client: beside it as the panel, or as a one-row
/// strip in the gap above or below it, or over its top-right corner when there's no room around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Left,
    Right,
    Above,
    Below,
    Corner,
}

impl Where {
    /// The panel beside the client; the strip elsewhere.
    pub fn layout(self) -> lobby::Layout {
        match self {
            Where::Left | Where::Right => lobby::Layout::Panel,
            Where::Above | Where::Below | Where::Corner => lobby::Layout::Strip,
        }
    }

    /// For augur.log: "Spells panel: beside the client (left)".
    pub fn text(self) -> &'static str {
        match self {
            Where::Left => "beside the client (left)",
            Where::Right => "beside the client (right)",
            Where::Above => "in a strip above the client",
            Where::Below => "in a strip below the client",
            Where::Corner => "in a strip over the client's top right (no room around it)",
        }
    }
}

/// The space between the League client window and the spells window, in points.
pub const SPELLS_GAP: f32 = 8.0;
/// Over a client with no room around it, the strip ends this far left of its right edge, clear of
/// the client's own buttons, and starts this far below its top: pixels at 100 %.
pub const CORNER_RIGHT: f32 = 160.0;
pub const CORNER_TOP: f32 = 8.0;

/// A length in points, in whole pixels at `scale`.
fn px(points: f32, scale: f32) -> i32 {
    (points * scale).ceil() as i32
}

/// Where the spells go for `client`: left of it when the `panel` (its size in points) fits in its
/// monitor's work area there, else right of it; else a strip `strip_h` points high in the gap
/// above it, with a gap on both sides, else below it; else over its top-right corner. Font-free,
/// so the game loop can say it.
pub fn spells_where(client: &ClientAt, panel: Vec2, strip_h: f32) -> Where {
    let (c, work, scale) = (client.rect, client.work, client.scale);
    let gap = (SPELLS_GAP * scale).round() as i32;
    let (w, h) = (px(panel.x, scale), px(panel.y, scale));
    let (right, bottom) = (work.x.saturating_add(work.w), work.y.saturating_add(work.h));
    if h <= work.h && w <= work.w {
        if c.x.saturating_sub(gap).saturating_sub(w) >= work.x {
            return Where::Left;
        }
        if c.x.saturating_add(c.w).saturating_add(gap).saturating_add(w) <= right {
            return Where::Right;
        }
    }
    let strip = px(strip_h, scale).saturating_add(2 * gap);
    if c.y.saturating_sub(work.y) >= strip {
        return Where::Above;
    }
    if bottom.saturating_sub(c.y.saturating_add(c.h)) >= strip {
        return Where::Below;
    }
    Where::Corner
}

/// The spells window's rect in screen pixels at `at`, for the layout's `size` in points: beside the
/// client level with its top, kept in the work area; a strip centred on the client, kept in the work
/// area, a gap above or below it; or over its corner, `CORNER_RIGHT` left of its right edge (never
/// left of its left edge) and `CORNER_TOP` below its top.
pub fn spells_rect(at: Where, client: &ClientAt, size: Vec2) -> Rect {
    let (c, work, scale) = (client.rect, client.work, client.scale);
    let gap = (SPELLS_GAP * scale).round() as i32;
    let (w, h) = (px(size.x, scale), px(size.y, scale));
    let (right, bottom) = (work.x.saturating_add(work.w), work.y.saturating_add(work.h));
    // Kept inside [lo, hi - len], the low edge winning when it doesn't fit.
    let keep = |v: i32, lo: i32, hi: i32, len: i32| v.min(hi.saturating_sub(len)).max(lo);
    let level = keep(c.y, work.y, bottom, h);
    let centred = keep(c.x.saturating_add(c.w.saturating_sub(w) / 2), work.x, right, w);
    let (x, y) = match at {
        Where::Left => (c.x.saturating_sub(gap).saturating_sub(w), level),
        Where::Right => (c.x.saturating_add(c.w).saturating_add(gap), level),
        Where::Above => (centred, c.y.saturating_sub(gap).saturating_sub(h)),
        Where::Below => (centred, c.y.saturating_add(c.h).saturating_add(gap)),
        // Not left of the client, and on its monitor even when the client is partly off it.
        Where::Corner => {
            let x =
                c.x.saturating_add(c.w)
                    .saturating_sub((CORNER_RIGHT * scale).round() as i32)
                    .saturating_sub(w);
            let y = c.y.saturating_add((CORNER_TOP * scale).round() as i32);
            (keep(x.max(c.x), work.x, right, w), keep(y, work.y, bottom, h))
        }
    };
    Rect { x, y, w, h }
}

/// What the overlay window covers in a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    /// League's client area, for the game's marks.
    Marks(Rect),
    /// The League client's client area, for the bench's win rates in champion select.
    Bench(Rect),
    /// Nothing: the window hides.
    Nothing,
}

impl Cover {
    /// The rect the window covers, in screen pixels; `None` when it hides.
    pub fn rect(self) -> Option<Rect> {
        match self {
            Cover::Marks(r) | Cover::Bench(r) => Some(r),
            Cover::Nothing => None,
        }
    }
}

/// What the overlay window covers: the League client for the bench's win rates, the game for its
/// marks, else nothing. The spells panel has a window of its own (`spells_viewport`).
pub fn overlay_cover(overlay: &Overlay) -> Cover {
    if !overlay.bench.is_empty() {
        Cover::Bench(overlay.client)
    } else if overlay.is_empty() {
        Cover::Nothing
    } else {
        Cover::Marks(overlay.client)
    }
}

/// What the workers publish.
pub struct Shared {
    pub startup: Startup,
    pub view: View,
    /// What the overlay window draws. Only the game loop writes it; it starts empty.
    pub overlay: Overlay,
    /// The spells window's content, in a Mayhem champion select. Only the game loop writes it.
    pub lobby: Option<Lobby>,
    /// The overlay window can't show anything: it never came, or it can't be made safe.
    pub overlay_failed: bool,
    /// Windows keeps the overlay window out of screen captures. Until then the game loop's reader
    /// blanks the overlay's marks in its captures. Only the overlay window's code writes it.
    pub overlay_excluded: bool,
    /// When the overlay window's last pass ran. When none follows something to draw, the game loop
    /// says the window couldn't be drawn.
    pub overlay_pass: Option<Instant>,
    /// The pairs clicked in the spells window, for the game loop to set. Only the spells window
    /// adds to it, and only the game loop takes from it.
    pub spell_clicks: Vec<[i64; 2]>,
    /// The Options window's Yes to "Delete all logs?", for the game loop, which owns the logs. Only
    /// `ask_clear_logs` sets it, and only the game loop takes it.
    pub clear_logs: bool,
    /// The game loop's thread, once it runs: a Yes or a change of options wakes it, so neither waits
    /// out the loop's sleep.
    pub game_loop: Option<std::thread::Thread>,
    /// Item icons for the overlay, new since its last pass: the startup ones, then the update's.
    /// The overlay window or the spells window takes them, whichever passes first.
    pub icons: Option<Icons>,
    /// The player's options, as the Options window left them (`choose`); the game loop reads them
    /// before each pass. They start as the startup read found them.
    pub choice: Choice,
    /// The last save of the options failed: the Options window says so ("Couldn't save") until one
    /// works. The saver's outcomes set it, and so does a change the saver couldn't take.
    pub save_failed: bool,
    /// The Options window is open: the gear sets it; its × or Esc clears it, and so does the main
    /// window's watchdog for an opening that's never drawn (`Life::watch`); the main window's pass
    /// keeps the window while it's set.
    pub options_open: bool,
}

impl Shared {
    /// The lock, even after a worker panicked while holding it: the data is still worth showing.
    pub fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
        shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The Options window's change, for the game loop, which it wakes: the overlay is drawn with it
    /// from the loop's next pass.
    pub fn choose(&mut self, choice: Choice) {
        self.choice = choice;
        self.wake_game_loop();
    }

    /// The Options window's Yes to "Delete all logs?", for the game loop, which it wakes.
    pub fn ask_clear_logs(&mut self) {
        self.clear_logs = true;
        self.wake_game_loop();
    }

    fn wake_game_loop(&self) {
        if let Some(game_loop) = &self.game_loop {
            game_loop.unpark();
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Startup,
    Main,
}

/// What one frame draws: the startup view, or the main view.
enum Content {
    Startup(startup::Lines),
    Main(View),
}

/// One frame's result.
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub commands: Vec<ViewportCommand>,
    pub action: Action,
    /// Draw again after this long, without waiting for a worker.
    pub repaint_after: Option<Duration>,
}

pub struct Shell {
    shared: Arc<Mutex<Shared>>,
    screen: Screen,
    /// The window's center in the last frame it wasn't minimized. A minimized window's rect is
    /// useless: Windows parks it far off-screen.
    center: Option<Pos2>,
    /// The startup window's center, kept for the main window once it has its size.
    recenter: Option<Pos2>,
    /// The item and spell icons' textures, shared with the overlay and spells windows: see `icons`.
    icons: Arc<Mutex<ItemIcons>>,
}

impl Shell {
    pub fn new(shared: Arc<Mutex<Shared>>) -> Shell {
        Shell { shared, screen: Screen::Startup, center: None, recenter: None, icons: Arc::default() }
    }

    /// The icons the overlay window and the spells window draw with. Either fills them from
    /// `Shared.icons`, whichever's pass comes first. The windows share one egui context, so a
    /// texture either loads serves both.
    pub fn icons(&self) -> Arc<Mutex<ItemIcons>> {
        self.icons.clone()
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }

    pub fn frame(&mut self, ui: &mut Ui, now: Instant) -> Frame {
        let mut commands = Vec::new();
        let mut action = Action::None;
        let mut skipped = false;
        let (viewport, minimized) = ui.ctx().input(|i| {
            let v = i.viewport();
            ((v.inner_rect, v.outer_rect), v.minimized == Some(true))
        });
        if !minimized && let Some(outer) = viewport.1 {
            self.center = Some(outer.center());
        }
        // A copy of what this frame shows, so the workers can publish while it paints.
        let content = {
            let shared = Shared::lock(&self.shared);
            if self.screen == Screen::Startup && shared.startup.done(now) {
                self.screen = Screen::Main;
                self.recenter = self.center;
                commands.push(ViewportCommand::Decorations(true));
            }
            match self.screen {
                Screen::Startup => Content::Startup(shared.startup.lines(now)),
                Screen::Main => Content::Main(shared.view.clone()),
            }
        };
        match content {
            Content::Startup(lines) => {
                if startup::draw(ui, &lines) {
                    Shared::lock(&self.shared).startup.skip();
                    skipped = true;
                }
            }
            Content::Main(view) => action = status::draw(ui, &view),
        }
        let width = if self.screen == Screen::Startup { STARTUP_WIDTH } else { MAIN_WIDTH };
        let want = vec2(width, ui.min_rect().max.y.ceil());
        match viewport {
            // Minimized, the window has no size to fit and the OS ignores the ask, so every frame
            // would ask again and redraw forever.
            _ if minimized => {}
            (Some(inner), _) if fits(inner.size(), want, ui.ctx().pixels_per_point()) => {
                if let (Some(center), Some(outer)) = (self.recenter, viewport.1) {
                    commands.push(ViewportCommand::OuterPosition(center - outer.size() / 2.0));
                    self.recenter = None;
                }
            }
            _ => commands.push(ViewportCommand::InnerSize(want)),
        }
        let repaint_after = match self.screen {
            Screen::Startup if skipped => Some(Duration::ZERO),
            Screen::Startup => Some(STARTUP_TICK),
            Screen::Main => None,
        };
        Frame { commands, action, repaint_after }
    }
}

/// Whether a window's inner size `inner` is the `want` it asked for, in points: within half a pixel
/// on each axis, since the size asked for is rounded to whole pixels (`ppp` pixels a point), and a
/// thousandth of a pixel more for the f32 sums that read the size back from the window's corners.
pub(crate) fn fits(inner: Vec2, want: Vec2, ppp: f32) -> bool {
    ((inner - want) * ppp).abs().max_elem() <= 0.5 + 1e-3
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fonts::{self, UiFaces};
    use crate::startup::{Finish, MIN_SHOWN, Progress};
    use augur_core::game::Status;
    use egui::{Context, RawInput, Rect, ViewportId};

    fn shared(now: Instant) -> Arc<Mutex<Shared>> {
        let view = View {
            status: Status::WaitingForLeague,
            champion: None,
            data: status::data_line("16.23", Some(1)),
            logs_on: true,
            cleared: 0,
            reading_off: false,
            old_launcher: false,
        };
        Arc::new(Mutex::new(Shared {
            startup: Startup::new(now),
            view,
            overlay: Overlay::default(),
            lobby: None,
            overlay_failed: false,
            spell_clicks: Vec::new(),
            overlay_excluded: false,
            overlay_pass: None,
            icons: None,
            clear_logs: false,
            game_loop: None,
            choice: Choice::default(),
            save_failed: false,
            options_open: false,
        }))
    }

    /// One frame with the window at `inner` (and a 32-point title bar above it once decorated).
    fn frame(ctx: &Context, shell: &mut Shell, now: Instant, inner: Option<Rect>, bar: f32) -> Frame {
        run(ctx, shell, now, inner, bar, None).0
    }

    /// Like `frame`, with the window's minimized state, and the full output as well.
    fn run(
        ctx: &Context,
        shell: &mut Shell,
        now: Instant,
        inner: Option<Rect>,
        bar: f32,
        minimized: Option<bool>,
    ) -> (Frame, egui::FullOutput, usize) {
        run_with(ctx, shell, now, input(inner, bar, minimized))
    }

    /// The input for a window at `inner`, with a title bar `bar` tall above it.
    fn input(inner: Option<Rect>, bar: f32, minimized: Option<bool>) -> RawInput {
        // A minimized window has no screen rect either.
        let screen = (minimized != Some(true)).then(|| Rect::from_min_size(Pos2::ZERO, vec2(400.0, 600.0)));
        let mut input = RawInput { screen_rect: screen, ..Default::default() };
        let vp = input.viewports.entry(ViewportId::ROOT).or_default();
        vp.inner_rect = inner;
        vp.outer_rect = inner.map(|r| Rect::from_min_max(r.min - vec2(0.0, bar), r.max));
        vp.minimized = minimized;
        input
    }

    /// One frame of `input`, and its full output.
    fn run_with(
        ctx: &Context,
        shell: &mut Shell,
        now: Instant,
        input: RawInput,
    ) -> (Frame, egui::FullOutput, usize) {
        let mut out = None;
        let mut full = ctx.run_ui(input, |ui| out = Some(shell.frame(ui, now)));
        // The count of new textures, which the tests then drop (egui panics on unapplied ones).
        let textures = full.textures_delta.set.len();
        full.textures_delta.clear();
        (out.expect("the frame ran"), full, textures)
    }

    fn ctx() -> Context {
        let ctx = Context::default();
        fonts::install(&ctx, UiFaces::default());
        ctx
    }

    fn size_asked(f: &Frame) -> Option<egui::Vec2> {
        f.commands.iter().find_map(|c| match c {
            ViewportCommand::InnerSize(s) => Some(*s),
            _ => None,
        })
    }

    #[test]
    fn the_startup_view_fits_its_content_and_keeps_ticking() {
        let t = Instant::now();
        let (ctx, mut shell) = (ctx(), Shell::new(shared(t)));
        let f = frame(&ctx, &mut shell, t, None, 0.0);
        let size = size_asked(&f).expect("asks for its size");
        assert_eq!(size.x, STARTUP_WIDTH);
        assert!((200.0..320.0).contains(&size.y), "{size:?}");
        assert_eq!(f.repaint_after, Some(STARTUP_TICK));
        let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        let f = frame(&ctx, &mut shell, t, Some(fitted), 0.0);
        assert!(f.commands.is_empty(), "{:?}", f.commands);
        assert_eq!(shell.screen(), Screen::Startup);
    }

    #[test]
    fn the_main_view_takes_over_with_a_title_bar_on_the_same_center() {
        let t = Instant::now();
        let data = shared(t);
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
        let startup = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        Shared::lock(&data).startup.finish(Finish::Done, t);
        let f = frame(&ctx, &mut shell, t + MIN_SHOWN, Some(startup), 0.0);
        assert_eq!(shell.screen(), Screen::Main);
        assert_eq!(f.commands[0], ViewportCommand::Decorations(true));
        let size = size_asked(&f).expect("asks for the main size");
        assert_eq!(size.x, MAIN_WIDTH);
        assert_eq!(f.repaint_after, None);
        // The new size landed, with a title bar: move so the window keeps the startup's center.
        let main = Rect::from_min_size(Pos2::new(780.0, 420.0), size);
        let f = frame(&ctx, &mut shell, t + MIN_SHOWN, Some(main), 32.0);
        let outer = vec2(size.x, size.y + 32.0);
        assert_eq!(f.commands, vec![ViewportCommand::OuterPosition(startup.center() - outer / 2.0)]);
        let f = frame(&ctx, &mut shell, t + MIN_SHOWN, Some(main), 32.0);
        assert!(f.commands.is_empty(), "moved once: {:?}", f.commands);
    }

    #[test]
    fn minimized_through_the_switch_the_main_window_still_takes_the_startup_center() {
        let t = Instant::now();
        let data = shared(t);
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
        let startup = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        let mut commands = frame(&ctx, &mut shell, t, Some(startup), 0.0).commands;
        // Windows parks a minimized window far off-screen.
        let parked = Rect::from_min_size(Pos2::new(-32000.0, -32000.0), vec2(160.0, 28.0));
        commands.extend(run(&ctx, &mut shell, t, Some(parked), 0.0, Some(true)).0.commands);
        Shared::lock(&data).startup.finish(Finish::Done, t);
        let f = run(&ctx, &mut shell, t + MIN_SHOWN, Some(parked), 0.0, Some(true)).0;
        assert_eq!(shell.screen(), Screen::Main);
        assert_eq!(f.commands, vec![ViewportCommand::Decorations(true)], "nothing else while minimized");
        // Restored at the startup size, now with a title bar: it fits, then moves once.
        let f = frame(&ctx, &mut shell, t + MIN_SHOWN, Some(startup), 32.0);
        let size = size_asked(&f).expect("asks for the main size");
        commands.extend(f.commands);
        let main = Rect::from_min_size(startup.min, size);
        for _ in 0..2 {
            commands.extend(frame(&ctx, &mut shell, t + MIN_SHOWN, Some(main), 32.0).commands);
        }
        let moves: Vec<_> =
            commands.iter().filter(|c| matches!(c, ViewportCommand::OuterPosition(_))).collect();
        let outer = vec2(size.x, size.y + 32.0);
        assert_eq!(moves, vec![&ViewportCommand::OuterPosition(startup.center() - outer / 2.0)]);
    }

    /// Every text a pass drew, with its bounds.
    fn texts(full: &egui::FullOutput) -> Vec<(String, Rect)> {
        fn walk(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        full.shapes.iter().for_each(|c| walk(&c.shape, &mut out));
        out
    }

    #[test]
    fn a_click_on_the_startup_button_shows_the_main_view_on_the_next_frame() {
        let t = Instant::now();
        let (ctx, mut shell) = (ctx(), Shell::new(shared(t)));
        let (_, full, _) = run(&ctx, &mut shell, t, None, 0.0, None);
        let label = texts(&full).into_iter().find(|(text, _)| text == "Use saved data");
        let at = label.expect("the button's label is drawn").1.center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let click = |events: Vec<egui::Event>, shell: &mut Shell| {
            run_with(&ctx, shell, t, RawInput { events, ..input(None, 0.0, None) }).0
        };
        let f = click(vec![egui::Event::PointerMoved(at), button(true)], &mut shell);
        assert_eq!(f.repaint_after, Some(STARTUP_TICK), "pressed, not yet clicked");
        let f = click(vec![button(false)], &mut shell);
        assert_eq!(f.repaint_after, Some(Duration::ZERO), "clicked: draws again at once");
        assert_eq!(shell.screen(), Screen::Startup);
        let f = frame(&ctx, &mut shell, t, None, 0.0);
        assert_eq!(shell.screen(), Screen::Main);
        assert_eq!(f.commands[0], ViewportCommand::Decorations(true));
        assert_eq!(size_asked(&f).map(|s| s.x), Some(MAIN_WIDTH));
    }

    #[test]
    fn a_worker_that_panicked_holding_the_lock_doesnt_stop_the_frames() {
        let t = Instant::now();
        let data = shared(t);
        let held = data.clone();
        let worker = std::thread::spawn(move || {
            let _guard = held.lock().unwrap();
            panic!("a worker dies holding the lock");
        });
        assert!(worker.join().is_err());
        assert!(data.is_poisoned());
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let f = frame(&ctx, &mut shell, t, None, 0.0);
        assert_eq!((shell.screen(), size_asked(&f).map(|s| s.x)), (Screen::Startup, Some(STARTUP_WIDTH)));
        Shared::lock(&data).startup.skip();
        let f = frame(&ctx, &mut shell, t, None, 0.0);
        assert_eq!((shell.screen(), size_asked(&f).map(|s| s.x)), (Screen::Main, Some(MAIN_WIDTH)));
    }

    #[test]
    fn the_frame_paints_without_holding_the_lock() {
        // A paint that panics (on a glyph no font has, with egui told to panic on those) would
        // leave the lock poisoned if the frame held it while painting.
        let t = Instant::now();
        for screen in [Screen::Startup, Screen::Main] {
            let data = shared(t);
            {
                let mut shared = Shared::lock(&data);
                shared.startup.progress(Progress::Step { what: "\u{10FFFD}".into(), n: 1, m: 1 });
                shared.view.status = Status::InGame;
                shared.view.champion = Some("\u{10FFFD}".into());
                if screen == Screen::Main {
                    shared.startup.skip();
                }
            }
            let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
            ctx.set_missing_glyph_policy(egui::epaint::text::MissingGlyphPolicy::Panic);
            let paint = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                frame(&ctx, &mut shell, t, None, 0.0);
            }));
            assert!(paint.is_err() && shell.screen() == screen, "{screen:?}: the paint panics");
            assert!(!data.is_poisoned(), "{screen:?}: the lock was free while painting");
        }
    }

    #[test]
    fn an_options_change_and_a_yes_to_clear_reach_the_game_loop_and_wake_it() {
        let t = Instant::now();
        let sh = shared(t);
        // This test's thread stands in for the game loop's.
        Shared::lock(&sh).game_loop = Some(std::thread::current());
        let choice = Choice { card_size: 80, ..Choice::default() };
        Shared::lock(&sh).choose(choice);
        assert_eq!(Shared::lock(&sh).choice, choice);
        let parked = Instant::now();
        std::thread::park_timeout(Duration::from_secs(10));
        assert!(parked.elapsed() < Duration::from_secs(5), "woken by the change");
        Shared::lock(&sh).ask_clear_logs();
        assert!(Shared::lock(&sh).clear_logs);
        let parked = Instant::now();
        std::thread::park_timeout(Duration::from_secs(10));
        assert!(parked.elapsed() < Duration::from_secs(5), "woken by the Yes");
        // Before the game loop runs, there's nothing to wake, and both still land.
        let early = shared(t);
        Shared::lock(&early).choose(choice);
        Shared::lock(&early).ask_clear_logs();
        let early = Shared::lock(&early);
        assert!(early.clear_logs && early.choice == choice && !early.save_failed && !early.options_open);
    }

    #[test]
    fn every_status_keeps_the_main_window_height() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let mut heights = Vec::new();
        // The widest name in the built-in data, or none yet.
        for champion in [None, Some("Nunu & Willump")] {
            for status in [Status::WaitingForLeague, Status::InGame, Status::SetBorderless] {
                let mut shared = Shared::lock(&data);
                (shared.view.status, shared.view.champion) = (status, champion.map(String::from));
                drop(shared);
                let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
                assert!(shell.screen() == Screen::Main && size.x == MAIN_WIDTH, "{status:?}: {size:?}");
                heights.push(size.y);
            }
        }
        assert!(heights.windows(2).all(|w| w[0] == w[1]), "{heights:?}");
        // The data line went onto the button row: 26 points, its own row and 14 points shorter
        // than the 276 points it was.
        let mut line = 0.0;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            line =
                crate::theme::lines(ui, "Patch 16.23", crate::fonts::ui(12.0), crate::theme::DATA, 344.0, 1)
                    .size()
                    .y;
        });
        out.textures_delta.clear();
        assert_eq!(heights[0], (276.0 - 26.0 - line - 14.0_f32).ceil(), "{heights:?}");
    }

    #[test]
    fn with_card_reading_off_the_main_window_is_taller_and_still_settles() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let mut heights = [Vec::new(), Vec::new()];
        for reading_off in [false, true] {
            for status in [Status::WaitingForLeague, Status::InGame, Status::SetBorderless] {
                let mut shared = Shared::lock(&data);
                (shared.view.status, shared.view.reading_off) = (status, reading_off);
                drop(shared);
                let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
                heights[usize::from(reading_off)].push(size.y);
                // Once the size lands, nothing more is asked.
                let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
                let f = frame(&ctx, &mut shell, t, Some(fitted), 32.0);
                assert!(f.commands.is_empty(), "{status:?}, reading off {reading_off}: {:?}", f.commands);
            }
        }
        let [on, off] = heights;
        assert!(off.windows(2).all(|w| w[0] == w[1]), "one height a run: {off:?}");
        assert!(off[0] > on[0], "the notice adds to the window: {off:?} over {on:?}");
    }

    #[test]
    fn with_an_older_augur_exe_the_main_window_is_taller_and_still_settles() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        // Each pair (card reading off, an older augur.exe): its first status's height.
        let mut heights = Vec::new();
        for (reading_off, old_launcher) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut run = Vec::new();
            for status in [Status::WaitingForLeague, Status::InGame, Status::SetBorderless] {
                let mut shared = Shared::lock(&data);
                (shared.view.status, shared.view.reading_off, shared.view.old_launcher) =
                    (status, reading_off, old_launcher);
                drop(shared);
                let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
                run.push(size.y);
                let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
                let f = frame(&ctx, &mut shell, t, Some(fitted), 32.0);
                let at = format!("{status:?}, reading off {reading_off}, older {old_launcher}");
                assert!(f.commands.is_empty(), "{at}: {:?}", f.commands);
            }
            assert!(run.windows(2).all(|w| w[0] == w[1]), "one height a run: {run:?}");
            heights.push(run[0]);
        }
        let &[plain, older, reading, both] = heights.as_slice() else { unreachable!() };
        assert!(older > plain && both > reading && both > older, "{heights:?}");
    }

    #[test]
    fn minimized_main_window_asks_nothing() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data));
        let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
        let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        assert!(frame(&ctx, &mut shell, t, Some(fitted), 32.0).commands.is_empty());
        for _ in 0..5 {
            let (f, full, _) = run(&ctx, &mut shell, t, None, 0.0, Some(true));
            for c in &f.commands {
                ctx.send_viewport_cmd(c.clone());
            }
            assert!(f.commands.is_empty(), "{:?}", f.commands);
            assert_eq!(full.viewport_output[&ViewportId::ROOT].repaint_delay, Duration::MAX);
        }
    }

    #[test]
    fn the_overlay_window_is_see_through_click_through_on_top_and_hidden() {
        let want = egui::ViewportBuilder {
            title: Some("Augur overlay".into()),
            decorations: Some(false),
            transparent: Some(true),
            mouse_passthrough: Some(true),
            window_level: Some(egui::WindowLevel::AlwaysOnTop),
            taskbar: Some(false),
            active: Some(false),
            visible: Some(false),
            resizable: Some(false),
            drag_and_drop: Some(false),
            inner_size: Some(vec2(1.0, 1.0)),
            position: Some(Pos2::new(-32000.0, -32000.0)),
            ..Default::default()
        };
        assert_eq!(overlay_viewport(), want);
        // The same value every pass, so egui never sends the window a change.
        assert_eq!(overlay_viewport(), overlay_viewport());
        // The one-Augur guard looks for the window titled "Augur": that has to stay the main one.
        assert_eq!(OVERLAY_TITLE, "Augur overlay");
        assert_ne!(overlay_viewport().title.as_deref(), Some("Augur"));
        assert_eq!(overlay_id(), ViewportId::from_hash_of("augur-overlay"));
        assert_ne!(overlay_id(), ViewportId::ROOT);
    }

    fn overlay_at(client: augur_core::geometry::Rect, cards: bool, dead: bool) -> Overlay {
        use augur_core::combo::Combo;
        use augur_core::overlay::{Card, Grade};
        let frame = augur_core::geometry::Rect { x: 443, y: 227, w: 298, h: 464 };
        Overlay {
            client,
            cards: if cards {
                vec![Card { frame, grade: Grade::Letter('S'), win_rate: None, note: None, destiny: vec![] }]
            } else {
                vec![]
            },
            combo: dead.then(|| Combo {
                title: "Core build".into(),
                star: false,
                track: None,
                condition: None,
                tip: None,
                items: vec![],
                rows: vec![],
                expanded: true,
                destiny: false,
                counts: vec![],
                leads: vec![],
                destiny_ids: vec![],
            }),
            ..Overlay::default()
        }
    }

    #[test]
    fn the_overlay_window_places_once_shows_once_then_only_paints() {
        use OverlayStep::{Hide, Paint, Place, Show};
        let r = augur_core::geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        let moved = augur_core::geometry::Rect { x: 0, y: 0, w: 2560, h: 1440 };
        let hidden = OverlayAt::default();
        let placed = OverlayAt { placed: Some(r), sized: true, ..OverlayAt::default() };
        let up = OverlayAt { placed: Some(r), shown: true, sized: true, wait: None };
        // Nothing to cover: hide once, then nothing.
        assert_eq!(overlay_steps(None, up), vec![Hide]);
        // Placed while hidden, then nothing to cover: it hides, which shrinks it.
        assert_eq!(overlay_steps(None, placed), vec![Hide]);
        assert_eq!(overlay_steps(None, hidden), vec![]);
        // Placed while hidden, it shows on the next pass, painted at its new size.
        assert_eq!(overlay_steps(Some(r), hidden), vec![Place(r)]);
        assert_eq!(overlay_steps(Some(r), placed), vec![Show, Paint]);
        assert_eq!(overlay_steps(Some(r), up), vec![Paint]);
        // League moved while it's up: placed again, and painted meanwhile.
        assert_eq!(overlay_steps(Some(moved), up), vec![Place(moved), Paint]);
    }

    #[test]
    fn a_hidden_window_that_may_be_big_hides_to_shrink_when_there_is_nothing_to_cover() {
        use OverlayStep::Hide;
        let r = augur_core::geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        // Placed while hidden, emptied before its show: it has its new size.
        let placed = OverlayAt { placed: Some(r), sized: true, ..OverlayAt::default() };
        assert_eq!(overlay_steps(None, placed), vec![Hide]);
        // Windows moved it, so its place is forgotten; its size isn't.
        assert_eq!(overlay_steps(None, OverlayAt { sized: true, ..OverlayAt::default() }), vec![Hide]);
        // Shrunk already: nothing, so a hide never feeds itself passes.
        assert_eq!(overlay_steps(None, OverlayAt::default()), vec![]);
    }

    #[test]
    fn a_rect_windows_refused_waits_and_a_big_hidden_window_shrinks_meanwhile() {
        use OverlayStep::{Hide, Place};
        let r = augur_core::geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        let wait = Some(std::time::Duration::from_millis(400));
        let waiting = OverlayAt { wait, ..OverlayAt::default() };
        assert_eq!(overlay_steps(Some(r), waiting), vec![]);
        // Placed elsewhere and big while it waits: it hides to shrink.
        let elsewhere = augur_core::geometry::Rect { x: 0, ..r };
        let big = OverlayAt { placed: Some(elsewhere), shown: false, sized: true, wait };
        assert_eq!(overlay_steps(Some(r), big), vec![Hide]);
        // Its wait over: placed.
        assert_eq!(overlay_steps(Some(r), OverlayAt::default()), vec![Place(r)]);
        // A shown window keeps painting while some rect waits.
        let up = OverlayAt { placed: Some(r), shown: true, sized: true, wait };
        assert_eq!(overlay_steps(Some(r), up), vec![OverlayStep::Paint]);
    }

    /// The overlay window after `steps`: a hide forgets its place.
    fn after(mut at: OverlayAt, steps: &[OverlayStep]) -> OverlayAt {
        for step in steps {
            match *step {
                OverlayStep::Hide => at = OverlayAt::default(),
                OverlayStep::Place(client) => (at.placed, at.sized) = (Some(client), true),
                OverlayStep::Show => at.shown = true,
                OverlayStep::Paint => {}
            }
        }
        at
    }

    /// A tiny seeded generator (xorshift64*), so a long run is the same every time.
    struct Seeded(u64);

    impl Seeded {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) % n
        }
    }

    #[test]
    fn ten_thousand_overlays_place_show_and_hide_the_window_once_each() {
        use OverlayStep::{Hide, Paint, Place, Show};
        let mut rng = Seeded(0x5eed_f0a4_c4c4);
        let sizes = [(480, 270), (1920, 1080), (2560, 1440)];
        let spot = |rng: &mut Seeded| {
            let (w, h) = sizes[rng.below(3) as usize];
            // A monitor left of the main one is at x < 0.
            let (x, y) = (rng.below(5120) as i32 - 2560, rng.below(400) as i32);
            augur_core::geometry::Rect { x, y, w, h }
        };
        let mut client = spot(&mut rng);
        let (mut shown, mut at) = (Overlay::default(), OverlayAt::default());
        let (mut shows, mut hides, mut moves) = (0, 0, 0);
        let mut all = Vec::new();
        for i in 0..10_000 {
            let next = match rng.below(6) {
                // The cards close, a respawn, alt-tab, Fullscreen, the game's end.
                0 => Overlay::default(),
                1 => overlay_at(client, true, false),
                2 => overlay_at(client, false, true),
                // League's window moves a little, with the marks or the panel up.
                3 => {
                    client.x += 3;
                    let cards = rng.below(2) == 0;
                    overlay_at(client, cards, !cards)
                }
                // The next game, somewhere else.
                4 => {
                    client = spot(&mut rng);
                    overlay_at(client, true, false)
                }
                _ => shown.clone(),
            };
            // Published only when it changed.
            if next == shown {
                continue;
            }
            // A pass for the publish, one more after a placement, then one with nothing new. A
            // window shows only once an earlier pass has placed it at the new rect, so it never shows
            // at its old size.
            let mut steps = Vec::new();
            for pass in 0..2 {
                let these = overlay_steps((!next.is_empty()).then_some(next.client), at);
                if these.contains(&Show) {
                    assert_eq!(at.placed, Some(next.client), "overlay {i}: shown before it was placed");
                }
                at = after(at, &these);
                let placed = these.iter().any(|s| matches!(s, Place(_)));
                steps.extend(these);
                if pass == 0 && !placed {
                    break;
                }
            }
            let idle = overlay_steps((!next.is_empty()).then_some(next.client), at);
            let count = |want: fn(&OverlayStep) -> bool| steps.iter().filter(|s| want(s)).count();
            let (places, show, hide) =
                (count(|s| matches!(s, Place(_))), count(|s| *s == Show), count(|s| *s == Hide));
            if next.is_empty() {
                assert_eq!(steps, if shown.is_empty() { vec![] } else { vec![Hide] }, "overlay {i}");
                assert_eq!(idle, vec![], "overlay {i}");
                hides += hide;
            } else {
                let appears = shown.is_empty();
                let moved = !appears && shown.client != next.client;
                assert_eq!(show, usize::from(appears), "overlay {i}: {steps:?}");
                assert_eq!(places, usize::from(appears || moved), "overlay {i}: {steps:?}");
                assert_eq!(hide, 0, "overlay {i}: {steps:?}");
                assert_eq!(
                    at,
                    OverlayAt { placed: Some(next.client), shown: true, sized: true, wait: None },
                    "overlay {i}"
                );
                assert_eq!(idle, vec![Paint], "overlay {i}");
                (shows, moves) = (shows + show, moves + usize::from(moved));
            }
            all.extend(steps);
            shown = next;
        }
        // Every kind of change came many times.
        assert!(shows > 1000 && hides > 1000 && moves > 1000, "{shows} shows, {hides} hides, {moves} moves");
        let places = all.iter().filter(|s| matches!(s, Place(_))).count();
        assert_eq!(places, shows + moves);
        assert_eq!(all.iter().filter(|s| **s == Show).count(), shows);
        assert_eq!(all.iter().filter(|s| **s == Hide).count(), hides);
    }

    #[test]
    fn thousands_of_frames_stay_flat() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
        let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        let statuses = [
            Status::WaitingForLeague,
            Status::LeagueOpen,
            Status::InLobby,
            Status::InGame,
            Status::ReadingCards,
            Status::SetBorderless,
        ];
        let names =
            ["Ahri", "Nunu & Willump", "Renata Glasc", "Jinx", "Kai'Sa", "Lee Sin", "Zed", "Tahm Kench"];
        let set_view = |i: usize| {
            let mut shared = Shared::lock(&data);
            shared.view.status = statuses[i % 6];
            shared.view.champion = Some(names[(i / 6) % 8].to_string());
        };
        for i in 0..48 {
            set_view(i);
            frame(&ctx, &mut shell, t, Some(fitted), 32.0);
        }
        let memory = ctx.memory(|m| m.data.len());
        let galleys = ctx.fonts(|f| f.num_galleys_in_cache());
        let mut textures = 0;
        for i in 0..2_000 {
            set_view(i);
            let (f, _, new) = run(&ctx, &mut shell, t, Some(fitted), 32.0, None);
            textures += new;
            assert!(f.commands.is_empty(), "frame {i}: {:?}", f.commands);
        }
        assert_eq!(textures, 0);
        assert_eq!(ctx.memory(|m| m.data.len()), memory);
        assert!(ctx.fonts(|f| f.num_galleys_in_cache()) <= galleys * 2 + 10);
    }

    #[test]
    fn the_gear_is_the_main_view_s_action_and_the_view_asks_no_timer() {
        let t = Instant::now();
        let sh = shared(t);
        Shared::lock(&sh).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(sh));
        let (f, full, _) = run(&ctx, &mut shell, t, None, 0.0, None);
        assert_eq!(f.repaint_after, None, "nothing in the main view changes by itself");
        // The gear's ring: the one stroked circle.
        let gear = full
            .shapes
            .iter()
            .find_map(|c| match &c.shape {
                egui::Shape::Circle(c) if c.stroke.width > 0.0 => Some(c.center),
                _ => None,
            })
            .expect("the gear");
        let button = |pressed| egui::Event::PointerButton {
            pos: gear,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let press = RawInput {
            events: vec![egui::Event::PointerMoved(gear), button(true)],
            ..input(None, 0.0, None)
        };
        run_with(&ctx, &mut shell, t, press);
        let release = RawInput { events: vec![button(false)], ..input(None, 0.0, None) };
        let (f, _, _) = run_with(&ctx, &mut shell, t, release);
        assert_eq!((f.action, f.repaint_after), (Action::Options, None));
    }

    #[test]
    fn ctrl_minus_doesn_t_zoom_the_windows() {
        let zoom_after_ctrl_minus = |ctx: &Context| {
            let key = egui::Event::Key {
                key: egui::Key::Minus,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            };
            ctx.run_ui(RawInput { events: vec![key], ..RawInput::default() }, |_| {}).textures_delta.clear();
            ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
            ctx.zoom_factor()
        };
        assert!(zoom_after_ctrl_minus(&Context::default()) < 1.0, "egui's own default zooms out");
        let ctx = Context::default();
        no_keyboard_zoom(&ctx);
        assert_eq!(zoom_after_ctrl_minus(&ctx), 1.0);
    }

    #[test]
    fn with_the_zoom_off_no_run_of_keys_moves_it() {
        let ctx = Context::default();
        no_keyboard_zoom(&ctx);
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        };
        let press = |keys: Vec<egui::Key>| {
            let events = keys.into_iter().map(key).collect();
            ctx.run_ui(RawInput { events, ..RawInput::default() }, |_| {}).textures_delta.clear();
            ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
            ctx.zoom_factor()
        };
        use egui::Key::{Equals, Minus, Num0, Plus};
        for keys in [vec![Plus; 50], vec![Equals; 50], vec![Minus; 50]] {
            assert_eq!(press(keys), 1.0);
        }
        // Ctrl+0 would put any zoom back to 1.0, so it starts from another.
        ctx.set_zoom_factor(1.5);
        assert_eq!(press(vec![Num0]), 1.5);
    }

    #[test]
    fn a_window_rounded_to_whole_pixels_fits_at_any_scale() {
        // From half a pixel a point to five: the size the OS gives back, rounded to whole pixels,
        // always fits, so the window never asks again; two pixels off never does.
        for ppp in [0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0] {
            for k in 0..200 {
                let want = vec2(400.0 + k as f32 * 1.13, 100.0 + k as f32 * 5.37);
                // Read back as egui-winit does, from the window's corners, here far from the origin.
                let at = egui::pos2(7680.0, 2160.0);
                let given = (Rect::from_min_size(at, (want * ppp).round()) / ppp).size();
                assert!(fits(given, want, ppp), "{ppp}: {want:?} given {given:?}");
                assert!(!fits(given + vec2(0.0, 2.0 / ppp), want, ppp), "{ppp}: {want:?}");
            }
        }
    }

    #[test]
    fn the_main_window_counts_its_fit_in_its_own_pixels() {
        // At 200 %, half a point is a whole pixel: a window that far off asks again, and a window
        // half a pixel off doesn't. A call that passed 1.0, not the context's scale, would let the
        // whole pixel through.
        let t = Instant::now();
        let (ctx, mut shell) = (ctx(), Shell::new(shared(t)));
        let at_200 = |inner: Option<Rect>| {
            let mut input = input(inner, 0.0, None);
            input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(2.0);
            input
        };
        let want = size_asked(&run_with(&ctx, &mut shell, t, at_200(None)).0).expect("asks for its size");
        let off = |dy: f32| Some(Rect::from_min_size(Pos2::ZERO, want + vec2(0.0, dy)));
        assert_eq!(size_asked(&run_with(&ctx, &mut shell, t, at_200(off(0.25))).0), None, "half a pixel");
        assert_eq!(size_asked(&run_with(&ctx, &mut shell, t, at_200(off(0.5))).0), Some(want), "a pixel");
    }

    #[test]
    fn a_window_fits_within_half_a_pixel_on_each_axis() {
        // 225 points at 0.9 pixels a point: 202.5 px asked, 203 px given, 225.56 points read back.
        let want = vec2(400.0, 225.0);
        assert!(fits(vec2(400.0, 203.0 / 0.9), want, 0.9), "rounded to whole pixels");
        assert!(fits(want, want, 1.0) && fits(vec2(400.4, 225.4), want, 1.0));
        assert!(!fits(vec2(400.0, 226.0), want, 1.0), "a pixel off");
        assert!(!fits(vec2(400.0, 225.0 + 1.0 / 1.5), want, 1.5), "a pixel off at 150 %");
    }
}

#[cfg(test)]
mod spells_place_tests {
    use super::*;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    const WORK: Rect = rect(0, 0, 1920, 1040);
    /// The panel and the strip, in points.
    const PANEL: Vec2 = vec2(300.0, 400.0);
    const STRIP: Vec2 = vec2(900.0, 40.0);
    const TALL: Vec2 = vec2(300.0, 1100.0);

    fn at(rect: Rect, work: Rect, scale: f32) -> ClientAt {
        ClientAt { rect, area: rect, work, scale, minimized: false, foreground: true }
    }

    /// Where the spells go, and the window's rect there with the layout's size.
    fn placed(client: ClientAt, panel: Vec2) -> (Where, Rect) {
        let w = spells_where(&client, panel, STRIP.y);
        let size = if w.layout() == lobby::Layout::Panel { panel } else { STRIP };
        (w, spells_rect(w, &client, size))
    }

    #[test]
    fn beside_the_client_left_then_right_as_before() {
        let client = at(rect(500, 100, 1280, 720), WORK, 1.0);
        assert_eq!(placed(client, PANEL), (Where::Left, rect(192, 100, 300, 400)));
        let near = at(rect(307, 100, 1280, 720), WORK, 1.0);
        assert_eq!(placed(near, PANEL), (Where::Right, rect(1595, 100, 300, 400)));
        // Level with the client's top, kept inside the work area.
        let low = at(rect(500, 900, 1280, 720), WORK, 1.0);
        assert_eq!(placed(low, PANEL), (Where::Left, rect(192, 640, 300, 400)));
    }

    #[test]
    fn with_no_room_beside_it_a_strip_goes_in_the_gap_above_centred_else_below() {
        // A 1600x900 client in the middle of a 1080p screen.
        let middle = at(rect(160, 70, 1600, 900), WORK, 1.0);
        assert_eq!(placed(middle, PANEL), (Where::Above, rect(510, 22, 900, 40)));
        // At the top: no gap above, so below.
        let top = at(rect(160, 40, 1600, 900), WORK, 1.0);
        assert_eq!(placed(top, PANEL), (Where::Below, rect(510, 948, 900, 40)));
        // A gap just too small for the strip and its two gaps.
        let tight = at(rect(160, 55, 1600, 985), WORK, 1.0);
        assert_eq!(spells_where(&tight, PANEL, STRIP.y), Where::Corner);
        let fits = at(rect(160, 56, 1600, 984), WORK, 1.0);
        assert_eq!(spells_where(&fits, PANEL, STRIP.y), Where::Above);
    }

    #[test]
    fn a_maximized_client_gets_the_strip_over_its_top_right_clear_of_its_buttons() {
        assert_eq!(placed(at(WORK, WORK, 1.0), PANEL), (Where::Corner, rect(860, 8, 900, 40)));
        let work = rect(0, 0, 2880, 1560);
        assert_eq!(placed(at(work, work, 1.5), PANEL), (Where::Corner, rect(1290, 12, 1350, 60)));
        // A narrow client: the strip starts at its left edge, not before it.
        let narrow = at(rect(100, 0, 800, 1040), WORK, 1.0);
        assert_eq!(placed(narrow, TALL), (Where::Corner, rect(100, 8, 900, 40)));
    }

    #[test]
    fn sizes_and_gaps_scale_with_the_client_s_monitor() {
        let work = rect(0, 0, 2880, 1560);
        let client = at(rect(800, 150, 1920, 1080), work, 1.5);
        assert_eq!(placed(client, PANEL), (Where::Left, rect(338, 150, 450, 600)));
        let middle = at(rect(240, 105, 2400, 1350), work, 1.5);
        // 60 px strip + 2 x 12 px gaps = 84 <= 105.
        assert_eq!(placed(middle, PANEL), (Where::Above, rect(765, 33, 1350, 60)));
    }

    #[test]
    fn right_and_below_at_150_percent_and_the_below_boundary() {
        let work = rect(0, 0, 2880, 1560);
        let near = at(rect(400, 150, 1920, 1080), work, 1.5);
        // 400 - 12 - 450 < 0; 2320 + 12 + 450 = 2782 <= 2880.
        assert_eq!(placed(near, PANEL), (Where::Right, rect(2332, 150, 450, 600)));
        let top = at(rect(240, 0, 2400, 1350), work, 1.5);
        // 1560 - 1350 = 210 >= 84: below, 12 px under the client.
        assert_eq!(placed(top, PANEL), (Where::Below, rect(765, 1362, 1350, 60)));
        let low = at(rect(160, 0, 1600, 984), WORK, 1.0);
        assert_eq!(spells_where(&low, PANEL, STRIP.y), Where::Below, "1040 - 984 = 56");
        let lower = at(rect(160, 0, 1600, 985), WORK, 1.0);
        assert_eq!(spells_where(&lower, PANEL, STRIP.y), Where::Corner);
    }

    #[test]
    fn the_strip_keeps_to_the_work_area_at_its_left_edge_and_when_wider_than_it() {
        let client = at(rect(0, 300, 500, 400), WORK, 1.0);
        assert_eq!(placed(client, TALL), (Where::Above, rect(0, 252, 900, 40)), "at the left edge");
        let small = rect(0, 0, 800, 600);
        let client = at(rect(0, 100, 800, 300), small, 1.0);
        assert_eq!(placed(client, TALL), (Where::Above, rect(0, 52, 900, 40)), "wider than the work area");
    }

    #[test]
    fn the_corner_strip_stays_on_the_monitor_when_the_client_is_partly_off_it() {
        // Dragged up and right past the work area's edges: 2400 - 160 - 900 = 1340 > 1920 - 900.
        let off = at(rect(800, -20, 1600, 1100), WORK, 1.0);
        assert_eq!(placed(off, TALL), (Where::Corner, rect(1020, 0, 900, 40)));
    }

    #[test]
    fn a_strip_wider_than_the_client_stays_on_its_monitor() {
        let client = at(rect(1400, 300, 500, 400), WORK, 1.0);
        assert_eq!(placed(client, TALL), (Where::Above, rect(1020, 252, 900, 40)));
        // A monitor left of the main one.
        let work = rect(-1920, 0, 1920, 1040);
        let client = at(rect(-1760, 70, 1600, 900), work, 1.0);
        assert_eq!(placed(client, PANEL), (Where::Above, rect(-1410, 22, 900, 40)));
    }

    #[test]
    fn the_panel_beside_the_client_the_strip_elsewhere_and_what_the_log_says() {
        assert_eq!(Where::Left.layout(), lobby::Layout::Panel);
        assert_eq!(Where::Right.layout(), lobby::Layout::Panel);
        for w in [Where::Above, Where::Below, Where::Corner] {
            assert_eq!(w.layout(), lobby::Layout::Strip);
        }
        assert_eq!(Where::Left.text(), "beside the client (left)");
        assert_eq!(Where::Above.text(), "in a strip above the client");
        assert_eq!(Where::Corner.text(), "in a strip over the client's top right (no room around it)");
    }
}

#[cfg(test)]
mod spells_window_tests {
    use super::*;
    use augur_core::lobby::SpellPair;
    use lobby::RowState::{Failed, Hover, Pressed, Rest, Set};

    fn three() -> LobbySpells {
        let pair = |spells: [i64; 2]| SpellPair { spells, names: ["A".into(), "B".into()], win_rate: 50.0 };
        LobbySpells {
            champion: "Annie".into(),
            pairs: vec![pair([4, 32]), pair([4, 7]), pair([6, 32])],
            current: None,
        }
    }

    #[test]
    fn the_overlay_window_covers_only_the_game_s_marks() {
        assert_eq!(overlay_cover(&Overlay::default()), Cover::Nothing);
        let client = Rect { x: 100, y: 50, w: 1920, h: 1080 };
        let marks = Overlay {
            client,
            combo: Some(augur_core::combo::Combo {
                title: "Core build".into(),
                star: false,
                track: None,
                condition: None,
                tip: None,
                items: vec![],
                rows: vec![],
                expanded: true,
                destiny: false,
                counts: vec![],
                leads: vec![],
                destiny_ids: vec![],
            }),
            ..Overlay::default()
        };
        assert_eq!(overlay_cover(&marks), Cover::Marks(client));
        assert_eq!(Cover::Marks(client).rect(), Some(client));
        assert_eq!(Cover::Nothing.rect(), None);
    }

    #[test]
    fn in_champion_select_the_overlay_window_covers_the_league_client_then_hands_over_to_the_game() {
        let client = Rect { x: 448, y: 232, w: 1024, h: 576 };
        let label = augur_core::bench::Label { slot: Rect { x: 282, y: 9, w: 38, h: 38 }, rate: 50.0 };
        let bench = Overlay { client, bench: vec![label], ..Overlay::default() };
        assert_eq!(overlay_cover(&bench), Cover::Bench(client));
        assert_eq!(Cover::Bench(client).rect(), Some(client));
        // The game starts: the bench goes, the window hides, then covers the game for its marks.
        let up = OverlayAt { placed: Some(client), shown: true, sized: true, wait: None };
        assert_eq!(overlay_steps(overlay_cover(&Overlay::default()).rect(), up), vec![OverlayStep::Hide]);
        let game = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        assert_eq!(
            overlay_steps(Cover::Marks(game).rect(), OverlayAt::default()),
            vec![OverlayStep::Place(game)]
        );
    }

    #[test]
    fn the_spells_window_is_its_own_clickable_on_top_window_that_never_takes_the_focus() {
        let want = egui::ViewportBuilder {
            title: Some("Augur spells".into()),
            decorations: Some(false),
            transparent: Some(true),
            mouse_passthrough: Some(false),
            window_level: Some(egui::WindowLevel::AlwaysOnTop),
            taskbar: Some(false),
            active: Some(false),
            visible: Some(false),
            resizable: Some(false),
            drag_and_drop: Some(false),
            inner_size: Some(vec2(1.0, 1.0)),
            position: Some(Pos2::new(-32000.0, -32000.0)),
            ..Default::default()
        };
        assert_eq!(spells_viewport(), want);
        assert_eq!(spells_viewport(), spells_viewport(), "the same every pass");
        assert_ne!(SPELLS_TITLE, OVERLAY_TITLE);
        assert_ne!(SPELLS_TITLE, "Augur", "the one-Augur guard looks for the main window by its title");
        assert_ne!(spells_id(), overlay_id());
    }

    #[test]
    fn the_spells_window_is_kept_from_its_first_champion_select_while_its_window_is_found() {
        // (lobby, found, kept last pass) -> kept this pass
        let table = [
            ((false, false, false), false), // no champion select yet: none made
            ((true, false, false), true),   // the first champion select makes it
            ((true, false, true), true),    // still being looked for
            ((true, true, true), true),     // shown beside the client
            ((false, true, true), true),    // the champion select ended: kept, hidden
            ((false, false, true), false),  // it never came, or can't be kept from the focus: left out
            ((true, true, false), true),
            ((false, true, false), false),
        ];
        for ((lobby, found, kept), want) in table {
            assert_eq!(spells_kept(lobby, found, kept), want, "lobby {lobby}, found {found}, kept {kept}");
        }
    }

    #[test]
    fn the_box_window_is_its_own_clickable_on_top_window_that_never_takes_the_focus() {
        let want = egui::ViewportBuilder {
            title: Some("Augur place".into()),
            decorations: Some(false),
            transparent: Some(true),
            mouse_passthrough: Some(false),
            window_level: Some(egui::WindowLevel::AlwaysOnTop),
            taskbar: Some(false),
            active: Some(false),
            visible: Some(false),
            resizable: Some(false),
            drag_and_drop: Some(false),
            inner_size: Some(vec2(1.0, 1.0)),
            position: Some(Pos2::new(-32000.0, -32000.0)),
            ..Default::default()
        };
        assert_eq!(place_viewport(), want);
        assert_eq!(place_viewport(), place_viewport(), "the same every pass");
        for other in ["Augur", OVERLAY_TITLE, SPELLS_TITLE, crate::options::OPTIONS_TITLE] {
            assert_ne!(PLACE_TITLE, other);
        }
        assert_ne!(place_id(), spells_id());
        assert_ne!(place_id(), overlay_id());
        assert_ne!(place_id(), crate::options::options_id());
    }

    #[test]
    fn a_row_shows_set_or_failed_over_pressed_over_hover() {
        let s = three();
        assert_eq!(row_states(&s, None, None, None), vec![Rest, Rest, Rest]);
        assert_eq!(row_states(&s, None, Some(1), None), vec![Rest, Hover, Rest]);
        assert_eq!(row_states(&s, None, Some(1), Some(1)), vec![Rest, Pressed, Rest]);
        assert_eq!(row_states(&s, None, Some(0), Some(2)), vec![Hover, Rest, Pressed]);
        assert_eq!(row_states(&s, Some(([4, 7], true)), Some(1), Some(1)), vec![Rest, Set, Rest]);
        assert_eq!(row_states(&s, Some(([6, 32], false)), Some(2), None), vec![Rest, Rest, Failed]);
        // A pair no longer shown (after a reroll) marks nothing.
        assert_eq!(row_states(&s, Some(([14, 3], true)), None, None), vec![Rest, Rest, Rest]);
    }

    fn rows() -> Vec<egui::Rect> {
        (0..3)
            .map(|i| egui::Rect::from_min_size(Pos2::new(12.0, 38.0 + 32.0 * i as f32), vec2(256.0, 32.0)))
            .collect()
    }

    #[test]
    fn a_click_stays_in_flight_until_the_game_loop_has_handled_it() {
        let t0 = Instant::now();
        let mut f = InFlight::default();
        f.start([4, 32], t0, 7);
        f.update(7, t0 + Duration::from_millis(500));
        assert_eq!(f.pair(), Some([4, 32]), "nothing handled yet, even with an old mark for the pair up");
        assert_eq!(f.left(t0 + Duration::from_millis(500)), Some(Duration::from_millis(2_500)));
        f.update(8, t0 + Duration::from_millis(600));
        assert_eq!(f.pair(), None, "handled");
    }

    #[test]
    fn an_unhandled_click_ends_after_three_seconds_and_a_hidden_window_drops_it() {
        let t0 = Instant::now();
        let mut f = InFlight::default();
        f.start([4, 32], t0, 0);
        f.update(0, t0 + IN_FLIGHT - Duration::from_millis(1));
        assert!(f.pair().is_some());
        f.update(0, t0 + IN_FLIGHT);
        assert_eq!(f.pair(), None);
        f.start([4, 32], t0, 0);
        f.clear();
        assert_eq!((f.pair(), f.left(t0)), (None, None));
    }

    #[test]
    fn the_pointer_is_a_hand_over_a_row_and_the_default_elsewhere() {
        assert_eq!(row_cursor(Some(0)), egui::CursorIcon::PointingHand);
        assert_eq!(row_cursor(Some(2)), egui::CursorIcon::PointingHand);
        assert_eq!(row_cursor(None), egui::CursorIcon::Default);
    }

    #[test]
    fn a_click_is_a_press_and_a_release_on_the_same_row_even_within_one_pass() {
        let (rows, on) = (rows(), |row: f32| Pos2::new(100.0, 50.0 + 32.0 * row));
        let mut press = RowPress::default();
        // A quick click: both in one pass.
        assert_eq!(press.take(&rows, &[(on(1.0), true), (on(1.0), false)]), Some(1));
        assert_eq!(press.held(), None);
        // Across passes, held meanwhile.
        assert_eq!(press.take(&rows, &[(on(2.0), true)]), None);
        assert_eq!(press.held(), Some(2));
        assert_eq!(press.take(&rows, &[]), None);
        assert_eq!(press.take(&rows, &[(on(2.0), false)]), Some(2));
        // Down on one row, up on another: nothing.
        assert_eq!(press.take(&rows, &[(on(0.0), true), (on(2.0), false)]), None);
    }

    #[test]
    fn a_press_off_the_rows_never_clicks_one() {
        let rows = rows();
        let mut press = RowPress::default();
        let header = Pos2::new(100.0, 10.0);
        assert_eq!(press.take(&rows, &[(header, true)]), None);
        assert_eq!(press.held(), None, "nothing shows pressed");
        assert_eq!(press.take(&rows, &[(Pos2::new(100.0, 50.0), false)]), None, "dragged onto a row");
    }

    #[test]
    fn a_new_press_replaces_one_whose_release_never_came() {
        let rows = rows();
        let mut press = RowPress::default();
        // Released outside the window, where it isn't seen.
        press.take(&rows, &[(Pos2::new(100.0, 50.0), true)]);
        assert_eq!(
            press.take(&rows, &[(Pos2::new(100.0, 82.0), true), (Pos2::new(100.0, 82.0), false)]),
            Some(1)
        );
    }

    #[test]
    fn a_point_finds_the_row_it_s_in() {
        let rows: Vec<egui::Rect> = (0..3)
            .map(|i| egui::Rect::from_min_size(Pos2::new(12.0, 38.0 + 32.0 * i as f32), vec2(256.0, 32.0)))
            .collect();
        assert_eq!(row_at(&rows, Pos2::new(20.0, 40.0)), Some(0));
        assert_eq!(row_at(&rows, Pos2::new(267.9, 101.9)), Some(1));
        assert_eq!(row_at(&rows, Pos2::new(100.0, 102.0)), Some(2), "a shared edge belongs to the row below");
        assert_eq!(row_at(&rows, Pos2::new(5.0, 40.0)), None, "the ground's padding");
        assert_eq!(row_at(&rows, Pos2::new(20.0, 10.0)), None, "the header");
        assert_eq!(row_at(&rows, Pos2::new(20.0, 200.0)), None);
    }
}
