//! The main window: the startup view first, then the main view. Worker threads write `Shared`;
//! each frame reads it, paints, and says what the window has to do: fit its content, gain its
//! title bar when the main view takes over, and keep its place on screen. Also the overlay
//! window's settings, which egui needs every pass.

use crate::startup::{self, Startup};
use crate::status::{self, Action, View};
use crate::theme::{MAIN_WIDTH, STARTUP_WIDTH};
use augur_core::icons::Icons;
use augur_core::lobby::LobbySpells;
use augur_core::overlay::Overlay;
use egui::{Pos2, Ui, ViewportBuilder, ViewportCommand, ViewportId, WindowLevel, vec2};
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
    /// League's client area it covers, in screen pixels.
    pub placed: Option<augur_core::geometry::Rect>,
    pub shown: bool,
}

/// One thing the overlay window does in a pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayStep {
    Hide,
    /// Cover League's client area, in screen pixels, then draw again at the new size.
    Place(augur_core::geometry::Rect),
    Show,
    Paint,
}

/// What the overlay window does this pass, in order. With nothing to draw it hides (the window then forgets
/// its place, so its next show places it again). Otherwise it covers League's client area when that moved,
/// shows, and paints. A window placed while hidden shows on the next pass, so it never shows at its old size.
pub fn overlay_steps(overlay: &Overlay, at: OverlayAt) -> Vec<OverlayStep> {
    if overlay.is_empty() {
        return if at.shown { vec![OverlayStep::Hide] } else { Vec::new() };
    }
    let mut steps = Vec::new();
    if at.placed != Some(overlay.client) {
        steps.push(OverlayStep::Place(overlay.client));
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

/// The League client window (not the game): where it is on screen, the work area of its monitor,
/// its scale (1.5 at 150 %), and whether it is minimized or in front. All in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientAt {
    pub rect: augur_core::geometry::Rect,
    pub work: augur_core::geometry::Rect,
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
}

/// What the workers publish.
pub struct Shared {
    pub startup: Startup,
    pub view: View,
    /// What the overlay window draws. Only the game loop writes it; it starts empty.
    pub overlay: Overlay,
    /// The spells panel, in a Mayhem champion select. Only the game loop writes it.
    pub lobby: Option<Lobby>,
    /// When the overlay window's last pass ran. When none follows something to draw, the game loop
    /// says the window couldn't be drawn.
    pub overlay_pass: Option<Instant>,
    /// Item icons for the overlay, new since its last pass: the startup ones, then the update's.
    /// The overlay window takes them.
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

/// What one frame draws.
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
}

impl Shell {
    pub fn new(shared: Arc<Mutex<Shared>>) -> Shell {
        Shell { shared, screen: Screen::Startup, center: None, recenter: None }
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
        // Nothing to draw: hide once, then nothing.
        assert_eq!(overlay_steps(&Overlay::default(), up), vec![Hide]);
        assert_eq!(overlay_steps(&Overlay::default(), placed), vec![]);
        assert_eq!(overlay_steps(&Overlay::default(), hidden), vec![]);
        // Placed while hidden, it shows on the next pass, painted at its new size.
        let cards = overlay_at(r, true, false);
        assert_eq!(overlay_steps(&cards, hidden), vec![Place(r)]);
        assert_eq!(overlay_steps(&cards, placed), vec![Show, Paint]);
        assert_eq!(overlay_steps(&cards, up), vec![Paint]);
        // League moved while it's up: placed again, and painted meanwhile.
        assert_eq!(overlay_steps(&overlay_at(moved, true, false), up), vec![Place(moved), Paint]);
        // The panel while dead shows the same way.
        assert_eq!(overlay_steps(&overlay_at(r, false, true), placed), vec![Show, Paint]);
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
                let these = overlay_steps(&next, at);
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
            let idle = overlay_steps(&next, at);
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
