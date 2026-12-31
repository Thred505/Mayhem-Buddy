//! The app: the main window on the main thread, showing the startup view and then the main view
//! (`augur_ui::shell`); the overlay window, which exists from the start and stays hidden while it
//! has nothing to show, for the game's marks over League and, in a Mayhem champion select, for the
//! bench's win rates over the League client; in a Mayhem champion select the spells window beside
//! the League client (`spells_window`), made at the first one and kept, hidden, between them; and,
//! from the main window's gear, the Options window (`augur_ui::options`). The startup update and
//! the game-following loop run on their own threads and publish into `Shared`. The player's options
//! are read once before them, and saved by a thread of their own (`settings_file`).

use crate::exclude::Exclusion;
use crate::main_window::{self, GameMinimize};
use crate::paths;
use crate::place_window::PlaceWindow;
use crate::run::{AppWindows, FromUpdate};
use crate::settings_file::{self, Loaded, Outcome, Saver, Timing};
use crate::spells_window::SpellsWindow;
use crate::win::overlay::OverlayWindow;
use augur_core::fetch::Http;
use augur_core::game::Status;
use augur_core::geometry::Rect;
use augur_core::icons::Icons;
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::reasons::Reasons;
use augur_core::refresh::Sources;
use augur_core::settings::Choice;
use augur_core::styles::StylePack;
use augur_core::update;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::options::{self, Life, OPTIONS_TITLE, Options, box_shows, options_id};
use augur_ui::overlay::ItemIcons;
use augur_ui::shell::{
    Cover, Lobby, OverlayStep, Shared, Shell, overlay_cover, overlay_id, overlay_steps, overlay_viewport,
    place_id, place_viewport, spells_id, spells_viewport,
};
use augur_ui::startup::{Finish, Startup};
use augur_ui::status::{Action, View, data_line};
use augur_ui::theme;
use eframe::egui::{self, SystemTheme, ViewportCommand, ViewportId};
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

/// The Grade logo, drawn by `augur_ui::brand::app_icon` and rendered by `augur-preview`.
const ICON: &[u8] = include_bytes!("../assets/icon-256.png");
/// How long eframe has to make the overlay window, from the first look for it.
const OVERLAY_WAIT: Duration = Duration::from_secs(5);

/// Shows the windows until they close. `loop_failed` is set when the game loop stops on an error
/// or a panic: it shows that in a box and then closes the window.
pub fn run(
    pack: DataPack,
    styles: StylePack,
    reasons: Reasons,
    icons: Icons,
    loaded: crate::run::Loaded,
    logs: &Path,
    loop_failed: Arc<AtomicBool>,
) -> Result<(), String> {
    let icons_version = icons.version;
    // The player's options, read once, before any window or thread: the overlay's first look is
    // theirs. Its lines wait in the window log for the game loop.
    let saved = settings_file::load(&settings_file::path());
    let view = View {
        status: Status::WaitingForLeague,
        champion: None,
        data: data_line(&pack.patch, Some(styles.styles.len())),
        // No Clear logs until the game loop says the logs are on.
        logs_on: false,
        cleared: 0,
        reading_off: false,
        // Known before the window exists, so the main view starts at its one height: the game
        // loop's first publish gives the same answer.
        old_launcher: crate::old_launcher(crate::launcher_version(std::env::var_os(
            augur_sign::contract::LAUNCHER_VERSION,
        ))),
    };
    let shared = Arc::new(Mutex::new(Shared {
        startup: Startup::new(Instant::now())
            .updated_to(crate::just_updated_to())
            .held_back(crate::held_back()),
        view,
        overlay: Overlay::default(),
        lobby: None,
        overlay_failed: false,
        spell_clicks: Vec::new(),
        overlay_excluded: false,
        overlay_pass: None,
        icons: Some(icons),
        clear_logs: false,
        // Set once the game loop's thread is spawned.
        game_loop: None,
        choice: saved.settings.choice(),
        save_failed: false,
        options_open: false,
    }));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(augur_sign::contract::MAIN_TITLE)
        .with_inner_size([theme::STARTUP_WIDTH, 250.0])
        .with_decorations(false)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_drag_and_drop(false)
        // Every window shares the GL config made for this one, so it's asked for see-through, for
        // the overlay. This window stays opaque: it paints its whole body.
        .with_transparent(true);
    // One copy of the app's icon, for the main window and the Options window.
    let icon = icon().map(Arc::new);
    if let Some(icon) = &icon {
        viewport = viewport.with_icon(icon.clone());
    }
    let native = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let logs = logs.to_path_buf();
    // Lines for augur.log from the window's own code, which has no log; the game loop says them.
    let (window_log, said) = mpsc::channel::<String>();
    // Said after the run's first lines, at the game loop's first pass.
    for line in &saved.lines {
        let _ = window_log.send(line.clone());
    }
    // The Mayhem games started, as the game loop counts them; this window minimizes for each.
    let games = Arc::new(AtomicU64::new(0));
    let log = window_log.clone();
    let spells = Arc::new(Mutex::new(SpellsWindow::new(window_log.clone())));
    let place = Arc::new(Mutex::new(PlaceWindow::new(window_log.clone())));
    let overlay = Arc::new(Mutex::new(OverlayState::new(window_log)));
    eframe::run_native(
        "Augur",
        native,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            // The minimum shown time counts from here, not from before the window existed.
            Shared::lock(&shared).startup = Startup::new(Instant::now())
                .updated_to(crate::just_updated_to())
                .held_back(crate::held_back());
            fonts::install(&ctx, UiFaces::segoe(&windows_fonts()));
            augur_ui::shell::no_keyboard_zoom(&ctx);
            augur_ui::shell::dark_title_bars(&ctx);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
            // Before the threads: from here on, every change the Options window makes is saved.
            let saver = start_saver(&ctx, &shared, saved, log.clone());
            start_workers(
                &ctx,
                &shared,
                pack,
                styles,
                reasons,
                loaded,
                icons_version,
                &logs,
                said,
                loop_failed,
                games.clone(),
            );
            let shell = Shell::new(shared.clone());
            // Filled from `Shared.icons` by the overlay window's and the spells window's passes;
            // both draw with them.
            let icons = shell.icons();
            let (minimize, spells_kept, spells_lobby) = (GameMinimize::default(), false, false);
            let options_state = Arc::new(Mutex::new(OptionsState { life: Life::new(icon), content: None }));
            Ok(Box::new(App {
                shell,
                shared,
                overlay,
                spells,
                icons,
                logs,
                log,
                games,
                minimize,
                spells_kept,
                spells_lobby,
                saver,
                options: options_state,
                options_shown: false,
                place,
                place_shown: false,
                overlay_made: false,
                gl_said: false,
            }))
        }),
    )
    .map_err(|e| format!("Augur couldn't open its window: {e}"))
}

