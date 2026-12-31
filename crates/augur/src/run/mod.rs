//! `augur.exe` with no arguments: wait for League, follow each Mayhem game, read the cards when a
//! pick is due, track the picks, and check them against the match history afterwards. It runs on
//! its own thread and publishes what the main window shows; augur.log carries the rest. The
//! Windows calls sit behind `Env`, so the whole loop runs with fakes on Linux.

use crate::allocs::ReadAt;
use crate::api_fail::{ApiFail, live_failure, session_failure};
use crate::api_log::ApiLog;
use crate::ink::{self, Ink};
use crate::reader_log::ReaderLog;
use crate::report::{
    AUGUR_OLD_LOGS, LOG_CAP, Log, clear_bands, clear_logs, keep_newest, save_band, stamp_after,
};
use crate::resources::{Memory, Resources};
use crate::watch::{Seen, Watch};
use augur_core::bench;
use augur_core::builds::lift_number;
use augur_core::combo::{self, AFTER_RESPAWN, Combo};
use augur_core::game::{Change, EVENT_CARDS, FAST_WINDOW, HEARTBEAT, SCAN_CARDS, SCAN_FAST, Status, Watcher};
use augur_core::geometry::{Layout, PickAt, Rect, capture_rect, click_areas};
use augur_core::live_fields;
use augur_core::lobby::LobbySpells;
use augur_core::localapi::{QUICK, Response};
use augur_core::matcher::{Line, Matcher};
use augur_core::notes::{Dead, Leans, Note, STAR, Scene, Why, base_item};
use augur_core::overlay::{Look, Overlay, with_why};
use augur_core::pack::DataPack;
use augur_core::picks::{Check, Event, Looks, Made, Pick, Tracker, check};
use augur_core::reader::{Ocr, Ready};
use augur_core::reasons::Reasons;
use augur_core::refresh::Outcome;
use augur_core::riot::{self, Build, GameStart, ItemFacts, Lockfile, Phase, Session, WindowMode};
use augur_core::settings::Choice;
use augur_core::start::{NOT_A_BUY, POTIONS, START_CAP, StartEnd, StartGone, StartWindow};
use augur_core::styles::StylePack;
use augur_core::triggers::{START_WAIT, ScanFor, Triggers, owed_levels};
use augur_core::update::{UPDATE_TIME, Updated};
use augur_ui::lobby;
use augur_ui::place::{Scale, pick_fits};
use augur_ui::shell::{ClientAt, Lobby, spells_where};
use augur_ui::status::{View, data_line};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[cfg(any(windows, test))]
mod app_loop;
mod client;
mod game;
mod reader;
mod spells;
mod start;

use self::game::Game;
#[cfg(windows)]
pub use app_loop::{AppWindows, run};
#[cfg(test)]
use app_loop::{
    LOOP_REST, OVERLAY_TICK, OVERLAY_UNDRAWN, following_line, overlay_undrawn, parks, publish_changed,
    sleep_for,
};
#[cfg(test)]
use reader::{after_comma, unread_slot_line};
#[cfg(test)]
use spells::{bench_line, rate_text};
#[cfg(test)]
use start::dead_line;

/// The session phases Augur doesn't know said in one run, at most.
const PHASE_NAMES: usize = 3;
/// Look for the League client this often while it's closed.
const CLIENT_EVERY: Duration = Duration::from_secs(5);
/// Ask the client's gameflow session, and the game's Live Client API, this often.
const POLL_EVERY: Duration = Duration::from_secs(2);
/// The walks after a game's end and after a Mayhem champion select wait this long, for the overlay or the
/// spells window to have gone.
const WALK_AFTER: Duration = Duration::from_secs(1);
/// While you're dead, ask the Live Client API this often instead: a respawn is seen within about
/// this long, and the tracker's 15 s after it count from then.
const DEAD_POLL_EVERY: Duration = Duration::from_millis(500);
/// Waits before each try to read a finished game from the match history. The game can show up
/// late, so the tries spread over about two minutes (Hexsight's numbers). Adapted from Hexsight
/// (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md).
const HISTORY_TRIES: [Duration; 5] = [
    Duration::from_secs(4),
    Duration::from_secs(10),
    Duration::from_secs(20),
    Duration::from_secs(30),
    Duration::from_secs(60),
];
/// Title bands kept as evidence.
pub(crate) const BANDS_KEPT: usize = 20;
/// The Live Client field-name files kept (`live-fields-*.txt`, saved only when a name has "augment" in it).
const LIVE_FIELDS_KEPT: usize = 20;
/// Title bands saved per game; past them, an unread look is said at most this often, unsaved.
const BANDS_PER_GAME: u32 = 5;
const UNREAD_SAY_EVERY: Duration = Duration::from_secs(60);
/// At most this many names under more than one id are named in their line; the rest are counted.
const SHARED_SAID: usize = 5;

/// Where the cursor was and how many mouse events the hook had counted, at one ask.
pub type Heard = ((i32, i32), u64);

/// The hook heard the mouse between two asks: unless the cursor moved and its count stayed. An
/// ask without both says nothing against it.
pub fn hears(last: Option<Heard>, now: Option<Heard>) -> bool {
    match (last, now) {
        (Some((was, n)), Some((at, m))) => !(was != at && n == m),
        _ => true,
    }
}

/// What the last ask read (`Heard`), and whether it already saw the cursor move with no count.
/// `Default` has nothing to compare, as after a start or a stop.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hearing {
    last: Option<Heard>,
    missed: bool,
}

impl Hearing {
    /// Whether the hook still hears, at an ask that read `now`: deaf only when this ask and the one
    /// before both saw the cursor move with no count (`hears`). One such ask alone can be a torn
    /// read: the hook counts a move before Windows places the cursor, so an ask between the two
    /// reads the old cursor with the new count, and the next, with the mouse still, sees it moved.
    pub fn ask(&mut self, now: Option<Heard>) -> bool {
        let missed = !hears(self.last, now);
        let deaf = missed && self.missed;
        (self.last, self.missed) = (now, missed);
        !deaf
    }
}
/// A card still unread this long after the cards around it read says what OCR read in its column,
/// once a pick: longer than the watch's one re-read of such a read (2 s), so a title still fading in
/// says nothing.
const UNREAD_SLOT_AFTER: Duration = Duration::from_secs(3);
const _: () = assert!(UNREAD_SLOT_AFTER.as_millis() > crate::watch::PARTIAL_REUSE.as_millis());
/// Those lines a game, so a game whose cards never read whole can't fill the log; and in each, at
/// most this many of the column's lines, each cut to this many letters.
const UNREAD_SLOT_LINES: u32 = 5;
const UNREAD_TEXT_LINES: usize = 4;
const UNREAD_TEXT_CHARS: usize = 40;
/// How long hidden cards keep the cards-up pace: the scoreboard, a popup or the shop is usually
/// shorter. The mouse hook stays on through the hide, until it ends or settles (a card clicked as the
/// cards went: their pick closes them).
const HIDDEN_WATCH: Duration = Duration::from_secs(20);
/// While the cards are hidden past the watch, with no look due or the next one at the heartbeat, how
/// often the loop checks for a click, which brings the next look sooner: a pick clicked as they come
/// back is read before they go.
const CLICK_CHECK: Duration = Duration::from_millis(50);
/// Outside-click lines a screen; the rest are counted in one line when it closes.
const OUTSIDE_SAID: usize = 5;
/// Your build from the Live Client is used for this long; after that its numbers are left out.
const BUILD_FRESH: Duration = Duration::from_secs(10);
/// In a game, League's window mode is read again this often: the player may switch it mid-game.
const SETTINGS_EVERY: Duration = Duration::from_secs(10);
/// What Augur asks for while League is in Fullscreen.
const SET_BORDERLESS: &str =
    "Set it to Borderless (Settings > Video > Window Mode) so Augur can read the cards";
