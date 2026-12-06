//! The main window: the startup view first, then the main view. Worker threads write `Shared`;
//! each frame reads it, paints, and says what the window has to do: fit its content, gain its
//! title bar when the main view takes over, and keep its place on screen. Also the overlay
//! window's settings, which egui needs every pass, and what it covers: the game's marks, or in
//! champion select the spells panel beside the League client.

use crate::lobby;
use crate::overlay::ItemIcons;
use crate::startup::{self, Startup};
use crate::status::{self, Action, View};
use crate::theme::{MAIN_WIDTH, STARTUP_WIDTH};
use augur_core::geometry::Rect;
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::overlay::Overlay;
use egui::{Pos2, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// While the startup view is up, it redraws this often, for its countdown and its minimum time.
pub const STARTUP_TICK: Duration = Duration::from_millis(250);

/// The overlay window's title. Not "Augur": the one-Augur guard raises the window it finds by
/// that title, and that has to be the main one.
pub const OVERLAY_TITLE: &str = "Augur overlay";

/// The overlay's viewport id.
pub fn overlay_id() -> ViewportId {
    ViewportId::from_hash_of("augur-overlay")
}

/// The overlay window: see-through, click-through, always on top, never active, and off the
/// taskbar. It starts hidden, 1x1 and off-screen; the app places and shows it on its HWND, in
/// physical pixels. The same value every pass, so egui never sends the window a change.
pub fn overlay_viewport() -> ViewportBuilder {
    ViewportBuilder::default()
        .with_title(OVERLAY_TITLE)
        .with_decorations(false)
        .with_transparent(true)
        .with_mouse_passthrough(true)
        .with_window_level(WindowLevel::AlwaysOnTop)
        .with_taskbar(false)
        .with_active(false)
        .with_visible(false)
        .with_resizable(false)
        .with_drag_and_drop(false)
        .with_inner_size([1.0, 1.0])
        .with_position([-32000.0, -32000.0])
}

/// Where the overlay window is, as its last pass left it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayAt {
    /// The rect its client area covers, in screen pixels: League's client area or the spells
    /// panel's.
    pub placed: Option<Rect>,
    pub shown: bool,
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

/// What the overlay window does this pass, in order. With nothing to cover (`None`) it hides (the window then
/// forgets its place, so its next show places it again). Otherwise it covers `target` when that moved, shows,
/// and paints. A window placed while hidden shows on the next pass, so it never shows at its old size.
pub fn overlay_steps(target: Option<Rect>, at: OverlayAt) -> Vec<OverlayStep> {
    let Some(target) = target else {
        return if at.shown { vec![OverlayStep::Hide] } else { Vec::new() };
    };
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

/// The League client window (not the game): where it is on screen, the work area and the scale of
/// its monitor (1.5 at 150 %), and whether it is minimized or in front. All in physical pixels. The
/// scale is the monitor's, whatever DPI awareness the client runs with: it is the one the overlay
/// window gets there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientAt {
    pub rect: Rect,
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
}

/// Where the spells panel goes beside League's client window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dock {
    /// The panel's rect, docked to the client's left edge.
    Left(Rect),
    /// The panel's rect, docked to the client's right edge.
    Right(Rect),
    /// No room beside the client: the panel goes in Augur's main window.
    Main,
}

/// Where a `panel` of that size (width, height) goes beside the `client` window, in screen pixels:
/// `gap` away from its left edge if it fits in `work`, the work area of the client's monitor,
/// else `gap` away from its right edge, else in the main window. It is level with the client's top,
/// moved to stay inside `work`. A panel taller than `work` fits nowhere.
pub fn dock(client: Rect, work: Rect, panel: (i32, i32), gap: i32) -> Dock {
    let (w, h) = panel;
    let bottom = work.y.saturating_add(work.h);
    if h > work.h || w > work.w {
        return Dock::Main;
    }
    let y = client.y.clamp(work.y, bottom - h);
    let right = work.x.saturating_add(work.w);
    let left_x = client.x.saturating_sub(gap).saturating_sub(w);
    if left_x >= work.x {
        return Dock::Left(Rect { x: left_x, y, w, h });
    }
    let right_x = client.x.saturating_add(client.w).saturating_add(gap);
    if right_x.saturating_add(w) <= right {
        return Dock::Right(Rect { x: right_x, y, w, h });
    }
    Dock::Main
}