struct App {
    shell: Shell,
    shared: Arc<Mutex<Shared>>,
    overlay: Arc<Mutex<OverlayState>>,
    /// The spells window, from the first Mayhem champion select with spells to show.
    spells: Arc<Mutex<SpellsWindow>>,
    /// The item and spell icons' textures, loaded by the overlay window's or the spells window's
    /// passes, and drawn with by both.
    icons: Arc<Mutex<ItemIcons>>,
    logs: PathBuf,
    /// To augur.log, through the game loop.
    log: mpsc::Sender<String>,
    /// The Mayhem games started this run (`Windows::games`).
    games: Arc<AtomicU64>,
    /// Which of them this window has minimized for, or left minimized.
    minimize: GameMinimize,
    /// Whether this window's last pass kept the spells window's viewport.
    spells_kept: bool,
    /// Whether a champion select's lobby was up at the last `logic`.
    spells_lobby: bool,
    /// Saves the player's options, on its own thread.
    saver: Saver,
    /// The Options window: its life, and its content while it's open.
    options: Arc<Mutex<OptionsState>>,
    /// Whether this window's last pass kept the Options window.
    options_shown: bool,
    /// The box window, while Options places the tracker on screen before a game.
    place: Arc<Mutex<PlaceWindow>>,
    /// Whether this window's last pass showed the box window.
    place_shown: bool,
    /// Whether the overlay window was asked for yet: it's made once, at the first pass.
    overlay_made: bool,
    /// Whether the GL driver's line was said: once a run.
    gl_said: bool,
}

/// The Options window across passes, on the UI thread. Locks: PlaceWindow's, then this one, then
/// `Shared`'s, when more than one is needed; never the other way.
pub(crate) struct OptionsState {
    life: Life,
    /// Its content, made at each opening, so its logs row starts from the clear count then.
    pub(crate) content: Option<Options>,
}