/// Said once at startup when Windows has no English OCR: everything but the card reader runs.
const READING_OFF: &str = "Card reading is off: Windows has no English OCR. Add English (United States) in \
     Windows Settings > Time & language > Language & region, then restart Augur.";
/// Each game's line when card reading is off (`READING_OFF` is the run's, once, at startup).
const CARD_READER_OFF: &str = "Card reader: off (no English OCR)";
/// Captures failing for this long slow the reader to the heartbeat until one works.
const FAILING_SLOW: Duration = Duration::from_secs(5);
/// In a Mayhem champion select, read the champion you hold this often: a reroll or a swap shows
/// within about this long.
const LOBBY_EVERY: Duration = Duration::from_secs(1);
/// The most "Bench:" lines one champion select writes to augur.log, and the most "Bench labels:"
/// lines; past either, one line says so. A bench that keeps changing can't fill the log.
const BENCH_LINES: u32 = 40;
/// While the bench can be labelled on a client it can be placed on, read the champion-select
/// session this often instead of `LOBBY_EVERY`: a swap's old labels show at most this long before
/// the read that hides them. It is three of the loop's `OVERLAY_TICK` wakes, so the reads ride the
/// wakes the drawn overlay already has and add none of their own.
const BENCH_EVERY: Duration = Duration::from_millis(300);
/// After a click on a pair, its row says "Set" or "Couldn't set" this long.
pub const SET_SHOWN: Duration = Duration::from_secs(2);

/// How long with no Mayhem game and no Mayhem champion select before the first idle trim and its
/// line, then how long between the next ones in the same spell.
pub const IDLE_AFTER: Duration = Duration::from_secs(5 * 60);
pub const IDLE_AGAIN: Duration = Duration::from_secs(60 * 60);

/// "idle to 5 min before any game", "idle to 60 min after game 3": the span an idle mark's GL line
/// covers.
fn idle_span(minutes: u64, games: u64) -> String {
    match games {
        0 => format!("idle to {minutes} min before any game"),
        n => format!("idle to {minutes} min after game {n}"),
    }
}

/// An idle spell's `n`th mark: `IDLE_AFTER`, then each full `IDLE_AGAIN`.
fn idle_mark(n: u32) -> Duration {
    if n == 0 { IDLE_AFTER } else { IDLE_AGAIN * n }
}

const SESSION: &str = "/lol-gameflow/v1/session";
const GAME_SETTINGS: &str = "/lol-game-settings/v1/game-settings";
const GAME_VERSION: &str = "/lol-patch/v1/game-version";
const CURRENT_SUMMONER: &str = "/lol-summoner/v1/current-summoner";
const LIVE_DATA: &str = "/liveclientdata/allgamedata";

/// The League game window: its client area on screen, and whether it is in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub rect: Rect,
    pub foreground: bool,
}

/// The League client window (not the game): the type the windows get in a `Lobby`.
pub type ClientWindow = ClientAt;

/// What the loop needs from Windows and from Riot's local APIs.
pub trait Env {
    /// The League client's lockfile, or `None` while the client isn't running.
    fn lockfile(&mut self) -> Option<Lockfile>;
    /// GET on the League Client API.
    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String>;
    /// PATCH with the JSON body `json` on the League Client API.
    fn lcu_patch(&mut self, lock: &Lockfile, path: &str, json: &str) -> Result<Response, String>;
    /// GET on the game's Live Client Data API.
    fn live(&mut self, path: &str) -> Result<Response, String>;
    fn game_window(&mut self) -> Option<Window>;
    /// The League client's window, or `None` while there is none or it isn't visible.
    fn client_window(&mut self) -> Option<ClientWindow>;
    /// The screen inside `r`, as BGRA rows, into `into`: its old pixels are written over, and its
    /// size is set to the capture's. `false` when the copy fails.
    fn capture(&mut self, r: Rect, into: &mut Vec<u8>) -> bool;
    /// The game is over: let go of whatever the captures kept for the next one.
    fn release_capture(&mut self) {}
    /// Start or stop recording left clicks. With `on`, says whether recording is running; with
    /// `off`, `false`.
    fn listen_clicks(&mut self, on: bool) -> bool;
    /// The left clicks since the last call, in screen pixels.
    fn clicks(&mut self) -> Vec<(i32, i32)>;
    /// Mouse events the hook saw since the last call, and the most any one reached it after it
    /// happened, in ms. The Windows hook counts them; elsewhere there are none.
    fn hook_stats(&mut self) -> (u64, u32) {
        (0, 0)
    }
    /// Whether the mouse hook still hears the mouse: `false` once its thread has ended, or when
    /// the cursor moved since the last ask and the hook counted no mouse event (`hears`). `true`
    /// with no hook, and off Windows.
    fn hook_hears(&mut self) -> bool {
        true
    }
    /// What this process holds of the system's resources now, and the most so far; `None` when the
    /// system doesn't say (and off Windows).
    fn resources(&mut self) -> Option<Resources> {
        None
    }
    /// What private memory is made of now, by overlapping views; `None` when the system doesn't
    /// say (and off Windows).
    fn memory(&mut self) -> Option<Memory> {
        None
    }
    /// Ask the system to trim every heap's caches and give back what it can: how long it took, or
    /// why it failed.
    fn trim_heaps(&mut self) -> Result<Duration, String> {
        Err("not on this system".into())
    }

    /// Which loaded DLLs point into `span` and at each heap (`win::holders`); `None` off Windows.
    fn holders(&mut self, _span: Option<crate::holders::Span>) -> Option<crate::holders::Holders> {
        None
    }

    /// The loaded DLLs from outside Windows, by file name, and how long listing them took; `None` off
    /// Windows.
    fn outside_dlls(&mut self) -> Option<(Vec<String>, std::time::Duration)> {
        None
    }

    /// This run's counts of what the windows did (`counts::now`); `None` off Windows.
    fn counts(&mut self) -> Option<crate::counts::Counts> {
        None
    }

    /// The allocation at `base`, read (`walk::Committed`); `None` off Windows.
    fn allocation(&mut self, _base: usize) -> Option<crate::walk::AllocRead> {
        None
    }

    /// Whether the overlay is up over the game now (`OverlaySeen::is_up`); `None` before it was found,
    /// when Windows can't say, and off Windows.
    fn overlay_shown(&mut self) -> Option<bool> {
        None
    }
}

/// What the startup update sends the game loop, in this order: the data pack as soon as it's
/// ready, then the rest when the update ends.
#[allow(clippy::large_enum_variant)] // two messages a run
pub enum FromUpdate {
    Pack(DataPack, Outcome),
    Rest(Updated),
    /// The update stopped on a panic, with its message on one line: the window reads it as offline.
    Failed(String),
}

/// The text a panic carried, or "unknown error".
pub fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|m| m.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown error".to_string())
}

/// What the update thread sends when it panicked: the message on one line, 200 characters at most;
/// "(no message)" for a blank one.
pub fn update_stopped(payload: &(dyn std::any::Any + Send)) -> FromUpdate {
    let words = crate::report::one_line(&panic_message(payload));
    if words.is_empty() {
        return FromUpdate::Failed("(no message)".to_string());
    }
    FromUpdate::Failed(words.chars().take(200).collect())
}

/// A finished game waiting for the match history.
struct HistoryCheck {
    game_id: i64,
    picks: Vec<Pick>,
    tries: usize,
    at: Instant,
}

