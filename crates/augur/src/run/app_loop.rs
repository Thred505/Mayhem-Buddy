//! The game loop's thread: it ticks the Runner and publishes to the app's windows.

use super::*;

/// Publish `value` (the main window's view, or the overlay) unless it's the one already shown.
/// Whether it was published.
#[cfg(any(windows, test))]
pub(super) fn publish_changed<T: PartialEq>(
    shown: &mut Option<T>,
    value: T,
    publish: &mut impl FnMut(&T),
) -> bool {
    if shown.as_ref() == Some(&value) {
        return false;
    }
    publish(&value);
    *shown = Some(value);
    true
}

/// While the overlay shows something or a lobby is published, the loop wakes at least this often,
/// so the overlay and the spells window follow League's windows (alt-tab, minimizing, a move)
/// within this long, and a click on the spells is sent within it.
#[cfg(any(windows, test))]
pub(super) const OVERLAY_TICK: Duration = Duration::from_millis(100);

/// The loop's shortest sleep between two passes.
#[cfg(any(windows, test))]
pub(super) const LOOP_REST: Duration = Duration::from_millis(50);

/// How long the loop sleeps after a pass at `now`: until the next pass is due at `next`, but at
/// least `LOOP_REST`, and at most `OVERLAY_TICK` while the overlay shows something or a lobby is
/// published (`drawn`).
#[cfg(any(windows, test))]
pub(super) fn sleep_for(next: Instant, now: Instant, drawn: bool) -> Duration {
    let wait = next.saturating_duration_since(now);
    let wait = if drawn { wait.min(OVERLAY_TICK) } else { wait };
    wait.max(LOOP_REST)
}

/// Whether the loop parks for `wait` rather than sleeping: only for a wait longer than
/// `OVERLAY_TICK`. The Options window can cut a park short (a Yes to clear the logs, or a change of
/// options: `Shared::game_loop`), but on Windows a park keeps to the system's timer tick, about
/// 16 ms, while a sleep is exact. So a game's short waits keep their timing, and they're short
/// enough for a clear or a change to wait them out.
#[cfg(any(windows, test))]
pub(super) fn parks(wait: Duration) -> bool {
    wait > OVERLAY_TICK
}

/// Something to draw that the overlay window runs no pass for in this long: it can't draw.
#[cfg(any(windows, test))]
pub(super) const OVERLAY_UNDRAWN: Duration = Duration::from_secs(5);

/// At the start, how long the loop waits for the overlay window's first pass (its first frames
/// drawn).
#[cfg(windows)]
const FIRST_PASS_WAIT: Duration = Duration::from_secs(2);
/// How often it looks then.
#[cfg(windows)]
const FIRST_PASS_POLL: Duration = Duration::from_millis(20);

/// Whether the overlay window couldn't draw: something to draw was published at `published`, at
/// least `OVERLAY_UNDRAWN` before `now`, and the window's last pass (`last_pass`) came before it.
/// A window that drew it can then go any time without a pass, while the overlay stays the same.
#[cfg(any(windows, test))]
pub(super) fn overlay_undrawn(published: Option<Instant>, last_pass: Option<Instant>, now: Instant) -> bool {
    published.is_some_and(|at| {
        now.saturating_duration_since(at) >= OVERLAY_UNDRAWN && last_pass.is_none_or(|pass| pass < at)
    })
}

/// The app's windows, as the game loop sees them.
#[cfg(windows)]
pub trait AppWindows {
    /// Show `view` in the main window.
    fn view(&mut self, view: &View);
    /// Draw `overlay` in the overlay window.
    fn overlay(&mut self, overlay: &Overlay);
    /// Show `lobby`'s spells in the spells window beside the League client; `None` takes it away.
    fn lobby(&mut self, lobby: Option<&Lobby>);
    /// When the overlay window last ran a pass; `None` before its first.
    fn overlay_pass(&self) -> Option<Instant>;
    /// The pairs clicked in the spells window since the last call, oldest first.
    fn spell_clicks(&mut self) -> Vec<[i64; 2]>;
    /// Whether the overlay's marks show in screen captures: while its window can show them and
    /// Windows doesn't keep it out.
    fn overlay_in_captures(&self) -> bool;
    /// How many Mayhem games have started this run (`Runner::games`): the main window minimizes once
    /// for each.
    fn games(&mut self, games: u64);
    /// Whether the Options window asked to clear the logs since the last call.
    fn clear_logs_asked(&mut self) -> bool;
    /// The player's options, as the Options window left them (`Shared.choice`).
    fn choice(&self) -> Choice;
}

/// The engine when Windows has none for English: it reads nothing, and the reader never asks it.
/// Its size is `WinOcr`'s fallback, so a path that did ask would still build a whole band image.
#[cfg(windows)]
struct NoOcr;

#[cfg(windows)]
impl Ocr for NoOcr {
    fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        None
    }
    fn max_side(&self) -> u32 {
        2600 // WinOcr's FALLBACK_MAX_DIMENSION
    }
}

/// The run's first line: the version, and the logs folder as `paths::shown` writes it.
#[cfg(any(windows, test))]
pub(super) fn following_line(logs: &Path) -> String {
    format!(
        "Augur {}: following League. Logs go to {}.",
        env!("CARGO_PKG_VERSION"),
        crate::paths::shown(logs)
    )
}