/// The space between the League client window and the spells panel, in points.
pub const PANEL_GAP: f32 = 8.0;

/// Where `lobby`'s spells panel goes: beside the client window, at its monitor's scale (the panel's
/// size rounded up to whole pixels), when the client is there, not minimized, and has room beside
/// it on its monitor; else in the main window. The overlay window and the main window both ask
/// this, so they agree.
pub fn panel_dock(lobby: &Lobby) -> Dock {
    let Some(client) = lobby.client.filter(|c| !c.minimized) else { return Dock::Main };
    let size = lobby::panel_size(&lobby.spells) * client.scale;
    let gap = (PANEL_GAP * client.scale).round() as i32;
    dock(client.rect, client.work, (size.x.ceil() as i32, size.y.ceil() as i32), gap)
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
    /// The spells panel's rect beside the League client.
    Panel(Rect),
    /// Nothing: the window hides.
    Nothing,
}

impl Cover {
    /// The rect the window covers, in screen pixels; `None` when it hides.
    pub fn rect(self) -> Option<Rect> {
        match self {
            Cover::Marks(r) | Cover::Panel(r) => Some(r),
            Cover::Nothing => None,
        }
    }
}

/// What the overlay window covers: the game's marks when there are any; else the spells panel,
/// docked beside a client window that's in front; else nothing. A panel with no room beside the
/// client (or no client to dock to) shows in the main window instead; behind another window it
/// just hides.
pub fn overlay_cover(overlay: &Overlay, lobby: Option<&Lobby>) -> Cover {
    if !overlay.is_empty() {
        return Cover::Marks(overlay.client);
    }
    match lobby.filter(|l| l.client.is_some_and(|c| c.foreground)).map(panel_dock) {
        Some(Dock::Left(r) | Dock::Right(r)) => Cover::Panel(r),
        Some(Dock::Main) | None => Cover::Nothing,
    }
}

/// The spells the main window shows: `lobby`'s, when the overlay window can't show anything
/// (`overlay_failed`) or the panel has no room or no client to dock beside; else none. The main
/// window redraws for a lobby only when this changes.
pub fn main_spells(lobby: Option<&Lobby>, overlay_failed: bool) -> Option<&LobbySpells> {
    lobby.filter(|l| overlay_failed || panel_dock(l) == Dock::Main).map(|l| &l.spells)
}

/// Paint `spells` in the overlay window's pass while it covers the panel's `rect` (screen pixels):
/// in a child `Ui` of exactly that rect, in points, from the window's corner. The window's client
/// area is a pixel taller (the 1-px fix), and bigger still just after a move onto a monitor with a
/// higher scale; painted over all of it, the panel's rounded corners would be cut off.
pub fn paint_panel(ui: &mut Ui, rect: Rect, spells: &LobbySpells, icons: &mut ItemIcons) {
    let size = vec2(rect.w as f32, rect.h as f32) / ui.ctx().pixels_per_point();
    let panel = egui::Rect::from_min_size(ui.max_rect().min, size);
    lobby::paint(
        &mut ui.new_child(UiBuilder::new().max_rect(panel)),
        spells,
        lobby::Layout::Panel,
        &[],
        icons,
    );
}

/// What the workers publish.
pub struct Shared {
    pub startup: Startup,
    pub view: View,
    /// What the overlay window draws. Only the game loop writes it; it starts empty.
    pub overlay: Overlay,
    /// The spells panel, in a Mayhem champion select. Only the game loop writes it.
    pub lobby: Option<Lobby>,
    /// The overlay window can't show anything: it never came, or it can't be made safe. The spells
    /// panel then shows in the main window, which takes the icons too.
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
    /// Item icons for the overlay, new since its last pass: the startup ones, then the update's.
    /// The overlay window takes them, or the main window while it shows the spells panel.
    pub icons: Option<Icons>,
}