/// Where the startup data came from, for augur.log: each "cached" or "built in", with a note when
/// there is one (why a cache that was there was refused, or what a cache in use dropped).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub pack: String,
    pub styles: String,
    /// The cached play-style list's own warnings, said with its line at the start.
    pub style_warnings: Vec<String>,
    pub reasons: String,
    pub icons: String,
}

/// Where one piece of startup data came from: the cache when it won over the built-in copy, else
/// the built-in copy; with a note when there is one (why a cache that was there was refused, or
/// what a cache in use dropped). That note is cut to 200 characters: a parse error quotes the
/// value it refused, and a hand-edited cache can make that megabytes.
pub fn loaded_from(cached: bool, note: Option<String>) -> String {
    const MOST: usize = 200;
    let from = if cached { "cached" } else { "built in" };
    match note {
        None => from.into(),
        Some(why) => match why.char_indices().nth(MOST) {
            Some((at, _)) => format!("{from} ({}…)", &why[..at]),
            None => format!("{from} ({why})"),
        },
    }
}

/// What a look is resolved for: the game's client width and height, and the player's options.
type LookKey = (i32, i32, Choice);

pub struct Runner<'a> {
    ocr: &'a dyn Ocr,
    pack: DataPack,
    matcher: Matcher,
    logs: PathBuf,
    /// `augur.log`: everything, each game's lines too, started fresh at each run; the last three
    /// runs' are `augur.old.log`, `augur.old-2.log` and `augur.old-3.log`. `None` when the logs
    /// folder or the file couldn't be made: the logs are off until a game's start can make them.
    log: Option<Log>,
    /// How many times the logs were cleared this run (`View::cleared`).
    cleared: u32,
    /// The size at which augur.log rolls over: `LOG_CAP`, smaller in tests.
    log_cap: u64,
    watcher: Watcher,
    /// What this game keeps: made fresh at each game's start, in one place (`Game::new`).
    game: Game,
    lock: Option<Lockfile>,
    /// The account playing this game, or the last one, read at the game's start (or at its pick
    /// check when the client wasn't there then): the match history's picks are found by it.
    puuid: Option<String>,
    shown: Option<Status>,
    fullscreen: bool,
    /// When to read the window mode again, in a game.
    next_settings: Instant,
    history: Option<HistoryCheck>,
    next_client: Instant,
    next_session: Instant,
    next_live: Instant,
    /// This screen's marks went for a look it couldn't read after a card was clicked, and the log said
    /// so. Once a screen: a new one starts it again.
    marks_off_said: bool,
    /// The overlay's marks show in screen captures, and what it drew lately: blanked from each
    /// capture while they show.
    ink_in_captures: bool,
    ink: Ink,
    /// The last look's capture, kept for the next look's, so a look doesn't allocate one. Let go at
    /// the game's end.
    frame: Vec<u8>,
    /// Windows has no English OCR: the reader never captures this run.
    reading_off: bool,
    /// The augur.exe that started Augur is older than the newest launcher worth having: the main
    /// window says so.
    old_launcher: bool,
    /// The League window as last read, while in a game: where the overlay goes.
    game_window: Option<Window>,
    /// This pass has read the League window already.
    window_read: bool,
    /// The mouse hook was asked for, and not stopped since.
    listening: bool,
    /// The League client's and the Live Client's runs of failed reads (`api_fail`).
    lcu_fail: ApiFail,
    live_fail: ApiFail,
    /// This game's champion, which the data doesn't know, is said.
    champion_said: bool,
    /// The session phases Augur doesn't know, said in this run: `PHASE_NAMES` at most.
    phases_said: Vec<String>,
    /// The client's `GAME_VERSION` answer, as it came (a JSON string), and the data patch and game
    /// patch last said to be behind.
    game_version: Option<String>,
    version_said: Option<(String, String)>,
    /// The play-style list as loaded, kept whole only while a pack may still come to fit it again
    /// (until the startup update's list, its last message); the same list fitted to the data pack;
    /// and how many styles the whole list has, for the main window.
    styles_all: Option<StylePack>,
    styles: Option<StylePack>,
    styles_count: Option<usize>,
    /// The last fit's warnings, as said: the next fit says its own only when they differ.
    fit_said: Vec<String>,
    /// The names under more than one id last said (`say_shared`): a pack says its own only when
    /// they differ.
    shared_said: Vec<augur_core::matcher::Shared>,
    /// The card reasons: none until the built-in or cached ones are swapped in.
    reasons: Reasons,
    /// This game's Live Client field names were said (and saved, when one has "augment" in it): once a game.
    fields_saved: bool,
    /// The styles whose why line has shown this game, by id: each shows once a game.
    whys_shown: BTreeSet<String>,
    /// Where the pick block went for the screen up (`pick_mode`): set as its cards are shown, then
    /// followed while they're drawn (`follow_pick`); `None` with no screen up.
    pick_was: Option<Option<PickAt>>,
    /// The Mayhem games started this run: the main window minimizes once for each.
    games: u64,
    /// The last `Resources` line's numbers this run, for the next line's changes.
    resources_said: Option<Resources>,
    /// The last game's end as it was left, for the next game's start line.
    last_end: Option<Resources>,
    /// When to walk memory again after the last game's end, and after the last Mayhem champion select:
    /// `WALK_AFTER` on, once.
    after_end: Option<Instant>,
    after_champ: Option<Instant>,
    /// A request ran out its deadline with no game followed since the last game's start: said once
    /// (`note_answer`). Between a start and the game's end nothing is asked with no game followed.
    no_game_slow_said: bool,
    /// The last game's session was lost and its OCR engine kept for the same game started again:
    /// let go at the next idle mark or at another game's start.
    engine_kept: bool,
    /// The last game's id, the picks it ended with and how they count: the same game started again goes on
    /// from them (`Tracker::for_restart`).
    carried: Option<(i64, Tracker, Vec<Counts>)>,
    /// This game's start held an engine (made or already held): only then can its end keep one.
    engine_held: bool,
    /// Since when no Mayhem game and no Mayhem champion select has been up, and how many of its
    /// marks (`idle_mark`) this spell has passed (`follow_idle`).
    idle_since: Option<Instant>,
    idle_marks: u32,
    /// Which allocation is which across the memory readings (`allocs`).
    allocs: crate::allocs::Allocs,
    /// The GL driver's arena, followed as the windows work (`gl_mem`).
    gl: crate::gl_mem::GlFollow,
    /// The idle spell's scan was made (`say_holders`): once a spell.
    idle_scanned: bool,
    /// The DLLs from outside Windows said at startup, and whether the first game's start looked again.
    dlls_said: Option<Vec<String>>,
    dlls_checked: bool,
    /// The client's id for the game counted last: a game started again with the same id (its session
    /// lost for a moment during the loading screen, or the client restarted) still counts once. A game
    /// counted before its id came takes the id when it comes.
    counted: Option<i64>,
    /// When the current pass started: how old `build` is.
    clock: Instant,
    /// When this game started.
    game_began: Option<Instant>,
    /// The last gameflow read was a Mayhem champion select. A failed read keeps it; the client
    /// closing ends it.
    champ_select: bool,
    /// When to read the champion-select session again, while in one, and whether the last read was
    /// answered: only then may the bench's faster pace apply.
    next_lobby: Instant,
    lobby_answered: bool,
    /// The spells for the champion you hold, from the last champion-select read, and that
    /// champion's id.
    spells: Option<LobbySpells>,
    spells_champion: Option<i64>,
    /// The League client window, read on every pass while there are spells to show.
    client: Option<ClientWindow>,
    /// The pair last clicked, whether the client took it, and when: the pass after the answer.
    set: Option<([i64; 2], bool, Instant)>,
    /// An answer came since the last pass: the next pass stamps `set` with its time.
    set_answered: bool,
    /// How many spell clicks have been handled, for the spells window.
    answered: u32,
    /// Said in this champion select: the last spells, where the panel went, and the client window.
    spells_said: Option<LobbySpells>,
    panel_said: Option<&'static str>,
    client_said: bool,
    /// The bench said last in augur.log in this champion select, and how many bench lines it has
    /// written (`BENCH_LINES` at most, then one more that says so).
    bench_said: Option<riot::Bench>,
    bench_lines: u32,
    /// The bench from the last champion-select answer, how many answers in a row gave it, and when
    /// the last answer came: what the labels' rules read (`augur_core::bench`).
    bench: Option<riot::Bench>,
    bench_reads: u32,
    bench_read_at: Option<Instant>,
    /// The bench labels are on (`bench::LAYOUT_MEASURED`, or a test's own); the labels' state said
    /// last in this champion select, and how many label lines it has written.
    bench_gate: bool,
    labels_said: Option<Result<(), bench::Hidden>>,
    labels_lines: u32,
    /// The spells for a champion: `LobbySpells::new`, or the tests' own.
    spells_for: fn(&DataPack, &StylePack, i64) -> Option<LobbySpells>,
    /// The player's options, as the Options window left them (`set_choice`).
    choice: Choice,
    /// The last look resolved, with the screen and the options it was resolved for: `look_at`
    /// resolves again only when either changes.
    resolved: Cell<Option<(LookKey, Look)>>,
    /// Resolves a look: `place::look_for`, or the tests' own.
    look_for: fn(i32, i32, &Choice) -> Look,
    /// Said this run: the tracker is drawn smaller than chosen, on a screen with no clear spot beside
    /// the cards at that size.
    shrunk_said: bool,
}