impl eframe::App for App {
    /// Before each pass of this window, and in place of one while eframe runs none (minimized, with
    /// no child window it counts as visible).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let games = self.games.load(Ordering::SeqCst);
        main_window::minimize_for_game(ctx, &mut self.minimize, games, &self.log);
        let (lobby, options_open, status) = {
            let shared = Shared::lock(&self.shared);
            (shared.lobby.is_some(), shared.options_open, shared.view.status)
        };
        // The spells window and the Options window come and go only in this window's pass: ask for
        // one when it's due.
        if lobby != self.spells_lobby || options_open != self.options_shown {
            main_window::ask_for_a_pass(ctx);
        }
        // The champion select's end hides the spells window here, on the UI thread, before any
        // pass, so it never waits for a pass of its own to go.
        if self.spells_lobby && !lobby {
            lock(&self.spells).lobby_ended();
        }
        self.spells_lobby = lobby;
        // An Options window that never came is left out, so the gear can try again; augur.log hears
        // of it once a run.
        let mut options = lock(&self.options);
        // The box window too: it comes and goes in this window's pass, and a game's start has to
        // close it even while the Options window is minimized and gets no pass. That start ends
        // placing here, so the box doesn't come back after the game.
        if let Some(content) = options.content.as_mut() {
            content.leave_placing_for(status);
        }
        let placing = options.content.as_ref().is_some_and(Options::placing);
        if box_shows(placing, status) != self.place_shown {
            main_window::ask_for_a_pass(ctx);
        }
        if let Some(said) = options.life.watch(ctx, options_open, Instant::now()) {
            if let Some(line) = said {
                let _ = self.log.send(line.into());
            }
            options.content = None;
            Shared::lock(&self.shared).options_open = false;
            main_window::ask_for_a_pass(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, eframe_frame: &mut eframe::Frame) {
        crate::counts::passed();
        // The GL driver, once a run: whose memory the GL windows use.
        if !self.gl_said {
            self.gl_said = true;
            if let Some(gl) = eframe_frame.gl() {
                use eframe::glow::HasContext as _;
                let (vendor, renderer, version) = unsafe {
                    (
                        gl.get_parameter_string(eframe::glow::VENDOR),
                        gl.get_parameter_string(eframe::glow::RENDERER),
                        gl.get_parameter_string(eframe::glow::VERSION),
                    )
                };
                let _ = self.log.send(crate::startup_facts::gl_line(&vendor, &renderer, &version));
            }
        }
        // The clear is see-through, for the overlay, so this window paints its own body. Past its
        // edges, so the fill's anti-aliased fringe falls outside the window.
        ui.painter().rect_filled(ui.ctx().viewport_rect().expand(2.0), 0.0, theme::BG);
        let frame = self.shell.frame(ui, Instant::now());
        for c in frame.commands {
            ui.ctx().send_viewport_cmd(c);
        }
        match frame.action {
            Action::Options => self.open_options(ui.ctx()),
            Action::Quit => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            // The logs' buttons are in the Options window (`options_pass`).
            Action::OpenLogs | Action::ClearYes | Action::None => {}
        }
        if let Some(after) = frame.repaint_after {
            ui.ctx().request_repaint_after(after);
        }
        self.keep_overlay(ui.ctx());
        self.keep_options(ui.ctx());
    }

    /// Every window's clear: see-through, for the overlay.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    /// At exit: an options change still waiting is saved at once, waiting a second at most.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.saver.finish(Duration::from_secs(1));
    }
}

impl App {
    /// The overlay window, on every pass from the first: egui makes a window during its parent's
    /// pass and closes one that a pass leaves out. Its own passes run `overlay_pass`.
    fn keep_overlay(&mut self, ctx: &egui::Context) {
        if !self.overlay_made {
            self.overlay_made = true;
            let _ = self.log.send(crate::counts::window_made(crate::counts::Made::Overlay));
        }
        // Found, and made safe, while it's still hidden; and a window that never came gets said.
        let now = Instant::now();
        let (failed, excluded, waiting) = {
            let mut overlay = lock(&self.overlay);
            overlay.look(now);
            (overlay.failed(), overlay.exclusion.excluded(), overlay.waiting(now))
        };
        // Until then, this window looks again by the end of the wait.
        if let Some(left) = waiting {
            ctx.request_repaint_after_for(left, ViewportId::ROOT);
        }
        sync_state(&self.shared, failed, excluded);
        let (shared, overlay, icons) = (self.shared.clone(), self.overlay.clone(), self.icons.clone());
        ctx.show_viewport_deferred(overlay_id(), overlay_viewport(), move |ui, _| {
            overlay_pass(ui, &shared, &overlay, &icons);
        });
        // The spells window from the first champion select on: a pass that leaves it out has egui
        // close it, so it's kept, hidden at 1x1 between champion selects, rather than made and closed
        // each time (the GL driver keeps a little of every window made). One that never came is left
        // out at its champion select's end.
        let lobby = Shared::lock(&self.shared).lobby.is_some();
        let found = lock(&self.spells).found();
        let keep = augur_ui::shell::spells_kept(lobby, found, self.spells_kept);
        if keep {
            if !self.spells_kept {
                let _ = self.log.send(crate::counts::window_made(crate::counts::Made::Spells));
            }
            let (shared, spells, icons) = (self.shared.clone(), self.spells.clone(), self.icons.clone());
            ctx.show_viewport_deferred(spells_id(), spells_viewport(), move |ui, _| {
                crate::counts::passed();
                lock(&spells).pass(ui, &shared, &icons);
            });
            // A window made in this pass gets its first pass from this, not only from the resize
            // that comes with it: a lobby that doesn't change wouldn't ask again. Once found, its
            // own changes ask for its passes.
            if lock(&self.spells).awaited() {
                ctx.request_repaint_of(spells_id());
            }
        } else {
            lock(&self.spells).forget();
        }
        self.spells_kept = keep;
    }