/// Follow League for as long as the app runs. The startup update's pack, then the rest, arrive on
/// `updated` and swap in; the lines on `said` go to the logs; every change to the main window's
/// view, to the overlay and to the lobby goes to `windows`. Runs until the app ends; without English
/// OCR, with card reading off (`Runner::reading_off`).
#[cfg(windows)]
#[allow(clippy::too_many_arguments)] // the data to start with and where it came from, then the loop's ends
pub fn run(
    pack: DataPack,
    styles: StylePack,
    reasons: Reasons,
    loaded: &Loaded,
    icons_version: u64,
    logs: &Path,
    updated: std::sync::mpsc::Receiver<FromUpdate>,
    said: std::sync::mpsc::Receiver<String>,
    windows: &mut impl AppWindows,
) -> Result<(), String> {
    crate::win::init_winrt();
    // The engine's own lines: when it's stuck, and when it answers again.
    let (ocr_log, ocr_said) = std::sync::mpsc::channel();
    // The first frames drawn (the overlay window's first pass, at most 2 s on), so GL's start is in
    // the walk before Windows' OCR library and not in its share.
    let asked = Instant::now();
    while windows.overlay_pass().is_none() && asked.elapsed() < FIRST_PASS_WAIT {
        std::thread::sleep(FIRST_PASS_POLL);
    }
    // What memory holds now, with the windows drawn, before Windows' OCR library comes in.
    let mut before_ocr = crate::win::memory();
    let ocr = crate::win::ocr::WinOcr::english(ocr_log);
    // The engine `english` made told the language: it goes now, and each game makes its own.
    // Without a language tag it stays, and the library's line says it's in the figure.
    let let_go = ocr.as_ref().is_some_and(|o| o.release());
    let mut with_ocr = ocr.as_ref().map(|_| crate::win::memory());
    let mut env = crate::win::env::WinEnv::new();
    let engine: &dyn Ocr = match &ocr {
        Some(o) => o,
        None => &NoOcr,
    };
    let mut runner = Runner::new(engine, pack, logs, Instant::now());
    runner.say(&following_line(logs));
    runner.say(&crate::launcher_line(std::env::var_os(augur_sign::contract::LAUNCHER_VERSION)));
    if let Some(v) = crate::held_back() {
        runner.say(&format!("Update held back: {v} didn't start here last time"));
    }
    if ocr.is_none() {
        runner.reading_off();
    }
    runner.say_loaded(loaded, icons_version);
    // Each startup walk names its allocations, in the order they were read.
    let mut before_windows = crate::resources::before_windows();
    if let Some(m) = before_windows.as_mut() {
        runner.see_memory(m, ReadAt::BeforeWindows);
    }
    runner.see_memory(&mut before_ocr, ReadAt::Windows);
    if let Some(m) = with_ocr.as_mut() {
        runner.see_memory(m, ReadAt::OcrLibrary);
    }
    // The floor's shares, once a run, before the first pass: before the windows (main's walk), with
    // them, and what Windows' OCR library added.
    for line in
        crate::resources::startup_lines(before_windows.as_ref(), &before_ocr, with_ocr.as_ref(), let_go)
    {
        runner.say(&line);
    }
    if let Some(check) = crate::win::holders::heap_check() {
        runner.say(&crate::startup_facts::heap_check_line(&check));
    }
    runner.say_outside(&mut env);
    runner.swap_styles(styles, &loaded.styles, &loaded.style_warnings);
    runner.swap_reasons(reasons, &loaded.reasons);
    let mut shown = None;
    // The overlay window starts with nothing to show, and no lobby.
    let mut overlay_shown = Some(Overlay::default());
    let mut lobby_shown = Some(None);
    // No game has started yet.
    let mut games_shown = Some(0);
    // When something for the overlay window to draw was last published, and whether the window not
    // drawing it was said. A lobby doesn't count: the spells window draws it.
    let (mut drawn_at, mut undrawn_said) = (None, false);
    loop {
        for msg in updated.try_iter() {
            runner.take(msg);
        }
        runner.say_sent(&said);
        runner.say_sent(&ocr_said);
        if windows.clear_logs_asked() {
            runner.clear_logs();
        }
        // Clicks queued meanwhile: the last one is what's wanted, and each costs two requests.
        if let Some(pair) = windows.spell_clicks().pop() {
            runner.click_spells(&mut env, pair, Instant::now());
        }
        // The options before the pass, so a change shows in this pass's overlay.
        runner.set_choice(windows.choice());
        runner.set_ink_in_captures(windows.overlay_in_captures());
        let next = runner.tick(&mut env, Instant::now());
        let view = runner.view();
        publish_changed(&mut shown, view, &mut |v: &View| windows.view(v));
        // Taken before the publish, so the window's pass for it always comes later.
        let at = Instant::now();
        let published =
            publish_changed(&mut overlay_shown, runner.overlay(), &mut |o: &Overlay| windows.overlay(o));
        let drawn = overlay_shown.as_ref().is_some_and(|o| !o.is_empty());
        publish_changed(&mut lobby_shown, runner.lobby(), &mut |l: &Option<Lobby>| windows.lobby(l.as_ref()));
        publish_changed(&mut games_shown, runner.games(), &mut |n: &u64| windows.games(*n));
        let lobby = lobby_shown.as_ref().is_some_and(Option::is_some);
        if published && drawn {
            drawn_at = Some(at);
        }
        if !undrawn_said && overlay_undrawn(drawn_at, windows.overlay_pass(), Instant::now()) {
            undrawn_said = true;
            runner.say("The overlay window couldn't be drawn");
        }
        // A long wait is parked, so the Options window can wake it for a clear or a change of
        // options (`parks`). Any other wake only brings the next pass forward.
        let wait = sleep_for(next, Instant::now(), drawn || lobby);
        if parks(wait) { std::thread::park_timeout(wait) } else { std::thread::sleep(wait) }
    }
}