/// How a pick counts for the picks owed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counts {
    /// One of the owed levels'.
    Level,
    /// An extra screen's, recorded then: a pick level's still, if that level is read within
    /// `FAST_WINDOW`.
    Extra(Instant),
    /// An event's screen's, whose cards are all `EVENT_CARDS`: never a pick level's.
    Event,
}

/// "Champion MonkeyKing (Wukong) isn't in the data (patch 16.24)": the champion a Live answer names
/// (`rawChampionName`'s alias, and the display name when it differs), as `shown_name` fits them for a
/// line; `None` when it names none. Nothing is made while both are empty.
fn unknown_champion(live: &riot::Live, patch: &str) -> Option<String> {
    let alias = live.champion_raw.rsplit('_').next().unwrap_or("");
    if alias.is_empty() && live.champion_name.is_empty() {
        return None;
    }
    let alias = riot::shown_name(alias);
    let name = riot::shown_name(&live.champion_name).filter(|n| Some(n) != alias.as_ref());
    let names = match (alias, name) {
        (None, None) => return None,
        (Some(a), None) | (None, Some(a)) => a,
        (Some(a), Some(n)) => format!("{a} ({n})"),
    };
    Some(format!("Champion {names} isn't in the data (patch {patch})"))
}

/// The body of a 200 answer.
fn ok_text(r: Result<Response, String>) -> Option<String> {
    r.ok().filter(|r| r.status == 200).map(|r| r.text())
}

impl<'a> Runner<'a> {
    /// A loop that writes its logs to `logs`. Following League needs no file, so logs that can't
    /// be written are left off, and the main window says so.
    pub fn new(ocr: &'a dyn Ocr, pack: DataPack, logs: &Path, now: Instant) -> Runner<'a> {
        let log = Runner::open_augur_log(logs, LOG_CAP);
        let mut runner = Runner {
            ocr,
            matcher: Matcher::from_pack(&pack),
            pack,
            logs: logs.to_path_buf(),
            log,
            cleared: 0,
            log_cap: LOG_CAP,
            watcher: Watcher::default(),
            game: Game::new(),
            lock: None,
            puuid: None,
            shown: None,
            fullscreen: false,
            next_settings: now,
            history: None,
            next_client: now,
            next_session: now,
            next_live: now,
            marks_off_said: false,
            ink_in_captures: false,
            ink: Ink::default(),
            frame: Vec::new(),
            reading_off: false,
            old_launcher: false,
            game_window: None,
            window_read: false,
            listening: false,
            lcu_fail: ApiFail::new("League client"),
            live_fail: ApiFail::new("Live Client"),
            champion_said: false,
            phases_said: Vec::new(),
            game_version: None,
            version_said: None,
            styles_all: None,
            styles_count: None,
            styles: None,
            fit_said: Vec::new(),
            shared_said: Vec::new(),
            reasons: Reasons::default(),
            games: 0,
            resources_said: None,
            last_end: None,
            after_end: None,
            after_champ: None,
            no_game_slow_said: false,
            engine_kept: false,
            carried: None,
            engine_held: false,
            idle_since: None,
            idle_marks: 0,
            allocs: crate::allocs::Allocs::default(),
            gl: crate::gl_mem::GlFollow::default(),
            idle_scanned: false,
            dlls_said: None,
            dlls_checked: false,
            counted: None,
            fields_saved: false,
            whys_shown: BTreeSet::new(),
            pick_was: None,
            clock: now,
            game_began: None,
            champ_select: false,
            next_lobby: now,
            lobby_answered: false,
            spells: None,
            spells_champion: None,
            client: None,
            set: None,
            set_answered: false,
            answered: 0,
            spells_said: None,
            panel_said: None,
            client_said: false,
            bench_said: None,
            bench_lines: 0,
            bench: None,
            bench_reads: 0,
            bench_read_at: None,
            bench_gate: bench::LAYOUT_MEASURED,
            labels_said: None,
            labels_lines: 0,
            spells_for: LobbySpells::new,
            choice: Choice::default(),
            resolved: Cell::new(None),
            look_for: augur_ui::place::look_for,
            shrunk_said: false,
        };
        // Images kept from a run that didn't end its game (a crash, or Augur closed mid-game).
        runner.cleared_bands();
        runner
    }

    /// Roll augur.log over at `cap` bytes, so a test sees rollovers quickly.
    #[cfg(test)]
    fn with_log_cap(mut self, cap: u64) -> Runner<'a> {
        self.log = self.log.map(|log| log.capped(cap));
        self.log_cap = cap;
        self
    }