    /// The gear: the Options window opens on this window, its content made from the options and the
    /// clear count now; or, open already, it comes to the front.
    fn open_options(&mut self, ctx: &egui::Context) {
        let mut state = lock(&self.options);
        let mut shared = Shared::lock(&self.shared);
        if state.life.gear(ctx, &mut shared.options_open, Instant::now()) {
            state.content = Some(Options::new(shared.choice, &shared.view));
        }
    }

    /// The Options window while it's open, and the box window while it places the tracker on screen:
    /// egui makes each during this window's pass and closes it once a pass leaves it out, and its GL
    /// memory goes with it.
    fn keep_options(&mut self, ctx: &egui::Context) {
        let open = Shared::lock(&self.shared).options_open;
        if open && !self.options_shown {
            let _ = self.log.send(crate::counts::window_made(crate::counts::Made::Options));
        }
        self.options_shown = open;
        if !open {
            lock(&self.options).content = None;
            lock(&self.place).forget();
            self.place_shown = false;
            return;
        }
        let (builder, awaited) = {
            let state = lock(&self.options);
            (state.life.builder(), state.life.awaited())
        };
        let (shared, state, saver) = (self.shared.clone(), self.options.clone(), self.saver.clone());
        let (logs, log) = (self.logs.clone(), self.log.clone());
        ctx.show_viewport_deferred(options_id(), builder, move |ui, _| {
            options_pass(ui, &shared, &state, &saver, &logs, &log);
        });
        // A window made in this pass gets its first pass from this; then its own input does.
        if awaited {
            ctx.request_repaint_of(options_id());
        }
        // The box window while Options places the tracker on screen, before a game; a pass that
        // leaves it out has egui close it. Locks: OptionsState, then Shared.
        let shows = {
            let options = lock(&self.options);
            let placing = options.content.as_ref().is_some_and(Options::placing);
            box_shows(placing, Shared::lock(&self.shared).view.status)
        };
        if shows && !self.place_shown {
            let _ = self.log.send(crate::counts::window_made(crate::counts::Made::PlaceBox));
        }
        self.place_shown = shows;
        if shows {
            let (state, place, shared) = (self.options.clone(), self.place.clone(), self.shared.clone());
            ctx.show_viewport_deferred(place_id(), place_viewport(), move |ui, _| {
                crate::counts::passed();
                lock(&place).pass(ui, &state, &shared);
            });
            if lock(&self.place).awaited() {
                ctx.request_repaint_of(place_id());
            }
        } else {
            lock(&self.place).forget();
        }
    }
}

/// One pass of the overlay window, on the UI thread: take what the workers left, then hide, or
/// place, show and paint the game's marks or the bench's win rates. It asks for another pass only after a placement,
/// or for the end of a refused rect's wait, so a hidden overlay costs nothing.
fn overlay_pass(
    ui: &mut egui::Ui,
    shared: &Mutex<Shared>,
    overlay: &Mutex<OverlayState>,
    icons: &Mutex<ItemIcons>,
) {
    crate::counts::passed();
    // The lock goes before any Win32 call or painting.
    let (drawn, new_icons) = {
        let mut shared = Shared::lock(shared);
        shared.overlay_pass = Some(Instant::now());
        (shared.overlay.clone(), shared.icons.take())
    };
    if let Some(new_icons) = new_icons {
        *lock(icons) = ItemIcons::new(new_icons);
    }
    // For the memory line at each game's end; a moment of the Context's lock.
    crate::resources::set_atlas(ui.ctx().fonts(|f| f.font_image_resolution()));
    // This callback is the only place the window is shown, so it has to run while the window is
    // hidden. eframe 0.38 runs the overlay's pass but skips this callback when egui's
    // `ViewportInfo::visible` says the window isn't visible (minimized or occluded). A hidden window
    // gets it only because winit 0.30 never reports occlusion on Windows: that leaves it unknown,
    // which eframe takes as visible. If occlusion starts being reported, the overlay stays hidden
    // for good, with only "couldn't be drawn" in augur.log; then try sending the overlay
    // `ViewportCommand::RequestPaintWhileHidden` when the game loop publishes (`Windows::overlay`).
    let cover = overlay_cover(&drawn);
    let paint = lock(overlay).show(cover.rect(), Instant::now(), ui.ctx());
    let (failed, excluded) = {
        let overlay = lock(overlay);
        (overlay.failed(), overlay.exclusion.excluded())
    };
    sync_state(shared, failed, excluded);
    if !paint {
        return;
    }
    // The game's marks, or the bench's win rates over the League client: `paint` draws whichever
    // the overlay holds.
    if cover != Cover::Nothing {
        augur_ui::overlay::paint(ui.painter(), &drawn, &mut lock(icons));
    }
}

