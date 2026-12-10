//! `augur.exe` with no arguments: wait for League, follow each Mayhem game, read the cards when a
//! pick is due, track the picks, and check them against the match history afterwards. It runs on
//! its own thread and publishes what the main window shows; the game logs carry the rest. The
//! Windows calls sit behind `Env`, so the whole loop runs with fakes on Linux.

use crate::ink::{self, Ink};
use crate::reader_log::ReaderLog;
use crate::report::{LOG_CAP, Log, clear_bands, clear_logs, keep_newest, old_path, save_band, stamp_after};
use crate::watch::{Seen, Watch};
use augur_core::builds::lift_number;
use augur_core::combo::{self, AFTER_RESPAWN, Combo};
use augur_core::game::{
    Change, EVENT_CARDS, FAST_WINDOW, HEARTBEAT, NOT_A_BUY, POTIONS, Pace, SCAN_CARDS, SCAN_FAST, START_CAP,
    StartEnd, StartGone, StartWindow, Status, Watcher, picks_due,
};
use augur_core::geometry::{Layout, Rect, capture_rect, card_frames};
use augur_core::live_fields;
use augur_core::lobby::LobbySpells;
use augur_core::localapi::{QUICK, Response};
use augur_core::matcher::Matcher;
use augur_core::notes::{Dead, Note, STAR, Scene, Why, base_item};
use augur_core::overlay::Overlay;
use augur_core::pack::DataPack;
use augur_core::picks::{Check, Event, Pick, Tracker, check};
use augur_core::reader::Ocr;
use augur_core::reasons::Reasons;
use augur_core::refresh::Outcome;
use augur_core::riot::{self, Build, ItemFacts, Lockfile, Phase, Session, WindowMode};
use augur_core::styles::StylePack;
use augur_core::update::Updated;
use augur_ui::lobby;
use augur_ui::shell::{ClientAt, Lobby, spells_where};
use augur_ui::status::{View, data_line};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Look for the League client this often while it's closed.
const CLIENT_EVERY: Duration = Duration::from_secs(5);
/// Ask the client's gameflow session, and the game's Live Client API, this often.
const POLL_EVERY: Duration = Duration::from_secs(2);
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
/// Game logs kept in the logs folder, and title bands kept as evidence.
const GAME_LOGS: usize = 20;
const BANDS_KEPT: usize = 20;
/// The Live Client field-name files kept (`live-fields-*.txt`, one a game): as many as the game logs,
/// so each game log's line names a file that is still there.
const LIVE_FIELDS_KEPT: usize = GAME_LOGS;
/// Title bands saved per game; past them, an unread look is said at most this often, unsaved.
const BANDS_PER_GAME: u32 = 5;
const UNREAD_SAY_EVERY: Duration = Duration::from_secs(60);
/// How long hidden cards keep the cards-up pace: the scoreboard, a popup or the shop is usually
/// shorter. The mouse hook stays on for the whole hide.
const HIDDEN_WATCH: Duration = Duration::from_secs(20);
/// While the cards are hidden past the watch at a slow pace, how often the loop checks for a click,
/// which brings the next look sooner: a pick clicked as they come back is read before they go.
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
/// Captures failing for this long slow the reader to the heartbeat until one works.
const FAILING_SLOW: Duration = Duration::from_secs(5);
/// In a Mayhem champion select, read the champion you hold this often: a reroll or a swap shows
/// within about this long.
const LOBBY_EVERY: Duration = Duration::from_secs(1);
/// After a click on a pair, its row says "Set" or "Couldn't set" this long.
pub const SET_SHOWN: Duration = Duration::from_secs(2);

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
    /// The screen inside `r`, as BGRA rows.
    fn capture(&mut self, r: Rect) -> Option<Vec<u8>>;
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
}

/// What the startup update sends the game loop, in this order: the data pack as soon as it's
/// ready, then the rest when the update ends.
#[allow(clippy::large_enum_variant)] // two messages a run
pub enum FromUpdate {
    Pack(DataPack, Outcome),
    Rest(Updated),
}

/// A finished game waiting for the match history.
struct HistoryCheck {
    game_id: i64,
    picks: Vec<Pick>,
    tries: usize,
    at: Instant,
}

/// Where the startup data came from, for augur.log: each "cached", "built in", or "built in" and
/// why the cache that was there was refused.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub pack: String,
    pub styles: String,
    pub reasons: String,
    pub icons: String,
}

/// Where one piece of startup data came from: the cache when it won over the built-in copy, else
/// the built-in copy, with why a cache that was there was refused.
pub fn loaded_from(cached: bool, note: Option<String>) -> String {
    match (cached, note) {
        (true, _) => "cached".into(),
        (false, None) => "built in".into(),
        (false, Some(why)) => format!("built in ({why})"),
    }
}

pub struct Runner<'a> {
    ocr: &'a dyn Ocr,
    pack: DataPack,
    matcher: Matcher,
    logs: PathBuf,
    /// `augur.log`: everything, started fresh at each run; the last run's is `augur.old.log`.
    /// `None` when the logs folder or the file couldn't be made: the logs are off for this run.
    log: Option<Log>,
    /// `game-<time>.log`: one game, from its start to its pick check.
    game_log: Option<Log>,
    /// How many times the logs were cleared this run (`View::cleared`).
    cleared: u32,
    /// The size at which augur.log and each game log roll over: `LOG_CAP`, smaller in tests.
    log_cap: u64,
    watcher: Watcher,
    lock: Option<Lockfile>,
    /// The account playing this game, or the last one, read at the game's start (or at its pick
    /// check when the client wasn't there then): the match history's picks are found by it.
    puuid: Option<String>,
    shown: Option<Status>,
    fullscreen: bool,
    /// When to read the window mode again, in a game.
    next_settings: Instant,
    tracker: Tracker,
    history: Option<HistoryCheck>,
    next_client: Instant,
    next_session: Instant,
    next_live: Instant,
    watch: Watch,
    /// The layout and slots of the last band read, for a look the memo answers.
    last_slots: Option<(Layout, Vec<Option<i64>>)>,
    /// The last look's pixel check found no cards: their marks go, though the pick waits.
    cards_gone: bool,
    /// The overlay's marks show in screen captures, and what it drew lately: blanked from each
    /// capture while they show.
    ink_in_captures: bool,
    ink: Ink,
    /// `None` while the reader is off.
    next_scan: Option<Instant>,
    /// The end of the reader's fast window: `FAST_WINDOW` after a pick level or a pick.
    fast_until: Option<Instant>,
    /// The picks due at the game's last level: one more opens the fast window.
    due: usize,
    /// How each pick the tracker holds this game counts, in order (see `count_picks`).
    counts: Vec<Counts>,
    capture_failed: bool,
    /// Since when the captures have been failing.
    failing_since: Option<Instant>,
    /// The League window as last read, while in a game: where the overlay goes.
    game_window: Option<Window>,
    /// This pass has read the League window already.
    window_read: bool,
    /// The mouse hook was asked for, and not stopped since.
    listening: bool,
    /// Said once per game that the mouse hook was refused.
    hook_refused: bool,
    /// Said once per game that a request ran out the game loop's deadline.
    slow_said: bool,
    /// Said once per game that a full read found cards the pixel check missed.
    pixel_missed: bool,
    /// This game's saved title bands, and when an unread look was last said.
    bands_saved: u32,
    unread_said: Option<Instant>,
    /// This game's looks: how many, their time, and the pace they kept.
    reader: ReaderLog,
    /// When the cards were last hidden, the hides this game, all their time and the longest.
    hidden_at: Option<Instant>,
    hides: u32,
    hidden_for: Duration,
    longest_hide: Duration,
    /// Clicks taken from the hook while the cards were hidden, for the look they bring.
    clicks_waiting: Vec<(i32, i32)>,
    /// When the reader last looked.
    looked_at: Option<Instant>,
    /// Outside-click lines said for this screen, and the clicks past them.
    outside_said: usize,
    outside_more: usize,
    /// The play-style list as loaded or refreshed, and the same list fitted to the data pack.
    styles_all: Option<StylePack>,
    styles: Option<StylePack>,
    /// The card reasons: none until the built-in or cached ones are swapped in.
    reasons: Reasons,
    /// Your build from the last Live Client answer, and when it came.
    build: Option<(Build, Instant)>,
    /// When you last respawned in this game, as the Live Client said it; `None` while dead and
    /// before a first death.
    respawned: Option<Instant>,
    /// When this game's starting items show, and what you've held since its first answer.
    start: StartWindow,
    /// The items said this game not to be a buy for the starting items, by base id.
    not_buys_said: Vec<i64>,
    /// This game's names for the items you've held, as the game sends them, by base id: for an item
    /// the list doesn't name.
    game_names: BTreeMap<i64, String>,
    /// This game's Live Client field names are saved (or couldn't be): once a game.
    fields_saved: bool,
    /// The styles whose why line has shown this game, by id: each shows once a game.
    whys_shown: BTreeSet<String>,
    /// The why line under the cards that are up, from the screen's first look, a reroll or a card
    /// read late, or back with the same cards.
    why_now: Option<Why>,
    /// The why of the cards that closed or hid last, back if the same cards come back.
    why_closed: Option<Why>,
    /// The Mayhem games started this run: the main window minimizes once for each.
    games: u64,
    /// The client's id for the game counted last: a game started again with the same id (its session
    /// lost for a moment during the loading screen, or the client restarted) still counts once. A game
    /// counted before its id came takes the id when it comes.
    counted: Option<i64>,
    /// When the current pass started: how old `build` is.
    clock: Instant,
    /// Said this game: which stats the game sends, and the starting items; said for this death:
    /// what to buy.
    stats_said: bool,
    stats_none_said: bool,
    start_said: bool,
    dead_said: bool,
    /// The last gameflow read was a Mayhem champion select. A failed read keeps it; the client
    /// closing ends it.
    champ_select: bool,
    /// When to read the champion-select session again, while in one.
    next_lobby: Instant,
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
    /// The spells for a champion: `LobbySpells::new`, or the tests' own.
    spells_for: fn(&DataPack, &StylePack, i64) -> Option<LobbySpells>,
}