    /// Give each champion `spells_for`'s spells, in place of the data pack's.
    #[cfg(test)]
    fn with_spells(
        mut self,
        spells_for: fn(&DataPack, &StylePack, i64) -> Option<LobbySpells>,
    ) -> Runner<'a> {
        self.spells_for = spells_for;
        self
    }

    /// Turn the bench labels on or off, whatever `bench::LAYOUT_MEASURED` says.
    #[cfg(test)]
    fn with_bench_gate(mut self, on: bool) -> Runner<'a> {
        self.bench_gate = on;
        self
    }

    /// Resolve each look with `look_for`, in place of `place::look_for`.
    #[cfg(test)]
    fn with_look_for(mut self, look_for: fn(i32, i32, &Choice) -> Look) -> Runner<'a> {
        self.look_for = look_for;
        self
    }

    /// augur.log in `logs`, started fresh (the last run's lines, which may say why it stopped, moved
    /// aside as augur.old.log, the two before as augur.old-2.log and augur.old-3.log), rolled over
    /// at `cap`; `None` when the folder or the file can't be made. Echoed to the terminal, except in
    /// tests, whose output stays readable.
    fn open_augur_log(logs: &Path, cap: u64) -> Option<Log> {
        std::fs::create_dir_all(logs).ok()?;
        Log::fresh(&logs.join("augur.log"), !cfg!(test), AUGUR_OLD_LOGS).ok().map(|log| log.capped(cap))
    }

    /// At a game's start: augur.log looks for its file at the game's first line, so a folder
    /// deleted since is made again; when the logs are off (augur.log couldn't be made), they're tried
    /// again.
    pub(super) fn logs_for_game(&mut self) {
        match self.log.as_mut() {
            Some(log) => log.look_again(),
            None => {
                self.log = Runner::open_augur_log(&self.logs, self.log_cap);
                if self.log.is_some() {
                    // A run start for whoever reads the log: the startup's own line went nowhere.
                    self.say(&format!(
                        "Augur {}: following League. Logs on from this game: augur.log couldn't be made at startup",
                        env!("CARGO_PKG_VERSION")
                    ));
                }
            }
        }
    }

    /// Delete the title bands saved as evidence of unread cards, and say how many went.
    fn cleared_bands(&mut self) {
        let n = clear_bands(&self.logs);
        if n > 0 {
            let s = if n == 1 { "" } else { "s" };
            self.say(&format!("Removed {n} saved card image{s}"));
        }
    }

    /// Say where the data pack and the item icons (at `icons_version`) came from at startup. The
    /// play-style list and the card reasons say theirs as they swap in.
    pub fn say_loaded(&mut self, loaded: &Loaded, icons_version: u64) {
        self.say(&format!(
            "Data: patch {} (AramHex #{}); {}",
            self.pack.patch, self.pack.aramhex_seq, loaded.pack
        ));
        self.say(&format!("Item icons: v{icons_version}; {}", loaded.icons));
        self.say_shared();
    }

    /// Said when the data's names under more than one id differ from the last said. Each reads as
    /// its lowest id; a name whose ids' grades differ then shows that id's grade on the other's
    /// card, so those come first, and the count never hides one.
    fn say_shared(&mut self) {
        if self.matcher.shared() == self.shared_said.as_slice() {
            return;
        }
        self.shared_said = self.matcher.shared().to_vec();
        if self.shared_said.is_empty() {
            return;
        }
        let all = &self.shared_said;
        let named: Vec<String> = all
            .iter()
            .filter(|s| !s.same)
            .chain(all.iter().filter(|s| s.same))
            .take(SHARED_SAID)
            .map(|s| {
                let ids: Vec<String> = s.ids.iter().map(i64::to_string).collect();
                let grades = if s.same { "same grades" } else { "grades differ" };
                format!("{} (ids {}: {grades}, read as {})", s.name, ids.join(", "), s.ids[0])
            })
            .collect();
        let more = all.len().saturating_sub(SHARED_SAID);
        let tail = if more > 0 { format!(" and {more} more") } else { String::new() };
        let line = format!("Card reading: names under more than one id: {}{tail}", named.join("; "));
        self.say(&line);
    }

    /// Use newer data (from the startup refresh).
    pub fn swap_pack(&mut self, pack: DataPack, outcome: &str) {
        self.matcher = Matcher::from_pack(&pack);
        self.pack = pack;
        self.say(&format!(
            "Data: patch {} (AramHex #{}); refresh: {outcome}",
            self.pack.patch, self.pack.aramhex_seq
        ));
        self.say_shared();
        self.say_version();
        self.fit_styles();
    }

    /// Use a play-style list: the built-in or cached one at startup. Kept whole: the startup update
    /// may still send a pack.
    pub fn swap_styles(&mut self, styles: StylePack, outcome: &str, warnings: &[String]) {
        self.use_styles(styles, outcome, warnings, true);
    }

    fn use_styles(&mut self, styles: StylePack, outcome: &str, warnings: &[String], keep_whole: bool) {
        self.say(&format!("Play styles: v{} ({} styles); {outcome}", styles.version, styles.styles.len()));
        for w in warnings {
            self.say(&format!("Play styles: {w}"));
        }
        self.styles_count = Some(styles.styles.len());
        self.styles_all = keep_whole.then(|| styles.clone());
        self.fit(styles);
    }

    /// Use card reasons: the built-in or cached ones at startup, or the startup refresh's. Their
    /// bench switch takes effect at the next pass.
    pub fn swap_reasons(&mut self, reasons: Reasons, outcome: &str) {
        let off = if reasons.bench_labels_on() { "" } else { "; bench labels turned off" };
        self.say(&format!("Card reasons: v{}; {outcome}{off}", reasons.version));
        self.reasons = reasons;
    }

    /// Use what the startup update sent: the pack, or the play-style list and the card reasons it
    /// ended with.
    pub fn take(&mut self, msg: FromUpdate) {
        match msg {
            FromUpdate::Pack(pack, outcome) => self.swap_pack(pack, &format!("{outcome:?}")),
            FromUpdate::Rest(u) => {
                // The list to use even when the outcome is Failed (its icons didn't arrive). The
                // update's last message: no pack comes after it, so one copy is kept.
                let outcome = format!("refresh: {:?}", u.styles.outcome);
                self.use_styles(u.styles.styles, &outcome, &u.styles.warnings, false);
                let outcome = match &u.reasons_note {
                    Some(note) => format!("refresh: {:?} ({note})", u.reasons_outcome),
                    None => format!("refresh: {:?}", u.reasons_outcome),
                };
                self.swap_reasons(u.reasons, &outcome);
                if u.timed_out {
                    self.say(&format!(
                        "Startup update: stopped after {} s; what hadn't arrived stays as it was",
                        UPDATE_TIME.as_secs()
                    ));
                }
            }
            FromUpdate::Failed(msg) => self.say(&format!(
                "The startup update stopped on an error: {msg}; what hadn't arrived stays as it was"
            )),
        }
    }

    /// Fit the play-style list to the data pack's augments again: the whole list while it's kept,
    /// else the fitted one (which can drop styles, not regain them).
    fn fit_styles(&mut self) {
        let list = match &self.styles_all {
            Some(all) => all.clone(),
            None => match self.styles.take() {
                Some(fitted) => fitted,
                None => return,
            },
        };
        self.fit(list);
    }

    /// `list` fitted to the data pack's augments as the list in use. Its warnings are said when they
    /// differ from the last fit's: the startup refresh fits again with the same pack and list.
    fn fit(&mut self, mut list: StylePack) {
        let warnings = list.retain_known(&self.pack);
        self.styles = Some(list);
        if warnings != self.fit_said {
            for w in &warnings {
                self.say(&format!("Play styles: {w}"));
            }
            self.fit_said = warnings;
        }
    }

    /// The play styles' view of this moment. `None` without a list.
    fn with_scene<T>(&self, f: impl FnOnce(&Scene) -> T) -> Option<T> {
        self.scene_with(self.fresh_build(), f)
    }

    /// The pick block's view of this moment: your build from the last answer this game, however
    /// old, and `f` told whether it's fresh. The block keeps its icons and hold from a build gone
    /// stale; everything else takes `with_scene`'s. `None` without a list.
    fn with_pick_scene<T>(&self, f: impl FnOnce(&Scene, bool) -> T) -> Option<T> {
        let fresh = self.fresh_build().is_some();
        self.scene_with(self.game.build.as_ref().map(|(b, _)| b), |s| f(s, fresh))
    }

    /// The play styles' view of this moment with `build` as your build. `None` without a list.
    fn scene_with<T>(&self, build: Option<&Build>, f: impl FnOnce(&Scene) -> T) -> Option<T> {
        let styles = self.styles.as_ref()?;
        let picks = self.game.tracker.known();
        let champion = self.watcher.game().and_then(|g| g.champion);
        Some(f(&Scene { pack: &self.pack, styles, champion, picks: &picks, build, reasons: &self.reasons }))
    }

    /// Your build from the last answer, while it's at most `BUILD_FRESH` old.
    fn fresh_build(&self) -> Option<&Build> {
        self.game
            .build
            .as_ref()
            .filter(|(_, at)| self.clock.saturating_duration_since(*at) <= BUILD_FRESH)
            .map(|(b, _)| b)
    }

    /// How many Mayhem games have started this run, from the client's session at the loading screen.
    pub fn games(&self) -> u64 {
        self.games
    }

    /// What the main window shows now.
    pub fn view(&self) -> View {
        let champion = self.watcher.game().and_then(|g| g.champion);
        let mut data = data_line(&self.pack.patch, self.styles_count);
        if self.log.is_none() {
            data.push_str(" · logs off");
        }
        View {
            status: self.status(),
            champion: champion
                .and_then(|id| self.pack.champions.iter().find(|c| c.id == id))
                .map(|c| c.name.clone()),
            data,
            logs_on: self.log.is_some(),
            cleared: self.cleared,
            reading_off: self.reading_off,
            old_launcher: self.old_launcher,
        }
    }

    /// The launcher that started the app, from `AUGUR_LAUNCHER`: its line in augur.log, and when
    /// it's older than `LAUNCHER_WANTED`, the main window's notice and one line more.
    pub fn say_launcher(&mut self, var: Option<OsString>) {
        self.say(&crate::launcher_line(var.clone()));
        self.old_launcher = crate::old_launcher(crate::launcher_version(var));
        if self.old_launcher {
            self.say(&format!(
                "Launcher notice: the main window asks for augur.exe v{} or later",
                crate::LAUNCHER_WANTED
            ));
        }
    }

    /// Card reading is off for this run (Windows has no English OCR): said once in augur.log, and
    /// the view carries it for the main window.
    pub fn reading_off(&mut self) {
        self.reading_off = true;
        self.say(READING_OFF);
    }

    /// The player's options, from the Options window, before each pass: the overlay is drawn with
    /// them from this pass on.
    pub fn set_choice(&mut self, choice: Choice) {
        self.choice = choice;
    }

    /// How the overlay is drawn on a game `w` x `h` pixels with the player's options: resolved
    /// (`place::look_for`) only when the screen's size or the options change, so a pass otherwise
    /// costs one compare. A screen with no area (a minimized window) gets today's look, uncached:
    /// no size fits there, so it would only say a false line.
    fn look_at(&self, w: i32, h: i32) -> Look {
        if w <= 0 || h <= 0 {
            return Look::default();
        }
        let key = (w, h, self.choice);
        if let Some((at, look)) = self.resolved.get()
            && at == key
        {
            return look;
        }
        let look = (self.look_for)(w, h, &self.choice);
        self.resolved.set(Some((key, look)));
        look
    }

    /// The first look this run that draws the tracker smaller than chosen, as this screen has no
    /// clear spot beside the cards at that size (`place::fitting_size`): said once, on the first
    /// pass `published` draws a tracker (or the starting items in its place), so it's true when said.
    fn say_shrunk(&mut self, published: &Overlay) {
        if self.shrunk_said || published.combo.is_none() {
            return;
        }
        let Some(((_, _, choice), look)) = self.resolved.get() else { return };
        if look.tracker < choice.tracker_size {
            self.shrunk_said = true;
            self.say(&format!(
                "Tracker: {} % doesn't fit beside the cards on this screen; drawn at {} %",
                choice.tracker_size, look.tracker
            ));
        }
    }

    /// Whether the overlay's marks show in screen captures: Windows doesn't keep its window out of
    /// them (`exclude`). The reader then blanks them out of each capture before it reads it.
    pub fn set_ink_in_captures(&mut self, on: bool) {
        self.ink_in_captures = on;
    }

    /// What the overlay shows now: in a Mayhem champion select, the bench's win rates over the
    /// League client's client area when `bench::labels` allows them; otherwise nothing without
    /// League in front, in Fullscreen or without a play-style list. With nothing to draw it's
    /// always the default, so a League window that moves meanwhile changes nothing. The marks go
    /// on the first look without cards. A look that's unread while the cards are up keeps them (a
    /// hover over the titles), unless a card was clicked: then it's another screen in their frame,
    /// or a hover the click came with, and they go until a look reads cards (`cards_drawn`).
    pub fn overlay(&self) -> Overlay {
        // The bench's labels in champion select. Once a game is followed, its marks take over.
        if self.watcher.game().is_none()
            && let Some(area) = self.client.map(|c| c.area)
            && let Ok(bench) = self.bench_labels()
        {
            return Overlay { client: area, bench, ..Overlay::default() };
        }
        let Some(w) = self.game_window.filter(|w| w.foreground && !self.fullscreen) else {
            return Overlay::default();
        };
        let drawn = self.cards_drawn();
        let slots = self.game.tracker.slots().filter(|_| drawn);
        let expanded = self.expanded();
        // The starting items take the tracker's place while they show and no cards are drawn. Here,
        // before the emptiness check: with no style started there's no tracker.
        let held = (self.game.start.showing(self.clock) && !drawn).then(|| self.game.start.held());
        let pick = self.pick_mode();
        self.with_scene(|s| {
            let mut o = Overlay::new(s, slots.as_deref(), w.rect, expanded);
            // Sized and placed as the player chose, as far as this screen allows: the painter and
            // the reader's ink both read it.
            o.look = self.look(w.rect);
            if let Some(start) = held.and_then(|held| combo::start(s, &held)) {
                o.combo = Some(start);
            }
            // The plan and the why ride with the card marks: in the pick block beside the cards where
            // it fits, else in the lines above them, the why where they leave room this frame.
            o.add_plan(pick, self.game.why_now.as_ref(), |at, why| {
                self.with_pick_scene(|s, fresh| s.pick_block(at, why, fresh))
            });
            o
        })
        .filter(|o| !o.is_empty())
        .unwrap_or_default()
    }

    /// How the overlay is drawn on a game window whose client area is `client`: the card notes'
    /// size and look, the tracker's size and spot. `overlay()` and `pick_mode()` both read it, so
    /// the pick block is decided for the look that's drawn.
    pub(crate) fn look(&self, client: Rect) -> Look {
        self.look_at(client.w, client.h)
    }

    /// Where the pick block goes while card slots are up (`place::pick_fits` on the game window,
    /// in front or not): `Some` beside the cards, `None` for the lines above them. Also `None` with
    /// no answer from the game this game (no tracker to draw: the lines say the plan), no game
    /// window known, or no slots. One decision a pass for the overlay, the why and the log.
    pub(crate) fn pick_mode(&self) -> Option<PickAt> {
        self.game.build.as_ref()?;
        let w = self.game_window?;
        let layout = if self.game.tracker.slots()?.len() == 4 { Layout::Four } else { Layout::Three };
        pick_fits(w.rect, layout, &self.look(w.rect), Scale::new(w.rect.h, 1.0))
    }

    /// Card slots are drawn: the tracker read cards, and the last look still saw them. Not after a
    /// pixel "no", and not after a look that couldn't read them once a card was clicked: another
    /// screen in their frame (the shard cards that can follow a pick, the shop while dead), or a
    /// hover the click came with or that followed a click the game didn't take.
    fn cards_drawn(&self) -> bool {
        self.game.tracker.cards_up()
            && !self.game.cards_gone
            && self.game.tracker.unread_after_choice().is_none()
    }

    /// What Augur is doing now.
    pub fn status(&self) -> Status {
        match self.watcher.status() {
            Status::InGame if self.fullscreen => Status::SetBorderless,
            Status::InGame if self.game.tracker.cards_up() => Status::ReadingCards,
            s => s,
        }
    }

    /// One pass: does what is due at `now`, and says when the next pass is due.
    pub fn tick(&mut self, env: &mut dyn Env, now: Instant) -> Instant {
        self.clock = now;
        // The mark's two seconds count from the pass after the answer, however long it took.
        if std::mem::take(&mut self.set_answered)
            && let Some((_, _, at)) = self.set.as_mut()
        {
            *at = now;
        }
        if self.set.is_some_and(|(_, _, at)| now.saturating_duration_since(at) >= SET_SHOWN) {
            self.set = None;
        }
        self.window_read = false;
        self.poll_client(env, now);
        self.poll_lobby(env, now);
        if self.watcher.wants_live() && now >= self.next_live {
            let answer = self.live(env, LIVE_DATA);
            let text = answer.as_ref().ok().filter(|r| r.status == 200).map(Response::text);
            // Its status or error is all that's kept of the answer: the body is in `text`.
            let answer = answer.map(|r| Response { status: r.status, body: Vec::new() });
            let live = text.as_deref().and_then(riot::parse_live);
            let dead = live.as_ref().is_some_and(|l| l.build.dead);
            self.next_live = now + if dead { DEAD_POLL_EVERY } else { POLL_EVERY };
            let changes = self.watcher.live(live.as_ref(), &self.pack);
            self.apply(env, changes, dead, now);
            // After `apply`: a game this answer started has its start's reset behind it. Without a
            // game (one without a queue before its first answer, a custom game, say) nothing counts.
            let line = match &live {
                _ if self.watcher.game().is_none() => None,
                Some(_) => self.live_fail.good(now),
                None => self.live_fail.failed(live_failure(&answer, text.as_deref()), now),
            };
            if let Some(line) = line {
                self.say(&line);
            }
            if let Some(l) = &live
                && !self.champion_said
                && self.watcher.game().is_some_and(|g| g.champion.is_none())
                && let Some(line) = unknown_champion(l, &self.pack.patch)
            {
                self.champion_said = true;
                self.say(&line);
            }
            if let Some(live) = live
                && self.watcher.game().is_some()
            {
                // Dead or not comes from your entry: without one, Augur can't tell.
                self.game.you_missing = live.champion_raw.is_empty() && live.champion_name.is_empty();
                // The game's first clock, from any answer, with your entry or not: a loading screen's
                // counts here, though the starting items never see it.
                if self.game.first_clock.is_none() {
                    self.game.first_clock = live.game_time.map(|clock| (now, clock));
                }
                self.got_build(live.build, live.game_time, live.game_start, &live.item_facts, now);
                // The first answer after the game's first known pick: its field names, once a game, to
                // learn whether the game lists the picks. The answer was read anyway. (An unknown pick
                // may be cards that weren't read for a moment, and come back.)
                if !self.fields_saved
                    && self.game.tracker.picks().iter().any(|p| matches!(p, Pick::Known(_)))
                    && let Some(text) = &text
                {
                    self.save_fields(text);
                }
            }
        }
        self.scan(env, now);
        self.say_start(now);
        // The overlay follows the window on every pass of a game, dead or alive.
        if self.watcher.game().is_some() && !self.window_read {
            self.read_window(env);
        }
        self.follow_pick();
        self.check_history(env, now);
        self.follow_idle(env, now);
        self.say_walks(env, now);
        self.follow_gl(env, now, false);
        let status = self.status();
        if self.shown != Some(status) {
            self.shown = Some(status);
            self.say(&format!("Status: {}", status.text()));
        }
        // What the loop publishes after this pass, which the window draws until the next: a pass
        // without a look can change it too (League moved), and the next look blanks it.
        let published = self.overlay();
        self.say_shrunk(&published);
        self.ink.at(&published, now);
        self.next_due(now)
    }

    /// A second after a game's end, and after a Mayhem champion select, what memory is made of once more, with the
    /// overlay hidden and the spells window hidden at 1x1: the readings then compare game to game. Said only when
    /// the system says both, as the game's end does. A champion select that no game follows (a dodge, the lobby,
    /// the client gone) says so then, and its walk says so too.
    fn say_walks(&mut self, env: &mut dyn Env, now: Instant) {
        for (champ, head) in
            [(false, "Memory a second after the game's end"), (true, "Memory after champion select")]
        {
            let due = if champ { &mut self.after_champ } else { &mut self.after_end };
            if due.is_none_or(|at| now < at) {
                continue;
            }
            *due = None;
            let alone = champ && self.watcher.game().is_none();
            if alone {
                self.say("Champion select ended without a game");
            }
            let head = if alone { "Memory after a champion select without a game" } else { head };
            if let Some(mut m) = env.memory()
                && let Some(held) = env.resources()
            {
                let at = if champ { ReadAt::ChampSelect(self.games) } else { ReadAt::AfterEnd(self.games) };
                self.see_memory(&mut m, at);
                self.say(&crate::resources::walk_line(head, &held, &m));
                if !champ {
                    self.say_holders(env, at);
                }
            }
        }
    }

    /// The DLLs from outside Windows: all of them the first time, and at the next call (the first
    /// game's start) only ones that came since, when there are; later calls say nothing.
    pub fn say_outside(&mut self, env: &mut dyn Env) {
        if self.dlls_checked {
            return;
        }
        let Some((now, took)) = env.outside_dlls() else { return };
        match self.dlls_said.take() {
            None => {
                self.say(&crate::startup_facts::outside_line("DLLs from outside Windows", &now, took));
                self.dlls_said = Some(now);
            }
            Some(before) => {
                let new: Vec<String> = now.iter().filter(|n| !before.contains(n)).cloned().collect();
                if !new.is_empty() {
                    let head = "DLLs from outside Windows, new since startup";
                    self.say(&crate::startup_facts::outside_line(head, &new, took));
                }
                self.dlls_said = Some(now);
                self.dlls_checked = true;
            }
        }
    }

    /// Which DLLs point at the allocation that grew most by the last game's start, and at each heap,
    /// said at `at`: a second after a game's end, and once an idle spell.
    fn say_holders(&mut self, env: &mut dyn Env, at: ReadAt) {
        let grown = self.allocs.grown_most();
        if let Some(h) = env.holders(grown.as_ref().map(crate::holders::span)) {
            self.say(&crate::holders::line(&at.text(), grown.as_ref(), self.allocs.against(), &h));
        }
    }

    /// Name `m`'s largest allocations by the reading that first saw each, taken now at `at`.
    pub fn see_memory(&mut self, m: &mut Memory, at: ReadAt) {
        // The GL driver's arena comes with the windows: picked from their reading, before it's taken.
        if at == ReadAt::Windows {
            let allocs = &self.allocs;
            if let Some(line) = self.gl.choose(&m.found, |base| allocs.seen(base)) {
                self.say(&line);
            }
        }
        self.allocs.see(m, at);
    }

    /// Read the GL driver's arena when it's due (`GlFollow::due`), or at once with `force`, so a
    /// line's totals take in everything up to it.
    fn follow_gl(&mut self, env: &mut dyn Env, now: Instant, force: bool) {
        let (Some(arena), Some(counts)) = (self.gl.arena(), env.counts()) else { return };
        let busy = self.watcher.game().is_some() || self.champ_select;
        if !force && !self.gl.due(now, counts, busy) {
            return;
        }
        // The overlay's look is timed with the read, so its cost is in the GL lines' slowest.
        let started = Instant::now();
        let shown = env.overlay_shown().unwrap_or(false);
        let Some(got) = env.allocation(arena.base) else { return };
        if let Some(line) = self.gl.read(now, counts, shown, got, started.elapsed()) {
            self.say(line);
        }
    }

    /// What the GL driver's arena did since the last such line, for `span` ("game 3").
    fn say_gl(&mut self, env: &mut dyn Env, now: Instant, span: &str) {
        self.follow_gl(env, now, true);
        if let Some(line) = self.gl.line(span) {
            self.say(&line);
        }
    }

    /// Count the time with no Mayhem game and no Mayhem champion select up; at each of its marks
    /// (`idle_mark`), give back what can be (`trim_steps`: an engine still held, then the heaps) and
    /// say what's held. A game or a champion select ends the spell. Every mark passed counts before
    /// the reads, so a spell that skipped some (the PC slept) says one line, and a system that can't
    /// say costs one read a mark.
    fn follow_idle(&mut self, env: &mut dyn Env, now: Instant) {
        if self.watcher.game().is_some() || self.champ_select {
            (self.idle_since, self.idle_marks, self.idle_scanned) = (None, 0, false);
            return;
        }
        let since = *self.idle_since.get_or_insert(now);
        let idle = now.saturating_duration_since(since);
        if idle < idle_mark(self.idle_marks) {
            return;
        }
        while idle_mark(self.idle_marks) <= idle {
            self.idle_marks += 1;
        }
        let Some(held) = env.resources() else {
            // Nothing to measure: a kept engine goes all the same.
            if std::mem::take(&mut self.engine_kept) {
                self.ocr.release();
            }
            return;
        };
        let (trim, _) = self.trim_steps(env, held, false);
        let minutes = idle.as_secs() / 60;
        let memory = env.memory().map(|mut m| {
            self.see_memory(&mut m, ReadAt::Idle { minutes, games: self.games });
            m
        });
        self.say(&crate::resources::idle_line(idle, &trim, memory.as_ref()));
        self.say_gl(env, now, &idle_span(minutes, self.games));
        if !std::mem::replace(&mut self.idle_scanned, true) {
            self.say_holders(env, ReadAt::Idle { minutes, games: self.games });
        }
    }

    /// The tracker shows expanded: while you're dead, and for `AFTER_RESPAWN` after you respawn.
    fn expanded(&self) -> bool {
        self.game.build.as_ref().is_some_and(|(b, _)| b.dead)
            || self.game.respawned.is_some_and(|at| self.clock.saturating_duration_since(at) < AFTER_RESPAWN)
    }

    fn next_due(&self, now: Instant) -> Instant {
        let mut next = if self.lock.is_none() { self.next_client } else { self.next_session };
        if self.watcher.wants_live() {
            next = next.min(self.next_live);
        }
        if let Some(h) = &self.history {
            next = next.min(h.at);
        }
        for at in [self.after_end, self.after_champ].into_iter().flatten() {
            next = next.min(at);
        }
        if let Some(scan) = self.game.next_scan {
            next = next.min(scan);
        }
        // A trigger that opens with no answer or look to bring it: the start's first look, a death's.
        if let Some(at) = self.game.triggers.next_open(now) {
            next = next.min(at);
        }
        // The last answer going stale: from then Augur can't tell whether you're dead, and the reader looks
        // as before the triggers. An answer just `BUILD_FRESH` old is still fresh: the wake is 1 ms past it.
        if self.watcher.game().is_some()
            && !self.reading_off
            && self.dead(now).is_some()
            && let Some((_, at)) = &self.game.build
        {
            next = next.min(*at + BUILD_FRESH + Duration::from_millis(1));
        }
        if self.champ_select {
            next = next.min(self.next_lobby);
        }
        // Wake at the end of the tracker's 15 s, even when it can't show (cards up, League behind):
        // that costs one wake per respawn.
        if let Some(end) = self.game.respawned.map(|at| at + AFTER_RESPAWN).filter(|end| *end > now) {
            next = next.min(end);
        }
        // The same at the starting items' cap: one wake a game. They're due on the answer that says
        // so, and show on its pass, so that needs no wake of its own.
        if let Some(end) = self.game.start.ends().filter(|end| *end > now) {
            next = next.min(end);
        }
        // While the cards are hidden, check for a click every `CLICK_CHECK`, but only when one could
        // bring a look sooner: past the watch, with no look due or one at the heartbeat. In the watch
        // and at half a second the floor is the pace, so the check would only add wakes. Not while
        // captures fail: a click can't bring a try sooner then.
        if self.listening
            && self.game.tracker.hidden()
            && self.game.failing_since.is_none()
            && let Some(at) = self.game.looked_at
            && self.game.next_scan.is_none_or(|scan| scan > at + self.click_gap(now))
        {
            next = next.min(now + CLICK_CHECK);
        }
        next.max(now)
    }

    /// The League window, kept for the overlay. Once per pass.
    fn read_window(&mut self, env: &mut dyn Env) -> Option<Window> {
        self.window_read = true;
        self.game_window = env.game_window();
        self.game_window
    }

    fn say(&mut self, line: &str) {
        if let Some(log) = self.log.as_mut() {
            log.say(line);
        }
    }

    /// Say the lines sent from elsewhere: the window's failures and the OCR engine's, which have no
    /// log of their own.
    pub fn say_sent(&mut self, lines: &std::sync::mpsc::Receiver<String>) {
        while let Ok(line) = lines.try_recv() {
            self.say(&line);
        }
    }

    /// Clear the logs at the Options window's ask (`report::clear_logs`): augur.log is emptied to one
    /// line that says what went. Between passes, on the game loop's thread, which holds augur.log.
    pub fn clear_logs(&mut self) {
        let mut cleared = clear_logs(&self.logs);
        // augur.log counts too: emptied rather than deleted, as the loop goes on writing to it.
        if let Some(bytes) = self.log.as_mut().and_then(|log| log.clear()) {
            cleared.files += 1;
            cleared.bytes += bytes;
        }
        self.cleared += 1;
        self.say(&cleared.line());
    }

    /// Follow the watcher's `changes`, from an answer or a session read at `now` that says `dead`.
    fn apply(&mut self, env: &mut dyn Env, changes: Vec<Change>, dead: bool, now: Instant) {
        for change in changes {
            match change {
                Change::Started => self.game_started(env, now),
                Change::Ended { id } => self.game_ended(env, id, now),
                Change::Champion(id) => {
                    let name =
                        self.pack.champions.iter().find(|c| c.id == id).map_or("?", |c| c.name.as_str());
                    let line = format!("Champion: {name}");
                    self.say(&line);
                }
                Change::Level(level) => {
                    self.say(&format!("Level {level}"));
                    // A real start reads a level below 3 first, and its level-3 cards come 7 s on at the
                    // earliest. A restart or a late Augur reads 3 or more first: its cards may be up
                    // already, so it looks at once.
                    self.game.low_start |= (1..3).contains(&level);
                    let wait = if self.game.low_start { START_WAIT } else { Duration::ZERO };
                    // A pick level: a look in this pass (the start's after its wait, through the wake); a
                    // level-up while dead too. Not while captures fail at the heartbeat's pace: a failing try
                    // keeps it, as at a death.
                    if self.game.triggers.level(level, self.game.due, dead, wait, now) == Some(now)
                        && !self.failing_slow(now)
                    {
                        self.game.next_scan = None;
                    }
                    self.game.due = owed_levels(level);
                }
            }
        }
    }

    fn name(&self, id: i64) -> String {
        self.pack.augment(id).map_or_else(|| format!("augment {id}"), |a| a.name.clone())
    }
}

#[cfg(test)]
mod soak;

#[cfg(test)]
pub(crate) mod tests;