/// Copy into `Shared` whether the overlay window can't show anything (`failed`), and whether
/// Windows keeps it out of screen captures (`excluded`): until it's kept out, and while it can show
/// marks, the game loop's reader blanks them in its captures. Take no other lock around it.
fn sync_state(shared: &Mutex<Shared>, failed: bool, excluded: bool) {
    let mut shared = Shared::lock(shared);
    (shared.overlay_failed, shared.overlay_excluded) = (failed, excluded);
}

/// One pass of the Options window, on the UI thread: its own ground, its content, then what that
/// asked for. A change goes to the game loop through `Shared` (which wakes it) and to the saver; a
/// change the saver can't take shows "Couldn't save"; a × or Esc closes it, and what's waiting is
/// saved at once. `Shared` is never held while it paints, as in the main window's frame.
fn options_pass(
    ui: &mut egui::Ui,
    shared: &Mutex<Shared>,
    state: &Mutex<OptionsState>,
    saver: &Saver,
    logs: &Path,
    log: &mpsc::Sender<String>,
) {
    crate::counts::passed();
    let now = Instant::now();
    // What it shows, copied, so the workers can publish while it paints.
    let (view, save_failed) = {
        let shared = Shared::lock(shared);
        (shared.view.clone(), shared.save_failed)
    };
    // As the main window: the clear is see-through, so it paints its own body, past its edges.
    ui.painter().rect_filled(ui.ctx().viewport_rect().expand(2.0), 0.0, theme::BG);
    let (pass, closed, placing) = {
        let mut state = lock(state);
        let OptionsState { life, content } = &mut *state;
        life.began(ui.ctx());
        let Some(content) = content.as_mut() else { return };
        let pass = content.pass(ui, &view, save_failed, now);
        let placing = content.placing();
        // A size Windows refuses is asked once, then the window is placed as it is.
        let asked = life.resize(ui.ctx(), &pass.commands);
        life.settle(ui.ctx(), asked, || crate::win::work_area(OPTIONS_TITLE));
        let closed = life.closing(ui.ctx(), &mut Shared::lock(shared).options_open);
        (pass, closed, placing)
    };
    if let Some(after) = pass.repaint_after {
        ui.ctx().request_repaint_after(after);
    }
    // The main window's pass makes or closes the box window; the box follows the draft (the arrows
    // on the screen move it too).
    if pass.placing_changed {
        ui.ctx().request_repaint_of(ViewportId::ROOT);
    }
    if placing {
        ui.ctx().request_repaint_of(place_id());
    }
    if let Some(choice) = pass.changed {
        let taken = saver.change(choice);
        let mut shared = Shared::lock(shared);
        shared.choose(choice);
        // The saver's thread has stopped: this run's options still hold, but won't be kept.
        if !taken {
            shared.save_failed = true;
        }
    }
    match pass.action {
        Action::OpenLogs => open_logs(logs, log),
        Action::ClearYes => Shared::lock(shared).ask_clear_logs(),
        Action::Options | Action::Quit | Action::None => {}
    }
    if closed {
        saver.now();
    }
}

/// The logs folder in Explorer: Options' Open logs. A folder deleted while Augur runs is made again
/// first: Explorer given a folder that isn't there opens its default one. If it can't be made,
/// that's what opens.
fn open_logs(logs: &Path, log: &mpsc::Sender<String>) {
    let _ = std::fs::create_dir_all(logs);
    if let Err(e) = std::process::Command::new("explorer").arg(logs).spawn() {
        let _ = log.send(format!("Couldn't open the logs folder: {e}"));
    }
}