/// "Unlocks Punch loop" -> "unlocks Punch loop", to sit after a comma.
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_lowercase().chain(chars).collect()).unwrap_or_default()
}

/// A note as it reads after a comma. Only a note that starts with a word of ours loses its
/// capital: a pair, a feed or a reason can start with a name or an acronym ("AP augment, you're
/// AD"), and a goal starts with "+". A unique style's star stays in front ("✦ unlocks Kamikaze").
fn after_comma(note: &Note) -> String {
    match note {
        Note::Builds { .. } | Note::Unlocks { .. } => {
            let text = note.text();
            match text.strip_prefix(STAR) {
                Some(rest) => format!("{STAR}{}", lower_first(rest)),
                None => lower_first(&text),
            }
        }
        Note::Goal { .. } | Note::Pair { .. } | Note::Feed { .. } | Note::Reason { .. } => note.text(),
    }
}

/// The lines under the cards with `why` added where there's room: under no line, the style's name
/// and then its why; under one, the why as the second; under two, nothing. Never "<name>: <why>",
/// which would be cut.
fn with_why(under: &mut Vec<String>, why: &Why) {
    match under.len() {
        0 => under.extend([why.name.clone(), why.why.clone()]),
        1 => under.push(why.why.clone()),
        _ => {}
    }
}

/// "Dagger ×2" for more than one copy, the name alone for one.
fn with_count(name: String, n: usize) -> String {
    if n > 1 { format!("{name} ×{n}") } else { name }
}

/// How a pick counts for the pace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counts {
    /// One of the four pick levels'.
    Level,
    /// An extra screen's, recorded then: a pick level's still, if that level is read within
    /// `FAST_WINDOW`.
    Extra(Instant),
    /// An event's screen's, whose cards are all `EVENT_CARDS`: never a pick level's.
    Event,
}