impl Shared {
    /// The lock, even after a worker panicked while holding it: the data is still worth showing.
    pub fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
        shared.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Startup,
    Main,
}

/// What one frame draws: the startup view, or the main view with the spells panel when it can't
/// dock beside the client or the overlay window can't show it.
enum Content {
    Startup(startup::Lines),
    Main(View, Option<LobbySpells>),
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
    /// The item and spell icons' textures, shared with the overlay window: see `icons`.
    icons: Arc<Mutex<ItemIcons>>,
}

impl Shell {
    pub fn new(shared: Arc<Mutex<Shared>>) -> Shell {
        Shell { shared, screen: Screen::Startup, center: None, recenter: None, icons: Arc::default() }
    }

    /// The icons the main window's spells panel draws with, and the overlay window too. Either
    /// window fills them from `Shared.icons`: the overlay window always, the main window while it
    /// shows the panel. Both windows share one egui context, so a texture either loads serves both.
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
        let (content, new_icons) = {
            let mut shared = Shared::lock(&self.shared);
            if self.screen == Screen::Startup && shared.startup.done(now) {
                self.screen = Screen::Main;
                self.recenter = self.center;
                commands.push(ViewportCommand::Decorations(true));
            }
            let content = match self.screen {
                Screen::Startup => Content::Startup(shared.startup.lines(now)),
                Screen::Main => Content::Main(
                    shared.view.clone(),
                    main_spells(shared.lobby.as_ref(), shared.overlay_failed).cloned(),
                ),
            };
            // While it shows the spells panel, new icons are taken by whichever window's pass comes
            // first: both draw with the same ones, and with no overlay window nobody else would.
            let shows_panel = matches!(content, Content::Main(_, Some(_)));
            (content, if shows_panel { shared.icons.take() } else { None })
        };
        if let Some(icons) = new_icons {
            *self.icons.lock().unwrap_or_else(|e| e.into_inner()) = ItemIcons::new(icons);
        }
        match content {
            Content::Startup(lines) => {
                if startup::draw(ui, &lines) {
                    Shared::lock(&self.shared).startup.skip();
                    skipped = true;
                }
            }
            Content::Main(view, None) => action = status::draw(ui, &view),
            Content::Main(view, Some(spells)) => {
                let mut icons = self.icons.lock().unwrap_or_else(|e| e.into_inner());
                action = status::draw_with_spells(ui, &view, Some((&spells, &mut icons)));
            }
        }
        let width = if self.screen == Screen::Startup { STARTUP_WIDTH } else { MAIN_WIDTH };
        let want = vec2(width, ui.min_rect().max.y.ceil());
        match viewport {
            // Minimized, the window has no size to fit and the OS ignores the ask, so every frame
            // would ask again and redraw forever.
            _ if minimized => {}
            (Some(inner), _) if (inner.size() - want).length() <= 0.5 => {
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
        fonts::install(&ctx, UiFaces { regular: None, semibold: None });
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
        use augur_core::overlay::{Card, DeadPanel, Grade};
        let frame = augur_core::geometry::Rect { x: 443, y: 227, w: 298, h: 464 };
        Overlay {
            client,
            cards: if cards {
                vec![Card { frame, grade: Grade::Letter('S'), win_rate: None, note: None }]
            } else {
                vec![]
            },
            dead: dead.then(|| DeadPanel { title: "Core build".into(), goal: None, items: vec![] }),
            ..Overlay::default()
        }
    }

    #[test]
    fn the_overlay_window_places_once_shows_once_then_only_paints() {
        use OverlayStep::{Hide, Paint, Place, Show};
        let r = augur_core::geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        let moved = augur_core::geometry::Rect { x: 0, y: 0, w: 2560, h: 1440 };
        let (hidden, placed) = (OverlayAt::default(), OverlayAt { placed: Some(r), shown: false });
        let up = OverlayAt { placed: Some(r), shown: true };
        // Nothing to cover: hide once, then nothing.
        assert_eq!(overlay_steps(None, up), vec![Hide]);
        assert_eq!(overlay_steps(None, placed), vec![]);
        assert_eq!(overlay_steps(None, hidden), vec![]);
        // Placed while hidden, it shows on the next pass, painted at its new size.
        assert_eq!(overlay_steps(Some(r), hidden), vec![Place(r)]);
        assert_eq!(overlay_steps(Some(r), placed), vec![Show, Paint]);
        assert_eq!(overlay_steps(Some(r), up), vec![Paint]);
        // League moved while it's up: placed again, and painted meanwhile.
        assert_eq!(overlay_steps(Some(moved), up), vec![Place(moved), Paint]);
        // From the game's client area to the spells panel's rect, the same way.
        let panel = augur_core::geometry::Rect { x: 212, y: 100, w: 280, h: 146 };
        assert_eq!(overlay_steps(Some(panel), up), vec![Place(panel), Paint]);
    }

    fn spells(pairs: usize) -> LobbySpells {
        use augur_core::lobby::SpellPair;
        let pair = SpellPair { spells: [4, 32], names: ["Flash".into(), "Mark".into()], win_rate: 52.1 };
        LobbySpells { champion: "Annie".into(), pairs: vec![pair; pairs] }
    }

    const WORK: augur_core::geometry::Rect = augur_core::geometry::Rect { x: 0, y: 0, w: 1920, h: 1040 };
    /// A 1280x720 client in front at 100 %, with room on its left.
    const CLIENT: ClientAt = ClientAt {
        rect: augur_core::geometry::Rect { x: 500, y: 100, w: 1280, h: 720 },
        work: WORK,
        scale: 1.0,
        minimized: false,
        foreground: true,
    };

    fn lobby(client: Option<ClientAt>) -> Lobby {
        Lobby { spells: spells(3), client, set: None }
    }

    /// The panel's size for `spells(3)` at `scale`, in whole pixels.
    fn panel_px(scale: f32) -> (i32, i32) {
        let size = crate::lobby::panel_size(&spells(3)) * scale;
        (size.x.ceil() as i32, size.y.ceil() as i32)
    }

    #[test]
    fn the_game_s_marks_win_over_the_spells_panel() {
        let r = augur_core::geometry::Rect { x: 100, y: 50, w: 1920, h: 1080 };
        let docked = lobby(Some(CLIENT));
        for (cards, dead) in [(true, false), (false, true), (true, true)] {
            let marks = overlay_at(r, cards, dead);
            assert_eq!(overlay_cover(&marks, Some(&docked)), Cover::Marks(r), "cards {cards}, dead {dead}");
            assert_eq!(overlay_cover(&marks, None), Cover::Marks(r));
        }
        assert_eq!(overlay_cover(&Overlay::default(), None), Cover::Nothing);
        assert_eq!(Cover::Marks(r).rect(), Some(r));
        assert_eq!(Cover::Nothing.rect(), None);
    }

    #[test]
    fn the_spells_panel_docks_left_of_the_client_in_front_or_right_when_only_the_right_has_room() {
        let (w, h) = panel_px(1.0);
        let left = augur_core::geometry::Rect { x: 500 - 8 - w, y: 100, w, h };
        assert_eq!(panel_dock(&lobby(Some(CLIENT))), Dock::Left(left));
        assert_eq!(overlay_cover(&Overlay::default(), Some(&lobby(Some(CLIENT)))), Cover::Panel(left));
        assert_eq!(Cover::Panel(left).rect(), Some(left));
        // Near the monitor's left edge.
        let near = ClientAt { rect: augur_core::geometry::Rect { x: 100, ..CLIENT.rect }, ..CLIENT };
        let right = augur_core::geometry::Rect { x: 100 + 1280 + 8, y: 100, w, h };
        assert_eq!(panel_dock(&lobby(Some(near))), Dock::Right(right));
        assert_eq!(overlay_cover(&Overlay::default(), Some(&lobby(Some(near)))), Cover::Panel(right));
    }

    #[test]
    fn a_scaled_client_gets_the_panel_and_the_gap_in_its_pixels_rounded_up() {
        let points = crate::lobby::panel_size(&spells(3));
        for (scale, gap) in [(1.25, 10), (1.5, 12), (1.75, 14), (2.0, 16)] {
            let (w, h) = panel_px(scale);
            assert!(w as f32 >= points.x * scale && (w as f32) < points.x * scale + 1.0, "{scale}");
            assert!(h as f32 >= points.y * scale && (h as f32) < points.y * scale + 1.0, "{scale}");
            let work = augur_core::geometry::Rect { x: 0, y: 0, w: 3840, h: 2080 };
            let rect = augur_core::geometry::Rect { x: 1200, y: 150, w: 1920, h: 1080 };
            let client = ClientAt { rect, work, scale, ..CLIENT };
            let want = augur_core::geometry::Rect { x: 1200 - gap - w, y: 150, w, h };
            assert_eq!(panel_dock(&lobby(Some(client))), Dock::Left(want), "{scale}");
        }
    }

    #[test]
    fn the_spells_panel_goes_to_the_main_window_without_room_a_client_or_with_it_minimized() {
        let maximized = ClientAt { rect: WORK, ..CLIENT };
        // Windows parks a minimized window far off-screen.
        let parked = augur_core::geometry::Rect { x: -32000, y: -32000, w: 160, h: 28 };
        let minimized = ClientAt { rect: parked, minimized: true, ..CLIENT };
        for client in [Some(maximized), None, Some(minimized), Some(ClientAt { minimized: true, ..CLIENT })] {
            assert_eq!(panel_dock(&lobby(client)), Dock::Main, "{client:?}");
            assert_eq!(
                overlay_cover(&Overlay::default(), Some(&lobby(client))),
                Cover::Nothing,
                "{client:?}"
            );
        }
    }

    /// The spells panel's ground in a frame's shapes: a rect in the window's own color.
    fn panel_ground(full: &egui::FullOutput) -> Option<Rect> {
        full.shapes.iter().find_map(|c| match &c.shape {
            egui::Shape::Rect(r) if r.fill == crate::theme::BG => Some(r.rect),
            _ => None,
        })
    }

    #[test]
    fn the_main_window_shows_the_spells_panel_under_the_status_when_it_cant_dock_beside_the_client() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        Shared::lock(&data).view.status = Status::InLobby;
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let mut height = |lobby: Option<Lobby>| {
            Shared::lock(&data).lobby = lobby;
            let (f, full, _) = run(&ctx, &mut shell, t, None, 0.0, None);
            (size_asked(&f).expect("asks for its size").y, panel_ground(&full), texts(&full))
        };
        let (plain, ground, _) = height(None);
        assert_eq!(ground, None);
        let panel = crate::lobby::panel_size(&spells(3));
        let maximized = ClientAt { rect: WORK, ..CLIENT };
        let minimized = ClientAt { minimized: true, ..CLIENT };
        for client in [None, Some(minimized), Some(maximized)] {
            let (with, ground, texts) = height(Some(lobby(client)));
            assert_eq!(with, plain + panel.y, "{client:?}: the window grows by the panel");
            let ground = ground.unwrap_or_else(|| panic!("{client:?}: the panel is painted"));
            assert_eq!(ground.size(), panel, "{client:?}");
            let top = |start: &str| texts.iter().find(|(t, _)| t.starts_with(start)).map(|(_, r)| r.top());
            // Under the status line, above the data line.
            assert!(top("In lobby").is_some_and(|y| y < ground.top()), "{client:?}");
            assert!(top("Data 16.23").is_some_and(|y| y >= ground.bottom()), "{client:?}");
        }
        // Docked beside the client, in front or behind: the main window stays as it was.
        for client in [CLIENT, ClientAt { foreground: false, ..CLIENT }] {
            let (with, ground, _) = height(Some(lobby(Some(client))));
            assert_eq!((with, ground), (plain, None), "{client:?}");
        }
        // The lobby clears: back to its height.
        height(Some(lobby(None)));
        assert_eq!(height(None).0, plain);
    }