/// The thread that saves the Options window's changes (`settings_file::Saver`), from what the
/// startup read `saved`. Each save's outcome sets `Shared.save_failed` for the window's "Couldn't
/// save", its lines go to augur.log through the game loop, and an open Options window redraws.
fn start_saver(
    ctx: &egui::Context,
    shared: &Arc<Mutex<Shared>>,
    saved: Loaded,
    log: mpsc::Sender<String>,
) -> Saver {
    let (ctx, shared) = (ctx.clone(), shared.clone());
    Saver::start(settings_file::path(), saved.settings, saved.unreadable, Timing::REAL, move |o: Outcome| {
        for line in o.lines {
            let _ = log.send(line);
        }
        let open = {
            let mut shared = Shared::lock(&shared);
            shared.save_failed = !o.saved;
            shared.options_open
        };
        // Closed, it reads `save_failed` when it next opens.
        if open {
            ctx.request_repaint_of(options_id());
        }
    })
}

/// The overlay window as the UI thread knows it: its HWND once found, whether Windows keeps it out
/// of screen captures, and what went wrong. Each failure is said once, and leaves the overlay
/// hidden; staying in captures isn't one: it shows anyway, and the reader blanks its marks. A
/// window Windows leaves black in captures is one (`Exclusion::stuck`).
struct OverlayState {
    window: Option<OverlayWindow>,
    /// The first look for the window.
    since: Option<Instant>,
    /// It has to stay hidden for good: Windows can't keep it from the focus, make it see-through,
    /// or keep it from showing black in captures.
    unfit: bool,
    /// The tries at keeping it out of screen captures.
    exclusion: Exclusion,
    /// Said already: the window never came; a placement failed; it lost its styles.
    missing_said: bool,
    place_said: bool,
    styles_said: bool,
    /// To augur.log, through the game loop.
    log: mpsc::Sender<String>,
}

impl OverlayState {
    fn new(log: mpsc::Sender<String>) -> OverlayState {
        OverlayState {
            window: None,
            since: None,
            unfit: false,
            exclusion: Exclusion::default(),
            missing_said: false,
            place_said: false,
            styles_said: false,
            log,
        }
    }

    /// The window can't show anything: it never came, or it can't be made safe. Staying in screen
    /// captures doesn't count.
    fn failed(&self) -> bool {
        self.unfit || (self.window.is_none() && self.missing_said)
    }

    /// While the window is still awaited at `now`: how long until it counts as never made.
    fn waiting(&self, now: Instant) -> Option<Duration> {
        let since = self.since?;
        let awaited = self.window.is_none() && !self.unfit && !self.missing_said;
        awaited.then(|| OVERLAY_WAIT.saturating_sub(now.saturating_duration_since(since)))
    }

    /// Until the window is found: look for it, and make it safe to show. Then, once, the first try
    /// at keeping it out of screen captures, made after `protect` set its layered attributes.
    fn look(&mut self, now: Instant) {
        if self.window.is_some() || self.unfit {
            return;
        }
        let since = *self.since.get_or_insert(now);
        match OverlayWindow::find(augur_ui::shell::OVERLAY_TITLE) {
            Some(mut window) => match window.protect() {
                Ok(()) => {
                    window.keep_for_readings();
                    self.window = Some(window);
                    self.exclude(now);
                }
                Err(line) => {
                    window.hide();
                    self.unfit = true;
                    let _ = self.log.send(line);
                }
            },
            None if !self.missing_said && now.saturating_duration_since(since) >= OVERLAY_WAIT => {
                self.missing_said = true;
                let _ = self.log.send("The overlay window couldn't be created".into());
            }
            None => {}
        }
    }

    /// Ask Windows to keep the window out of screen captures, and check a shown one that was, as
    /// `Exclusion::pass` says. Each try, and a lost affinity, go to augur.log. A window left black
    /// in captures is hidden and dropped, and is unfit for the run.
    fn exclude(&mut self, now: Instant) {
        if let Some(window) = self.window.as_ref() {
            for line in self.exclusion.pass(window, now) {
                let _ = self.log.send(line);
            }
        }
        // Black in captures and stuck so: hidden for good, as a window that can't be made safe.
        if self.exclusion.stuck()
            && let Some(mut window) = self.window.take()
        {
            window.hide();
            self.unfit = true;
        }
    }