/// A time into the game as its clock shows it: "0:10", "2:31".
fn game_clock(into: Duration) -> String {
    let s = into.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// The Start tracker's items, a repeated one with how many are left: "Doran's Ring, Dagger ×2".
fn start_items(start: &Combo) -> String {
    let names: Vec<String> = start
        .items
        .iter()
        .enumerate()
        .map(|(k, i)| with_count(i.name.clone(), start.count(k).into()))
        .collect();
    names.join(", ")
}

/// The body of a 200 answer.
fn ok_text(r: Result<Response, String>) -> Option<String> {
    r.ok().filter(|r| r.status == 200).map(|r| r.text())
}

impl<'a> Runner<'a> {
    /// A loop that writes its logs to `logs`. Following League needs no file, so logs that can't
    /// be written are left off, and the main window says so.
    pub fn new(ocr: &'a dyn Ocr, pack: DataPack, logs: &Path, now: Instant) -> Runner<'a> {
        // The last run's lines, which may say why it stopped, are kept in augur.old.log. Echoed to
        // the terminal, except in tests, whose output stays readable.
        let log = std::fs::create_dir_all(logs)
            .ok()
            .and_then(|()| Log::fresh(&logs.join("augur.log"), !cfg!(test)).ok())
            .map(|log| log.capped(LOG_CAP));
        let mut runner = Runner {
            ocr,
            matcher: Matcher::from_pack(&pack),
            pack,
            logs: logs.to_path_buf(),
            log,
            game_log: None,
            cleared: 0,
            log_cap: LOG_CAP,
            watcher: Watcher::default(),
            lock: None,
            puuid: None,
            shown: None,
            fullscreen: false,
            next_settings: now,
            tracker: Tracker::default(),
            history: None,
            next_client: now,
            next_session: now,
            next_live: now,
            watch: Watch::default(),
            last_slots: None,
            cards_gone: false,
            ink_in_captures: false,
            ink: Ink::default(),
            next_scan: None,
            fast_until: None,
            due: 0,
            capture_failed: false,
            failing_since: None,
            game_window: None,
            window_read: false,
            listening: false,
            hook_refused: false,
            slow_said: false,
            pixel_missed: false,
            bands_saved: 0,
            unread_said: None,
            reader: ReaderLog::default(),
            hidden_at: None,
            hides: 0,
            hidden_for: Duration::ZERO,
            longest_hide: Duration::ZERO,
            clicks_waiting: Vec::new(),
            looked_at: None,
            outside_said: 0,
            outside_more: 0,
            counts: Vec::new(),
            styles_all: None,
            styles: None,
            reasons: Reasons::default(),
            build: None,
            respawned: None,
            start: StartWindow::default(),
            not_buys_said: Vec::new(),
            game_names: BTreeMap::new(),
            games: 0,
            counted: None,
            fields_saved: false,
            whys_shown: BTreeSet::new(),
            why_now: None,
            why_closed: None,
            clock: now,
            stats_said: false,
            stats_none_said: false,
            start_said: false,
            dead_said: false,
            champ_select: false,
            next_lobby: now,
            spells: None,
            spells_champion: None,
            client: None,
            set: None,
            set_answered: false,
            answered: 0,
            spells_said: None,
            panel_said: None,
            client_said: false,
            spells_for: LobbySpells::new,
        };
        // Images kept from a run that didn't end its game (a crash, or Augur closed mid-game).
        runner.cleared_bands();
        runner
    }

    /// Roll augur.log and the game logs over at `cap` bytes, so a test sees rollovers quickly.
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
    }

    /// Use newer data (from the startup refresh).
    pub fn swap_pack(&mut self, pack: DataPack, outcome: &str) {
        self.matcher = Matcher::from_pack(&pack);
        self.pack = pack;
        self.say(&format!(
            "Data: patch {} (AramHex #{}); refresh: {outcome}",
            self.pack.patch, self.pack.aramhex_seq
        ));
        self.fit_styles();
    }

    /// Use a play-style list: the built-in or cached one at startup, or the startup refresh's.
    pub fn swap_styles(&mut self, styles: StylePack, outcome: &str, warnings: &[String]) {
        self.say(&format!("Play styles: v{} ({} styles); {outcome}", styles.version, styles.styles.len()));
        for w in warnings {
            self.say(&format!("Play styles: {w}"));
        }
        self.styles_all = Some(styles);
        self.fit_styles();
    }

    /// Use card reasons: the built-in or cached ones at startup, or the startup refresh's.
    pub fn swap_reasons(&mut self, reasons: Reasons, outcome: &str) {
        self.say(&format!("Card reasons: v{}; {outcome}", reasons.version));
        self.reasons = reasons;
    }

    /// Use what the startup update sent: the pack, or the play-style list and the card reasons it
    /// ended with.
    pub fn take(&mut self, msg: FromUpdate) {
        match msg {
            FromUpdate::Pack(pack, outcome) => self.swap_pack(pack, &format!("{outcome:?}")),
            FromUpdate::Rest(u) => {
                // The list to use even when the outcome is Failed (its icons didn't arrive).
                let outcome = format!("refresh: {:?}", u.styles.outcome);
                self.swap_styles(u.styles.styles, &outcome, &u.styles.warnings);
                self.swap_reasons(u.reasons, &format!("refresh: {:?}", u.reasons_outcome));
            }
        }
    }

    /// Fit the play-style list to the data pack's augments.
    fn fit_styles(&mut self) {
        let Some(all) = &self.styles_all else { return };
        let mut fitted = all.clone();
        let warnings = fitted.retain_known(&self.pack);
        self.styles = Some(fitted);
        for w in warnings {
            self.say(&format!("Play styles: {w}"));
        }
    }

    /// The play styles' view of this moment. `None` without a list.
    fn with_scene<T>(&self, f: impl FnOnce(&Scene) -> T) -> Option<T> {
        let styles = self.styles.as_ref()?;
        let picks = self.tracker.known();
        let build = self
            .build
            .as_ref()
            .filter(|(_, at)| self.clock.saturating_duration_since(*at) <= BUILD_FRESH)
            .map(|(b, _)| b);
        let champion = self.watcher.game().and_then(|g| g.champion);
        Some(f(&Scene { pack: &self.pack, styles, champion, picks: &picks, build, reasons: &self.reasons }))
    }

    /// How many Mayhem games have started this run, from the client's session at the loading screen.
    pub fn games(&self) -> u64 {
        self.games
    }

    /// What the main window shows now.
    pub fn view(&self) -> View {
        let champion = self.watcher.game().and_then(|g| g.champion);
        let mut data = data_line(&self.pack.patch, self.styles_all.as_ref().map(|s| s.styles.len()));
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
        }
    }

    /// Whether the overlay's marks show in screen captures: Windows doesn't keep its window out of
    /// them (`exclude`). The reader then blanks them out of each capture before it reads it.
    pub fn set_ink_in_captures(&mut self, on: bool) {
        self.ink_in_captures = on;
    }

    /// What the overlay shows now: nothing without League in front, in Fullscreen or without a
    /// play-style list. With nothing to draw it's always the default, so a League window that moves
    /// meanwhile changes nothing. The marks go on the first look without cards; a look that's
    /// unread while the cards are up keeps them.
    pub fn overlay(&self) -> Overlay {
        let Some(w) = self.game_window.filter(|w| w.foreground && !self.fullscreen) else {
            return Overlay::default();
        };
        let slots = self.tracker.slots().filter(|_| !self.cards_gone);
        let expanded = self.expanded();
        // The starting items take the tracker's place while they show and no cards are drawn. Here,
        // before the emptiness check: with no style started there's no tracker.
        let held = (self.start.showing(self.clock) && !self.cards_drawn()).then(|| self.start.held());
        self.with_scene(|s| {
            let mut o = Overlay::new(s, slots.as_deref(), w.rect, expanded);
            if let Some(start) = held.and_then(|held| combo::start(s, &held)) {
                o.combo = Some(start);
            }
            // The why rides with the card marks, where the lines under them leave room this frame.
            if let Some(why) = self.why_now.as_ref().filter(|_| !o.cards.is_empty()) {
                with_why(&mut o.under, why);
            }
            o
        })
        .filter(|o| !o.is_empty())
        .unwrap_or_default()
    }

    /// Card slots are drawn: the tracker read cards, and the last look still saw some.
    fn cards_drawn(&self) -> bool {
        self.tracker.slots().is_some() && !self.cards_gone
    }

    /// What a Mayhem champion select shows now: `None` outside one, before you hold a champion, and
    /// without spell data for it.
    pub fn lobby(&self) -> Option<Lobby> {
        let spells = self.spells.clone()?;
        let set = self.set.filter(|(pair, ..)| spells.pairs.iter().any(|p| p.spells == *pair));
        Some(Lobby {
            spells,
            client: self.client,
            set: set.map(|(pair, ok, _)| (pair, ok)),
            answered: self.answered,
        })
    }

    /// A click on the pair `pair` in the spells window, at `now`: set your summoner spells to it,
    /// keeping a spell you hold on its key. Only one of the pairs shown, in your own Mayhem champion
    /// select: the session is read again first, and without it (or without your cell) nothing is
    /// sent. The pair held already sends nothing. The client's answer goes to augur.log.
    pub fn click_spells(&mut self, env: &mut dyn Env, pair: [i64; 2], now: Instant) {
        self.handle_spells_click(env, pair, now);
        // Whatever it did, the window can tell this click is no longer waiting.
        self.answered = self.answered.wrapping_add(1);
    }

    fn handle_spells_click(&mut self, env: &mut dyn Env, pair: [i64; 2], now: Instant) {
        let (true, Some(lock)) = (self.champ_select, self.lock.clone()) else {
            self.say("Spell click ignored: not in champion select");
            return;
        };
        let Some(shown) =
            self.spells.as_ref().and_then(|s| s.pairs.iter().find(|p| p.spells == pair)).cloned()
        else {
            self.say("Spell click ignored: not one of the pairs shown");
            return;
        };
        let name = |id: i64| shown.names[usize::from(shown.spells[1] == id)].clone();
        let read =
            self.lcu(env, &lock, riot::CHAMP_SELECT).ok().filter(|r| r.status == 200).map(|r| r.text());
        // The pairs shown were for the champion last read: after a swap since, they aren't yours.
        if let Some(text) = &read
            && riot::champ_select_champion(text).is_some_and(|id| Some(id) != self.spells_champion)
        {
            self.say("Spell click ignored: your champion changed");
            return;
        }
        let held = read.and_then(|text| riot::champ_select_spells(&text));
        self.set_answered = true;
        let Some(held) = held else {
            self.set = Some((pair, false, now));
            self.say("Couldn't set the spells: champion select didn't answer");
            return;
        };
        let Some(keys) = riot::keys_kept(held, pair) else {
            self.set = Some((pair, true, now));
            self.say(&format!("Spells already set: {} + {}", shown.names[0], shown.names[1]));
            return;
        };
        let ok = match env.lcu_patch(&lock, riot::MY_SELECTION, &riot::selection_body(keys)) {
            Ok(r) if (200..300).contains(&r.status) => {
                self.say(&format!("Spells set: {} (D) + {} (F)", name(keys[0]), name(keys[1])));
                true
            }
            Ok(r) => {
                // One line of augur.log, however the client lays its answer out.
                let answer: String =
                    r.text().chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
                self.say(&format!("Couldn't set the spells: {} {answer}", r.status));
                false
            }
            Err(e) => {
                self.say(&format!("Couldn't set the spells: {e}"));
                false
            }
        };
        self.set = Some((pair, ok, now));
    }

    /// What Augur is doing now.
    pub fn status(&self) -> Status {
        match self.watcher.status() {
            Status::InGame if self.fullscreen => Status::SetBorderless,
            Status::InGame if self.tracker.cards_up() => Status::ReadingCards,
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
            let text = ok_text(self.live(env, LIVE_DATA));
            let live = text.as_deref().and_then(riot::parse_live);
            let dead = live.as_ref().is_some_and(|l| l.build.dead);
            self.next_live = now + if dead { DEAD_POLL_EVERY } else { POLL_EVERY };
            let changes = self.watcher.live(live.as_ref(), &self.pack);
            self.apply(env, changes, now);
            if let Some(live) = live
                && self.watcher.game().is_some()
            {
                self.got_build(live.build, live.game_time, &live.item_facts, now);
                // The first answer after the game's first known pick: its field names, once a game, to
                // learn whether the game lists the picks. The answer was read anyway. (An unknown pick
                // may be cards that weren't read for a moment, and come back.)
                if !self.fields_saved
                    && self.tracker.picks().iter().any(|p| matches!(p, Pick::Known(_)))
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
        self.check_history(env, now);
        let status = self.status();
        if self.shown != Some(status) {
            self.shown = Some(status);
            self.say(&format!("Status: {}", status.text()));
        }
        // What the loop publishes after this pass, which the window draws until the next: a pass
        // without a look can change it too (League moved), and the next look blanks it.
        let published = self.overlay();
        self.ink.at(&published, now);
        self.next_due(now)
    }

    /// The tracker shows expanded: while you're dead, and for `AFTER_RESPAWN` after you respawn.
    fn expanded(&self) -> bool {
        self.build.as_ref().is_some_and(|(b, _)| b.dead)
            || self.respawned.is_some_and(|at| self.clock.saturating_duration_since(at) < AFTER_RESPAWN)
    }

    fn next_due(&self, now: Instant) -> Instant {
        let mut next = if self.lock.is_none() { self.next_client } else { self.next_session };
        if self.watcher.wants_live() {
            next = next.min(self.next_live);
        }
        if let Some(h) = &self.history {
            next = next.min(h.at);
        }
        if let Some(scan) = self.next_scan {
            next = next.min(scan);
        }
        if self.champ_select {
            next = next.min(self.next_lobby);
        }
        // Wake at the end of the tracker's 15 s, even when it can't show (cards up, League behind):
        // that costs one wake per respawn.
        if let Some(end) = self.respawned.map(|at| at + AFTER_RESPAWN).filter(|end| *end > now) {
            next = next.min(end);
        }
        // The same when the starting items are due, and at their cap: two wakes a game.
        if let Some(end) = self.start.due().or(self.start.ends()).filter(|end| *end > now) {
            next = next.min(end);
        }
        // While the cards are hidden, check for a click every `CLICK_CHECK`, but only when one could
        // bring a look sooner than the pace: past the watch, at the heartbeat. In the watch and at
        // half a second the floor is the pace, so the check would only add wakes.
        if self.listening
            && self.tracker.hidden()
            && let (Some(scan), Some(at)) = (self.next_scan, self.looked_at)
            && scan > at + self.click_gap(now)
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
        if let Some(g) = self.game_log.as_mut() {
            g.say(line);
        }
    }

    /// Say the lines sent from elsewhere: the window's failures and the OCR engine's, which have no
    /// log of their own.
    pub fn say_sent(&mut self, lines: &std::sync::mpsc::Receiver<String>) {
        while let Ok(line) = lines.try_recv() {
            self.say(&line);
        }
    }

    /// Clear the logs at the main window's ask (`report::clear_logs`): this game's log and its
    /// rolled-over copy stay, and augur.log is emptied to one line that says what went. Between
    /// passes, on the game loop's thread, which holds every log.
    pub fn clear_logs(&mut self) {
        let keep: Vec<PathBuf> =
            self.game_log.iter().flat_map(|g| [g.path().to_path_buf(), old_path(g.path())]).collect();
        let mut cleared = clear_logs(&self.logs, &keep);
        // augur.log counts too: emptied rather than deleted, as the loop goes on writing to it.
        if let Some(bytes) = self.log.as_mut().and_then(|log| log.clear()) {
            cleared.files += 1;
            cleared.bytes += bytes;
        }
        self.cleared += 1;
        self.say(&cleared.line());
    }

    fn poll_client(&mut self, env: &mut dyn Env, now: Instant) {
        if self.lock.is_none() {
            if now < self.next_client {
                return;
            }
            self.next_client = now + CLIENT_EVERY;
            let Some(lock) = env.lockfile() else {
                let changes = self.watcher.no_client();
                self.apply(env, changes, now);
                return;
            };
            self.say(&format!("League client found (port {})", lock.port));
            self.note_version(env, &lock);
            self.lock = Some(lock);
            self.next_session = now;
        }
        if now < self.next_session {
            return;
        }
        self.next_session = now + POLL_EVERY;
        let Some(lock) = self.lock.clone() else { return };
        let read = match self.lcu(env, &lock, SESSION) {
            Ok(r) if r.status == 200 => riot::parse_session(&r.text()),
            // No gameflow session: the client is open and idle.
            Ok(r) if r.status == 404 => Some(Session::default()),
            _ => None,
        };
        if read.is_none() {
            // The client may have closed, or restarted on a new port.
            match env.lockfile() {
                Some(l) if l == lock => {}
                Some(l) => {
                    self.say(&format!("League client restarted (port {})", l.port));
                    self.lock = Some(l);
                }
                None => {
                    self.say("League client closed");
                    self.champ_select_is(false, now);
                    self.lock = None;
                    self.next_client = now + CLIENT_EVERY;
                    let changes = self.watcher.no_client();
                    self.apply(env, changes, now);
                    return;
                }
            }
        }
        if let Some(s) = &read {
            self.champ_select_is(s.phase == Phase::ChampSelect && s.queue == Some(riot::MAYHEM_QUEUE), now);
        }
        let changes = self.watcher.session(read);
        self.apply(env, changes, now);
        // A game counted before the client gave its id takes the id once it comes: started again
        // with it, it's still one game.
        if self.counted.is_none() {
            self.counted = self.watcher.game().and_then(|g| g.id);
        }
        self.recheck_window_mode(env, now);
    }

    /// Whether the client is in a Mayhem champion select, from a gameflow read at `now`. Going in,
    /// the champion is read at once; going out (the game loads, a dodge, the lobby) the spells go.
    fn champ_select_is(&mut self, on: bool, now: Instant) {
        if on == self.champ_select {
            return;
        }
        self.champ_select = on;
        self.next_lobby = now;
        if !on {
            (self.spells, self.client, self.spells_said, self.panel_said) = (None, None, None, None);
            self.set = None;
            self.client_said = false;
        }
    }

    /// In a Mayhem champion select: read the champion you hold every `LOBBY_EVERY`, and the client
    /// window on every pass while there are spells for it, so the panel follows a moved client.
    /// Only an answer changes the spells: a read that fails, runs out its deadline or gets another
    /// status keeps them, so a slow client doesn't make the panel blink.
    fn poll_lobby(&mut self, env: &mut dyn Env, now: Instant) {
        if !self.champ_select {
            return;
        }
        if now >= self.next_lobby {
            self.next_lobby = now + LOBBY_EVERY;
            let read = self.lock.clone().map(|lock| self.lcu(env, &lock, riot::CHAMP_SELECT));
            match read {
                // Your champion, or none yet (the client sends 0).
                Some(Ok(r)) if r.status == 200 => {
                    let text = r.text();
                    self.spells_champion = riot::champ_select_champion(&text);
                    let mut spells = self
                        .spells_champion
                        .zip(self.styles.as_ref())
                        .and_then(|(id, styles)| (self.spells_for)(&self.pack, styles, id));
                    if let Some(spells) = spells.as_mut() {
                        spells.current = riot::champ_select_spells(&text);
                    }
                    // A mark was for the champion it was set on.
                    if spells.as_ref().map(|s| &s.champion) != self.spells.as_ref().map(|s| &s.champion) {
                        self.set = None;
                    }
                    self.spells = spells;
                }
                // No champion-select session.
                Some(Ok(r)) if r.status == 404 => self.spells = None,
                _ => {}
            }
        }
        self.client = if self.spells.is_some() { env.client_window() } else { None };
        self.say_lobby();
    }

    /// Say a champion's spells once per champion select ("Spells: Annie — Flash + Mark 52.1% /
    /// ...", or "few games" for a pair without a win rate), the client window once (where it is, its
    /// monitor's work area and scale), and where the spells window goes whenever that changes, or
    /// why it's hidden. Behind another window it keeps its place, only hidden.
    fn say_lobby(&mut self) {
        let Some(lobby) = self.lobby() else { return };
        // The pair you hold changes without a new line: only the champion's pairs are said.
        let said = LobbySpells { current: None, ..lobby.spells.clone() };
        if self.spells_said.as_ref() != Some(&said) {
            let pairs: Vec<String> = lobby
                .spells
                .pairs
                .iter()
                .map(|p| {
                    // As on the panel: a win rate of 0 is a pair with too few games for a number.
                    let rate =
                        if p.win_rate > 0.0 { format!("{:.1}%", p.win_rate) } else { "few games".into() };
                    format!("{} + {} {rate}", p.names[0], p.names[1])
                })
                .collect();
            self.say(&format!("Spells: {} — {}", lobby.spells.champion, pairs.join(" / ")));
            self.spells_said = Some(said);
        }
        // A minimized client's rect is where Windows parks it: not worth saying.
        if !self.client_said
            && let Some(c) = lobby.client.filter(|c| !c.minimized)
        {
            self.client_said = true;
            let (r, w) = (c.rect, c.work);
            self.say(&format!(
                "Client window {}x{} at {},{}, work area {}x{} at {},{}, scale {:.0}%",
                r.w,
                r.h,
                r.x,
                r.y,
                w.w,
                w.h,
                w.x,
                w.y,
                c.scale * 100.0
            ));
        }
        let place = match lobby.client {
            None => "hidden (no client window)",
            Some(c) if c.minimized => "hidden (client minimized)",
            Some(c) => spells_where(&c, lobby::panel_size(&lobby.spells), lobby::STRIP_HEIGHT).text(),
        };
        if self.panel_said != Some(place) {
            self.panel_said = Some(place);
            self.say(&format!("Spells panel: {place}"));
        }
    }

    /// League's window mode from the client's game settings.
    fn window_mode(&mut self, env: &mut dyn Env) -> Option<WindowMode> {
        let lock = self.lock.clone()?;
        ok_text(self.lcu(env, &lock, GAME_SETTINGS)).and_then(|m| riot::parse_window_mode(&m))
    }

    /// In a game, read League's window mode again every `SETTINGS_EVERY`. Once it is Windowed or
    /// Borderless the cards can be read; once it is Fullscreen the overlay hides.
    fn recheck_window_mode(&mut self, env: &mut dyn Env, now: Instant) {
        if self.watcher.game().is_none() || now < self.next_settings {
            return;
        }
        self.next_settings = now + SETTINGS_EVERY;
        let mode = match self.window_mode(env) {
            Some(WindowMode::Fullscreen) if !self.fullscreen => {
                self.fullscreen = true;
                self.say(&format!("League is in Fullscreen now. {SET_BORDERLESS}"));
                return;
            }
            Some(WindowMode::Windowed) if self.fullscreen => "Windowed",
            Some(WindowMode::Borderless) if self.fullscreen => "Borderless",
            _ => return,
        };
        self.fullscreen = false;
        self.say(&format!("League is in {mode} now, so Augur can read the cards"));
    }

    /// The puuid of the account signed in to the client.
    fn read_puuid(&mut self, env: &mut dyn Env) -> Option<String> {
        let lock = self.lock.clone()?;
        ok_text(self.lcu(env, &lock, CURRENT_SUMMONER)).and_then(|t| riot::parse_puuid(&t))
    }

    /// GET on the League Client API, saying so when it runs out its deadline.
    fn lcu(&mut self, env: &mut dyn Env, lock: &Lockfile, path: &str) -> Result<Response, String> {
        let answer = env.lcu(lock, path);
        self.note_slow(&answer);
        answer
    }

    /// GET on the Live Client Data API, saying so when it runs out its deadline.
    fn live(&mut self, env: &mut dyn Env, path: &str) -> Result<Response, String> {
        let answer = env.live(path);
        self.note_slow(&answer);
        answer
    }

    /// Say once a game that a request ran out the game loop's deadline: League is slow to answer,
    /// and the loop waited that long for it.
    fn note_slow(&mut self, answer: &Result<Response, String>) {
        let timed_out = format!("timed out after {} ms", QUICK.as_millis());
        if !self.slow_said && answer.as_ref().is_err_and(|e| e.contains(&timed_out)) {
            self.slow_said = true;
            let secs = QUICK.as_secs_f64();
            self.say(&format!("The game's data took over {secs} s to answer; Augur keeps trying"));
        }
    }

    /// Say so once when the game's patch is newer than the data's.
    fn note_version(&mut self, env: &mut dyn Env, lock: &Lockfile) {
        if let Some(version) = ok_text(self.lcu(env, lock, GAME_VERSION))
            && riot::data_is_behind(&version, &self.pack.patch)
        {
            let game = version.trim().trim_matches('"').to_string();
            self.say(&format!("Data from {}; the game is on {game}", self.pack.patch));
        }
    }

    fn apply(&mut self, env: &mut dyn Env, changes: Vec<Change>, now: Instant) {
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
                    // A pick level reached: a look in this pass, then the fast window.
                    let due = picks_due(level);
                    if due > self.due {
                        (self.fast_until, self.next_scan) = (Some(now + FAST_WINDOW), None);
                    }
                    self.due = due;
                }
            }
        }
    }

    /// A fresh build from the game, with the game's clock and what it says of your items: once a
    /// game, say which stats it sends and what it holds; feed the starting items; once a death, say
    /// what the play style suggests buying.
    fn got_build(
        &mut self,
        build: Build,
        clock: Option<Duration>,
        facts: &BTreeMap<i64, ItemFacts>,
        now: Instant,
    ) {
        if !self.stats_said {
            if build.stats.is_empty() {
                // Keep waiting: this line is how the first game shows the field name.
                if !self.stats_none_said {
                    self.stats_none_said = true;
                    self.say("Live stats: none yet");
                }
            } else {
                self.stats_said = true;
                let names: Vec<&str> = build.stats.keys().map(String::as_str).collect();
                self.say(&format!("Live stats: {}", names.join(", ")));
            }
        }
        // The starting items count what you hold from the game's first answer that knows your
        // champion on: an answer without your entry has neither your items nor your starters.
        for (id, name) in facts.iter().filter_map(|(id, f)| Some((base_item(*id), f.name.clone()?))) {
            self.game_names.entry(id).or_insert(name);
        }
        if self.watcher.game().is_some_and(|g| g.champion.is_some()) {
            let first = self.start.baseline().is_none();
            let starters = self.starters();
            let (items, not_buys) = self.buys_counted(&build.items, &starters, facts);
            let end = self.start.answer(&items, &starters, clock, now);
            if first {
                // The only build log line that writes ×N: it reports what `Build.items` holds, stacks included.
                let line = format!("Start baseline: holding {}", self.holding(&build.items));
                self.say(&line);
            }
            self.say_not_buys(&not_buys);
            if let Some(end) = end {
                self.say_end(end);
            }
        }
        // The tracker stays expanded for a while after you respawn: count from the first alive
        // answer after a dead one.
        let was_dead = self.build.as_ref().is_some_and(|(b, _)| b.dead);
        if build.dead {
            self.respawned = None;
        } else if was_dead {
            self.respawned = Some(now);
        }
        let dead = build.dead;
        self.build = Some((build, now));
        if !dead {
            self.dead_said = false;
            return;
        }
        if self.dead_said {
            return;
        }
        if let Some(Some((d, destiny))) = self.with_scene(|s| s.dead().map(|d| (d, s.destiny()))) {
            self.dead_said = true;
            let line = dead_line(&d, destiny, |id| self.item_name(id));
            self.say(&line);
        }
    }

    /// The items `held` the starting items count, and the others by base id with why: an item the
    /// game gives free (its price is 0) isn't a buy, nor one without a price that the list doesn't
    /// name. A starter, a potion and the `NOT_A_BUY` items are never left out here.
    fn buys_counted(
        &self,
        held: &[i64],
        starters: &[i64],
        facts: &BTreeMap<i64, ItemFacts>,
    ) -> (Vec<i64>, Vec<(i64, &'static str)>) {
        let (mut kept, mut not_buys) = (Vec::new(), Vec::new());
        for &id in held {
            let base = base_item(id);
            let known = starters.iter().any(|s| base_item(*s) == base)
                || POTIONS.contains(&base)
                || NOT_A_BUY.contains(&base);
            let named = self.styles.as_ref().is_some_and(|s| s.items.contains_key(&base));
            let why = match facts.get(&id).and_then(|f| f.price) {
                _ if known => None,
                Some(0) => Some("is free"),
                None if !named => Some("has no price and isn't in the item list"),
                _ => None,
            };
            match why {
                Some(why) => not_buys.push((base, why)),
                None => kept.push(id),
            }
        }
        (kept, not_buys)
    }

    /// "Item 9001 ("Mayhem charm") is free, so it isn't a buy": each once a game, while the starting
    /// items are due or show.
    fn say_not_buys(&mut self, not_buys: &[(i64, &str)]) {
        for &(base, why) in not_buys {
            if self.start.open() && !self.not_buys_said.contains(&base) {
                self.not_buys_said.push(base);
                let name = self.game_names.get(&base).map(|n| format!(" (\"{n}\")")).unwrap_or_default();
                self.say(&format!("Item {base}{name} {why}, so it isn't a buy"));
            }
        }
    }

    /// Your champion's main build's starting items, as the list has them.
    fn starters(&self) -> Vec<i64> {
        let champion = self.watcher.game().and_then(|g| g.champion);
        let data = self.styles.as_ref().zip(champion).and_then(|(s, c)| s.champions.get(&c));
        data.and_then(|d| d.builds.first()).map(|b| b.starters.clone()).unwrap_or_default()
    }

    /// "Health Potion ×2, item 2052": item ids held once per copy, named by base id, in the order
    /// first held; "nothing" for none.
    fn holding(&self, items: &[i64]) -> String {
        let mut held: Vec<(i64, usize)> = Vec::new();
        for id in items.iter().map(|id| base_item(*id)) {
            match held.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, n)) => *n += 1,
                None => held.push((id, 1)),
            }
        }
        if held.is_empty() {
            return "nothing".into();
        }
        let names: Vec<String> = held.iter().map(|(id, n)| with_count(self.item_name(*id), *n)).collect();
        names.join(", ")
    }

    /// "Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)", once a game, when the starting
    /// items first show; and their end at the cap.
    fn say_start(&mut self, now: Instant) {
        if let Some(end) = self.start.capped(now) {
            self.say_end(end);
        }
        let cards = self.cards_drawn();
        self.start.show(now, cards);
        if self.start_said || !self.start.showing(now) {
            return;
        }
        let held = self.start.held();
        let Some(Some(items)) = self.with_scene(|s| combo::start(s, &held).map(|c| start_items(&c))) else {
            return;
        };
        self.start_said = true;
        let at = game_clock(self.start.shown_into().unwrap_or_default());
        self.say(&format!("Start: {items} (at {at} of the game)"));
    }

    /// How the starting items ended: why they went, after their `Start:` line; or, when they never
    /// showed, what ended them first: a buy, or a start of only potions.
    fn say_end(&mut self, end: StartEnd) {
        let line = match end {
            StartEnd::Gone(_) if !self.start_said => return,
            StartEnd::Gone(StartGone::AllBought) => "Start gone: all bought".to_string(),
            StartEnd::Gone(StartGone::OffList(id)) => format!("Start gone: bought {}", self.item_name(id)),
            StartEnd::Gone(StartGone::Cap) => format!("Start gone: {} s", START_CAP.as_secs()),
            StartEnd::NotShown(StartGone::OffList(id)) => {
                format!("Start not shown: bought {} first", self.item_name(id))
            }
            StartEnd::NotShown(StartGone::AllBought) => {
                "Start not shown: all bought before it showed".to_string()
            }
            StartEnd::NotShown(StartGone::OnlyPotions) => {
                "Start not shown: the starting items are only potions".to_string()
            }
            StartEnd::NotShown(StartGone::Late(clock)) => {
                format!("Start not shown: Augur came in at {} of the game", game_clock(clock))
            }
            // The cap only ends a window that showed; a start of only potions and a late Augur never
            // show one.
            StartEnd::NotShown(StartGone::Cap)
            | StartEnd::Gone(StartGone::OnlyPotions | StartGone::Late(_)) => return,
        };
        self.say(&line);
    }

    /// The list's name for the item `id` (a base id), else the game's, else "item 3089".
    fn item_name(&self, id: i64) -> String {
        let listed = self.styles.as_ref().and_then(|s| s.items.get(&id));
        listed.or(self.game_names.get(&id)).cloned().unwrap_or_else(|| format!("item {id}"))
    }

    fn game_started(&mut self, env: &mut dyn Env, now: Instant) {
        if let Some(h) = self.history.take() {
            self.say(&format!("A new game started before the match history had game {}", h.game_id));
        }
        // The folder may have been deleted while Augur ran; a failure shows as the log's.
        let _ = std::fs::create_dir_all(&self.logs);
        let path = self.logs.join(format!("game-{}.log", stamp_after(&self.logs, "game-")));
        match Log::at(&path, false, false) {
            Ok(log) => {
                self.game_log = Some(log.capped(self.log_cap));
                let _ = keep_newest(&self.logs, "game-", ".log", GAME_LOGS);
            }
            Err(e) => {
                self.game_log = None;
                self.say(&format!("Couldn't start a game log: {e}"));
            }
        }
        self.say("Mayhem game started");
        let id = self.watcher.game().and_then(|g| g.id);
        // The same game started again (the client and the game lost a moment) isn't a new game, and
        // has its field names already.
        let again = id.is_some() && id == self.counted;
        if !again {
            self.games += 1;
        }
        self.fields_saved &= again;
        // A style's why shows once a real game: the same game started again keeps the ones shown.
        if !again {
            self.whys_shown = BTreeSet::new();
        }
        (self.why_now, self.why_closed) = (None, None);
        self.counted = id;
        (self.build, self.respawned) = (None, None);
        (self.start, self.start_said) = (StartWindow::default(), false);
        (self.not_buys_said, self.game_names) = (Vec::new(), BTreeMap::new());
        (self.stats_said, self.stats_none_said, self.dead_said) = (false, false, false);
        (self.tracker, self.counts) = (Tracker::default(), Vec::new());
        (self.hidden_at, self.hides, self.hidden_for, self.longest_hide) =
            (None, 0, Duration::ZERO, Duration::ZERO);
        (self.clicks_waiting, self.looked_at, self.outside_said, self.outside_more) =
            (Vec::new(), None, 0, 0);
        // The hook's counts so far belong to no game.
        let _ = env.hook_stats();
        self.watch = Watch::default();
        (self.hook_refused, self.pixel_missed, self.slow_said, self.failing_since) =
            (false, false, false, None);
        (self.bands_saved, self.unread_said) = (0, None);
        (self.last_slots, self.cards_gone, self.next_scan) = (None, false, None);
        (self.fast_until, self.due) = (None, 0);
        self.reader = ReaderLog::default();
        // Read for each game: the client can switch accounts between games.
        self.puuid = self.read_puuid(env);
        self.fullscreen = self.window_mode(env) == Some(WindowMode::Fullscreen);
        self.next_settings = now + SETTINGS_EVERY;
        if self.fullscreen {
            self.say(&format!("League is in Fullscreen. {SET_BORDERLESS}"));
        }
    }

    /// Save the field names (never the values) of the Live Client answer `text` to a file in the logs
    /// folder, and say so. Once a game, even when the file can't be written.
    fn save_fields(&mut self, text: &str) {
        let Some(fields) = live_fields::fields(text) else { return };
        self.fields_saved = true;
        // The folder may have been deleted while Augur ran.
        let _ = std::fs::create_dir_all(&self.logs);
        let name = format!("live-fields-{}.txt", stamp_after(&self.logs, "live-fields-"));
        let line = match std::fs::write(self.logs.join(&name), fields.text()) {
            Ok(()) => {
                let _ = keep_newest(&self.logs, "live-fields-", ".txt", LIVE_FIELDS_KEPT);
                fields.line(&name)
            }
            Err(e) => format!("Live Client fields: couldn't save them: {e}"),
        };
        self.say(&line);
    }

    fn game_ended(&mut self, env: &mut dyn Env, id: Option<i64>, now: Instant) {
        self.listening = false;
        env.listen_clicks(false);
        // Cards still hidden at the end were that pick: unknown, or the card clicked as they went.
        if let Some(at) = self.hidden_at.take() {
            self.hide_ended(now.saturating_duration_since(at));
        }
        let events = self.tracker.finish();
        // No `count_picks` here: `counts` is reset below and nothing reads it after this.
        self.report(events);
        self.say_outside_more(); // the cards in view at the end
        let picks = self.tracker.picks().to_vec();
        let line = format!("Game over. Picks recorded: {}", self.pick_names(&picks));
        self.say(&line);
        self.reader.at(None, now);
        for line in self.reader.lines() {
            self.say(&line);
        }
        let hidden = match self.hides {
            0 => "Cards hidden: never".to_string(),
            n => format!(
                "Cards hidden: {n} time{}, {} s in all, the longest {} s",
                if n == 1 { "" } else { "s" },
                self.hidden_for.as_secs_f64().round(),
                self.longest_hide.as_secs_f64().round()
            ),
        };
        let hook = match env.hook_stats() {
            (0, _) => "Mouse hook: no mouse events this game".to_string(),
            (events, late) => format!(
                "Mouse hook: {events} mouse events, the slowest reached Augur {late} ms after it happened"
            ),
        };
        if let Some(g) = self.game_log.as_mut() {
            g.say(&hidden);
            g.say(&hook);
        }
        self.cleared_bands();
        (self.tracker, self.counts) = (Tracker::default(), Vec::new());
        (self.next_scan, self.fast_until, self.fullscreen, self.failing_since) = (None, None, false, None);
        self.game_window = None;
        // Nothing after a game's end reads the starting items; a window left showing would wake
        // the loop at its cap and log its end.
        self.start = StartWindow::default();
        match id {
            Some(game_id) => {
                self.history = Some(HistoryCheck { game_id, picks, tries: 0, at: now + HISTORY_TRIES[0] })
            }
            None => {
                self.say("The client gave no game id, so there is no match history check");
                self.game_log = None;
            }
        }
    }

    /// One look at the cards, when one is due.
    fn scan(&mut self, env: &mut dyn Env, now: Instant) {
        let Some(level) = self.watcher.game().map(|g| g.level) else {
            self.next_scan = None;
            self.reader.at(None, now);
            return;
        };
        let Some(pace) = self.pace(level, now) else {
            self.next_scan = None;
            self.reader.at(None, now);
            return;
        };
        // Every pass of a game, so the time goes to the pace the reader kept, looking or not.
        self.reader.at(Some(pace), now);
        let pause = pace.pause();
        // While the cards are hidden, a click brings the next look sooner (though never within
        // `click_gap` of the last): if it was on the cards coming back, that look still finds them.
        if self.listening && self.tracker.hidden() {
            let clicks = env.clicks();
            if !clicks.is_empty() {
                self.clicks_waiting.extend(clicks);
                let soon = self.looked_at.map_or(now, |at| at + self.click_gap(now));
                self.next_scan = Some(self.next_scan.map_or(soon, |at| at.min(soon)));
            }
        }
        if self.next_scan.is_some_and(|at| now < at) {
            return;
        }
        self.next_scan = Some(now + pause);
        self.looked_at = Some(now);
        if self.fullscreen {
            // Clicks in Fullscreen can't be placed on the cards: drop them, and stop the hook until
            // League is in Borderless again.
            let _ = env.clicks();
            self.clicks_waiting.clear();
            if self.listening {
                self.listen(env, false);
            }
            return;
        }
        // Clicks first: they came before this look's picture. Clicks made while League isn't in
        // front belong to other apps: drop them.
        let mut clicks = std::mem::take(&mut self.clicks_waiting);
        clicks.extend(env.clicks());
        let Some(window) = self.read_window(env).filter(|w| w.foreground) else {
            // The next look in front turns the hook back on; the pace stays, so that comes quickly.
            if self.listening {
                self.listen(env, false);
            }
            return;
        };
        for (x, y) in clicks {
            let events = self.tracker.click(x, y);
            self.report(events);
        }
        let cap = capture_rect(window.rect);
        let started = std::time::Instant::now();
        let Some(mut bgra) = env.capture(cap) else {
            if !self.capture_failed {
                self.say("Capture failed");
                self.capture_failed = true;
            }
            self.tracker.no_look();
            self.failed_capture(now, pause);
            return;
        };
        if self.capture_failed {
            self.say("Capture working again");
            self.capture_failed = false;
        }
        self.failing_since = None;
        let (w, h) = (cap.w as u32, cap.h as u32);
        // What the overlay draws now and drew a moment ago, followed even while it's kept out of
        // captures, so a change of that is known. While its marks show in captures, they're
        // blanked first; while card marks are blanked, carried ones too, the band stands in for
        // the pixel check, whose rows they cover.
        let on_screen = self.overlay();
        let ink = self.ink.at(&on_screen, now);
        let marks_up = self.ink_in_captures && self.ink.cards_blanked();
        if self.ink_in_captures {
            ink::blank(&mut bgra, w, &ink::in_capture(&ink, cap));
        }
        let seen = self.watch.look(self.ocr, &self.matcher, &bgra, w, h, now, marks_up);
        self.reader.look(started.elapsed(), matches!(seen, Seen::Read { .. } | Seen::Unread { .. }));
        self.cards_gone = matches!(seen, Seen::NoCards);
        // An unread look, or a `Same` that repeats one (a read's `Same` keeps its slots).
        let unread =
            matches!(seen, Seen::Unread { .. }) || (matches!(seen, Seen::Same) && self.last_slots.is_none());
        let slots = match seen {
            Seen::Read { reading: r, overruled } => {
                if overruled && !self.pixel_missed {
                    self.pixel_missed = true;
                    self.say("Cards read though the pixel check missed them");
                }
                Some((r.layout, r.slots))
            }
            Seen::Same => self.last_slots.clone(),
            Seen::Unread { reading, evidence } => {
                if evidence {
                    self.unread_band(&bgra, w, h, reading.engine_failed, now);
                }
                None
            }
            Seen::NoCards => None,
        };
        self.last_slots = slots.clone();
        let mut events = match slots {
            Some((layout, slots)) => self.tracker.seen(&slots, card_frames(window.rect, layout)),
            None if unread => self.tracker.unread(),
            None => self.tracker.missed(),
        };
        if events.iter().any(|e| matches!(e, Event::Hidden { .. })) {
            (self.hidden_at, self.hides) = (Some(now), self.hides + 1);
        }
        // The watch is over with no Back: a card clicked as the cards went is the pick.
        if self.hidden_at.is_some() && !self.watching(now) {
            events.extend(self.tracker.settle());
        }
        if !self.tracker.hidden()
            && let Some(at) = self.hidden_at.take()
        {
            self.hide_ended(now.saturating_duration_since(at));
        }
        self.count_picks(level, now);
        if events
            .iter()
            .any(|e| matches!(e, Event::Picked(_) | Event::PickedGoing(_) | Event::UnknownPick { .. }))
        {
            // A screen that follows a pick comes while the shop is still open.
            self.fast_until = Some(now + FAST_WINDOW);
        }
        // The hook stays on while the cards are hidden: a click as they come back counts.
        let want = self.tracker.cards_up() || self.tracker.hidden();
        if want != self.listening {
            self.listen(env, want);
        }
        // The next look follows what this one found: cards that just came up get the cards-up pace,
        // a pick the fast window.
        let pace = self.pace(level, now);
        if let Some(pace) = pace {
            self.next_scan = Some(now + pace.pause());
        }
        self.reader.at(pace, now);
        self.report(events);
    }

    /// The card reader's pace at `level`: dead is the Live Client's, as for the tracker.
    fn pace(&self, level: i64, now: Instant) -> Option<Pace> {
        let dead = self.build.as_ref().is_some_and(|(b, _)| b.dead);
        let window = self.fast_until.is_some_and(|end| now < end);
        let cards = self.tracker.cards_up() || (self.tracker.hidden() && self.watching(now));
        Pace::of(level, self.regular_picks(), cards, dead, window)
    }

    /// Follow the tracker's picks at `level`, at `now`. A new one is one of the four pick levels'
    /// when a pick was due as it was recorded and its screen isn't an event's; else an extra, or an
    /// event's. So an extra screen (an event's, or a pick level's follow-up) doesn't count, a pick
    /// level's screen opened late does, and so does an unknown pick on a screen that was due. A pick
    /// taken back (the same cards back) goes. It goes by count, not by screen: an extra screen held
    /// open past the next pick level counts, and that level's own screen after it doesn't, so the
    /// total stays right. A pick level read within `FAST_WINDOW` after an extra's pick makes it that
    /// level's: its screen was picked before Augur read the level.
    fn count_picks(&mut self, level: i64, now: Instant) {
        let picks = self.tracker.picks().len();
        self.counts.truncate(picks);
        // An event's screen shows only its cards (`EVENT_CARDS`): one such card among others is a
        // misread.
        let screen = self.tracker.closed().unwrap_or_default();
        let read: Vec<i64> = screen.iter().flatten().copied().collect();
        let event = read.len() >= 2 && read.iter().all(|id| EVENT_CARDS.contains(id));
        for _ in self.counts.len()..picks {
            let due = picks_due(level) > self.regular_picks();
            self.counts.push(match (due, event) {
                (_, true) => Counts::Event,
                (true, false) => Counts::Level,
                (false, false) => Counts::Extra(now),
            });
        }
        if picks_due(level) > self.regular_picks()
            && let Some(late) =
                self.counts.iter_mut().rev().find(
                    |c| matches!(c, Counts::Extra(at) if now.saturating_duration_since(*at) <= FAST_WINDOW),
                )
        {
            *late = Counts::Level;
        }
    }

    /// The picks this game that count for the four pick levels.
    fn regular_picks(&self) -> usize {
        self.counts.iter().filter(|c| **c == Counts::Level).count()
    }

    /// A hide that lasted `took`.
    fn hide_ended(&mut self, took: Duration) {
        self.hidden_for += took;
        self.longest_hide = self.longest_hide.max(took);
    }

    /// Hidden cards still in `HIDDEN_WATCH`.
    fn watching(&self, now: Instant) -> bool {
        self.hidden_at.is_some_and(|at| now.saturating_duration_since(at) < HIDDEN_WATCH)
    }

    /// How soon after the last look a click while hidden can bring the next: the cards-up pace in
    /// the watch, then half a second, so a fight's clicks can't drive the captures up.
    fn click_gap(&self, now: Instant) -> Duration {
        if self.watching(now) { SCAN_CARDS } else { SCAN_FAST }
    }

    /// The outside clicks past `OUTSIDE_SAID`, in one line, then the count starts again.
    fn say_outside_more(&mut self) {
        let n = std::mem::take(&mut self.outside_more);
        self.outside_said = 0;
        if n > 0 {
            self.say(&format!("…and {n} more click{} outside the cards", if n == 1 { "" } else { "s" }));
        }
    }

    /// A failed capture with League in front. The hook stays: clicks still count against the cards'
    /// last frames. After `FAILING_SLOW` of these, the reader looks at the heartbeat's pace.
    fn failed_capture(&mut self, now: Instant, pause: Duration) {
        let since = *self.failing_since.get_or_insert(now);
        if now.saturating_duration_since(since) >= FAILING_SLOW {
            self.next_scan = Some(now + pause.max(HEARTBEAT));
        }
    }

    /// Start or stop recording clicks; say once a game when Windows refuses.
    fn listen(&mut self, env: &mut dyn Env, on: bool) {
        self.listening = on;
        if !env.listen_clicks(on) && on && !self.hook_refused {
            self.hook_refused = true;
            self.say("The mouse hook was refused, so picks will be unknown");
        }
    }

    /// Say that the cards are up but unread, saving the title band as evidence: `BANDS_PER_GAME` a
    /// game, then the line alone, at most once every `UNREAD_SAY_EVERY`.
    fn unread_band(&mut self, bgra: &[u8], w: u32, h: u32, engine_failed: bool, now: Instant) {
        let what = if engine_failed { "OCR engine failed" } else { "Cards up but unread" };
        if self.bands_saved < BANDS_PER_GAME {
            self.bands_saved += 1;
            match save_band(&self.logs, bgra, w, h, BANDS_KEPT) {
                Ok(path) => self.say(&format!("{what}. Saved {}", path.display())),
                Err(e) => self.say(&format!("{what}. Couldn't save the title band: {e}")),
            }
        } else if self.unread_said.is_none_or(|at| now.saturating_duration_since(at) >= UNREAD_SAY_EVERY) {
            self.say(&format!("{what}. Not saved: this game has {BANDS_PER_GAME} card images already"));
        } else {
            return;
        }
        self.unread_said = Some(now);
    }

    fn report(&mut self, events: Vec<Event>) {
        for event in events {
            // A why lasts for its screen. Cards that close or hide set it aside, but the same cards may
            // come back (that close wasn't a pick, or the hide is over), and its why with them.
            match &event {
                Event::Picked(_)
                | Event::PickedGoing(_)
                | Event::UnknownPick { .. }
                | Event::Hidden { .. } => {
                    // Only a why that's up: a pick settled while hidden finds it set aside already.
                    if let Some(why) = self.why_now.take() {
                        self.why_closed = Some(why);
                    }
                }
                Event::Reopened | Event::Back => {
                    if let Some(why) = self.why_closed.take() {
                        self.why_now = Some(why);
                    }
                }
                _ => {}
            }
            // The outside clicks past the lines, before the pick's line.
            if matches!(event, Event::Picked(_) | Event::PickedGoing(_) | Event::UnknownPick { .. }) {
                self.say_outside_more();
            }
            let line = match &event {
                Event::Shown(slots) => format!("Cards: {}", self.views(slots)),
                Event::Rerolled { slot, from, to } => {
                    let now = self.tracker.slots().map(|s| self.views(&s)).unwrap_or_default();
                    format!(
                        "Reroll, card {}: {} -> {}. Cards: {now}",
                        slot + 1,
                        self.name(*from),
                        self.name(*to)
                    )
                }
                Event::ReadLate { slot, id } => format!("Card {} read: {}", slot + 1, self.name(*id)),
                Event::Chose(slot) => format!("Clicked card {}", slot + 1),
                Event::Outside { x, y, held } => {
                    let Some(r) = self.game_window.map(|w| w.rect).filter(|r| r.w > 0 && r.h > 0) else {
                        continue;
                    };
                    if self.outside_said == OUTSIDE_SAID {
                        self.outside_more += 1;
                        continue;
                    }
                    self.outside_said += 1;
                    format!(
                        "Click outside the cards at x {:.3}, y {:.3} of the game window{}",
                        (x - r.x) as f32 / r.w as f32,
                        (y - r.y) as f32 / r.h as f32,
                        if *held { ", made while they were out of view" } else { "" }
                    )
                }
                Event::ChoiceDropped(slot) => {
                    format!("The cards stayed after the click on card {}: it wasn't the pick", slot + 1)
                }
                Event::ChoiceCleared(slot) => {
                    format!("Card {} changed after the click: it was a reroll", slot + 1)
                }
                Event::Picked(id) => format!("Picked {}", self.name(*id)),
                Event::PickedGoing(id) => {
                    format!("Picked {} (clicked as the cards went out of view)", self.name(*id))
                }
                Event::UnknownPick { clicked: Some(k), .. } => {
                    format!(
                        "Cards closed after a click on card {}, whose name was never read: unknown pick",
                        k + 1
                    )
                }
                Event::UnknownPick { clicks, clicked: None } => {
                    let s = if *clicks == 1 { "" } else { "s" };
                    format!(
                        "Cards closed without a click on a card ({clicks} click{s} elsewhere): unknown pick"
                    )
                }
                Event::Hidden { went: Some(k), .. } => {
                    format!(
                        "Cards hidden right after a click on card {}: that's the pick unless they come back",
                        k + 1
                    )
                }
                Event::Hidden { clicks, went: None } => {
                    let s = if *clicks == 1 { "" } else { "s" };
                    format!("Cards hidden with no card clicked ({clicks} click{s} elsewhere): not a pick")
                }
                Event::Back => "The same cards are back".into(),
                Event::Reopened => "The same cards are back: that close wasn't a pick".into(),
            };
            self.say(&line);
            match &event {
                Event::Shown(slots) => {
                    // A new screen, or the cards that came back (whose why is back already).
                    self.why_closed = None;
                    if self.why_now.is_none() {
                        self.show_why(slots);
                    }
                    let mut under = self.with_scene(|s| s.under()).unwrap_or_default();
                    if let Some(why) = &self.why_now {
                        with_why(&mut under, why);
                    }
                    if !under.is_empty() {
                        self.say(&format!("Under the cards: {}", under.join(" / ")));
                    }
                }
                // A reroll, or a card read late, can bring a why while none shows.
                Event::Rerolled { .. } | Event::ReadLate { .. } if self.why_now.is_none() => {
                    if let Some(slots) = self.tracker.slots() {
                        self.show_why(&slots);
                    }
                }
                _ => {}
            }
        }
    }

    /// The next style's why line, for the cards in `slots`, when one is left this game and the lines
    /// under the cards have room for it (fewer than two). Said once a style a game.
    fn show_why(&mut self, slots: &[Option<i64>]) {
        let offers: Vec<i64> = slots.iter().flatten().copied().collect();
        let shown = &self.whys_shown;
        let Some(Some(why)) = self.with_scene(|s| s.why(&offers, shown).filter(|_| s.under().len() < 2))
        else {
            return;
        };
        self.say(&format!("Why: {}", why.name));
        self.whys_shown.insert(why.id.clone());
        self.why_now = Some(why);
    }

    /// What the overlay would show: "S 54.2% Mystic Punch, unlocks Punch loop | B 49.8% Sneakerhead,
    /// Strong with Blade Waltz | few games ...". The notes come from the play styles and the card
    /// reasons.
    fn views(&self, slots: &[Option<i64>]) -> String {
        let champion = self.watcher.game().and_then(|g| g.champion);
        let picked = self.tracker.known();
        let cards: Vec<String> = slots
            .iter()
            .map(|slot| {
                let Some(id) = *slot else { return "(unread)".to_string() };
                let Some(view) = augur_core::score::score(&self.pack, champion, &[id], &picked).pop() else {
                    return self.name(id);
                };
                let tier = view.label();
                let note = self.with_scene(|s| s.note(id)).flatten();
                let note = note.map(|n| format!(", {}", after_comma(&n))).unwrap_or_default();
                format!("{tier} {}{note}", self.name(id))
            })
            .collect();
        cards.join(" | ")
    }

    fn check_history(&mut self, env: &mut dyn Env, now: Instant) {
        let Some(h) = self.history.as_mut() else { return };
        if now < h.at {
            return;
        }
        let Some(lock) = self.lock.clone() else {
            // The client is restarting after the game: that try failed, so wait for the next.
            self.history_try_failed(now);
            return;
        };
        if self.puuid.is_none() {
            self.puuid = self.read_puuid(env);
        }
        let Some(h) = self.history.as_mut() else { return };
        let path = format!("/lol-match-history/v1/games/{}", h.game_id);
        // Not through `lcu`: the match history has the long deadline, not the game loop's.
        let found = self
            .puuid
            .as_deref()
            .and_then(|puuid| ok_text(env.lcu(&lock, &path)).and_then(|t| riot::history_picks(&t, puuid)));
        match found {
            Some(history) => {
                let (game_id, picks) = (h.game_id, h.picks.clone());
                self.report_check(game_id, &picks, &history);
                self.finish_history("");
            }
            None => self.history_try_failed(now),
        }
    }

    /// Count a failed try; reschedule it, or give up after the last.
    fn history_try_failed(&mut self, now: Instant) {
        let Some(h) = self.history.as_mut() else { return };
        h.tries += 1;
        match HISTORY_TRIES.get(h.tries) {
            Some(wait) => h.at = now + *wait,
            None => {
                let id = h.game_id;
                self.finish_history(&format!("The match history didn't have game {id}; no pick check"));
            }
        }
    }

    fn finish_history(&mut self, line: &str) {
        if !line.is_empty() {
            self.say(line);
        }
        self.history = None;
        self.game_log = None;
    }

    /// The pick check's lines: how many match, one per recorded pick, and the history's picks left
    /// over. A pick after the last one the history has, when the history is full or more than
    /// `HISTORY_SLOTS` were recorded, says the history keeps no more.
    fn report_check(&mut self, game_id: i64, picks: &[Pick], history: &[i64]) {
        let checked = check(picks, history, |id| self.pack.augment(id).is_some());
        let lines = checked.lines;
        let matches = lines.iter().filter(|c| matches!(c, Check::Match(_))).count();
        self.say(&format!("Pick check, game {game_id}: {matches} of {} picks match", lines.len()));
        let full = if history.len() >= riot::HISTORY_SLOTS || picks.len() > riot::HISTORY_SLOTS {
            format!(", which keeps {}", riot::HISTORY_SLOTS)
        } else {
            String::new()
        };
        // Only a pick after the last one the history has can be past its slots.
        let tail = lines.iter().rposition(|c| !matches!(c, Check::Extra(_))).map_or(0, |last| last + 1);
        for (i, c) in lines.iter().enumerate() {
            let line = match *c {
                Check::Match(id) => format!("{}: match", self.name(id)),
                Check::Mismatch { recorded, history } => {
                    format!(
                        "recorded {}, the history says {}: MISMATCH",
                        self.name(recorded),
                        self.name(history)
                    )
                }
                Check::Unknown { history } => format!("unknown, the history says {}", self.name(history)),
                Check::Extra(p) => {
                    let full = if i >= tail { full.as_str() } else { "" };
                    format!("recorded {}, not in the history{full}", self.pick_names(&[p]))
                }
            };
            self.say(&format!("  {}. {line}", i + 1));
        }
        if !checked.extras.is_empty() {
            let names: Vec<String> = checked.extras.iter().map(|id| self.name(*id)).collect();
            self.say(&format!("  Also in the history, not recorded: {}", names.join(", ")));
        }
    }

    fn name(&self, id: i64) -> String {
        self.pack.augment(id).map_or_else(|| format!("augment {id}"), |a| a.name.clone())
    }

    fn pick_names(&self, picks: &[Pick]) -> String {
        if picks.is_empty() {
            return "none".into();
        }
        let names: Vec<String> = picks
            .iter()
            .map(|p| match p {
                Pick::Known(id) => self.name(*id),
                Pick::Unknown => "unknown".into(),
            })
            .collect();
        names.join(", ")
    }
}