    #[test]
    fn without_an_overlay_window_the_main_window_shows_the_spells_panel_and_takes_the_icons() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let icons = || Some(Icons { version: 1, png: Default::default() });
        let mut frame_with = |failed: bool| {
            let mut shared = Shared::lock(&data);
            (shared.overlay_failed, shared.icons) = (failed, icons());
            shared.lobby = Some(lobby(Some(CLIENT)));
            drop(shared);
            let (f, full, _) = run(&ctx, &mut shell, t, None, 0.0, None);
            let left = Shared::lock(&data).icons.is_some();
            (size_asked(&f).expect("asks for its size").y, panel_ground(&full), left)
        };
        // Docked beside a client in front: the overlay window shows it, and takes the icons.
        let (docked, ground, left) = frame_with(false);
        assert_eq!((ground, left), (None, true));
        // The overlay window never came or can't be made safe: the main window shows it.
        let (failed, ground, left) = frame_with(true);
        assert_eq!(failed, docked + crate::lobby::panel_size(&spells(3)).y);
        assert!(ground.is_some());
        assert!(!left, "the main window takes the icons, which nobody else would");
    }

    #[test]
    fn the_main_window_takes_new_icons_while_it_shows_the_spells_panel() {
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        let (ctx, mut shell) = (ctx(), Shell::new(data.clone()));
        let mut taken = |client: Option<ClientAt>| {
            let mut shared = Shared::lock(&data);
            shared.icons = Some(Icons { version: 1, png: Default::default() });
            shared.lobby = Some(lobby(client));
            drop(shared);
            run(&ctx, &mut shell, t, None, 0.0, None);
            Shared::lock(&data).icons.is_none()
        };
        // In the main window, with the overlay window fine: it takes them, whichever window's pass
        // comes first.
        assert!(taken(None));
        assert!(taken(Some(ClientAt { minimized: true, ..CLIENT })));
        // Docked: the overlay window's.
        assert!(!taken(Some(CLIENT)));
    }

    /// The full output of an overlay pass at `ppp` on a client area of `window` pixels that covers
    /// the panel's `rect`: the last of three alike, as a new context asks for another pass after
    /// each of its first two, whatever they paint.
    fn panel_pass(window: (f32, f32), ppp: f32, rect: augur_core::geometry::Rect) -> egui::FullOutput {
        let ctx = ctx();
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(window.0, window.1) / ppp)),
            ..Default::default()
        };
        input.viewports.entry(ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        let mut icons = ItemIcons::default();
        let mut full = None;
        for _ in 0..3 {
            let mut out = ctx.run_ui(input.clone(), |ui| paint_panel(ui, rect, &spells(3), &mut icons));
            out.textures_delta.clear();
            full = Some(out);
        }
        full.expect("the passes ran")
    }

    #[test]
    fn the_panel_fills_exactly_its_rect_however_big_the_overlay_window_is() {
        let points = crate::lobby::panel_size(&spells(3));
        for ppp in [1.0, 1.5, 2.0] {
            let (w, h) = ((points.x * ppp).ceil(), (points.y * ppp).ceil());
            let rect = augur_core::geometry::Rect { x: 212, y: 100, w: w as i32, h: h as i32 };
            let want = Rect::from_min_size(Pos2::ZERO, vec2(w, h) / ppp);
            // One pixel taller (the 1-px fix), and half as big again (just after a move onto a
            // monitor with a higher scale).
            for window in [(w, h + 1.0), (w * 1.5, (h + 1.0) * 1.5)] {
                let ground = panel_ground(&panel_pass(window, ppp, rect)).expect("the panel is painted");
                assert!((ground.min - want.min).length() < 1e-3, "{ppp} {window:?}: {ground:?}");
                assert!((ground.max - want.max).length() < 1e-3, "{ppp} {window:?}: {ground:?}");
            }
        }
    }

    #[test]
    fn the_main_window_s_part_changes_only_when_its_panel_comes_goes_or_changes() {
        let moved = |client: ClientAt, x| ClientAt {
            rect: augur_core::geometry::Rect { x, ..client.rect },
            ..client
        };
        let minimized = ClientAt { minimized: true, ..CLIENT };
        let zed = || Lobby {
            spells: LobbySpells { champion: "Zed".into(), ..spells(3) },
            client: Some(minimized),
            set: None,
        };
        let part = |lobby: &Lobby, failed| main_spells(Some(lobby), failed).cloned();
        // A docked client that moves: the main window shows nothing either way.
        assert_eq!(part(&lobby(Some(CLIENT)), false), None);
        assert_eq!(part(&lobby(Some(moved(CLIENT, 600))), false), None);
        // A client that moves while the panel is in the main window: the same part.
        assert_eq!(part(&lobby(Some(minimized)), false), Some(spells(3)));
        assert_eq!(part(&lobby(Some(moved(minimized, 600))), false), part(&lobby(Some(minimized)), false));
        // It changes when the panel goes into the main window, or its spells change there.
        assert_ne!(part(&lobby(Some(CLIENT)), false), part(&lobby(Some(minimized)), false));
        assert_ne!(part(&zed(), false), part(&lobby(Some(minimized)), false));
        // Without an overlay window, the main window always shows it; with no lobby, never.
        assert_eq!(part(&lobby(Some(CLIENT)), true), Some(spells(3)));
        assert_eq!(main_spells(None, true), None);
    }

    #[test]
    fn painting_the_spells_panel_asks_for_no_more_passes() {
        // The overlay window: a pass that paints the same panel again asks for nothing.
        let points = crate::lobby::panel_size(&spells(3));
        let rect = augur_core::geometry::Rect { x: 212, y: 100, w: points.x as i32, h: points.y as i32 };
        let full = panel_pass((points.x, points.y + 1.0), 1.0, rect);
        assert_eq!(full.viewport_output[&ViewportId::ROOT].repaint_delay, Duration::MAX, "overlay");
        // The main window with the panel in it, fitted to its size.
        let t = Instant::now();
        let data = shared(t);
        Shared::lock(&data).startup.skip();
        Shared::lock(&data).lobby = Some(lobby(None));
        let (ctx, mut shell) = (ctx(), Shell::new(data));
        let size = size_asked(&frame(&ctx, &mut shell, t, None, 0.0)).unwrap();
        let fitted = Rect::from_min_size(Pos2::new(800.0, 400.0), size);
        frame(&ctx, &mut shell, t, Some(fitted), 32.0);
        let (f, full, _) = run(&ctx, &mut shell, t, Some(fitted), 32.0, None);
        assert!(f.commands.is_empty(), "{:?}", f.commands);
        assert_eq!(full.viewport_output[&ViewportId::ROOT].repaint_delay, Duration::MAX, "main window");
    }

    #[test]
    fn a_client_behind_hides_the_spells_panel_without_moving_it_to_the_main_window() {
        let behind = ClientAt { foreground: false, ..CLIENT };
        assert!(matches!(panel_dock(&lobby(Some(behind))), Dock::Left(_)));
        assert_eq!(overlay_cover(&Overlay::default(), Some(&lobby(Some(behind)))), Cover::Nothing);
    }

    /// The overlay window after `steps`: a hide forgets its place.
    fn after(mut at: OverlayAt, steps: &[OverlayStep]) -> OverlayAt {
        for step in steps {
            match *step {
                OverlayStep::Hide => at = OverlayAt::default(),
                OverlayStep::Place(client) => at.placed = Some(client),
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
                assert_eq!(at, OverlayAt { placed: Some(next.client), shown: true }, "overlay {i}");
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
}

#[cfg(test)]
mod dock_tests {
    use super::*;

    const fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }

    const WORK: Rect = rect(0, 0, 1920, 1040);
    const PANEL: (i32, i32) = (300, 400);

    #[test]
    fn the_panel_goes_left_of_the_client_when_it_fits_there() {
        let client = rect(500, 100, 1280, 720);
        assert_eq!(dock(client, WORK, PANEL, 8), Dock::Left(rect(192, 100, 300, 400)));
        // Flush with the work area's edge still fits.
        assert_eq!(dock(rect(308, 100, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(0, 100, 300, 400)));
    }

    #[test]
    fn the_panel_goes_right_when_only_the_right_has_room() {
        // One pixel short on the left.
        assert_eq!(dock(rect(307, 100, 1280, 720), WORK, PANEL, 8), Dock::Right(rect(1595, 100, 300, 400)));
        assert_eq!(dock(rect(0, 100, 1280, 720), WORK, PANEL, 8), Dock::Right(rect(1288, 100, 300, 400)));
        // Flush with the work area's right edge still fits.
        assert_eq!(dock(rect(100, 0, 1512, 720), WORK, PANEL, 8), Dock::Right(rect(1620, 0, 300, 400)));
    }

    #[test]
    fn the_panel_goes_to_the_main_window_when_neither_side_has_room() {
        // A maximized client is the work area.
        assert_eq!(dock(WORK, WORK, PANEL, 8), Dock::Main);
        // One pixel short on the right, too.
        assert_eq!(dock(rect(307, 100, 1613, 720), WORK, PANEL, 8), Dock::Main);
    }

    #[test]
    fn a_client_partly_off_the_work_area_s_top_keeps_the_panel_inside_it() {
        assert_eq!(dock(rect(500, -30, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(192, 0, 300, 400)));
        // Near the bottom, the panel moves up to end at the work area's bottom.
        assert_eq!(dock(rect(500, 900, 1280, 720), WORK, PANEL, 8), Dock::Left(rect(192, 640, 300, 400)));
        // A work area that doesn't start at 0.
        let work = rect(0, 30, 1920, 1010);
        assert_eq!(dock(rect(500, 0, 1280, 720), work, PANEL, 8), Dock::Left(rect(192, 30, 300, 400)));
    }

    #[test]
    fn a_monitor_at_negative_coordinates_works_the_same() {
        let work = rect(-1920, 0, 1920, 1040);
        assert_eq!(dock(rect(-1500, 50, 1280, 720), work, PANEL, 8), Dock::Left(rect(-1808, 50, 300, 400)));
        assert_eq!(dock(rect(-1920, 50, 1280, 720), work, PANEL, 8), Dock::Right(rect(-632, 50, 300, 400)));
        assert_eq!(dock(work, work, PANEL, 8), Dock::Main);
        // Above the main monitor too.
        let above = rect(0, -1080, 1920, 1040);
        assert_eq!(dock(rect(400, -1100, 1280, 720), above, PANEL, 8), Dock::Left(rect(92, -1080, 300, 400)));
    }

    #[test]
    fn a_panel_taller_than_the_work_area_fits_nowhere() {
        assert_eq!(dock(rect(500, 100, 1280, 720), WORK, (300, 1041), 8), Dock::Main);
        assert_eq!(dock(rect(500, 0, 1280, 720), WORK, (300, 1040), 8), Dock::Left(rect(192, 0, 300, 1040)));
    }

    #[test]
    fn a_scaled_client_is_docked_with_the_caller_s_bigger_pixel_sizes() {
        // At 150 %: a 1920x1080 client, a 450x600 panel and a 12-px gap, on a 3840x2160 monitor.
        let work = rect(0, 0, 3840, 2080);
        let client = rect(900, 150, 1920, 1080);
        assert_eq!(dock(client, work, (450, 600), 12), Dock::Left(rect(438, 150, 450, 600)));
        assert_eq!(
            dock(rect(450, 150, 1920, 1080), work, (450, 600), 12),
            Dock::Right(rect(2382, 150, 450, 600))
        );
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
        ClientAt { rect, work, scale, minimized: false, foreground: true }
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