    /// Hide (`None`), or cover `target`, show and say to paint. After a placement, `ctx` is asked
    /// for one more pass, at the new size. A shown window is then tried or checked as due
    /// (`exclude`), after the steps, so a window shown in this pass counts as shown. Whether to
    /// paint.
    fn show(&mut self, target: Option<Rect>, now: Instant, ctx: &egui::Context) -> bool {
        self.look(now);
        let Some(window) = self.window.as_mut() else { return false };
        let at = window.at(target, now);
        // A rect Windows refused waits. eframe keeps only the latest pass's request for a later pass,
        // and the shrink's resize runs passes at once, so every pass that waits asks for the one at the
        // wait's end.
        if let Some(left) = at.wait {
            ctx.request_repaint_after_for(left, overlay_id());
        }
        let mut paint = false;
        for step in overlay_steps(target, at) {
            match step {
                OverlayStep::Hide => window.hide(),
                OverlayStep::Place(rect) => {
                    if let Err(code) = window.place(rect) {
                        ctx.request_repaint_after_for(window.refused(rect, now), overlay_id());
                        if !self.place_said {
                            self.place_said = true;
                            let _ =
                                self.log.send(format!("The overlay couldn't be placed over League ({code})"));
                        }
                        return false;
                    }
                    ctx.request_repaint_of(overlay_id());
                }
                // Without its styles it stays hidden, shrunk, and isn't painted; its rect is asked
                // for again once its wait ends.
                OverlayStep::Show if !window.show() => {
                    if let Some(rect) = target {
                        ctx.request_repaint_after_for(window.refused(rect, now), overlay_id());
                    }
                    if !self.styles_said {
                        self.styles_said = true;
                        let _ = self.log.send("The overlay window lost its settings; it stays hidden".into());
                    }
                    return false;
                }
                OverlayStep::Show => {}
                OverlayStep::Paint => paint = true,
            }
        }
        // A try made here can leave the window hidden for good: then nothing to paint.
        self.exclude(now);
        paint && !self.unfit
    }
}

/// The lock, even after a panic while it was held: the state is still good.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The update, then the game loop it hands the data pack to as soon as it's ready, and the rest
/// when it ends. Each asks the window to redraw when it publishes. The game loop also says the
/// lines on `said`, and sets `loop_failed` when it stops on an error or a panic. They name the main
/// window: a bare `request_repaint` from here would go to whichever window's pass is running,
/// maybe the overlay's.
#[allow(clippy::too_many_arguments)] // the window, the data to start with, then the game loop's ends
fn start_workers(
    ctx: &egui::Context,
    shared: &Arc<Mutex<Shared>>,
    pack: DataPack,
    styles: StylePack,
    reasons: Reasons,
    loaded: crate::run::Loaded,
    icons_version: u64,
    logs: &Path,
    said: mpsc::Receiver<String>,
    loop_failed: Arc<AtomicBool>,
    games: Arc<AtomicU64>,
) {
    let (tx, updated) = mpsc::channel();
    {
        let (ctx, shared, pack) = (ctx.clone(), shared.clone(), pack.clone());
        let (styles, reasons) = (styles.clone(), reasons.clone());
        std::thread::Builder::new()
            .name("update".into())
            .spawn(move || {
                let saved_patch = pack.patch.clone();
                let ran = std::panic::catch_unwind(AssertUnwindSafe(|| {
                    let mut report = |progress| {
                        Shared::lock(&shared).startup.progress(progress);
                        ctx.request_repaint_of(ViewportId::ROOT);
                    };
                    // The pack goes ahead: the play-style list's icons can take a while.
                    update::run(
                        &Http::new(),
                        &Sources::default(),
                        &paths::data_dir(),
                        pack,
                        &styles,
                        &reasons,
                        &mut report,
                        &mut |pack, outcome| {
                            let _ = tx.send(FromUpdate::Pack(pack, outcome));
                        },
                    )
                }));
                match ran {
                    Ok(mut u) => {
                        let finish = if u.offline { Finish::Offline { saved_patch } } else { Finish::Done };
                        Shared::lock(&shared).startup.finish(finish, Instant::now());
                        ctx.request_repaint_of(ViewportId::ROOT);
                        // New icons go to the overlay window and the spells window; the game loop has
                        // no use for them.
                        if let Some(icons) = u.styles.icons.take() {
                            Shared::lock(&shared).icons = Some(icons);
                            ctx.request_repaint_of(overlay_id());
                            ctx.request_repaint_of(spells_id());
                        }
                        let _ = tx.send(FromUpdate::Rest(u));
                    }
                    // The window moves on as if offline; the game loop keeps the data it has, and names
                    // the panic in augur.log.
                    Err(payload) => {
                        Shared::lock(&shared).startup.finish(Finish::Offline { saved_patch }, Instant::now());
                        ctx.request_repaint_of(ViewportId::ROOT);
                        let _ = tx.send(crate::run::update_stopped(payload.as_ref()));
                    }
                }
            })
            .expect("a thread for the update");
    }
    let (ctx, logs) = (ctx.clone(), logs.to_path_buf());
    let mut windows = Windows { ctx: ctx.clone(), shared: shared.clone(), games };
    let game_loop = std::thread::Builder::new()
        .name("game loop".into())
        .spawn(move || {
            let ran = std::panic::catch_unwind(AssertUnwindSafe(|| {
                crate::run::run(
                    pack,
                    styles,
                    reasons,
                    &loaded,
                    icons_version,
                    &logs,
                    updated,
                    said,
                    &mut windows,
                )
            }));
            let failure = match ran {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e),
                Err(payload) => {
                    let message = payload
                        .downcast_ref::<&str>()
                        .map(|m| m.to_string())
                        .or_else(|| payload.downcast_ref::<String>().cloned())
                        .unwrap_or_else(|| "unknown error".to_string());
                    Some(format!("Augur stopped following League: {message}"))
                }
            };
            if let Some(e) = failure {
                // Set before the box, which waits for a click: the window can be closed meanwhile.
                loop_failed.store(true, Ordering::SeqCst);
                // The error box waits for a click: no marks or panel stay up meanwhile.
                windows.overlay(&Overlay::default());
                windows.lobby(None);
                crate::win::error_box(&e);
                ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        })
        .expect("a thread for the game loop");
    // The Options window wakes the game loop with this: a Yes to clear the logs, or a change of
    // options.
    Shared::lock(shared).game_loop = Some(game_loop.thread().clone());
}