/// The `Dead:` line: the title, then what to buy. Without rows, `dead.items`, named by `name`. With
/// rows, each row's items you don't own (`all owned` when none are left) and a measured row's ±, the
/// second row after "; or". Weapon of Destiny's item (`destiny`) is marked where the tracker labels
/// it: in the items, or on the first row.
fn dead_line(dead: &Dead, destiny: Option<i64>, name: impl Fn(i64) -> String) -> String {
    let mark = |id, label: String| if destiny == Some(id) { format!("{label} (Destiny)") } else { label };
    if dead.rows.is_empty() {
        let items: Vec<String> = dead.items.iter().map(|&id| mark(id, name(id))).collect();
        let buy = if items.is_empty() { String::new() } else { format!("; buy {}", items.join(", ")) };
        return format!("Dead: {}{buy}", dead.title);
    }
    let rows: Vec<String> = (dead.rows.iter().enumerate())
        .map(|(k, row)| {
            let left: Vec<String> = (row.items.iter().filter(|i| !i.owned))
                .map(|i| if k == 0 { mark(i.item.id, i.item.name.clone()) } else { i.item.name.clone() })
                .collect();
            let items = if left.is_empty() { "all owned".to_string() } else { left.join(", ") };
            match row.lift {
                Some(lift) => format!("{items} ({}%)", lift_number(lift)),
                None => items,
            }
        })
        .collect();
    format!("Dead: {}; buy {}", dead.title, rows.join("; or "))
}

