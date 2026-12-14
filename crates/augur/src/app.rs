//! The app: the main window on the main thread, showing the startup view and then the main view
//! (`augur_ui::shell`); the overlay window, which exists from the start and stays hidden while it
//! has nothing to show, for the game's marks over League and, in a Mayhem champion select, for the
//! bench's win rates over the League client; and in a Mayhem champion select the
//! spells window beside the League client (`spells_window`). The startup update and the
//! game-following loop run on their own threads and publish into `Shared`.

use crate::exclude::Exclusion;
use crate::main_window::{self, GameMinimize};
use crate::paths;
use crate::run::{AppWindows, FromUpdate};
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
use augur_core::styles::StylePack;
use augur_core::update;
use augur_ui::fonts::{self, UiFaces};
use augur_ui::overlay::ItemIcons;
use augur_ui::shell::{
    Cover, Lobby, OverlayStep, Shared, Shell, overlay_cover, overlay_id, overlay_steps, overlay_viewport,
    spells_id, spells_viewport,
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
    let view = View {
        status: Status::WaitingForLeague,
        champion: None,
        data: data_line(&pack.patch, Some(styles.styles.len())),
        // No Clear logs until the game loop says the logs are on.
        logs_on: false,
        cleared: 0,
        reading_off: false,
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
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    let logs = logs.to_path_buf();
    // Lines for augur.log from the window's own code, which has no log; the game loop says them.
    let (window_log, said) = mpsc::channel::<String>();
    // The Mayhem games started, as the game loop counts them; this window minimizes for each.
    let games = Arc::new(AtomicU64::new(0));
    let log = window_log.clone();
    let spells = Arc::new(Mutex::new(SpellsWindow::new(window_log.clone())));
    let overlay = Arc::new(Mutex::new(OverlayState::new(window_log)));
    eframe::run_native(
        "Augur",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            // The minimum shown time counts from here, not from before the window existed.
            Shared::lock(&shared).startup = Startup::new(Instant::now())
                .updated_to(crate::just_updated_to())
                .held_back(crate::held_back());
            fonts::install(&ctx, UiFaces::segoe(&windows_fonts()));
            augur_ui::shell::no_keyboard_zoom(&ctx);
            ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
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
            let (minimize, spells_shown) = (GameMinimize::default(), false);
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
                spells_shown,
            }))
        }),
    )
    .map_err(|e| format!("Augur couldn't open its window: {e}"))
}

struct App {
    shell: Shell,
    shared: Arc<Mutex<Shared>>,
    overlay: Arc<Mutex<OverlayState>>,
    /// The spells window, while a Mayhem champion select has spells to show.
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
    /// Whether this window's last pass showed the spells window.
    spells_shown: bool,
}

impl eframe::App for App {
    /// Before each pass of this window, and in place of one while eframe runs none (minimized, with
    /// no child window it counts as visible).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let games = self.games.load(Ordering::SeqCst);
        main_window::minimize_for_game(ctx, &mut self.minimize, games, &self.log);
        // The spells window comes and goes only in this window's pass: ask for one when it's due.
        if Shared::lock(&self.shared).lobby.is_some() != self.spells_shown {
            main_window::ask_for_a_pass(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // The clear is see-through, for the overlay, so this window paints its own body. Past its
        // edges, so the fill's anti-aliased fringe falls outside the window.
        ui.painter().rect_filled(ui.ctx().viewport_rect().expand(2.0), 0.0, theme::BG);
        let frame = self.shell.frame(ui, Instant::now());
        for c in frame.commands {
            ui.ctx().send_viewport_cmd(c);
        }
        match frame.action {
            Action::OpenLogs => {
                // A folder deleted while Augur runs is made again first: Explorer given a folder
                // that isn't there opens its default one. If it can't be made, that's what opens.
                let _ = std::fs::create_dir_all(&self.logs);
                if let Err(e) = std::process::Command::new("explorer").arg(&self.logs).spawn() {
                    let _ = self.log.send(format!("Couldn't open the logs folder: {e}"));
                }
            }
            Action::Quit => ui.ctx().send_viewport_cmd(ViewportCommand::Close),
            // The shell asks first, then hands a Yes to the game loop.
            Action::ClearLogs | Action::ClearYes | Action::ClearNo | Action::None => {}
        }
        if let Some(after) = frame.repaint_after {
            ui.ctx().request_repaint_after(after);
        }
        self.keep_overlay(ui.ctx());
    }

    /// Every window's clear: see-through, for the overlay.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }
}

impl App {
    /// The overlay window, on every pass from the first: egui makes a window during its parent's
    /// pass and closes one that a pass leaves out. Its own passes run `overlay_pass`.
    fn keep_overlay(&mut self, ctx: &egui::Context) {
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
        // The spells window only while there are spells to show: a pass that leaves it out has
        // egui close it, and its GL memory goes with it.
        let lobby = Shared::lock(&self.shared).lobby.is_some();
        if lobby {
            let (shared, spells, icons) = (self.shared.clone(), self.spells.clone(), self.icons.clone());
            ctx.show_viewport_deferred(spells_id(), spells_viewport(), move |ui, _| {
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
        self.spells_shown = lobby;
    }
}

/// One pass of the overlay window, on the UI thread: take what the workers left, then hide, or
/// place, show and paint the game's marks or the bench's win rates. It asks for another pass only after a placement, so a
/// hidden overlay costs nothing.
fn overlay_pass(
    ui: &mut egui::Ui,
    shared: &Mutex<Shared>,
    overlay: &Mutex<OverlayState>,
    icons: &Mutex<ItemIcons>,
) {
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
        let mut paint = false;
        for step in overlay_steps(target, window.at(now)) {
            match step {
                OverlayStep::Hide => window.hide(),
                OverlayStep::Place(rect) => {
                    if let Err(code) = window.place(rect) {
                        window.hide();
                        if !self.place_said {
                            self.place_said = true;
                            let _ =
                                self.log.send(format!("The overlay couldn't be placed over League ({code})"));
                        }
                        return false;
                    }
                    ctx.request_repaint_of(overlay_id());
                }
                // Without its styles it stays hidden, and isn't painted; the next publish tries
                // again.
                OverlayStep::Show if !window.show() => {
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
                    // The window moves on as if offline; the game loop keeps the data it has.
                    Err(_) => {
                        Shared::lock(&shared).startup.finish(Finish::Offline { saved_patch }, Instant::now());
                        ctx.request_repaint_of(ViewportId::ROOT);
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
    // The main window wakes the game loop with this when it asks for a clear.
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
    fn view(&mut self, view: &View) {
        Shared::lock(&self.shared).view = view.clone();
        self.ctx.request_repaint_of(ViewportId::ROOT);
    }

    fn overlay(&mut self, overlay: &Overlay) {
        Shared::lock(&self.shared).overlay = overlay.clone();
        self.ctx.request_repaint_of(overlay_id());
    }

    /// The spells window redraws; the main window only when the lobby comes or goes, as its pass
    /// makes or closes the spells window.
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