/// The windows as the game loop reaches them: what it publishes goes into `Shared`, and only the
/// window it's for redraws.
struct Windows {
    ctx: egui::Context,
    shared: Arc<Mutex<Shared>>,
    /// The Mayhem games started, for the main window's `logic`.
    games: Arc<AtomicU64>,
}

impl AppWindows for Windows {
    /// The main window redraws; the Options window too, while it's open, when its logs row changes
    /// (a clear, or the logs going off), so "Logs cleared" doesn't wait for the pointer to move, or a
    /// game starts or ends (Place on screen greys, and placing ends); and with it the box window.
    fn view(&mut self, view: &View) {
        let redraw_options = {
            let mut shared = Shared::lock(&self.shared);
            let redraw = shared.options_open && options::redraws(&shared.view, view);
            shared.view = view.clone();
            redraw
        };
        self.ctx.request_repaint_of(ViewportId::ROOT);
        if redraw_options {
            self.ctx.request_repaint_of(options_id());
            // A game's start hides the box in its own pass too.
            self.ctx.request_repaint_of(place_id());
        }
    }

    fn overlay(&mut self, overlay: &Overlay) {
        Shared::lock(&self.shared).overlay = overlay.clone();
        self.ctx.request_repaint_of(overlay_id());
    }

    /// The spells window redraws; the main window only when the lobby comes or goes, as its pass
    /// keeps the spells window and its `logic` hides it at the lobby's end.
    fn lobby(&mut self, lobby: Option<&Lobby>) {
        let came_or_went = {
            let mut shared = Shared::lock(&self.shared);
            let before = shared.lobby.is_some();
            shared.lobby = lobby.cloned();
            before != shared.lobby.is_some()
        };
        self.ctx.request_repaint_of(spells_id());
        if came_or_went {
            self.ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    fn overlay_pass(&self) -> Option<Instant> {
        Shared::lock(&self.shared).overlay_pass
    }

    fn spell_clicks(&mut self) -> Vec<[i64; 2]> {
        std::mem::take(&mut Shared::lock(&self.shared).spell_clicks)
    }

    fn clear_logs_asked(&mut self) -> bool {
        std::mem::take(&mut Shared::lock(&self.shared).clear_logs)
    }

    fn choice(&self) -> Choice {
        Shared::lock(&self.shared).choice
    }

    /// A window that can't show anything draws no marks to blank.
    fn overlay_in_captures(&self) -> bool {
        let shared = Shared::lock(&self.shared);
        !shared.overlay_excluded && !shared.overlay_failed
    }

    /// The main window wakes for its `logic`, which minimizes it for the game.
    fn games(&mut self, games: u64) {
        self.games.store(games, Ordering::SeqCst);
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(ICON).ok()?.to_rgba8();
    Some(egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() })
}

fn windows_fonts() -> PathBuf {
    std::env::var_os("WINDIR").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join("Fonts")
}