/// Publish `value` (the main window's view, or the overlay) unless it's the one already shown.
/// Whether it was published.
#[cfg(any(windows, test))]
fn publish_changed<T: PartialEq>(shown: &mut Option<T>, value: T, publish: &mut impl FnMut(&T)) -> bool {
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
const OVERLAY_TICK: Duration = Duration::from_millis(100);
/// The loop's shortest sleep between two passes.
#[cfg(any(windows, test))]
const LOOP_REST: Duration = Duration::from_millis(50);

/// How long the loop sleeps after a pass at `now`: until the next pass is due at `next`, but at
/// least `LOOP_REST`, and at most `OVERLAY_TICK` while the overlay shows something or a lobby is
/// published (`drawn`).
#[cfg(any(windows, test))]
fn sleep_for(next: Instant, now: Instant, drawn: bool) -> Duration {
    let wait = next.saturating_duration_since(now);
    let wait = if drawn { wait.min(OVERLAY_TICK) } else { wait };
    wait.max(LOOP_REST)
}

/// Whether the loop parks for `wait` rather than sleeping: only for a wait longer than
/// `OVERLAY_TICK`. The main window can cut a park short (a clear, `Shared::game_loop`), but on
/// Windows a park keeps to the system's timer tick, about 16 ms, while a sleep is exact. So a
/// game's short waits keep their timing, and they're short enough for a clear to wait them out.
#[cfg(any(windows, test))]
fn parks(wait: Duration) -> bool {
    wait > OVERLAY_TICK
}

/// Something to draw that the overlay window runs no pass for in this long: it can't draw.
#[cfg(any(windows, test))]
const OVERLAY_UNDRAWN: Duration = Duration::from_secs(5);

/// Whether the overlay window couldn't draw: something to draw was published at `published`, at
/// least `OVERLAY_UNDRAWN` before `now`, and the window's last pass (`last_pass`) came before it.
/// A window that drew it can then go any time without a pass, while the overlay stays the same.
#[cfg(any(windows, test))]
fn overlay_undrawn(published: Option<Instant>, last_pass: Option<Instant>, now: Instant) -> bool {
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
    /// Whether the main window asked to clear the logs since the last call.
    fn clear_logs_asked(&mut self) -> bool;
}

/// Follow League for as long as the app runs. The startup update's pack, then the rest, arrive on
/// `updated` and swap in; the lines on `said` go to the logs; every change to the main window's
/// view, to the overlay and to the lobby goes to `windows`. Returns only when it can't start.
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
    let ocr = crate::win::ocr::WinOcr::english(ocr_log).ok_or(crate::check::NO_ENGLISH_OCR)?;
    let mut env = crate::win::env::WinEnv::new();
    let mut runner = Runner::new(&ocr, pack, logs, Instant::now());
    runner.say(&format!(
        "Augur {}: following League. Logs go to {}.",
        env!("CARGO_PKG_VERSION"),
        logs.display()
    ));
    runner.say_loaded(loaded, icons_version);
    runner.swap_styles(styles, &loaded.styles, &[]);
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
        // A long wait is parked, so the main window can wake it for a clear (`parks`). Any other
        // wake only brings the next pass forward.
        let wait = sleep_for(next, Instant::now(), drawn || lobby);
        if parks(wait) { std::thread::park_timeout(wait) } else { std::thread::sleep(wait) }
    }
}

#[cfg(test)]
mod soak;

#[cfg(test)]
pub(crate) mod tests;
