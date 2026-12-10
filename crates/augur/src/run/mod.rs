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
pub(crate) mod tests {
    use super::*;
    use crate::watch::tests::{FakeOcr, capture_of, line, screen_with_cards};
    use augur_core::builds::{PathRow, RowItem};
    use augur_core::geometry::{Layout, card_frames};
    use augur_core::lobby::SpellPair;
    use augur_core::overlay::{Grade, Item};
    use augur_core::pack::{Augment, Champion, Rarity};
    use augur_core::styles::{BuildOption, Family, FourthItem, ItemPath, Refreshed};
    use std::collections::HashMap;

    #[test]
    fn the_game_loop_publishes_only_changes() {
        let view = |champion: &str| View {
            status: Status::WaitingForLeague,
            champion: Some(champion.to_string()),
            data: String::new(),
            logs_on: true,
            cleared: 0,
        };
        let mut shown = None;
        let published = std::cell::RefCell::new(Vec::new());
        let mut publish = |v: &View| published.borrow_mut().push(v.clone());
        assert!(publish_changed(&mut shown, view("Ahri"), &mut publish));
        assert!(!publish_changed(&mut shown, view("Ahri"), &mut publish));
        assert_eq!(published.borrow().len(), 1);
        assert!(publish_changed(&mut shown, view("Zed"), &mut publish));
        assert_eq!(published.borrow().len(), 2);
        assert_eq!(published.borrow()[1].champion.as_deref(), Some("Zed"));
    }

    #[test]
    fn the_overlay_window_is_undrawn_when_no_pass_follows_a_publish_for_five_seconds() {
        let t = Instant::now();
        assert!(!overlay_undrawn(None, None, ms(t, 60_000)), "nothing to draw was published");
        assert!(!overlay_undrawn(Some(t), None, ms(t, 4_999)));
        assert!(overlay_undrawn(Some(t), None, ms(t, 5_000)), "no pass at all");
        assert_eq!(OVERLAY_UNDRAWN, Duration::from_secs(5));
        // A pass after the publish: drawn, however long the overlay then stays the same.
        assert!(!overlay_undrawn(Some(t), Some(t), ms(t, 60_000)));
        assert!(!overlay_undrawn(Some(t), Some(ms(t, 20)), ms(t, 60_000)));
        // Passes only before the publish.
        assert!(!overlay_undrawn(Some(ms(t, 1_000)), Some(ms(t, 900)), ms(t, 5_999)));
        assert!(overlay_undrawn(Some(ms(t, 1_000)), Some(ms(t, 900)), ms(t, 6_000)));
    }

    /// The clock a game's answers carry once it has just started, in seconds: a clock of 0 (the
    /// loading screen's) arms no Start, and 1 ns leaves it due 10 s on, to the millisecond.
    pub const JUST_STARTED: f64 = 1e-9;

    /// A League client and game made of canned answers.
    #[derive(Default)]
    pub struct FakeEnv {
        pub lock: Option<Lockfile>,
        /// Path to (status, body) on the League Client API.
        pub lcu: HashMap<String, (u16, String)>,
        pub live: Option<(u16, String)>,
        pub window: Option<Window>,
        pub client: Option<ClientWindow>,
        pub screen: Option<Vec<u8>>,
        pub clicks: Vec<(i32, i32)>,
        pub listening: bool,
        /// The mouse hook is refused.
        pub refuse_hook: bool,
        /// Every request and capture, in order.
        pub asked: Vec<String>,
        /// Paths whose requests, on either API, run out the game loop's deadline.
        pub timed_out: Vec<String>,
        /// Path to (status, body) for a PATCH on the League Client API.
        pub patch: HashMap<String, (u16, String)>,
        /// The game's clock, in seconds, in each answer `level` and `build` write: 0 by default, which
        /// they write as `JUST_STARTED`.
        pub clock: f64,
        /// Mouse events the hook saw, and the most any one reached it after it happened, in ms:
        /// `hook_stats` returns them and starts again.
        pub hook_events: u64,
        pub hook_late: u32,
    }

    impl FakeEnv {
        /// The local API's error for a request to `path` on `port` that ran out its deadline.
        fn timed_out(&self, port: u16, path: &str) -> Option<String> {
            let slow = self.timed_out.iter().any(|p| p == path);
            slow.then(|| format!("127.0.0.1:{port}{path}: timed out after 750 ms"))
        }
    }

    impl Env for FakeEnv {
        fn lockfile(&mut self) -> Option<Lockfile> {
            self.lock.clone()
        }
        fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
            self.asked.push(path.to_string());
            if let Some(e) = self.timed_out(lock.port, path) {
                return Err(e);
            }
            match self.lcu.get(path) {
                Some((status, body)) => Ok(Response { status: *status, body: body.clone().into_bytes() }),
                None => Err(format!("{path}: connection refused")),
            }
        }
        fn live(&mut self, path: &str) -> Result<Response, String> {
            self.asked.push(path.to_string());
            if let Some(e) = self.timed_out(augur_core::localapi::LIVE_PORT, path) {
                return Err(e);
            }
            match &self.live {
                Some((status, body)) => Ok(Response { status: *status, body: body.clone().into_bytes() }),
                None => Err("connection refused".into()),
            }
        }
        fn lcu_patch(&mut self, lock: &Lockfile, path: &str, json: &str) -> Result<Response, String> {
            self.asked.push(format!("PATCH {path} {json}"));
            if let Some(e) = self.timed_out(lock.port, path) {
                return Err(e);
            }
            match self.patch.get(path) {
                Some((status, body)) => Ok(Response { status: *status, body: body.clone().into_bytes() }),
                None => Err(format!("{path}: connection refused")),
            }
        }
        fn game_window(&mut self) -> Option<Window> {
            self.window
        }
        fn client_window(&mut self) -> Option<ClientWindow> {
            self.client
        }
        fn capture(&mut self, _r: Rect) -> Option<Vec<u8>> {
            self.asked.push("capture".into());
            self.screen.clone()
        }
        fn listen_clicks(&mut self, on: bool) -> bool {
            self.listening = on;
            on && !self.refuse_hook
        }
        fn clicks(&mut self) -> Vec<(i32, i32)> {
            std::mem::take(&mut self.clicks)
        }
        fn hook_stats(&mut self) -> (u64, u32) {
            (std::mem::take(&mut self.hook_events), std::mem::take(&mut self.hook_late))
        }
    }

    impl FakeEnv {
        pub fn session(&mut self, phase: &str, queue: i64, game_id: i64) {
            let body = format!(
                r#"{{"phase":"{phase}","gameData":{{"gameId":{game_id},"queue":{{"id":{queue}}}}}}}"#
            );
            self.lcu.insert(SESSION.into(), (200, body));
        }
        pub fn level(&mut self, level: i64) {
            let body = format!(
                r#"{{"activePlayer":{{"level":{level},"riotId":"Me#1"}},
                    "allPlayers":[{{"riotId":"Me#1","championName":"Annie","rawChampionName":"game_character_displayname_Annie"}}],
                    "gameData":{{"gameMode":"KIWI","gameTime":{:?}}}}}"#,
                self.clock.max(JUST_STARTED)
            );
            self.live = Some((200, body));
        }
        /// Like `level`, with 85 ability haste, Q at rank 3 and W at rank 1, no items, and
        /// whether you're dead.
        pub fn build(&mut self, level: i64, dead: bool) {
            self.build_with(level, dead, &[]);
        }
        /// Like `build`, holding `items`: each (id, copies) is one slot, a stack when copies > 1,
        /// as the game stacks potions.
        pub fn build_with(&mut self, level: i64, dead: bool, items: &[(i64, u32)]) {
            let items: Vec<(i64, u32, &str)> = items.iter().map(|(id, n)| (*id, *n, "")).collect();
            self.build_facts(level, dead, &items);
        }
        /// Like `build_with`, each item with more of its fields: `,"price":0,"displayName":"A gift"`.
        pub fn build_facts(&mut self, level: i64, dead: bool, items: &[(i64, u32, &str)]) {
            let items: Vec<String> =
                items.iter().map(|(id, n, more)| format!(r#"{{"itemID":{id},"count":{n}{more}}}"#)).collect();
            let items = items.join(",");
            let body = format!(
                r#"{{"activePlayer":{{"level":{level},"riotId":"Me#1",
                    "championStats":{{"abilityHaste":85.0,"critChance":0.0}},
                    "abilities":{{"Q":{{"abilityLevel":3}},"W":{{"abilityLevel":1}},
                                  "E":{{"abilityLevel":0}},"R":{{"abilityLevel":0}}}}}},
                    "allPlayers":[{{"riotId":"Me#1","championName":"Annie","isDead":{dead},"items":[{items}],
                                    "rawChampionName":"game_character_displayname_Annie"}}],
                    "gameData":{{"gameMode":"KIWI","gameTime":{:?}}}}}"#,
                self.clock.max(JUST_STARTED)
            );
            self.live = Some((200, body));
        }
        /// The champion-select session, with `champion` in your cell (0 before you have one).
        /// Your cell holds `champion` with `spells` on D and F.
        pub fn holding(&mut self, champion: i64, spells: [i64; 2]) {
            let body = format!(
                r#"{{"localPlayerCellId":2,"myTeam":[{{"cellId":1,"championId":99,"spell1Id":4,"spell2Id":7}},
                    {{"cellId":2,"championId":{champion},"spell1Id":{},"spell2Id":{}}}]}}"#,
                spells[0], spells[1]
            );
            self.lcu.insert(riot::CHAMP_SELECT.into(), (200, body));
        }

        /// The PATCH requests made, as "PATCH <path> <body>".
        pub fn patches(&self) -> Vec<&str> {
            self.asked.iter().filter(|a| a.starts_with("PATCH ")).map(String::as_str).collect()
        }

        pub fn champion(&mut self, champion: i64) {
            let body = format!(
                r#"{{"localPlayerCellId":2,"myTeam":[{{"cellId":1,"championId":99}},
                    {{"cellId":2,"championId":{champion}}}]}}"#
            );
            self.lcu.insert(riot::CHAMP_SELECT.into(), (200, body));
        }
    }

    /// One style on `pack()`: "Punch loop" starts with Mystic Punch (1), Sneakerhead (2) builds
    /// it and adds 60 haste; Annie's target is Q + W at 135.
    pub fn styles() -> StylePack {
        let json = r#"{"schema": 1, "version": 3, "patch": "16.23",
          "styles": [{"id": "punch-loop", "name": "Punch loop", "kind": "generic", "roles": ["mage"],
                      "core": [1], "support": [2], "full": 2, "play": "Weave autos between spells.",
                      "items": {"ap": [3118]},
                      "goal": {"type": "spell_loop", "loop_s": 0.75, "refund": 0.3},
                      "targets": {"1": {"spells": ["Q", "W"], "value": 135}}}],
          "champions": {"1": {"roles": ["mage"], "damage": "ap", "core_items": [3118],
                              "cooldowns": {"q": [4, 4, 4, 4, 4], "w": [14, 13, 12, 11, 10],
                                            "e": [14, 14, 14, 14, 14], "r": [130, 115, 100]}}},
          "grants": {"2": {"haste": 60}},
          "items": {"3118": "Malignance"}}"#;
        StylePack::from_json(json).unwrap().0
    }

    /// `styles()` with why lines: Punch loop's (unique), with its goal or without, and with `waltz`
    /// a second style, "Waltz", that Blade Waltz (4) unlocks, with a why of its own.
    pub fn why_styles(goal: bool, waltz: bool) -> StylePack {
        let mut styles = styles();
        let punch = &mut styles.styles[0];
        (punch.fun, punch.why) = (true, "Each spell's punch refunds the loop.".into());
        if !goal {
            punch.goal = None;
        }
        if waltz {
            let mut w = styles.styles[0].clone();
            (w.id, w.name, w.play) = ("waltz".into(), "Waltz".into(), "Dance between casts.".into());
            (w.core, w.support, w.full, w.goal, w.fun) = (vec![4], vec![], 1, None, false);
            w.why = "Each step lands on the next cast.".into();
            styles.styles.push(w);
        }
        styles
    }

    /// `styles()` with one build for Annie, whose starting items are Doran's Ring, two Daggers and a
    /// Health Potion, which the Start never names; Boots has a name too.
    pub fn start_styles() -> StylePack {
        let mut styles = styles();
        styles.champions.get_mut(&1).unwrap().builds = vec![BuildOption {
            family: Family::Ap,
            items: vec![3118],
            next: vec![],
            sets: vec![vec![3118]],
            cards: vec![],
            starters: vec![1056, 1042, 1042, 2003],
        }];
        styles.items.extend([
            (1056, "Doran's Ring".to_string()),
            (1042, "Dagger".to_string()),
            (2003, "Health Potion".to_string()),
            (1001, "Boots".to_string()),
        ]);
        styles
    }

    /// `styles()` with two item paths for Annie, Malignance's (+3.4) and Luden's Companion's (+2.5),
    /// both on to Rabadon's Deathcap and Zhonya's Hourglass, and Void Staff as the 4th; with every
    /// item's name, and Malignance's gold.
    pub fn path_styles() -> StylePack {
        let mut styles = styles();
        let annie = styles.champions.get_mut(&1).unwrap();
        annie.paths = vec![
            ItemPath { items: [3118, 3089, 3157], lift: 34 },
            ItemPath { items: [6655, 3089, 3157], lift: 25 },
        ];
        annie.fourth = vec![FourthItem { id: 3135, lift: 12 }];
        styles.items.extend([
            (3089, "Rabadon's Deathcap".to_string()),
            (3157, "Zhonya's Hourglass".to_string()),
            (6655, "Luden's Companion".to_string()),
            (3135, "Void Staff".to_string()),
        ]);
        styles.item_gold.insert(3118, 2700);
        styles
    }

    /// Mystic Punch (1), Sneakerhead (2), Symphony of War (3), Blade Waltz (4); for Annie (1) they
    /// are S, B, few games and A.
    pub fn pack() -> DataPack {
        let aug = |id, name: &str| Augment { id, name: name.into(), rarity: Rarity::Gold, tags: vec![] };
        DataPack {
            patch: "16.22".into(),
            aramhex_seq: 18,
            augments: vec![
                aug(1, "Mystic Punch"),
                aug(2, "Sneakerhead"),
                aug(3, "Symphony of War"),
                aug(4, "Blade Waltz"),
            ],
            champions: vec![Champion { id: 1, name: "Annie".into(), alias: "Annie".into() }],
            tiers: [(1, "SB?A".to_string())].into_iter().collect(),
            rates: Default::default(),
            spells: Default::default(),
        }
    }

    pub fn logs_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("augur-test-run-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    pub fn ms(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    pub fn read_log(dir: &Path, prefix: &str) -> String {
        let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix))
            .collect();
        files.sort();
        files.last().map(|p| std::fs::read_to_string(p).unwrap()).unwrap_or_default()
    }

    fn lock() -> Lockfile {
        Lockfile { port: 52314, password: "pw".into() }
    }

    #[test]
    fn follows_the_client_from_closed_to_lobby_and_back() {
        let dir = logs_dir("stages");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        assert_eq!(r.tick(&mut env, t0), ms(t0, 5000), "no client: look again in 5 s");
        assert_eq!(r.status(), Status::WaitingForLeague);
        assert_eq!(r.tick(&mut env, ms(t0, 1000)), ms(t0, 5000), "nothing is due before then");
        env.lock = Some(lock());
        env.lcu.insert(SESSION.into(), (404, r#"{"message":"No gameflow session"}"#.into()));
        env.lcu.insert(GAME_VERSION.into(), (200, r#""16.23.734.6363""#.into()));
        assert_eq!(r.tick(&mut env, ms(t0, 5000)), ms(t0, 7000), "the session every 2 s");
        assert_eq!(r.status(), Status::LeagueOpen);
        env.session("Lobby", 2400, 0);
        r.tick(&mut env, ms(t0, 7000));
        assert_eq!(r.status(), Status::InLobby);
        env.lock = None;
        env.lcu.clear();
        r.tick(&mut env, ms(t0, 9000));
        assert_eq!(r.status(), Status::WaitingForLeague);
        let log = read_log(&dir, "augur.log");
        for line in [
            "Status: Waiting for League",
            "League client found (port 52314)",
            "Data from 16.22; the game is on 16.23.734.6363",
            "Status: League open",
            "Status: In lobby",
            "League client closed",
        ] {
            assert!(log.contains(line), "{line:?} in\n{log}");
        }
        assert!(!log.contains("pw"), "the password is never logged");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_view_names_your_champion_and_the_data() {
        let dir = logs_dir("view");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let v = r.view();
        assert_eq!((v.status, v.champion, v.data.as_str()), (Status::WaitingForLeague, None, "Patch 16.22"));
        r.swap_styles(styles(), "built in", &[]);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        env.session("InProgress", 2400, 77);
        env.level(3);
        r.tick(&mut env, t0);
        let v = r.view();
        assert_eq!(v.status, Status::InGame);
        assert_eq!(v.champion.as_deref(), Some("Annie"));
        assert_eq!(v.data, "Patch 16.22 · 1 play style");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_notes_that_start_with_a_word_of_ours_lose_their_capital() {
        let note = |n: Note| after_comma(&n);
        assert_eq!(note(Note::Reason { line: "AP augment, you're AD".into() }), "AP augment, you're AD");
        assert_eq!(note(Note::Feed { line: "Bees!!! feeds it: on-hit".into() }), "Bees!!! feeds it: on-hit");
        assert_eq!(note(Note::Unlocks { style: "Punch loop".into(), star: false }), "unlocks Punch loop");
        assert_eq!(
            note(Note::Builds { style: "Punch loop".into(), n: 2, full: 2, star: false }),
            "builds Punch loop (2 of 2)"
        );
        // A unique style's note keeps its star; the word after it loses its capital.
        assert_eq!(note(Note::Unlocks { style: "Kamikaze".into(), star: true }), "✦ unlocks Kamikaze");
        assert_eq!(
            note(Note::Builds { style: "Bloodlust medic".into(), n: 2, full: 3, star: true }),
            "✦ builds Bloodlust medic (2 of 3)"
        );
    }

    #[test]
    fn a_why_goes_under_the_cards_as_its_style_s_name_and_why_or_as_the_second_line_or_not_at_all() {
        let why = Why { id: "punch-loop".into(), name: "Punch loop".into(), why: "Punches refund.".into() };
        let with = |under: &[&str]| {
            let mut under: Vec<String> = under.iter().map(|l| l.to_string()).collect();
            with_why(&mut under, &why);
            under
        };
        assert_eq!(with(&[]), ["Punch loop", "Punches refund."]);
        assert_eq!(with(&["Waltz: Dance."]), ["Waltz: Dance.", "Punches refund."]);
        assert_eq!(with(&["Waltz: Dance.", "haste 85 / 135"]), ["Waltz: Dance.", "haste 85 / 135"]);
    }

    #[test]
    fn the_update_s_pack_swaps_in_on_its_own() {
        let dir = logs_dir("update-pack");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        r.swap_styles(styles(), "built in", &[]);
        let mut newer = pack();
        (newer.patch, newer.aramhex_seq) = ("16.23".into(), 19);
        r.take(FromUpdate::Pack(newer, Outcome::Updated));
        assert_eq!(r.view().data, "Patch 16.23 · 1 play style");
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Data: patch 16.23 (AramHex #19); refresh: Updated"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn augur_log_says_when_the_refresh_kept_the_old_spell_pairs() {
        let dir = logs_dir("kept-pairs");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        let why = "updated, but AramHex seq 25 has spell pairs for 80 listed champions, down from 170; keeping the old pairs";
        r.take(FromUpdate::Pack(pack(), Outcome::Failed(why.into())));
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("keeping the old pairs"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rest_of_the_update_swaps_the_play_styles_and_the_card_reasons() {
        let dir = logs_dir("update-rest");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        r.swap_styles(styles(), "built in", &[]);
        let mut newer = styles();
        newer.version = 4;
        // A newer list with one more style: the count follows it.
        let mut more = newer.styles[0].clone();
        more.id = "punch-loop-two".into();
        newer.styles.push(more);
        let refreshed = Refreshed { styles: newer, icons: None, outcome: Outcome::Updated, warnings: vec![] };
        let reasons = crate::built_in_reasons();
        let v = reasons.version;
        r.take(FromUpdate::Rest(Updated {
            styles: refreshed,
            reasons,
            reasons_outcome: Outcome::Updated,
            offline: false,
        }));
        assert_eq!(r.view().data, "Patch 16.22 · 2 play styles");
        assert_eq!(r.reasons.version, v);
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Play styles: v4 (2 styles); refresh: Updated"), "{log}");
        assert!(log.contains(&format!("Card reasons: v{v}; refresh: Updated")), "{log}");
        assert!(!log.contains("Data: patch"), "the pack came on its own: {log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn another_mode_is_not_followed() {
        let dir = logs_dir("aram");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.session("InProgress", 450, 5);
        env.level(3);
        for s in 0..5 {
            r.tick(&mut env, ms(t0, s * 2000));
        }
        assert!(!env.asked.iter().any(|a| a == LIVE_DATA), "{:?}", env.asked);
        assert_eq!(r.status(), Status::LeagueOpen);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mayhem_game_gets_its_own_log_and_a_pick_check_afterwards() {
        let dir = logs_dir("game");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        env.session("InProgress", 2400, 77);
        env.level(3);
        // A last look in an earlier game found no cards; this one starts without that.
        r.cards_gone = true;
        r.tick(&mut env, t0);
        assert_eq!(r.status(), Status::InGame);
        assert!(!r.cards_gone);
        env.session("EndOfGame", 2400, 77);
        r.tick(&mut env, ms(t0, 2000));
        assert_eq!(r.status(), Status::LeagueOpen);
        // The first try is 4 s after the end; the history isn't there yet.
        env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
        assert_eq!(r.tick(&mut env, ms(t0, 3000)), ms(t0, 4000));
        r.tick(&mut env, ms(t0, 6000));
        assert!(env.asked.iter().any(|a| a == "/lol-match-history/v1/games/77"));
        env.lcu.insert(
            "/lol-match-history/v1/games/77".into(),
            (
                200,
                r#"{"participantIdentities":[{"participantId":3,"player":{"puuid":"p-me"}}],
                    "participants":[{"participantId":3,"stats":{"playerAugment1":2,"playerAugment2":3}}]}"#
                    .into(),
            ),
        );
        r.tick(&mut env, ms(t0, 15_999));
        assert!(read_log(&dir, "game-").contains("Game over"), "the check waits for its 10 s");
        r.tick(&mut env, ms(t0, 16_000));
        let game = read_log(&dir, "game-");
        for line in [
            "Mayhem game started",
            "Champion: Annie",
            "Level 3",
            "Game over. Picks recorded: none",
            "Pick check, game 77: 0 of 0 picks match",
            "  Also in the history, not recorded: Sneakerhead, Symphony of War",
        ] {
            assert!(game.contains(line), "{line:?} in\n{game}");
        }
        assert!(read_log(&dir, "augur.log").contains("Pick check, game 77"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pick_check_lines_up_around_the_history_s_extras_and_names_its_six_slots() {
        let dir = logs_dir("pick-check-extras");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        // As in the Pentakill games: the event's holder first, an event pick before the pick it
        // followed, and a full history without the last pick. 3170 and up aren't in the pack.
        let recorded = [Pick::Known(1), Pick::Known(2), Pick::Known(3), Pick::Known(3170)];
        r.report_check(5, &recorded, &[3176, 2, 1, 3, 3177, 3178]);
        let log = read_log(&dir, "augur.log");
        let lines: Vec<&str> = log.lines().map(|l| &l[20..]).collect();
        assert_eq!(
            lines[lines.len() - 6..],
            [
                "Pick check, game 5: 3 of 4 picks match",
                "  1. Mystic Punch: match",
                "  2. Sneakerhead: match",
                "  3. Symphony of War: match",
                "  4. recorded augment 3170, not in the history, which keeps 6",
                "  Also in the history, not recorded: augment 3176, augment 3177, augment 3178",
            ],
            "{log}"
        );
        // Seven picks recorded, five in the history: the history keeps six.
        let seven = [1, 2, 3, 1, 2, 3, 4].map(Pick::Known);
        r.report_check(7, &seven, &[1, 2, 3, 1, 2]);
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("  6. recorded Symphony of War, not in the history, which keeps 6\n"), "{log}");
        assert!(log.contains("  7. recorded Blade Waltz, not in the history, which keeps 6\n"), "{log}");
        // A full history says nothing of its slots for a pick before the last one it has.
        r.report_check(
            8,
            &[Pick::Known(1), Pick::Unknown, Pick::Known(2), Pick::Known(3)],
            &[3176, 1, 2, 3, 3177, 3178],
        );
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Pick check, game 8: 3 of 4 picks match\n"), "{log}");
        assert!(log.contains("  2. recorded unknown, not in the history\n"), "{log}");
        // A history with room left says nothing of its slots.
        r.report_check(6, &[Pick::Known(1), Pick::Unknown], &[1]);
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Pick check, game 6: 1 of 2 picks match\n"), "{log}");
        assert!(log.contains("  2. recorded unknown, not in the history\n"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn gives_up_on_the_match_history_after_five_tries() {
        let dir = logs_dir("giveup");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, t0);
        env.session("EndOfGame", 2400, 77);
        // Tries at 4, 14, 34, 64 and 124 s after the end.
        let mut now = ms(t0, 2000);
        while now < ms(t0, 130_000) {
            now = r.tick(&mut env, now);
        }
        let tries = env.asked.iter().filter(|a| a.as_str() == "/lol-match-history/v1/games/77").count();
        assert_eq!(tries, 5);
        assert!(read_log(&dir, "game-").contains("The match history didn't have game 77; no pick check"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_when_league_is_in_fullscreen() {
        let dir = logs_dir("fullscreen");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, t0);
        assert_eq!(r.status(), Status::SetBorderless);
        assert!(read_log(&dir, "augur.log").contains("Status: Set League to Borderless"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn fullscreen_chosen_mid_game_hides_the_overlay_and_says_so() {
        let dir = logs_dir("fullscreen-mid-game");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        r.tick(&mut env, t0);
        assert!(r.overlay().combo.is_some());
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":0}}"#.into()));
        r.tick(&mut env, ms(t0, 8000));
        assert!(r.overlay().combo.is_some(), "read again 10 s after the start");
        r.tick(&mut env, ms(t0, 10_000));
        assert_eq!(r.status(), Status::SetBorderless);
        assert_eq!(r.overlay(), Overlay::default());
        assert_eq!(env.asked.iter().filter(|a| *a == GAME_SETTINGS).count(), 2);
        let game = read_log(&dir, "game-");
        let line = "League is in Fullscreen now. Set it to Borderless (Settings > Video > Window Mode) so Augur can read the cards";
        assert_eq!(game.matches(line).count(), 1, "{game}");
        r.tick(&mut env, ms(t0, 20_000));
        assert_eq!(read_log(&dir, "game-").matches(line).count(), 1, "said once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn three_cards() -> FakeOcr {
        FakeOcr(Some(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]))
    }

    #[test]
    fn the_fake_env_gives_the_client_window_it_was_given() {
        let mut env = FakeEnv::default();
        assert_eq!(env.client_window(), None);
        let win = ClientWindow {
            rect: Rect { x: 100, y: 50, w: 1280, h: 720 },
            work: Rect { x: 0, y: 0, w: 1920, h: 1040 },
            scale: 1.5,
            minimized: false,
            foreground: true,
        };
        env.client = Some(win);
        assert_eq!(env.client_window(), Some(win));
    }

    /// The spells the tests' champions get: Annie (1) and Zed (2) have three pairs, Kayle (5) only
    /// a pair with too few games for a win rate (0); any other champion has no spell data.
    pub fn spells_of(_pack: &DataPack, _styles: &StylePack, id: i64) -> Option<LobbySpells> {
        let pair = |spells: [i64; 2], names: [&str; 2], win_rate| SpellPair {
            spells,
            names: names.map(String::from),
            win_rate,
        };
        let (champion, rate) = match id {
            1 => ("Annie", 52.14),
            2 => ("Zed", 53.0),
            5 => {
                let pairs = vec![pair([4, 32], ["Flash", "Mark"], 0.0)];
                return Some(LobbySpells { champion: "Kayle".into(), pairs, current: None });
            }
            _ => return None,
        };
        Some(LobbySpells {
            champion: champion.into(),
            pairs: vec![
                pair([4, 32], ["Flash", "Mark"], rate),
                pair([4, 7], ["Flash", "Heal"], 51.0),
                pair([6, 32], ["Ghost", "Mark"], 49.5),
            ],
            current: None,
        })
    }

    pub const CLIENT_WINDOW: ClientWindow = ClientWindow {
        rect: Rect { x: 500, y: 100, w: 1280, h: 720 },
        work: Rect { x: 0, y: 0, w: 1920, h: 1040 },
        scale: 1.0,
        minimized: false,
        foreground: true,
    };

    /// A Runner with the play styles and the tests' spells, and a client in a champion select of
    /// `queue` with `champion` in your cell.
    fn in_champ_select<'a>(
        ocr: &'a FakeOcr,
        dir: &Path,
        t0: Instant,
        queue: i64,
        champion: i64,
    ) -> (Runner<'a>, FakeEnv) {
        let mut r = Runner::new(ocr, pack(), dir, t0).with_spells(spells_of);
        r.swap_styles(styles(), "built in", &[]);
        let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_WINDOW), ..FakeEnv::default() };
        env.session("ChampSelect", queue, 0);
        env.champion(champion);
        (r, env)
    }

    const FLASH: i64 = 4;
    const MARK: i64 = 32;
    const IGNITE: i64 = 14;

    /// In a Mayhem champion select holding Annie with `held`, the client answering a PATCH with
    /// `answer`; the spells read.
    fn clicking<'a>(
        ocr: &'a FakeOcr,
        dir: &Path,
        t0: Instant,
        held: [i64; 2],
        answer: (u16, &str),
    ) -> (Runner<'a>, FakeEnv) {
        let (mut r, mut env) = in_champ_select(ocr, dir, t0, 2400, 1);
        env.holding(1, held);
        env.patch.insert(riot::MY_SELECTION.into(), (answer.0, answer.1.into()));
        r.tick(&mut env, t0);
        assert!(r.lobby().is_some());
        (r, env)
    }

    fn set_of(r: &Runner) -> Option<([i64; 2], bool)> {
        r.lobby().and_then(|l| l.set)
    }

    #[test]
    fn every_spell_click_handled_moves_the_lobby_s_count_even_one_that_sends_nothing() {
        let dir = logs_dir("spells-answered");
        let ocr = three_cards();
        let t0 = Instant::now();
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [FLASH, MARK], (204, ""));
        let before = r.lobby().unwrap().answered;
        // Already held: nothing is sent, and the click is still handled.
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert_eq!(r.lobby().unwrap().answered, before + 1);
        // Not one of the pairs shown: ignored, and handled.
        r.click_spells(&mut env, [99, 98], ms(t0, 200));
        assert_eq!(r.lobby().unwrap().answered, before + 2);
        assert!(env.patches().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_lobby_says_which_pair_you_hold_and_republishes_when_it_changes() {
        let dir = logs_dir("lobby-current");
        let ocr = three_cards();
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        env.holding(1, [FLASH, MARK]);
        let shown = std::cell::RefCell::new(Vec::new());
        let mut last = Some(None);
        let mut publish = |l: &Option<Lobby>| shown.borrow_mut().push(l.clone());
        r.tick(&mut env, t0);
        publish_changed(&mut last, r.lobby(), &mut publish);
        assert_eq!(r.lobby().and_then(|l| l.spells.current), Some([FLASH, MARK]));
        // The same pair a second later: nothing new.
        r.tick(&mut env, ms(t0, 1_000));
        publish_changed(&mut last, r.lobby(), &mut publish);
        assert_eq!(shown.borrow().len(), 1);
        // You change a spell in the client: the next read has it, published once.
        env.holding(1, [FLASH, IGNITE]);
        r.tick(&mut env, ms(t0, 2_000));
        publish_changed(&mut last, r.lobby(), &mut publish);
        assert_eq!(r.lobby().and_then(|l| l.spells.current), Some([FLASH, IGNITE]));
        assert_eq!(shown.borrow().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_your_cell_the_lobby_holds_no_current_pair() {
        let dir = logs_dir("lobby-current-none");
        let ocr = three_cards();
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        // `champion(id)` writes a session whose cell has no spell ids.
        r.tick(&mut env, t0);
        assert!(r.lobby().is_some());
        assert_eq!(r.lobby().and_then(|l| l.spells.current), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_sent_without_a_click() {
        let (dir, ocr, t0) = (logs_dir("spells-no-click"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        for k in 1..60 {
            r.tick(&mut env, ms(t0, k * 500));
        }
        assert!(env.patches().is_empty());
        assert_eq!(set_of(&r), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_sets_the_pair_keeping_a_held_spell_on_its_key() {
        let (dir, ocr, t0) = (logs_dir("spells-click"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        env.asked.clear();
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert_eq!(
            env.asked,
            vec![
                riot::CHAMP_SELECT.to_string(),
                format!("PATCH {} {}", riot::MY_SELECTION, r#"{"spell1Id":32,"spell2Id":4}"#)
            ],
            "the session read again first, then Flash kept on F"
        );
        assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
        assert!(read_log(&dir, "augur").contains("Spells set: Mark (D) + Flash (F)"));
        // The mark shows for two seconds from the pass after the answer, which the loop runs at once.
        r.tick(&mut env, ms(t0, 100));
        let lobby = r.lobby();
        r.tick(&mut env, ms(t0, 1_000));
        assert_eq!(r.lobby(), lobby, "the same lobby: published once");
        r.tick(&mut env, ms(t0, 2_099));
        assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
        r.tick(&mut env, ms(t0, 2_100));
        assert_eq!(set_of(&r), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pair_held_already_sends_nothing_and_shows_set() {
        let (dir, ocr, t0) = (logs_dir("spells-held"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [MARK, FLASH], (204, ""));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert!(env.patches().is_empty());
        assert_eq!(set_of(&r), Some(([FLASH, MARK], true)));
        assert!(read_log(&dir, "augur").contains("Spells already set: Flash + Mark"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_refused_request_shows_couldn_t_set_and_logs_the_answer() {
        for (status, body) in [(400, r#"{"message":"Invalid spell"}"#), (500, "oops")] {
            let (dir, ocr, t0) =
                (logs_dir(&format!("spells-refused-{status}")), three_cards(), Instant::now());
            let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (status, body));
            r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
            assert_eq!(env.patches().len(), 1);
            assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
            let log = read_log(&dir, "augur");
            assert!(log.contains(&format!("Couldn't set the spells: {status} {body}")), "{log}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn no_request_without_your_champion_select_session() {
        let (dir, ocr, t0) = (logs_dir("spells-gone"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        // The session is gone between the last read and the click.
        env.lcu.insert(riot::CHAMP_SELECT.into(), (404, String::new()));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert!(env.patches().is_empty());
        assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
        assert!(read_log(&dir, "augur").contains("Couldn't set the spells: champion select didn't answer"));
        // In game: no lobby, and a late click sends nothing.
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, ms(t0, 3_000));
        assert!(r.lobby().is_none());
        env.asked.clear();
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 3_100));
        assert!(env.asked.is_empty(), "{:?}", env.asked);
        assert!(read_log(&dir, "augur").contains("Spell click ignored: not in champion select"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_mark_shows_two_seconds_from_the_pass_after_the_answer() {
        let (dir, ocr, t0) = (logs_dir("spells-answer-time"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        // A slow client: the next pass comes 1.5 s after the click.
        r.tick(&mut env, ms(t0, 1_600));
        r.tick(&mut env, ms(t0, 3_599));
        assert_eq!(set_of(&r), Some(([FLASH, MARK], true)), "still shown: its time counts from 1.6 s");
        r.tick(&mut env, ms(t0, 3_600));
        assert_eq!(set_of(&r), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reroll_takes_the_mark_away() {
        let (dir, ocr, t0) = (logs_dir("spells-reroll-mark"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (400, "no"));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
        // Zed has Flash + Mark too: the mark was for Annie's.
        env.holding(2, [IGNITE, FLASH]);
        r.tick(&mut env, ms(t0, 1_100));
        assert_eq!(champion_of(&r).as_deref(), Some("Zed"));
        assert_eq!(set_of(&r), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_client_s_answer_is_logged_on_one_line_and_cut_at_200_characters() {
        let (dir, ocr, t0) = (logs_dir("spells-answer-cut"), three_cards(), Instant::now());
        let long = format!("{{\"message\":\"bad\r\nrequest\tnow\"}}{}", "x".repeat(300));
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (400, ""));
        env.patch.insert(riot::MY_SELECTION.into(), (400, long));
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        let log = read_log(&dir, "augur");
        let line = log.lines().find(|l| l.contains("Couldn't set the spells: 400 ")).expect(&log);
        assert!(line.contains(r#"{"message":"bad  request now"}"#), "{line}");
        let answer = line.split("Couldn't set the spells: 400 ").nth(1).unwrap();
        assert_eq!(answer.chars().count(), 200, "{answer}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_request_that_fails_says_why() {
        let (dir, ocr, t0) = (logs_dir("spells-error"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        env.patch.clear();
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert_eq!(set_of(&r), Some(([FLASH, MARK], false)));
        let log = read_log(&dir, "augur");
        assert!(
            log.contains(
                "Couldn't set the spells: /lol-champ-select/v1/session/my-selection: connection refused"
            ),
            "{log}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_readme_says_what_a_spells_click_does() {
        let readme = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../README.md"))
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            readme.contains(
                "In champion select it can set your summoner spells when you click a suggestion (the client's \
                 own local API, the same one rune and spell import tools use). It never sends game input and \
                 never reads game memory."
            ),
            "README.md"
        );
    }

    #[test]
    fn a_click_for_a_champion_you_no_longer_hold_sends_nothing() {
        let (dir, ocr, t0) = (logs_dir("spells-swapped"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        // A bench swap to Zed just before the click, not read yet: the shown pairs are Annie's.
        env.holding(2, [IGNITE, FLASH]);
        r.click_spells(&mut env, [FLASH, MARK], ms(t0, 100));
        assert!(env.patches().is_empty());
        assert_eq!(set_of(&r), None);
        assert!(read_log(&dir, "augur").contains("Spell click ignored: your champion changed"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_on_a_pair_no_longer_shown_sends_nothing() {
        let (dir, ocr, t0) = (logs_dir("spells-stale"), three_cards(), Instant::now());
        let (mut r, mut env) = clicking(&ocr, &dir, t0, [IGNITE, FLASH], (204, ""));
        env.asked.clear();
        r.click_spells(&mut env, [IGNITE, MARK], ms(t0, 100));
        assert!(env.asked.is_empty(), "{:?}", env.asked);
        assert_eq!(set_of(&r), None);
        assert!(read_log(&dir, "augur").contains("Spell click ignored: not one of the pairs shown"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn champion_of(r: &Runner) -> Option<String> {
        r.lobby().map(|l| l.spells.champion)
    }

    #[test]
    fn the_spells_show_in_a_mayhem_champion_select_only() {
        let dir = logs_dir("lobby-mayhem");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        assert_eq!(r.lobby(), None, "nothing before the first pass");
        r.tick(&mut env, t0);
        let lobby = r.lobby().expect("spells in a Mayhem champion select");
        assert_eq!(lobby.spells, spells_of(&pack(), &styles(), 1).unwrap());
        assert_eq!(lobby.client, Some(CLIENT_WINDOW));
        // Another queue's champion select: no spells, and the session isn't asked for.
        for queue in [450, 420] {
            let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, queue, 1);
            for at in [0, 1000, 2000] {
                r.tick(&mut env, ms(t0, at));
            }
            assert_eq!(r.lobby(), None, "queue {queue}");
            assert!(!env.asked.iter().any(|a| a == riot::CHAMP_SELECT), "queue {queue}: {:?}", env.asked);
        }
        // The lobby before champion select: none either.
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        env.session("Lobby", 2400, 0);
        r.tick(&mut env, t0);
        assert_eq!(r.lobby(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_champion_is_read_about_once_a_second() {
        let dir = logs_dir("lobby-pace");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        assert_eq!(r.tick(&mut env, t0), ms(t0, 1000), "the next read is due in a second");
        let mut at = 0;
        while at < 4000 {
            at += 100;
            r.tick(&mut env, ms(t0, at));
        }
        let reads = env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count();
        assert_eq!(reads, 5, "at 0, 1, 2, 3 and 4 s");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reroll_changes_the_spells_within_a_second() {
        let dir = logs_dir("lobby-reroll");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        r.tick(&mut env, t0);
        assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
        env.champion(2);
        r.tick(&mut env, ms(t0, 500));
        assert_eq!(champion_of(&r).as_deref(), Some("Annie"), "not read again yet");
        r.tick(&mut env, ms(t0, 1000));
        assert_eq!(champion_of(&r).as_deref(), Some("Zed"));
        // A champion without spell data: nothing to show.
        env.champion(3);
        r.tick(&mut env, ms(t0, 2000));
        assert_eq!(r.lobby(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_champion_yet_shows_nothing() {
        let dir = logs_dir("lobby-no-champion");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 0);
        r.tick(&mut env, t0);
        assert_eq!(r.lobby(), None, "the client sends 0 before you have one");
        env.champion(1);
        r.tick(&mut env, ms(t0, 1000));
        assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
        // A session that doesn't read shows nothing.
        env.lcu.insert(riot::CHAMP_SELECT.into(), (404, r#"{"message":"No active delegate"}"#.into()));
        r.tick(&mut env, ms(t0, 2000));
        assert_eq!(r.lobby(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_champion_select_read_that_fails_keeps_the_spells_without_a_blink() {
        let dir = logs_dir("lobby-slow-read");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        let mut shown = Some(None);
        let published = std::cell::RefCell::new(Vec::new());
        let mut publish = |l: &Option<Lobby>| published.borrow_mut().push(l.clone());
        let mut tick = |r: &mut Runner, env: &mut FakeEnv, at| {
            r.tick(env, ms(t0, at));
            publish_changed(&mut shown, r.lobby(), &mut publish);
        };
        tick(&mut r, &mut env, 0);
        // A read that runs out its deadline, one the client refuses, and a server error.
        env.timed_out.push(riot::CHAMP_SELECT.into());
        tick(&mut r, &mut env, 1000);
        env.timed_out.clear();
        env.lcu.remove(riot::CHAMP_SELECT);
        tick(&mut r, &mut env, 2000);
        env.lcu.insert(riot::CHAMP_SELECT.into(), (500, "{}".into()));
        tick(&mut r, &mut env, 3000);
        assert_eq!(champion_of(&r).as_deref(), Some("Annie"), "kept through each failed read");
        env.champion(1);
        tick(&mut r, &mut env, 4000);
        assert_eq!(env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count(), 5);
        assert_eq!(published.borrow().len(), 1, "published once: no blink");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_spells_go_when_the_game_loads_on_a_dodge_and_with_the_client() {
        let dir = logs_dir("lobby-clears");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let leave = |env: &mut FakeEnv, how: &str| match how {
            "closed" => {
                (env.lock, env.client) = (None, None);
                env.lcu.clear();
            }
            "no session" => {
                env.lcu.insert(SESSION.into(), (404, r#"{"message":"No gameflow session"}"#.into()));
            }
            phase => env.session(phase, 2400, if phase == "InProgress" { 77 } else { 0 }),
        };
        for how in ["InProgress", "Lobby", "no session", "closed"] {
            let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
            r.tick(&mut env, t0);
            assert!(r.lobby().is_some(), "{how}");
            // On a phase change the champion-select session still answers: the phase decides.
            leave(&mut env, how);
            r.tick(&mut env, ms(t0, 2000));
            assert_eq!(r.lobby(), None, "{how}");
            r.tick(&mut env, ms(t0, 3000));
            assert_eq!(r.lobby(), None, "{how}: and stays gone");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_gameflow_read_keeps_the_spells() {
        let dir = logs_dir("lobby-failed-read");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        r.tick(&mut env, t0);
        env.timed_out.push(SESSION.into());
        r.tick(&mut env, ms(t0, 2000));
        assert_eq!(champion_of(&r).as_deref(), Some("Annie"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_equal_ticks_publish_the_lobby_once() {
        let dir = logs_dir("lobby-once");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        // Nothing is shown to start with.
        let mut shown = Some(None);
        let published = std::cell::RefCell::new(Vec::new());
        let mut publish = |l: &Option<Lobby>| published.borrow_mut().push(l.clone());
        for at in [0, 100, 200, 1000, 1100] {
            r.tick(&mut env, ms(t0, at));
            publish_changed(&mut shown, r.lobby(), &mut publish);
        }
        assert_eq!(published.borrow().len(), 1);
        assert_eq!(published.borrow()[0].as_ref().map(|l| l.spells.champion.as_str()), Some("Annie"));
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, ms(t0, 2000));
        publish_changed(&mut shown, r.lobby(), &mut publish);
        assert_eq!(published.borrow().len(), 2);
        assert_eq!(published.borrow()[1], None, "cleared when the game loads");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn augur_log_says_each_champion_s_spells_once_and_where_the_panel_goes_when_that_changes() {
        let dir = logs_dir("lobby-log");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        let mut at = 0;
        let mut run_to = |r: &mut Runner, env: &mut FakeEnv, until: u64| {
            while at < until {
                at += 100;
                r.tick(env, ms(t0, at));
            }
        };
        let count = |line: &str| read_log(&dir, "augur.log").matches(line).count();
        let annie = "Spells: Annie — Flash + Mark 52.1% / Flash + Heal 51.0% / Ghost + Mark 49.5%";
        let (left, right, main) = (
            "Spells panel: beside the client (left)",
            "Spells panel: beside the client (right)",
            "Spells panel: in a strip over the client's top right (no room around it)",
        );
        r.tick(&mut env, t0);
        run_to(&mut r, &mut env, 3000);
        assert_eq!((count(annie), count(left)), (1, 1), "{}", read_log(&dir, "augur.log"));
        // Near the monitor's left edge, then maximized, then back.
        let at_x = |x| Some(ClientWindow { rect: Rect { x, ..CLIENT_WINDOW.rect }, ..CLIENT_WINDOW });
        env.client = at_x(100);
        run_to(&mut r, &mut env, 3500);
        env.client = Some(ClientWindow { rect: CLIENT_WINDOW.work, ..CLIENT_WINDOW });
        run_to(&mut r, &mut env, 4000);
        env.client = at_x(500);
        run_to(&mut r, &mut env, 4500);
        assert_eq!((count(left), count(right), count(main)), (2, 1, 1));
        // Behind another window it's still beside the client, only hidden.
        env.client = Some(ClientWindow { foreground: false, ..CLIENT_WINDOW });
        run_to(&mut r, &mut env, 5000);
        assert_eq!(count("Spells panel: "), 4);
        // A reroll, then a session that misses a read: the new champion is said once.
        env.champion(2);
        run_to(&mut r, &mut env, 6000);
        let zed = "Spells: Zed — Flash + Mark 53.0% / Flash + Heal 51.0% / Ghost + Mark 49.5%";
        assert_eq!(count(zed), 1, "{}", read_log(&dir, "augur.log"));
        env.lcu.insert(riot::CHAMP_SELECT.into(), (404, "{}".into()));
        run_to(&mut r, &mut env, 7000);
        env.champion(2);
        run_to(&mut r, &mut env, 8000);
        assert_eq!((count(zed), count("Spells panel: ")), (1, 4));
        // The next champion select says both again.
        env.session("InProgress", 2400, 77);
        run_to(&mut r, &mut env, 10_000);
        env.session("ChampSelect", 2400, 0);
        env.champion(1);
        run_to(&mut r, &mut env, 12_000);
        assert_eq!((count(annie), count(left)), (2, 3), "{}", read_log(&dir, "augur.log"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pair_with_too_few_games_reads_few_games_in_the_log_like_on_the_panel() {
        let dir = logs_dir("lobby-log-few");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 5);
        r.tick(&mut env, t0);
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Spells: Kayle — Flash + Mark few games\n"), "{log}");
        assert!(!log.contains("0.0%"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn augur_log_says_why_the_spells_are_hidden_or_in_a_strip_and_the_client_window_once() {
        let dir = logs_dir("lobby-log-why");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        let log = || read_log(&dir, "augur.log");
        let count = |line: &str| log().matches(line).count();
        let client = "Client window 1280x720 at 500,100, work area 1920x1040 at 0,0, scale 100%";
        env.client = None;
        r.tick(&mut env, t0);
        assert_eq!(count("Spells panel: hidden (no client window)"), 1, "{}", log());
        assert_eq!(count("Client window "), 0, "no client window to say");
        // Windows parks a minimized window far off-screen: not worth saying.
        let parked = Rect { x: -32000, y: -32000, w: 160, h: 28 };
        env.client = Some(ClientWindow { rect: parked, minimized: true, ..CLIENT_WINDOW });
        r.tick(&mut env, ms(t0, 100));
        assert_eq!(count("Spells panel: hidden (client minimized)"), 1, "{}", log());
        assert_eq!(count("Client window "), 0);
        env.client = Some(CLIENT_WINDOW);
        r.tick(&mut env, ms(t0, 200));
        let maximized = ClientWindow { rect: CLIENT_WINDOW.work, scale: 1.5, ..CLIENT_WINDOW };
        env.client = Some(maximized);
        r.tick(&mut env, ms(t0, 300));
        assert_eq!(
            count("Spells panel: in a strip over the client's top right (no room around it)"),
            1,
            "{}",
            log()
        );
        assert_eq!(count(client), 1, "{}", log());
        assert_eq!(count("Client window "), 1, "once per champion select");
        // The client line comes before where the panel goes.
        let (said, left) = (log().find(client), log().find("Spells panel: beside the client (left)"));
        assert!(said.is_some() && said < left, "{}", log());
        // The next champion select says it again.
        env.session("Lobby", 2400, 0);
        r.tick(&mut env, ms(t0, 2000));
        env.session("ChampSelect", 2400, 0);
        r.tick(&mut env, ms(t0, 4000));
        let at_150 = "Client window 1920x1040 at 0,0, work area 1920x1040 at 0,0, scale 150%";
        assert_eq!(count(at_150), 1, "{}", log());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_real_mayhem_champion_select_shows_the_built_in_spells_docked_beside_the_client() {
        let dir = logs_dir("lobby-built-in");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        // The built-in data pack and play-style list, and the real spell ranking.
        let mut r = Runner::new(&ocr, DataPack::from_json(crate::STARTER).unwrap(), &dir, t0);
        r.swap_styles(crate::built_in_styles(), "built in", &[]);
        let mut env = FakeEnv { lock: Some(lock()), client: Some(CLIENT_WINDOW), ..FakeEnv::default() };
        env.session("ChampSelect", 2400, 0);
        env.champion(1);
        r.tick(&mut env, t0);
        let lobby = r.lobby().expect("Annie has spells in the built-in pack");
        assert_eq!(lobby.spells.champion, "Annie");
        assert!((1..=3).contains(&lobby.spells.pairs.len()), "{:?}", lobby.spells);
        for pair in &lobby.spells.pairs {
            assert!(pair.names.iter().all(|n| !n.is_empty()), "{pair:?}");
            assert!((30.0..70.0).contains(&pair.win_rate), "{pair:?}");
        }
        let client = lobby.client.expect("the client window");
        let at = spells_where(&client, lobby::panel_size(&lobby.spells), lobby::STRIP_HEIGHT);
        assert_eq!(at, augur_ui::shell::Where::Left);
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Spells: Annie — "), "{log}");
        assert!(log.contains("Spells panel: beside the client (left)"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_client_window_is_followed_at_every_tick_while_the_spells_show() {
        let dir = logs_dir("lobby-follows");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let (mut r, mut env) = in_champ_select(&ocr, &dir, t0, 2400, 1);
        r.tick(&mut env, t0);
        let moved = ClientWindow { rect: Rect { x: 640, y: 180, w: 1280, h: 720 }, ..CLIENT_WINDOW };
        env.client = Some(moved);
        r.tick(&mut env, ms(t0, 100));
        assert_eq!(r.lobby().and_then(|l| l.client), Some(moved));
        let behind = ClientWindow { foreground: false, ..moved };
        env.client = Some(behind);
        r.tick(&mut env, ms(t0, 200));
        assert_eq!(r.lobby().and_then(|l| l.client), Some(behind));
        env.client = None;
        r.tick(&mut env, ms(t0, 300));
        let lobby = r.lobby().expect("the spells stay without a client window");
        assert_eq!(lobby.client, None);
        assert_eq!(env.asked.iter().filter(|a| *a == riot::CHAMP_SELECT).count(), 1, "read once meanwhile");
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn in_mayhem_game(env: &mut FakeEnv) {
        env.lock = Some(lock());
        env.session("InProgress", 2400, 77);
        env.level(3);
        env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: true });
    }

    #[test]
    fn the_game_s_end_logs_the_reader_s_looks_by_its_pace() {
        let dir = logs_dir("reader-waits");
        // Nothing to read: no cards come up.
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // The loading screen: the game has started, but no level yet (no Live Client answer) for 4 s.
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.session("InProgress", 2400, 77);
        tick_until(&mut r, &mut env, t0, 0, 4_000);
        // Level 3 with no cards on screen: a pick owed, alive, for 10 s.
        overlay_game(&mut r, &mut env, false, false);
        tick_until(&mut r, &mut env, t0, 4_000, 14_000);
        // Dead for 30 s, then alive again for 20 s; then the game ends.
        env.build(3, true);
        tick_until(&mut r, &mut env, t0, 14_000, 44_000);
        env.build(3, false);
        tick_until(&mut r, &mut env, t0, 44_000, 64_000);
        env.session("EndOfGame", 2400, 77);
        tick_until(&mut r, &mut env, t0, 64_000, 66_000);
        let game = read_log(&dir, "game-");
        let lines: Vec<&str> =
            game.lines().filter_map(|l| l.find("Card reader").map(|at| &l[at..])).collect();
        assert_eq!(lines.len(), 2, "{game}");
        assert!(lines[0].starts_with("Card reader: "), "{}", lines[0]);
        assert!(lines[0].contains(" ms on average), the slowest "), "{}", lines[0]);
        // Dead counts from the first answer that says so (they come every 2 s alive) to the first
        // that doesn't (every half second dead). Nothing counts until the level comes, with the Live
        // Client's answer at 6 s: the loading screen's 4 s, then the wait for that answer.
        assert_eq!(
            lines[1],
            "Card reader in 1.0 min of game: a pick owed alive 63 looks in 0.5 min (120 a minute); dead \
             57 in 0.5 min (120 a minute); fast window 0 in 0.0 min; nothing owed 0 in 0.0 min; after the \
             4th pick 0 in 0.0 min; cards up 0 in 0.0 min",
            "{game}"
        );
        // The next game's lines hold only its own time: 8 s owed alive, from its start.
        let mut at = 66_000;
        for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        tick_until(&mut r, &mut env, t0, at, at + 6_000);
        env.session("EndOfGame", 2400, 78);
        tick_until(&mut r, &mut env, t0, at + 6_000, at + 8_000);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains(
                "Card reader in 0.1 min of game: a pick owed alive 16 looks in 0.1 min (120 a minute); \
                 dead 0 in 0.0 min; fast window 0 in 0.0 min; nothing owed 0 in 0.0 min; after the 4th \
                 pick 0 in 0.0 min; cards up 0 in 0.0 min"
            ),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tick as `tick_until` does; the times of the passes that captured the screen: the looks.
    fn looks_until(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, until: u64) -> Vec<u64> {
        let captures = |env: &FakeEnv| env.asked.iter().filter(|a| *a == "capture").count();
        let (mut at, mut looks) = (from, Vec::new());
        loop {
            let before = captures(env);
            let next = r.tick(env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
            if captures(env) > before {
                looks.push(at);
            }
            if at >= until {
                return looks;
            }
            at = next.clamp(at + 1, until);
        }
    }

    /// The gaps between `looks`, in ms.
    fn gaps(looks: &[u64]) -> Vec<u64> {
        looks.windows(2).map(|w| w[1] - w[0]).collect()
    }

    /// When the next Live Client read is due, in ms after `t0`.
    fn next_live(r: &Runner, t0: Instant) -> u64 {
        r.next_live.saturating_duration_since(t0).as_millis() as u64
    }

    #[test]
    fn after_a_pick_the_reader_looks_each_half_second_for_5_s_then_at_the_heartbeat() {
        for clicked in [true, false] {
            let dir = logs_dir(if clicked { "pace-picked" } else { "pace-picked-unknown" });
            let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
            let t0 = Instant::now();
            let mut r = Runner::new(&ocr, pack(), &dir, t0);
            let mut env = FakeEnv::default();
            r.swap_styles(styles(), "built in", &[]);
            // The only pick owed so far, known or not: the window opens all the same.
            let picked = if clicked {
                pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[])
            } else {
                // Two names read, and a click on the card whose name never was: an unknown pick.
                *ocr.0.borrow_mut() = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
                in_mayhem_game(&mut env);
                env.build(3, false);
                env.window = Some(Window { rect: CLIENT, foreground: true });
                env.screen = Some(capture_of(&screen_with_cards(true)).0);
                r.tick(&mut env, t0);
                env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
                r.tick(&mut env, ms(t0, 200));
                let at = close_cards(&mut r, &mut env, t0, 200);
                ocr.0.borrow_mut().clear();
                assert_eq!(r.tracker.picks(), &[Pick::Unknown]);
                let unknown = "Cards closed after a click on card 3, whose name was never read: unknown pick";
                assert!(read_log(&dir, "game-").contains(unknown));
                at
            };
            assert_eq!(r.tracker.picks().len(), picks_due(3));
            let looks = looks_until(&mut r, &mut env, t0, picked, picked + 12_000);
            let fast = (picked + 500..=picked + 5_000).step_by(500);
            let want: Vec<u64> =
                fast.chain([picked + 6_500, picked + 8_000, picked + 9_500, picked + 11_000]).collect();
            assert_eq!(looks, want, "clicked {clicked}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_pick_level_reached_alive_gets_a_look_in_the_pass_that_learns_it_then_one_each_half_second() {
        let dir = logs_dir("pace-level");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // Levels 4 to 6, out fighting: no pick level, so the heartbeat only.
        let mut at = picked + 6_000;
        tick_until(&mut r, &mut env, t0, picked, at);
        let mut seen = Vec::new();
        for level in 4..=6 {
            env.build(level, false);
            seen.extend(looks_until(&mut r, &mut env, t0, at, at + 6_000));
            at += 6_000;
        }
        assert!(gaps(&seen).iter().all(|g| *g == 1_500), "{seen:?}");
        // Level 7: the next read learns it, and that pass looks, off the heartbeat; then a look each
        // half second while the pick is owed, however long.
        env.build(7, false);
        let learned = next_live(&r, t0);
        let looks = looks_until(&mut r, &mut env, t0, at, at + 20_000);
        seen.extend(looks.iter().filter(|l| **l < learned));
        let last = *seen.last().unwrap();
        assert!(learned - last < 1_500, "the heartbeat's next look is at {}", last + 1_500);
        let after: Vec<u64> = looks.iter().filter(|l| **l >= learned).map(|l| l - learned).collect();
        assert_eq!(after.first(), Some(&0), "{looks:?}");
        assert!(after.len() > 30 && gaps(&after).iter().all(|g| *g == 500), "{after:?}");
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Level 7").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dead_the_reader_looks_each_half_second_owed_or_not_and_a_pick_level_gets_a_look_at_once() {
        let dir = logs_dir("pace-dead");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        let mut at = picked + 6_000;
        tick_until(&mut r, &mut env, t0, picked, at);
        // Dead at level 6, nothing owed: a screen nobody expected comes while the shop is open.
        env.build(6, true);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        at += 2_000;
        let mut seen = looks_until(&mut r, &mut env, t0, at, at + 6_000);
        assert!(seen.len() >= 12 && gaps(&seen).iter().all(|g| *g == 500), "{seen:?}");
        at += 6_000;
        // Level 7 while dead: the pass that learns it looks, off the half-second looks.
        env.build(7, true);
        let learned = next_live(&r, t0);
        let looks = looks_until(&mut r, &mut env, t0, at, at + 3_000);
        seen.extend(looks.iter().filter(|l| **l < learned));
        let last = *seen.last().unwrap();
        assert!(learned - last < 500, "the next half-second look is at {}", last + 500);
        assert!(looks.contains(&learned), "{learned} in {looks:?}");
        assert!(gaps(&looks).iter().all(|g| *g <= 500), "{looks:?}");
        // A surprise screen while dead: read at the next look, within half a second.
        let up = ocr_up(&mut r, &mut env, &ocr, t0, at + 3_000, three_cards().0.unwrap());
        assert!(up <= at + 3_500, "read at {up}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Put cards reading `lines` on the screen at `from` and tick until the reader has them up.
    /// Returns when.
    fn ocr_up(
        r: &mut Runner,
        env: &mut FakeEnv,
        ocr: &Script,
        t0: Instant,
        from: u64,
        lines: Vec<augur_core::matcher::Line>,
    ) -> u64 {
        *ocr.0.borrow_mut() = lines;
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let mut at = from;
        while !r.tracker.cards_up() {
            assert!(at < from + 5_000, "no cards up by {at}");
            at = (r.tick(env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64).max(at + 1);
        }
        at
    }

    #[test]
    fn a_screen_nobody_expected_well_before_a_pick_level_leaves_that_level_s_pick_owed() {
        let dir = logs_dir("pace-extend");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // A screen nobody expected at level 6, two of its names read, Blade Waltz picked: two picks
        // recorded, but only level 3's counts.
        env.build(6, false);
        tick_until(&mut r, &mut env, t0, first, first + 8_000);
        let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
        let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 8_000, lines);
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, at + 200));
        let second = close_cards(&mut r, &mut env, t0, at + 200);
        ocr.0.borrow_mut().clear();
        assert_eq!((r.tracker.picks().len(), r.regular_picks()), (2, 1));
        // Level 7 well after that pick (`FAST_WINDOW`): its pick is owed, so the pace stays fast past
        // the window until that pick.
        tick_until(&mut r, &mut env, t0, second, second + 5_500);
        env.build(7, false);
        let learned = next_live(&r, t0);
        assert!(learned > second + 5_500 && learned < second + 8_000, "{second} {learned}");
        let looks = looks_until(&mut r, &mut env, t0, second + 5_500, learned + 9_000);
        let late: Vec<u64> = looks.iter().copied().filter(|&l| l > learned + 5_000).collect();
        assert!(late.len() >= 6 && late.windows(2).all(|w| w[1] - w[0] == 500), "{looks:?}");
        assert_eq!(r.pace(7, ms(t0, learned + 9_000)), Some(Pace::Owed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pick_level_s_screen_picked_before_augur_reads_the_level_counts_for_it() {
        let dir = logs_dir("pace-stale-level");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // Level 7's screen picked while Augur still reads level 6: not due as it's recorded.
        env.build(6, false);
        tick_until(&mut r, &mut env, t0, first, first + 8_000);
        let lines = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.74)];
        let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 8_000, lines);
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, at + 200));
        let second = close_cards(&mut r, &mut env, t0, at + 200);
        ocr.0.borrow_mut().clear();
        assert_eq!(levels(&r), vec![true, false]);
        // Level 7 read within `FAST_WINDOW` of that pick: it counts for level 7 after all.
        env.build(7, false);
        let learned = next_live(&r, t0);
        assert!(learned < second + 5_000, "{second} {learned}");
        tick_until(&mut r, &mut env, t0, second, learned + 200);
        assert_eq!(levels(&r), vec![true, true]);
        assert_eq!(r.pace(7, ms(t0, learned + 6_000)), Some(Pace::Alive));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_event_s_screen_right_after_a_pick_never_counts_for_the_level_read_next() {
        let dir = logs_dir("pace-event-window");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        // Blade Waltz with HEAVY's id, and POWER: the event's cards.
        let mut pack = pack();
        pack.augments.iter_mut().find(|a| a.id == 4).unwrap().id = EVENT_CARDS[0];
        pack.augments.push(Augment {
            id: EVENT_CARDS[1],
            name: "POWER".into(),
            rarity: Rarity::Gold,
            tags: vec![],
        });
        let mut r = Runner::new(&ocr, pack, &dir, t0);
        let mut env = FakeEnv::default();
        let first = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // The event's screen 1 s after level 3's pick, HEAVY picked.
        let lines = vec![line("Blade Waltz", 0.26), line("POWER", 0.74)];
        let at = ocr_up(&mut r, &mut env, &ocr, t0, first + 1_000, lines);
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, at + 200));
        let second = close_cards(&mut r, &mut env, t0, at + 200);
        ocr.0.borrow_mut().clear();
        assert_eq!(r.tracker.known(), vec![3, EVENT_CARDS[0]]);
        // Level 7 read within `FAST_WINDOW` of it: HEAVY stays the event's, and level 7's pick is
        // owed.
        env.build(7, false);
        let learned = next_live(&r, t0);
        assert!(learned < second + 5_000, "{second} {learned}");
        tick_until(&mut r, &mut env, t0, second, learned + 200);
        assert_eq!(r.counts.iter().map(|c| matches!(c, Counts::Event)).collect::<Vec<_>>(), [false, true]);
        assert_eq!(levels(&r), vec![true, false]);
        assert_eq!(r.pace(7, ms(t0, learned + 6_000)), Some(Pace::Owed));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Whether each pick the tracker holds this game counts for a pick level.
    fn levels(r: &Runner) -> Vec<bool> {
        r.counts.iter().map(|c| *c == Counts::Level).collect()
    }

    /// Take the cards away and keep looking at the cards-up pace for a second, until they count as
    /// closed. Returns the time of the last look.
    fn close_cards(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from_ms: u64) -> u64 {
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        let mut at = from_ms;
        for _ in 0..5 {
            at += 200;
            r.tick(env, ms(t0, at));
        }
        at
    }

    /// A Mayhem game with the three cards up and read at `t0`.
    fn cards_up_at_t0<'a>(ocr: &'a Script, dir: &Path, t0: Instant) -> (Runner<'a>, FakeEnv) {
        let mut r = Runner::new(ocr, pack(), dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        assert!(r.tracker.cards_up());
        (r, env)
    }

    fn looks(env: &FakeEnv) -> usize {
        env.asked.iter().filter(|a| *a == "capture").count()
    }

    /// The cards gone with no click (the OCR cleared too, so the 30 s full read finds nothing).
    fn hide(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, from_ms: u64) -> u64 {
        ocr.0.borrow_mut().clear();
        close_cards(r, env, t0, from_ms)
    }

    /// The cards back on screen and readable.
    fn unhide(env: &mut FakeEnv, ocr: &Script) {
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
    }

    #[test]
    fn hidden_cards_say_so_and_keep_the_hook() {
        let dir = logs_dir("run-hidden");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let at = hide(&mut r, &mut env, &ocr, t0, 0);
        assert!(r.tracker.hidden() && env.listening, "hidden keeps the hook");
        assert_eq!(r.tracker.picks(), &[]);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains("Cards hidden with no card clicked (0 clicks elsewhere): not a pick"),
            "{game}"
        );
        assert!(!game.contains("unknown pick"), "{game}");
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, at, at + 300);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains("The same cards are back") && !game.contains("that close wasn't a pick"),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_cards_keep_the_cards_pace_for_twenty_seconds_and_the_hook_all_along() {
        let dir = logs_dir("run-hidden-watch");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let hidden = hide(&mut r, &mut env, &ocr, t0, 0);
        let before = looks(&env);
        tick_until(&mut r, &mut env, t0, hidden, hidden + 10_000);
        let n = looks(&env) - before;
        assert!((48..=51).contains(&n), "the cards pace: {n} looks in 10 s");
        tick_until(&mut r, &mut env, t0, hidden + 10_000, hidden + 20_400);
        let before = looks(&env);
        tick_until(&mut r, &mut env, t0, hidden + 20_400, hidden + 30_400);
        let n = looks(&env) - before;
        assert!((19..=21).contains(&n), "a pick owed: {n} looks in 10 s");
        assert!(env.listening, "the hook stays on through the hide");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_long_into_a_hide_counts_at_the_next_look() {
        // Picked late, when dead: the cards back after a long hide, clicked at once.
        // A pick is owed, so the looks come every 0.5 s and a click can't bring one sooner.
        let dir = logs_dir("run-hidden-click");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let hidden = hide(&mut r, &mut env, &ocr, t0, 0);
        // The last look at +30.0 s, the next due at +30.5 s; a click at +30.25 s.
        tick_until(&mut r, &mut env, t0, hidden, hidden + 30_250);
        unhide(&mut env, &ocr);
        env.clicks = vec![(960, 450)];
        let before = looks(&env);
        tick_until(&mut r, &mut env, t0, hidden + 30_250, hidden + 30_450);
        assert_eq!(looks(&env), before, "no look before the pace's");
        tick_until(&mut r, &mut env, t0, hidden + 30_450, hidden + 30_550);
        assert_eq!(looks(&env) - before, 1);
        assert!(read_log(&dir, "game-").contains("Clicked card 2"));
        ocr.0.borrow_mut().clear();
        close_cards(&mut r, &mut env, t0, hidden + 30_550);
        assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_click_as_the_cards_go_is_the_pick_after_twenty_seconds_and_their_return_undoes_it() {
        let dir = logs_dir("run-went");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        // A popup under the cursor: one look without the cards, then a click on card 2.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 200));
        env.clicks = vec![(960, 450)];
        let gone = close_cards(&mut r, &mut env, t0, 200);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains(
                "Cards hidden right after a click on card 2: that's the pick unless they come back"
            ),
            "{game}"
        );
        assert_eq!(r.tracker.picks(), &[]);
        // The watch ends with no Back: that click was the pick, for the notes; the hook stays on.
        tick_until(&mut r, &mut env, t0, gone, 21_500);
        assert!(
            read_log(&dir, "game-").contains("Picked Sneakerhead (clicked as the cards went out of view)")
        );
        assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
        assert!(r.tracker.hidden() && env.listening, "still hidden, the hook on");
        // Past the fast window, at the heartbeat: find a look, then click 100 ms after it, with the
        // cards back. The look comes half a second after the last (the floor), not at once.
        tick_until(&mut r, &mut env, t0, 21_500, 28_000);
        let (before, mut at) = (looks(&env), 28_000);
        while looks(&env) == before {
            at += 50;
            r.tick(&mut env, ms(t0, at));
        }
        unhide(&mut env, &ocr);
        env.clicks = vec![(592, 450)];
        let before = looks(&env);
        tick_until(&mut r, &mut env, t0, at + 100, at + 450);
        assert_eq!(looks(&env), before, "no look within half a second of the last");
        tick_until(&mut r, &mut env, t0, at + 450, at + 550);
        assert_eq!(looks(&env) - before, 1, "the click's look, at the floor");
        let game = read_log(&dir, "game-");
        assert!(
            game.contains("The same cards are back: that close wasn't a pick")
                && game.contains("Clicked card 1"),
            "{game}"
        );
        assert_eq!(r.tracker.picks(), &[]);
        ocr.0.borrow_mut().clear();
        close_cards(&mut r, &mut env, t0, at + 550);
        assert_eq!(r.tracker.picks(), &[Pick::Known(1)]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pentakill_screen_clicked_as_it_went_stays_the_event_s_at_the_settle_and_at_the_next_screen() {
        // The runner's pick count asks `closed()` which screen a pick came from as it lands.
        // Clicked as the cards went, the pick lands at the settle or at the next screen: each time
        // from the hidden screen, so the event's pick stays the event's and level 3's stays owed.
        let dir = logs_dir("run-went-event");
        let t0 = Instant::now();
        let mut event = pack();
        for (a, id) in event.augments.iter_mut().zip([EVENT_CARDS[1], EVENT_CARDS[2], EVENT_CARDS[0]]) {
            a.id = id;
        }
        for next_screen in [false, true] {
            let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
            let mut r = Runner::new(&ocr, event.clone(), &dir, t0);
            let mut env = FakeEnv::default();
            in_mayhem_game(&mut env);
            env.build(3, false);
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
            r.tick(&mut env, t0);
            // A look without the cards, a click on card 2 (THRASH's id) as they go, then the hide.
            ocr.0.borrow_mut().clear();
            env.screen = Some(capture_of(&screen_with_cards(false)).0);
            r.tick(&mut env, ms(t0, 200));
            env.clicks = vec![(960, 450)];
            let gone = close_cards(&mut r, &mut env, t0, 200);
            assert_eq!(r.tracker.picks(), &[], "next screen {next_screen}");
            if next_screen {
                // Within the watch: two cards changed, another screen.
                *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
                env.screen = Some(capture_of(&screen_with_cards(true)).0);
                tick_until(&mut r, &mut env, t0, gone, gone + 500);
                assert!(r.tracker.cards_up());
            } else {
                tick_until(&mut r, &mut env, t0, gone, 21_500);
                assert!(r.tracker.hidden(), "settled, still hidden");
            }
            assert_eq!(r.tracker.picks(), &[Pick::Known(EVENT_CARDS[2])], "next screen {next_screen}");
            let events: Vec<bool> = r.counts.iter().map(|c| matches!(c, Counts::Event)).collect();
            assert_eq!((events, r.regular_picks()), (vec![true], 0), "next screen {next_screen}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_capture_while_hidden_drops_the_click_held_for_the_next_look() {
        let dir = logs_dir("run-hidden-no-look");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let at = hide(&mut r, &mut env, &ocr, t0, 0);
        env.clicks = vec![(960, 450)];
        env.screen = None; // the capture fails
        tick_until(&mut r, &mut env, t0, at, at + 250);
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, at + 250, at + 700);
        let game = read_log(&dir, "game-");
        assert!(game.contains("The same cards are back") && !game.contains("Clicked card 2"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_cards_that_never_come_back_are_an_unknown_pick_at_the_game_s_end() {
        let dir = logs_dir("run-hidden-gone");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let at = hide(&mut r, &mut env, &ocr, t0, 0);
        assert_eq!(r.tracker.picks(), &[], "no pick until the game's end");
        env.hook_events = 1234;
        env.hook_late = 16;
        env.session("EndOfGame", 2400, 77);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        let game = read_log(&dir, "game-");
        let unknown = game
            .find("Cards closed without a click on a card (0 clicks elsewhere): unknown pick")
            .expect(&game);
        assert!(unknown < game.find("Game over").expect(&game), "{game}");
        assert!(game.contains("Picks recorded: unknown"), "{game}");
        assert!(game.contains("Cards hidden: 1 time, "), "{game}");
        assert!(
            game.contains("Mouse hook: 1234 mouse events, the slowest reached Augur 16 ms after it happened"),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_reader_lines_read_as_planned() {
        let dir = logs_dir("run-reader-lines");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        // A pixel "no", then a click outside every frame as the cards come back: the next look
        // reads them and applies the held click.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        tick_until(&mut r, &mut env, t0, 0, 400);
        env.clicks = vec![(10, 10)];
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, 400, 1_000);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains(
                "Click outside the cards at x 0.005, y 0.009 of the game window, made while they were out of view"
            ),
            "{game}"
        );
        // The same, with a click on card 2: the cards stay, so it wasn't the pick.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        tick_until(&mut r, &mut env, t0, 1_000, 1_600);
        env.clicks = vec![(960, 450)];
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, 1_600, 5_000);
        let game = read_log(&dir, "game-");
        assert!(game.contains("Clicked card 2"), "{game}");
        assert!(game.contains("The cards stayed after the click on card 2: it wasn't the pick"), "{game}");
        // The game ends with the hook having seen nothing.
        env.session("EndOfGame", 2400, 77);
        tick_until(&mut r, &mut env, t0, 5_000, 7_000);
        let game = read_log(&dir, "game-");
        assert!(game.contains("Mouse hook: no mouse events this game"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_without_a_hide_says_so() {
        let dir = logs_dir("run-hidden-never");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        env.session("EndOfGame", 2400, 77);
        tick_until(&mut r, &mut env, t0, 0, 2_000);
        assert!(read_log(&dir, "game-").contains("Cards hidden: never"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_cards_followed_by_other_cards_are_an_unknown_pick_before_the_new_cards() {
        let dir = logs_dir("run-hidden-next");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        let at = hide(&mut r, &mut env, &ocr, t0, 0);
        // `pack()` holds only names 1–4: another screen is those names in other slots.
        *ocr.0.borrow_mut() =
            vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5), line("Sneakerhead", 0.74)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 400);
        let game = read_log(&dir, "game-");
        assert!(game.find("unknown pick").expect(&game) < game.rfind("Cards: ").unwrap(), "{game}");
        assert_eq!(r.tracker.picks(), &[Pick::Unknown]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clicks_outside_the_cards_say_where_they_landed_five_times_a_screen() {
        let dir = logs_dir("run-outside");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        // Under the right card's frame (y 227–691 at 1080p): 1301/1920, 712/1080; then five more.
        env.clicks = vec![(1301, 712), (10, 10), (20, 10), (30, 10), (40, 10), (50, 10), (60, 10)];
        tick_until(&mut r, &mut env, t0, 0, 300);
        let game = read_log(&dir, "game-");
        assert!(game.contains("Click outside the cards at x 0.678, y 0.659 of the game window"), "{game}");
        assert_eq!(game.matches("Click outside the cards").count(), 5, "{game}");
        env.clicks = vec![(960, 450)];
        tick_until(&mut r, &mut env, t0, 300, 500);
        ocr.0.borrow_mut().clear();
        close_cards(&mut r, &mut env, t0, 500);
        let game = read_log(&dir, "game-");
        let more = game.find("…and 2 more clicks outside the cards").expect(&game);
        assert!(more < game.find("Picked Sneakerhead").expect(&game), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_card_read_late_is_logged_once() {
        // Smolder's 23:10:35 screen: one card unread at first.
        let dir = logs_dir("run-read-late");
        let ocr = Script(std::cell::RefCell::new(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)]));
        let t0 = Instant::now();
        let (mut r, mut env) = cards_up_at_t0(&ocr, &dir, t0);
        assert!(read_log(&dir, "game-").contains("| (unread)"));
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        tick_until(&mut r, &mut env, t0, 0, 12_000);
        assert_eq!(read_log(&dir, "game-").matches("Card 3 read: Symphony of War").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_the_cards_tracks_a_click_and_records_the_pick() {
        let dir = logs_dir("pick");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut rated = pack();
        rated.rates = [(1, vec![5420, 4980, 0, 5130])].into_iter().collect();
        let mut r = Runner::new(&ocr, rated, &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        let (cards, _, _) = capture_of(&screen_with_cards(true));
        let (empty, _, _) = capture_of(&screen_with_cards(false));
        env.screen = Some(cards);
        // Level 3: a pick is due, so the reader looks right away; the cards are up, so it looks
        // again in a fifth of a second.
        assert_eq!(r.tick(&mut env, t0), ms(t0, 200));
        assert_eq!(r.status(), Status::ReadingCards);
        assert!(env.listening);
        env.clicks = vec![(960, 450), (960, 760)];
        r.tick(&mut env, ms(t0, 200));
        env.screen = Some(empty);
        for at in [400, 600, 800, 1000] {
            r.tick(&mut env, ms(t0, at));
            assert!(env.listening, "under a second without cards can be a flicker or a reroll's flip");
        }
        r.tick(&mut env, ms(t0, 1200));
        assert!(!env.listening);
        assert_eq!(r.status(), Status::InGame);
        let game = read_log(&dir, "game-");
        for line in [
            "Cards: S 54.2% Mystic Punch | B 49.8% Sneakerhead | few games Symphony of War",
            "Clicked card 2",
            "Picked Sneakerhead",
        ] {
            assert!(game.contains(line), "{line:?} in\n{game}");
        }
        assert_eq!(game.matches("Clicked card").count(), 1, "the reroll button is outside the frames");
        // Picked: the fast window, a look every half second; after it, the heartbeat.
        assert_eq!(r.tick(&mut env, ms(t0, 2000)), ms(t0, 2500));
        env.session("EndOfGame", 2400, 77);
        r.tick(&mut env, ms(t0, 4000));
        let game = read_log(&dir, "game-");
        assert!(game.contains("Card reader: 8 looks ("), "{game}");
        assert!(game.contains("), 1 of them read text ("), "{game}");
        assert!(
            game.contains(
                "Card reader in 0.1 min of game: a pick owed alive 1 look in 0.0 min; dead 0 in 0.0 min; \
                 fast window 1 in 0.0 min (21 a minute); nothing owed 0 in 0.0 min; after the 4th pick 0 in \
                 0.0 min; cards up 6 in 0.0 min (300 a minute)"
            ),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// OCR whose answer the test can change.
    struct Script(std::cell::RefCell<Vec<augur_core::matcher::Line>>);

    impl Ocr for Script {
        fn recognize(&self, _bgra: &[u8], _w: u32, _h: u32) -> Option<Vec<augur_core::matcher::Line>> {
            Some(self.0.borrow().clone())
        }
        fn max_side(&self) -> u32 {
            2600
        }
    }

    #[test]
    fn a_reroll_clears_the_click_and_a_close_without_a_choice_is_unknown() {
        let dir = logs_dir("reroll");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(960, 450)];
        r.tick(&mut env, ms(t0, 500));
        // The middle card rerolls. The band memo trusts a read for 10 s, then reads again.
        *ocr.0.borrow_mut() =
            vec![line("Mystic Punch", 0.26), line("Blade Waltz", 0.5), line("Symphony of War", 0.74)];
        r.tick(&mut env, ms(t0, 11_000));
        // Hidden with no card chosen, then another screen: the hidden one was an unknown pick.
        let at = hide(&mut r, &mut env, &ocr, t0, 11_000);
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 500);
        let game = read_log(&dir, "game-");
        for line in [
            "Clicked card 2",
            "Reroll, card 2: Sneakerhead -> Blade Waltz. Cards: S Mystic Punch | A Blade Waltz | few games Symphony of War",
            "Card 2 changed after the click: it was a reroll",
            "Cards closed without a click on a card (1 click elsewhere): unknown pick",
        ] {
            assert!(game.contains(line), "{line:?} in\n{game}");
        }
        assert_eq!(r.tracker.picks(), &[Pick::Unknown]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn play_styles_add_notes_the_lines_under_the_cards_and_what_to_buy_while_dead() {
        let dir = logs_dir("styles");
        let ocr = Script(std::cell::RefCell::new(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(styles(), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(500, 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        // Level 7: new cards (only Sneakerhead was on the last screen, so it's a new one), and
        // Mystic Punch has started the loop.
        *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
        env.build(7, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let level7 = 2000.max(at + 200);
        for step in 0..3 {
            r.tick(&mut env, ms(t0, level7 + step * 200));
        }
        env.build(7, true);
        r.tick(&mut env, ms(t0, level7 + 2000));
        r.tick(&mut env, ms(t0, level7 + 4000)); // still dead: said once
        let game = read_log(&dir, "game-");
        for line in [
            "Live stats: abilityHaste, critChance",
            "Cards: S Mystic Punch, unlocks Punch loop | B Sneakerhead | few games Symphony of War",
            "Picked Mystic Punch",
            "Cards: B Sneakerhead, +60 haste → 145 / 135 | A Blade Waltz | (unread)",
            "Under the cards: Punch loop: Weave autos between spells. / haste 85 / 135 · Q 2.2 s, W 7.6 s",
            "Dead: Punch loop · haste 85 / 135; buy Malignance",
        ] {
            assert!(game.contains(line), "{line:?} in\n{game}");
        }
        assert_eq!(game.matches("Live stats:").count(), 1);
        assert_eq!(game.matches("Dead:").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_card_reasons_add_why_a_card_stands_out_on_your_champion() {
        let dir = logs_dir("reasons");
        let ocr = FakeOcr(Some(vec![
            line("Eureka", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]));
        let t0 = Instant::now();
        // Eureka, at S for Annie, has a line in the built-in reasons.
        let mut eureka = pack();
        eureka.augments.push(Augment { id: 1030, name: "Eureka".into(), rarity: Rarity::Gold, tags: vec![] });
        eureka.tiers.insert(1, "SB?AS".into());
        let reasons = crate::built_in_reasons();
        let why = reasons.strong(1, 1030).expect("a line for Eureka on Annie").to_string();
        let mut r = Runner::new(&ocr, eureka, &dir, t0);
        r.swap_styles(styles(), "built in", &[]);
        r.swap_reasons(reasons, "built in");
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        let game = read_log(&dir, "game-");
        let line = format!("Cards: S Eureka, {why} | B Sneakerhead | few games Symphony of War");
        assert!(game.contains(&line), "{line:?} in\n{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn live_stats_wait_for_an_answer_that_has_them() {
        let dir = logs_dir("stats-wait");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        r.tick(&mut env, t0);
        r.tick(&mut env, ms(t0, 2000));
        env.build(3, false);
        r.tick(&mut env, ms(t0, 4000));
        r.tick(&mut env, ms(t0, 6000));
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Live stats: none yet").count(), 1, "{game}");
        assert_eq!(game.matches("Live stats: abilityHaste, critChance").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_build_older_than_ten_seconds_shows_no_numbers() {
        let dir = logs_dir("stale");
        let ocr = Script(std::cell::RefCell::new(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(styles(), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(500, 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        // The game stops answering; new cards come up well over ten seconds after the last answer.
        env.live = Some((500, String::new()));
        *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let later = at + 20_000;
        for step in 0..3 {
            r.tick(&mut env, ms(t0, later + step * 200));
        }
        let game = read_log(&dir, "game-");
        assert!(game.contains("Cards: B Sneakerhead, builds Punch loop (2 of 2) | A Blade Waltz"), "{game}");
        assert!(!game.contains("+60 haste → 145"), "{game}");
        for l in game.lines().filter(|l| l.contains("Under the cards:")) {
            assert!(!l.contains("haste"), "{l}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_card_images_are_removed_at_startup_and_when_a_game_ends() {
        let dir = logs_dir("clear-bands");
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["band-001.png", "band-002.png"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        assert!(!dir.join("band-001.png").exists(), "leftovers from an earlier run go at startup");
        assert!(read_log(&dir, "augur.log").contains("Removed 2 saved card images"));
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        r.tick(&mut env, t0);
        std::fs::write(dir.join("band-003.png"), "x").unwrap();
        env.session("EndOfGame", 2400, 77);
        r.tick(&mut env, ms(t0, 2000));
        assert!(!dir.join("band-003.png").exists(), "this game's images go when it ends");
        let game = read_log(&dir, "game-");
        assert!(game.contains("Removed 1 saved card image"), "{game}");
        assert!(!game.contains("Removed 1 saved card images"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn four_cards_are_shown_and_their_fourth_frame_takes_a_click() {
        let dir = logs_dir("four");
        let ocr = FakeOcr(Some(vec![
            line("Mystic Punch", 0.141),
            line("Sneakerhead", 0.38),
            line("Symphony of War", 0.62),
            line("Blade Waltz", 0.859),
        ]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(1512, 450)];
        r.tick(&mut env, ms(t0, 500));
        close_cards(&mut r, &mut env, t0, 500);
        let game = read_log(&dir, "game-");
        for line in [
            "Cards: S Mystic Punch | B Sneakerhead | few games Symphony of War | A Blade Waltz",
            "Clicked card 4",
            "Picked Blade Waltz",
        ] {
            assert!(game.contains(line), "{line:?} in\n{game}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nothing_is_captured_before_the_level_is_known_or_while_league_is_behind() {
        let dir = logs_dir("idle");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.live = None;
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        assert!(!env.asked.iter().any(|a| a == "capture"), "the game hasn't answered: no level");
        env.level(3);
        env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: false });
        r.tick(&mut env, ms(t0, 2000));
        assert!(!env.asked.iter().any(|a| a == "capture"), "League is in the background");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clicks_made_while_league_is_behind_are_dropped() {
        let dir = logs_dir("background");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        let front = env.window;
        env.window = front.map(|w| Window { foreground: false, ..w });
        env.clicks = vec![(960, 450)];
        r.tick(&mut env, ms(t0, 500));
        env.window = front;
        close_cards(&mut r, &mut env, t0, 500);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains("Cards hidden with no card clicked (0 clicks elsewhere): not a pick"),
            "{game}"
        );
        assert!(!game.contains("Clicked card"), "{game}");
        assert_eq!(r.tracker.picks(), &[]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_once_per_game_that_the_mouse_hook_was_refused() {
        let dir = logs_dir("hook");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { refuse_hook: true, ..FakeEnv::default() };
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        let at = close_cards(&mut r, &mut env, t0, 0);
        assert!(!r.tracker.cards_up(), "the cards hidden");
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        // Hidden cards keep the cards-up pace for a while.
        r.tick(&mut env, ms(t0, at + 500));
        assert!(r.tracker.cards_up(), "the same cards back");
        let game = read_log(&dir, "game-");
        let line = "The mouse hook was refused, so picks will be unknown";
        assert_eq!(game.matches(line).count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lines_from_the_window_thread_go_to_augur_log_once() {
        let dir = logs_dir("window-lines");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send("The overlay window couldn't be created".to_string()).unwrap();
        tx.send("The overlay couldn't be placed over League".to_string()).unwrap();
        r.say_sent(&rx);
        r.say_sent(&rx);
        // The window closed first: nothing more, and no fuss.
        drop(tx);
        r.say_sent(&rx);
        let log = read_log(&dir, "augur.log");
        assert_eq!(log.matches("The overlay window couldn't be created").count(), 1, "{log}");
        assert_eq!(log.matches("The overlay couldn't be placed over League").count(), 1, "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn where_startup_data_came_from_reads_plainly() {
        assert_eq!(loaded_from(true, None), "cached");
        assert_eq!(loaded_from(false, None), "built in");
        let why = "cached styles.json refused: styles: schema 2".to_string();
        assert_eq!(loaded_from(false, Some(why)), "built in (cached styles.json refused: styles: schema 2)");
    }

    #[test]
    fn augur_log_says_where_each_piece_of_startup_data_came_from() {
        let dir = logs_dir("loaded");
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        let loaded = Loaded {
            pack: "cached".into(),
            styles: "built in (cached styles.json refused: styles: schema 2)".into(),
            reasons: "built in".into(),
            icons: "built in (cached icons.bin is v7, the list is v6)".into(),
        };
        r.say_loaded(&loaded, 6);
        r.swap_styles(styles(), &loaded.styles, &[]);
        r.swap_reasons(Reasons::default(), &loaded.reasons);
        let log = read_log(&dir, "augur.log");
        let p = pack();
        assert!(
            log.contains(&format!("Data: patch {} (AramHex #{}); cached", p.patch, p.aramhex_seq)),
            "{log}"
        );
        assert!(log.contains("Item icons: v6; built in (cached icons.bin is v7, the list is v6)"), "{log}");
        assert!(log.contains("styles); built in (cached styles.json refused: styles: schema 2)"), "{log}");
        assert!(log.contains("Card reasons: v0; built in"), "{log}");
        assert!(!log.contains("built in or cached"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// League's client area away from the screen's corner, so client-area and screen pixels differ.
    const CLIENT: Rect = Rect { x: 100, y: 50, w: 1920, h: 1080 };

    /// In a Mayhem game at level 3 with the play styles, League in front at `CLIENT`, and the cards
    /// on screen (or not).
    fn overlay_game(r: &mut Runner, env: &mut FakeEnv, cards: bool, dead: bool) {
        r.swap_styles(styles(), "built in", &[]);
        in_mayhem_game(env);
        env.build(3, dead);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(cards)).0);
    }

    #[test]
    fn the_overlay_marks_each_card_on_its_client_area_frame_with_the_logged_note() {
        let dir = logs_dir("overlay-cards");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        r.tick(&mut env, t0);
        let game = read_log(&dir, "game-");
        let logged = "Cards: S Mystic Punch, unlocks Punch loop | B Sneakerhead | few games Symphony of War";
        assert!(game.contains(logged), "{game}");
        let o = r.overlay();
        assert_eq!(o.client, CLIENT);
        let frames: Vec<i32> = o.cards.iter().map(|c| c.frame.x).collect();
        assert_eq!(frames, vec![443, 811, 1179], "from the client area's corner, not the screen's");
        let grades: Vec<Grade> = o.cards.iter().map(|c| c.grade).collect();
        assert_eq!(grades, vec![Grade::Letter('S'), Grade::Letter('B'), Grade::FewGames]);
        let notes: Vec<Option<&str>> = o.cards.iter().map(|c| c.note.as_deref()).collect();
        assert_eq!(notes, vec![Some("Unlocks Punch loop"), None, None]);
        assert!(o.combo.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_overlay_is_empty_with_league_behind_in_fullscreen_or_without_a_window() {
        let dir = logs_dir("overlay-empty");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        r.tick(&mut env, t0);
        assert_eq!(r.overlay().cards.len(), 3);
        env.window = Some(Window { rect: CLIENT, foreground: false });
        r.tick(&mut env, ms(t0, 200));
        assert!(r.tracker.cards_up(), "the cards are still up behind");
        assert_eq!(r.overlay(), Overlay::default(), "League behind");
        env.window = None;
        r.tick(&mut env, ms(t0, 400));
        assert_eq!(r.overlay(), Overlay::default(), "no game window");
        env.window = Some(Window { rect: CLIENT, foreground: true });
        r.tick(&mut env, ms(t0, 600));
        assert_eq!(r.overlay().cards.len(), 3, "back in front");
        r.fullscreen = true;
        assert_eq!(r.overlay(), Overlay::default(), "Fullscreen");
        // Alive with no cards: nothing to draw, and no rect either, so a moving League publishes nothing.
        let mut calm = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut calm, &mut env, false, false);
        calm.tick(&mut env, t0);
        assert_eq!(calm.overlay(), Overlay::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_marks_go_with_the_first_look_without_cards_and_stay_through_an_unread_one() {
        let dir = logs_dir("overlay-marks-go");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        r.tick(&mut env, t0);
        assert_eq!(r.overlay().cards.len(), 3);
        r.tick(&mut env, ms(t0, 200));
        assert_eq!(r.overlay().cards.len(), 3, "a look the band memo answers keeps them");
        // A hover over the titles: the cards are up but unread. The memo trusts a read for 10 s.
        // Two unread reads of the same band, 2 s apart: the second says so.
        ocr.0.borrow_mut().clear();
        r.tick(&mut env, ms(t0, 11_000));
        assert_eq!(r.overlay().cards.len(), 3, "an unread look keeps them");
        r.tick(&mut env, ms(t0, 13_000));
        assert!(read_log(&dir, "game-").contains("Cards up but unread"));
        assert_eq!(r.overlay().cards.len(), 3, "a second unread look keeps them too");
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 13_200));
        assert!(r.tracker.cards_up(), "the pick waits out a flicker");
        assert!(r.overlay().cards.is_empty(), "the marks go with the cards");
        // The cards were only flickering: back at the next look.
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, ms(t0, 13_400));
        assert_eq!(r.overlay().cards.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Reads the names painted on a capture: each colour of its list is that name wherever it
    /// shows, as one line around all of it. Real ink for the reader, unlike `FakeOcr`.
    struct PixelOcr(Vec<([u8; 3], &'static str)>);

    impl Ocr for PixelOcr {
        fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<augur_core::matcher::Line>> {
            let near = |a: u8, b: u8| a.abs_diff(b) <= 2;
            let lines = self.0.iter().filter_map(|(rgb, name)| {
                let (mut x0, mut y0, mut x1, mut y1, mut n) = (u32::MAX, u32::MAX, 0, 0, 0u32);
                for (i, px) in bgra.chunks_exact(4).enumerate() {
                    if near(px[2], rgb[0]) && near(px[1], rgb[1]) && near(px[0], rgb[2]) {
                        let (x, y) = (i as u32 % w, i as u32 / w);
                        (x0, y0, x1, y1, n) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y), n + 1);
                    }
                }
                (n >= 20).then(|| augur_core::matcher::Line {
                    text: name.to_string(),
                    x: (x0 + x1) as f32 / 2.0 / w as f32,
                    y: (y0 + y1) as f32 / 2.0 / h as f32,
                    h: (y1 + 1 - y0) as f32 / h as f32,
                })
            });
            Some(lines.collect())
        }
        fn max_side(&self) -> u32 {
            2600
        }
    }

    const MP: [u8; 3] = [250, 0, 250];
    const SH: [u8; 3] = [0, 250, 250];
    const SW: [u8; 3] = [250, 250, 0];
    const BW: [u8; 3] = [250, 0, 0];
    /// The overlay's own notes, naming augments: other colours, the same names.
    const NOTE_BW: [u8; 3] = [0, 0, 250];
    const NOTE_MP: [u8; 3] = [0, 250, 0];

    /// The capture of the 1920x1080 client: 1536x712, from (192, 129).
    const CAPTURE_AT: (i32, i32) = (192, 129);

    fn paint_at(bgra: &mut [u8], w: u32, r: Rect, rgb: [u8; 3]) {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                let i = ((y as u32 * w + x as u32) * 4) as usize;
                bgra[i..i + 4].copy_from_slice(&[rgb[2], rgb[1], rgb[0], 255]);
            }
        }
    }

    /// A title in a capture of the 1920x1080 client: a block mid-band at `x` (client pixels).
    fn title_at(x: i32) -> Rect {
        let (top, rows) = augur_core::geometry::band_rows(712);
        Rect { x: x - CAPTURE_AT.0 - 20, y: (top + rows / 2) as i32 - 7, w: 40, h: 14 }
    }

    /// Card `slot`'s title, at its center.
    fn title_block(layout: Layout, slot: usize) -> Rect {
        let f = card_frames(Rect { x: 0, y: 0, w: 1920, h: 1080 }, layout)[slot];
        title_at(f.x + f.w / 2)
    }

    /// A block inside card `slot`'s note, where the overlay writes it.
    fn note_block(layout: Layout, slot: usize) -> Rect {
        let frame = card_frames(Rect { x: 0, y: 0, w: 1920, h: 1080 }, layout)[slot];
        let note = augur_ui::place::card(frame, augur_ui::place::Scale::new(1080, 1.0)).note;
        Rect {
            x: note.min.x as i32 + 10 - CAPTURE_AT.0,
            y: note.min.y as i32 + 10 - CAPTURE_AT.1,
            w: 40,
            h: 14,
        }
    }

    /// The capture of a 1920x1080 screen with cards at `offsets` (card pitches from the middle),
    /// drawn as `screen_with_cards` draws its three.
    fn cards_at(offsets: &[f32]) -> Vec<u8> {
        cards_drawn(offsets, true)
    }

    /// The same, with a light rim round each card's body or without one: then only the body
    /// tells the pixel check the cards are up.
    fn cards_drawn(offsets: &[f32], rim: bool) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(1920, 1080, |x, y| {
            let n = ((x * 7 + y * 13) % 40) as u8;
            let mut px = [60 + n, 100 + n, 90 + n, 255];
            for k in offsets {
                let dx = (x as f32 - (960.0 + k * 368.0)).abs();
                if dx <= 160.0 && (193.0..=718.0).contains(&(y as f32)) {
                    px = if rim && dx >= 138.0 { [190, 190, 190, 255] } else { [1, 15, 16, 255] };
                }
            }
            image::Rgba(px)
        });
        capture_of(&img).0
    }

    /// A reroll's flip under the overlay's marks, with the overlay in captures (`in_captures`) or
    /// kept out: the game log, and the marks left after it.
    fn notes_under_a_flip(in_captures: bool) -> (String, usize) {
        let dir = logs_dir(&format!("ink-notes-{in_captures}"));
        let ocr = PixelOcr(vec![
            (MP, "Mystic Punch"),
            (SH, "Sneakerhead"),
            (SW, "Symphony of War"),
            (NOTE_BW, "Blade Waltz"),
            (NOTE_MP, "Mystic Punch"),
        ]);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.set_ink_in_captures(in_captures);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
        for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
            paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
        }
        env.screen = Some(cards);
        r.tick(&mut env, t0);
        assert_eq!(r.overlay().cards.len(), 3);
        // Two cards mid-flip, their titles not readable, and the overlay's notes on screen.
        let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
        paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
        paint_at(&mut flip, 1536, note_block(Layout::Three, 0), NOTE_BW);
        paint_at(&mut flip, 1536, note_block(Layout::Three, 2), NOTE_MP);
        env.screen = Some(flip);
        r.tick(&mut env, ms(t0, 200));
        let (log, marks) = (read_log(&dir, "game-"), r.overlay().cards.len());
        let _ = std::fs::remove_dir_all(&dir);
        (log, marks)
    }

    #[test]
    fn a_note_naming_augments_never_reads_as_a_card_while_the_overlay_shows_in_captures() {
        let (log, marks) = notes_under_a_flip(true);
        assert!(log.contains("Cards: S Mystic Punch"), "{log}");
        assert!(!log.contains("Blade Waltz"), "the notes are blanked: {log}");
        assert_eq!(marks, 0, "one card read with the marks up: the cards are gone, and the marks go");
        // Kept out of captures, the reader is as before: this screen's notes would read.
        let (log, _) = notes_under_a_flip(false);
        assert!(log.contains("Blade Waltz"), "{log}");
    }

    #[test]
    fn marks_drawn_while_kept_out_are_blanked_once_the_overlay_falls_into_captures() {
        // The marks go up and follow League to p1 while Windows keeps the overlay out of captures,
        // so nothing is blanked. Windows then drops the exclusion; League is back at p2 with a
        // flip, and the p1 marks still on screen: they're blanked at once, from the ink followed
        // while kept out.
        let dir = logs_dir("ink-kept-out-then-in");
        let ocr = PixelOcr(vec![
            (MP, "Mystic Punch"),
            (SH, "Sneakerhead"),
            (SW, "Symphony of War"),
            (NOTE_BW, "Blade Waltz"),
            (NOTE_MP, "Mystic Punch"),
        ]);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.set_ink_in_captures(false);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        let p2 = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let p1 = Rect { y: 90, ..p2 };
        env.window = Some(Window { rect: p2, foreground: true });
        let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
        for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
            paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
        }
        env.screen = Some(cards);
        r.tick(&mut env, t0);
        assert_eq!(r.overlay().cards.len(), 3);
        env.window = Some(Window { rect: p1, foreground: true });
        r.tick(&mut env, ms(t0, 100));
        assert_eq!(r.overlay().client, p1, "a pass without a look follows League");
        r.set_ink_in_captures(true);
        env.window = Some(Window { rect: p2, foreground: true });
        let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
        paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
        for (slot, rgb) in [(0, NOTE_BW), (2, NOTE_MP)] {
            let b = note_block(Layout::Three, slot);
            paint_at(&mut flip, 1536, Rect { y: b.y + 90, ..b }, rgb);
        }
        env.screen = Some(flip);
        r.tick(&mut env, ms(t0, 200));
        let game = read_log(&dir, "game-");
        assert!(!game.contains("Blade Waltz"), "the p1 notes are blanked: {game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marks_published_between_two_looks_are_blanked_at_the_next_one() {
        // The marks go up with League at p2. A pass without a look follows League to p1, and the
        // window draws them there; League is back at p2 for the next look, with the p1 marks still
        // on screen.
        let dir = logs_dir("ink-between");
        let ocr = PixelOcr(vec![
            (MP, "Mystic Punch"),
            (SH, "Sneakerhead"),
            (SW, "Symphony of War"),
            (NOTE_BW, "Blade Waltz"),
            (NOTE_MP, "Mystic Punch"),
        ]);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.set_ink_in_captures(true);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        let p2 = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let p1 = Rect { y: 90, ..p2 };
        env.window = Some(Window { rect: p2, foreground: true });
        let mut cards = cards_at(&[-1.0, 0.0, 1.0]);
        for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
            paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
        }
        env.screen = Some(cards);
        r.tick(&mut env, t0);
        assert_eq!(r.overlay().cards.len(), 3);
        env.window = Some(Window { rect: p1, foreground: true });
        r.tick(&mut env, ms(t0, 100));
        assert_eq!(r.overlay().client, p1, "a pass without a look follows League");
        env.window = Some(Window { rect: p2, foreground: true });
        // One title readable (a flip), and the notes the window still draws at p1.
        let mut flip = cards_at(&[-1.0, 0.0, 1.0]);
        paint_at(&mut flip, 1536, title_block(Layout::Three, 1), SH);
        for (slot, rgb) in [(0, NOTE_BW), (2, NOTE_MP)] {
            let b = note_block(Layout::Three, slot);
            paint_at(&mut flip, 1536, Rect { y: b.y + 90, ..b }, rgb);
        }
        env.screen = Some(flip);
        r.tick(&mut env, ms(t0, 200));
        let game = read_log(&dir, "game-");
        assert!(!game.contains("Blade Waltz"), "the p1 notes are blanked: {game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_unread_look_with_the_marks_up_doesn_t_close_the_cards() {
        // The marks go with a look that reads fewer than two cards, but their ink stays blanked
        // for a second: meanwhile the pixel check would read blanked card bodies, so the band
        // decides, as while the marks were up.
        let dir = logs_dir("ink-unread");
        let ocr = PixelOcr(vec![(MP, "Mystic Punch"), (SH, "Sneakerhead"), (SW, "Symphony of War")]);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.set_ink_in_captures(true);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        let mut cards = cards_drawn(&[-1.0, 0.0, 1.0], false);
        for (slot, rgb) in [MP, SH, SW].into_iter().enumerate() {
            paint_at(&mut cards, 1536, title_block(Layout::Three, slot), rgb);
        }
        env.screen = Some(cards.clone());
        r.tick(&mut env, t0);
        let mut hovered = cards_drawn(&[-1.0, 0.0, 1.0], false);
        paint_at(&mut hovered, 1536, title_block(Layout::Three, 1), SH);
        env.screen = Some(hovered);
        r.tick(&mut env, ms(t0, 200));
        assert!(r.overlay().cards.is_empty(), "fewer than two read: the marks go");
        env.screen = Some(cards);
        r.tick(&mut env, ms(t0, 400));
        assert_eq!(r.overlay().cards.len(), 3, "read again at the next look");
        for at in (600..=3000).step_by(200) {
            r.tick(&mut env, ms(t0, at));
            assert!(r.tracker.cards_up(), "still up at {at} ms");
        }
        let game = read_log(&dir, "game-");
        assert!(!game.contains("Cards closed"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_panel_while_dead_is_blanked_over_the_maestro_left_card_until_the_cards_come() {
        let dir = logs_dir("ink-maestro");
        let ocr = PixelOcr(vec![
            (MP, "Mystic Punch"),
            (SH, "Sneakerhead"),
            (SW, "Symphony of War"),
            (BW, "Blade Waltz"),
        ]);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.set_ink_in_captures(true);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        assert!(r.overlay().combo.as_ref().is_some_and(|c| c.expanded), "the tracker while dead");
        // A Maestro screen comes up while dead. Its left title sits where the tracker is drawn
        // (x 260 to 300; the tracker's shade reaches 293 at 70 %, 404 before), so it can't be read
        // through it.
        let mut four = cards_at(&[-1.5, -0.5, 0.5, 1.5]);
        paint_at(&mut four, 1536, title_at(280), MP);
        for (slot, rgb) in [(1, SH), (2, SW), (3, BW)] {
            paint_at(&mut four, 1536, title_block(Layout::Four, slot), rgb);
        }
        env.screen = Some(four);
        r.tick(&mut env, ms(t0, 500));
        assert_eq!(r.tracker.slots(), Some(vec![None, Some(2), Some(3), Some(4)]), "blanked with the panel");
        // The cards win, so the panel goes, and its ink isn't carried: the left title reads at the
        // next look.
        r.tick(&mut env, ms(t0, 700));
        assert_eq!(r.tracker.slots(), Some(vec![Some(1), Some(2), Some(3), Some(4)]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_overlay_shows_the_style_s_panel_while_dead_after_a_pick() {
        let dir = logs_dir("overlay-dead");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        r.tick(&mut env, t0);
        env.clicks = vec![(600, 500)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        assert!(read_log(&dir, "game-").contains("Picked Mystic Punch"));
        env.build(3, true);
        r.tick(&mut env, ms(t0, at + 2000));
        let o = r.overlay();
        assert_eq!((o.cards.len(), o.client), (0, CLIENT));
        let combo = o.combo.expect("the tracker while dead");
        assert_eq!((combo.title.as_str(), combo.expanded), ("Punch loop", true));
        assert_eq!(combo.items, vec![Item { id: 3118, name: "Malignance".into() }]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_tracker_stays_expanded_for_fifteen_seconds_after_respawning() {
        let dir = logs_dir("overlay-respawn");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        assert!(r.overlay().combo.is_some_and(|c| c.expanded), "expanded while dead");
        // Respawned just after that answer: seen at the next dead poll, half a second later.
        env.build(3, false);
        r.tick(&mut env, ms(t0, 400));
        r.tick(&mut env, ms(t0, 500));
        assert!(r.expanded(), "respawned at 500 ms");
        // Alive: the Live Client every 2 s again.
        let asked = |env: &FakeEnv| env.asked.iter().filter(|a| *a == LIVE_DATA).count();
        let before = asked(&env);
        for at in (600..2500).step_by(100) {
            r.tick(&mut env, ms(t0, at));
        }
        assert_eq!(asked(&env), before);
        r.tick(&mut env, ms(t0, 2500));
        assert_eq!(asked(&env), before + 1);
        r.tick(&mut env, ms(t0, 500 + 14_900));
        assert!(r.overlay().combo.is_some_and(|c| c.expanded), "still expanded at 14.9 s");
        r.tick(&mut env, ms(t0, 500 + 15_000));
        assert!(!r.expanded(), "15 s after the respawn");
        // No style is started here, so there is no goal to show compact: nothing at all.
        assert_eq!(r.overlay(), Overlay::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_pass_after_the_fifteen_seconds_is_due_on_time() {
        let dir = logs_dir("overlay-respawn-due");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        env.build(3, false);
        r.tick(&mut env, ms(t0, 500));
        assert!(r.expanded());
        // A pass where nothing else is due before the end asks to be woken exactly at the end.
        let next = r.tick(&mut env, ms(t0, 500 + 14_600));
        assert_eq!(next, ms(t0, 500 + 15_000));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dying_again_ends_the_fifteen_seconds_and_a_respawn_starts_a_new_count() {
        let dir = logs_dir("overlay-respawn-reset");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        env.build(3, false);
        r.tick(&mut env, ms(t0, 500));
        assert!(r.expanded());
        // Dead again within the 15 s: expanded because dead; respawned again: a fresh 15 s.
        env.build(3, true);
        r.tick(&mut env, ms(t0, 2_600));
        assert!(r.expanded());
        env.build(3, false);
        r.tick(&mut env, ms(t0, 3_100));
        r.tick(&mut env, ms(t0, 3_100 + 14_000));
        assert!(r.expanded(), "the 15 s count from the last respawn");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// In a Mayhem game at level `level`, League in front at `CLIENT`, holding `held` from the game's
    /// first answer: the cards come up at `t0`, the right one (Symphony of War, in no style) is
    /// clicked, and they close. Returns the time of the pick; after it, OCR reads nothing.
    fn pick_symphony(
        r: &mut Runner,
        env: &mut FakeEnv,
        ocr: &Script,
        t0: Instant,
        level: i64,
        held: &[(i64, u32)],
    ) -> u64 {
        in_mayhem_game(env);
        env.build_with(level, false, held);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(env, t0);
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        r.tick(env, ms(t0, 200));
        let at = close_cards(r, env, t0, 200);
        ocr.0.borrow_mut().clear();
        at
    }

    #[test]
    fn a_pick_from_an_event_s_screen_leaves_the_pick_level_s_pick_owed_and_a_misread_card_counts() {
        let t0 = Instant::now();
        let dir = logs_dir("event-pick");
        // The pack with the first three cards' ids changed.
        let ids = |ids: [i64; 3]| {
            let mut pack = pack();
            for (a, id) in pack.augments.iter_mut().zip(ids) {
                a.id = id;
            }
            pack
        };
        // All three cards the event's: an event's screen. Only Symphony of War DOOM's: a pick
        // level's screen with a card misread as an event's, as in the Smolder game.
        let event = ids([EVENT_CARDS[1], EVENT_CARDS[2], EVENT_CARDS[0]]);
        let misread = ids([1, 2, EVENT_CARDS[3]]);
        for (pack, owed) in [(event.clone(), true), (misread, false), (pack(), false)] {
            let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
            let mut r = Runner::new(&ocr, pack, &dir, t0);
            let mut env = FakeEnv::default();
            let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
            assert_eq!(r.tracker.picks().len(), 1);
            // Past the fast window after the pick: the level 3 pick is still owed after an event's.
            let pace = r.pace(3, ms(t0, picked + 6_000));
            assert_eq!(pace, Some(if owed { Pace::Owed } else { Pace::Alive }), "event {owed}");
        }
        // Cards hidden with no click, then another screen: an unknown pick, the event's on its
        // screen, else a pick level's.
        for (pack, owed) in [(event, true), (pack(), false)] {
            let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
            let mut r = Runner::new(&ocr, pack, &dir, t0);
            let mut env = FakeEnv::default();
            in_mayhem_game(&mut env);
            env.build(3, false);
            env.window = Some(Window { rect: CLIENT, foreground: true });
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
            r.tick(&mut env, t0);
            let hidden = close_cards(&mut r, &mut env, t0, 0);
            // Two cards changed: another screen, for both packs.
            *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
            tick_until(&mut r, &mut env, t0, hidden, hidden + 500);
            assert_eq!(r.tracker.picks(), &[Pick::Unknown]);
            assert_eq!(r.regular_picks(), if owed { 0 } else { 1 }, "event {owed}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_screen_closed_while_no_pick_is_due_is_an_extra_and_a_pick_level_s_screen_opened_late_counts() {
        let dir = logs_dir("extra-screens");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let screen = |ocr: &Script, env: &mut FakeEnv, names: [&str; 2]| {
            *ocr.0.borrow_mut() = vec![line(names[0], 0.26), line(names[1], 0.5)];
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
        };
        // A click on the third card, whose name these screens never read: an unknown pick.
        let unread_card = (CLIENT.x + 1300, CLIENT.y + 450);
        // Level 3's pick, then a screen right after it (an event's follow-up), closed with no pick
        // known.
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
        tick_until(&mut r, &mut env, t0, picked, picked + 1_000);
        assert!(r.tracker.cards_up());
        ocr.0.borrow_mut().clear();
        env.clicks = vec![unread_card];
        let closed = close_cards(&mut r, &mut env, t0, picked + 1_000);
        assert_eq!(r.tracker.picks(), &[Pick::Known(3), Pick::Unknown]);
        assert_eq!((levels(&r), r.regular_picks()), (vec![true, false], 1));
        // The same cards back: that close wasn't a pick, and it leaves the count too.
        screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
        tick_until(&mut r, &mut env, t0, closed, closed + 1_000);
        assert_eq!(r.tracker.picks(), &[Pick::Known(3)]);
        assert_eq!(levels(&r), vec![true]);
        ocr.0.borrow_mut().clear();
        env.clicks = vec![unread_card];
        let closed = close_cards(&mut r, &mut env, t0, closed + 1_000);
        assert_eq!(levels(&r), vec![true, false]);
        // Well past that close (`FAST_WINDOW`), level 7 reached, its screen opened only at level 9: it
        // counts.
        tick_until(&mut r, &mut env, t0, closed, closed + 6_000);
        let closed = closed + 6_000;
        env.build(9, false);
        tick_until(&mut r, &mut env, t0, closed, closed + 2_000);
        screen(&ocr, &mut env, ["Mystic Punch", "Blade Waltz"]);
        tick_until(&mut r, &mut env, t0, closed + 2_000, closed + 3_000);
        ocr.0.borrow_mut().clear();
        env.clicks = vec![unread_card];
        let closed = close_cards(&mut r, &mut env, t0, closed + 3_000);
        assert_eq!(levels(&r), vec![true, false, true]);
        assert_eq!(r.pace(9, ms(t0, closed + 6_000)), Some(Pace::Alive), "both pick levels' picks are in");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_extra_screen_held_past_a_pick_level_counts_in_its_place_and_the_total_stays_right() {
        let dir = logs_dir("extra-held");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let screen = |ocr: &Script, env: &mut FakeEnv, names: [&str; 2]| {
            *ocr.0.borrow_mut() = vec![line(names[0], 0.26), line(names[1], 0.5)];
            env.screen = Some(capture_of(&screen_with_cards(true)).0);
        };
        // A click on the third card, whose name these screens never read: an unknown pick.
        let unread_card = (CLIENT.x + 1300, CLIENT.y + 450);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // An extra screen first shown at level 6, still up when level 7 comes, then closed.
        env.build(6, false);
        tick_until(&mut r, &mut env, t0, picked, picked + 2_000);
        screen(&ocr, &mut env, ["Sneakerhead", "Blade Waltz"]);
        tick_until(&mut r, &mut env, t0, picked + 2_000, picked + 3_000);
        assert!(r.tracker.cards_up());
        env.build(7, false);
        tick_until(&mut r, &mut env, t0, picked + 3_000, picked + 5_000);
        assert_eq!(r.watcher.game().map(|g| g.level), Some(7));
        ocr.0.borrow_mut().clear();
        env.clicks = vec![unread_card];
        let closed = close_cards(&mut r, &mut env, t0, picked + 5_000);
        assert_eq!(levels(&r), vec![true, true], "due when it closed: it counts for level 7");
        // Level 7's own screen after it: the extra, by count.
        screen(&ocr, &mut env, ["Mystic Punch", "Blade Waltz"]);
        tick_until(&mut r, &mut env, t0, closed, closed + 1_000);
        ocr.0.borrow_mut().clear();
        env.clicks = vec![unread_card];
        let closed = close_cards(&mut r, &mut env, t0, closed + 1_000);
        assert_eq!(levels(&r), vec![true, true, false]);
        assert_eq!(r.regular_picks(), 2, "two pick levels, two picks: neither counted twice");
        assert_eq!(r.pace(7, ms(t0, closed + 6_000)), Some(Pace::Alive));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_augur_started_late_counts_its_first_screen_as_a_pick_level_s() {
        let dir = logs_dir("late-screen");
        let two = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
        let ocr = Script(std::cell::RefCell::new(two));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        // Augur comes in at level 12, with three picks due and none recorded; a screen closes
        // after a click on its card never read.
        in_mayhem_game(&mut env);
        env.build(12, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, 0, 1_000);
        ocr.0.borrow_mut().clear();
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        let closed = close_cards(&mut r, &mut env, t0, 1_000);
        assert_eq!((r.tracker.picks(), levels(&r)), (&[Pick::Unknown][..], vec![true]));
        assert_eq!(r.pace(12, ms(t0, closed + 6_000)), Some(Pace::Owed), "two more due");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Tick at the times the loop asks for, from `from` to `until` ms after `t0`, the last tick at
    /// `until`. The times it asked for, in ms after `t0`.
    fn tick_until(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, until: u64) -> Vec<u64> {
        let (mut at, mut asked) = (from, Vec::new());
        while at < until {
            let next = r.tick(env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
            asked.push(next);
            at = next.clamp(at + 1, until);
        }
        r.tick(env, ms(t0, until));
        asked
    }

    /// The Start tracker on the overlay now: each item's name with how many are left.
    fn start_left(r: &Runner) -> Option<Vec<(String, u8)>> {
        let c = r.overlay().combo.filter(|c| c.title == "Start")?;
        Some(c.items.iter().enumerate().map(|(k, i)| (i.name.clone(), c.count(k))).collect())
    }

    /// What `start_left` gives for these names and counts.
    fn left(items: &[(&str, u8)]) -> Option<Vec<(String, u8)>> {
        Some(items.iter().map(|(name, n)| (name.to_string(), *n)).collect())
    }

    /// A Mayhem game from `t0` with the start list: League in front at `CLIENT` with no cards up,
    /// the game's clock at `clock` s in its answers, holding `held`. One pass at `t0`, which reads the
    /// game's first answer.
    fn start_game(r: &mut Runner, env: &mut FakeEnv, t0: Instant, clock: f64, held: &[(i64, u32)]) {
        r.swap_styles(start_styles(), "built in", &[]);
        in_mayhem_game(env);
        env.clock = clock;
        env.build_with(3, false, held);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(env, t0);
    }

    #[test]
    fn a_first_answer_without_your_entry_is_left_out_of_the_start() {
        let dir = logs_dir("start-late-champion");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(start_styles(), "built in", &[]);
        // The game's first answer has no entry for you yet: no champion, none of your items, no clock.
        in_mayhem_game(&mut env);
        env.live = Some((200, r#"{"activePlayer":{"level":1,"riotId":"Me#1"},"allPlayers":[]}"#.into()));
        r.tick(&mut env, t0);
        assert_eq!(r.watcher.game().map(|g| g.champion), Some(None));
        // Your entry at 3 s, 3 s into the game: due 7 s later.
        env.clock = 3.0;
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        tick_until(&mut r, &mut env, t0, 3_000, 9_900);
        assert_eq!(start_left(&r), None);
        tick_until(&mut r, &mut env, t0, 9_900, 10_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start baseline: holding nothing").count(), 1, "{game}");
        assert!(game.contains("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)\n"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_start_shows_10_s_into_the_game_on_its_clock_on_a_wake_of_its_own() {
        let dir = logs_dir("start-shows");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // The first answer comes 2.5 s into the game, with the cards up: Symphony of War is picked.
        let mut env = FakeEnv { clock: 2.5, ..FakeEnv::default() };
        r.swap_styles(start_styles(), "built in", &[]);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        assert_eq!((picked, r.tracker.known()), (1_200, vec![3]), "Symphony of War is in no style");
        let asked = tick_until(&mut r, &mut env, t0, picked, 7_499);
        assert_eq!(r.overlay(), Overlay::default(), "no tracker: nothing to track yet");
        assert!(asked.contains(&7_500), "a wake when it's due, off the polls and the looks: {asked:?}");
        tick_until(&mut r, &mut env, t0, 7_499, 7_500);
        let combo = r.overlay().combo.expect("the Start tracker 10 s into the game");
        assert_eq!((combo.title.as_str(), combo.expanded, combo.track.is_none()), ("Start", true, true));
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start baseline: holding nothing").count(), 1, "{game}");
        assert_eq!(game.matches("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)").count(), 1, "{game}");
        tick_until(&mut r, &mut env, t0, 7_500, 20_000);
        assert_eq!(read_log(&dir, "game-").matches("Start:").count(), 1, "said once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_first_cards_up_at_10_s_hold_the_start_until_they_go_and_its_90_s_count_from_then() {
        let dir = logs_dir("start-cards-first");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // The first answer 9 s into the game, so it's due at 1 s; the first cards are up until 6.2 s.
        let mut env = FakeEnv { clock: 9.0, ..FakeEnv::default() };
        r.swap_styles(start_styles(), "built in", &[]);
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, 0, 6_000);
        let o = r.overlay();
        assert_eq!((o.cards.len(), o.combo), (3, None), "due, but the cards are drawn");
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        tick_until(&mut r, &mut env, t0, 6_000, 6_200);
        assert_eq!(start_left(&r), None);
        // The first look without cards takes their marks down, and the Start tracker comes up.
        close_cards(&mut r, &mut env, t0, 6_200);
        assert_eq!(r.tracker.known(), vec![3]);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        assert_eq!(r.start.shown_into(), Some(Duration::from_millis(15_400)), "10 s, then 5.4 s of cards");
        assert_eq!(r.start.ends(), Some(ms(t0, 96_400)));
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start: Doran's Ring, Dagger ×2 (at 0:15 of the game)").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_starter_bought_leaves_the_start_and_the_last_one_ends_it() {
        let dir = logs_dir("start-buys");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        env.build_with(3, false, &[(1042, 1)]);
        tick_until(&mut r, &mut env, t0, 10_000, 12_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 1)]), "one Dagger bought");
        env.build_with(3, false, &[(1042, 1), (1042, 1)]);
        tick_until(&mut r, &mut env, t0, 12_000, 14_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1)]));
        // One sold: it doesn't come back.
        env.build_with(3, false, &[(1042, 1)]);
        tick_until(&mut r, &mut env, t0, 14_000, 16_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1)]));
        env.build_with(3, false, &[(1042, 1), (1056, 1)]);
        tick_until(&mut r, &mut env, t0, 16_000, 18_000);
        assert_eq!(r.overlay(), Overlay::default(), "all bought: gone, and nothing else to track");
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
        assert_eq!(game.matches("Start:").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_whole_start_bought_at_once_or_an_item_off_its_list_ends_the_start() {
        for (name, held, line) in [
            ("start-all", &[(1056, 1), (1042, 1), (1042, 1)][..], "Start gone: all bought"),
            ("start-off-list", &[(1001, 1)][..], "Start gone: bought Boots"),
        ] {
            let dir = logs_dir(name);
            let ocr = FakeOcr(Some(vec![]));
            let t0 = Instant::now();
            let mut r = Runner::new(&ocr, pack(), &dir, t0);
            let mut env = FakeEnv::default();
            start_game(&mut r, &mut env, t0, 0.0, &[]);
            tick_until(&mut r, &mut env, t0, 0, 10_000);
            assert!(start_left(&r).is_some(), "{name}");
            env.build_with(3, false, held);
            tick_until(&mut r, &mut env, t0, 10_000, 12_000);
            assert_eq!(r.overlay(), Overlay::default(), "{name}");
            let game = read_log(&dir, "game-");
            assert_eq!(game.matches(line).count(), 1, "{game}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn a_free_item_and_one_without_a_price_or_a_name_end_nothing_and_a_priced_one_is_named_by_the_game() {
        let dir = logs_dir("start-free");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        // Item 13 comes before the start is due, as in the games where it never showed: no line.
        let gift = r#","price":0,"displayName":"A gift""#;
        env.build_facts(3, false, &[(13, 1, gift)]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        // A free item the list doesn't name, one with no price and no name in the list, and Boots,
        // which the list names, given free: none is a buy.
        env.build_facts(
            3,
            false,
            &[
                (13, 1, gift),
                (9001, 1, r#","price":0,"displayName":"Mayhem charm""#),
                (9002, 1, r#","displayName":"Odd thing""#),
                (1001, 1, r#","price":0"#),
            ],
        );
        tick_until(&mut r, &mut env, t0, 10_000, 14_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "still up");
        // Cloth Armor, which the list doesn't name, bought: it ends the start, by the game's name.
        env.build_facts(3, false, &[(13, 1, gift), (1029, 1, r#","price":300,"displayName":"Cloth Armor""#)]);
        tick_until(&mut r, &mut env, t0, 14_000, 16_000);
        assert_eq!(r.overlay(), Overlay::default());
        // Once it's over, nothing more is said of free items.
        env.build_facts(3, false, &[(9003, 1, r#","price":0,"displayName":"Late charm""#)]);
        tick_until(&mut r, &mut env, t0, 16_000, 18_000);
        let game = read_log(&dir, "game-");
        let lines: Vec<&str> = game.lines().map(|l| &l[20..]).filter(|l| l.starts_with("Item ")).collect();
        assert_eq!(
            lines,
            [
                r#"Item 9001 ("Mayhem charm") is free, so it isn't a buy"#,
                r#"Item 9002 ("Odd thing") has no price and isn't in the item list, so it isn't a buy"#,
                r#"Item 1001 is free, so it isn't a buy"#,
            ],
            "{game}"
        );
        assert_eq!(game.matches("Start gone: bought Cloth Armor").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_potion_is_never_named_by_the_start_and_one_bought_ends_nothing() {
        let dir = logs_dir("start-potions");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        // A Health Potion held at the first answer: named by the baseline line, not by the Start.
        start_game(&mut r, &mut env, t0, 0.0, &[(2003, 1)]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        // Potions bought while it shows, a Refillable and its mode copy too: still there.
        env.build_with(3, false, &[(2003, 3), (2031, 1), (772033, 1)]);
        tick_until(&mut r, &mut env, t0, 10_000, 14_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        // The rest bought beside the potions: all bought.
        env.build_with(3, false, &[(2003, 3), (1056, 1), (1042, 1), (1042, 1)]);
        tick_until(&mut r, &mut env, t0, 14_000, 16_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert!(game.contains("Start baseline: holding Health Potion\n"), "{game}");
        assert!(game.contains("Start: Doran's Ring, Dagger ×2 (at 0:10 of the game)\n"), "{game}");
        assert_eq!(game.matches("Start gone: all bought").count(), 1, "{game}");
        assert!(!game.contains("Start gone: bought") && !game.contains("Item "), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_of_only_potions_never_shows_and_the_first_answer_says_so() {
        let dir = logs_dir("start-only-potions");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let mut list = start_styles();
        list.champions.get_mut(&1).unwrap().builds[0].starters = vec![2003, 2003];
        r.swap_styles(list, "built in", &[]);
        in_mayhem_game(&mut env);
        env.build(3, false);
        tick_until(&mut r, &mut env, t0, 0, 20_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start not shown: the starting items are only potions").count(), 1, "{game}");
        assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn what_you_hold_at_the_first_answer_leaves_the_start_and_a_start_ended_first_says_so() {
        // A Dagger bought before the game's first answer: one Dagger left.
        let dir = logs_dir("start-held");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[(1042, 1)]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 1)]));
        let game = read_log(&dir, "game-");
        assert!(game.contains("Start baseline: holding Dagger\n"), "{game}");
        assert!(game.contains("Start: Doran's Ring, Dagger (at 0:10 of the game)"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
        // The whole start held at the first answer: never shown, and that answer says why.
        let dir = logs_dir("start-held-all");
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[(1056, 1), (1042, 1), (1042, 1)]);
        tick_until(&mut r, &mut env, t0, 0, 20_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert!(game.contains("Start baseline: holding Doran's Ring, Dagger ×2"), "{game}");
        assert_eq!(game.matches("Start not shown: all bought before it showed").count(), 1, "{game}");
        assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
        // Boots bought before it's due.
        let dir = logs_dir("start-boots-first");
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        env.build_with(3, false, &[(1001, 1)]);
        tick_until(&mut r, &mut env, t0, 0, 20_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start not shown: bought Boots first").count(), 1, "{game}");
        assert!(!game.contains("Start:"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn augur_started_mid_game_never_shows_the_start_and_says_when_it_came_in() {
        let dir = logs_dir("start-late");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        // The game's first answer 2:31 into it, holding the whole start and an item given free.
        r.swap_styles(start_styles(), "built in", &[]);
        in_mayhem_game(&mut env);
        env.clock = 151.0;
        let free = r#","price":0,"displayName":"Mayhem charm""#;
        env.build_facts(3, false, &[(1056, 1, ""), (1042, 1, ""), (1042, 1, ""), (9001, 1, free)]);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, t0);
        tick_until(&mut r, &mut env, t0, 0, 20_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert!(game.contains("Start baseline: holding Doran's Ring, Dagger ×2"), "{game}");
        assert_eq!(game.matches("Start not shown: Augur came in at 2:31 of the game").count(), 1, "{game}");
        assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
        assert!(!game.contains("Item "), "a start that never shows says nothing of free items: {game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_start_goes_90_s_after_it_shows_on_a_wake_of_its_own() {
        let dir = logs_dir("start-cap");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert!(start_left(&r).is_some());
        // The polls and the looks are on a grid through 100 s: one late pass, after the polls due at
        // 12 s, moves them off it.
        tick_until(&mut r, &mut env, t0, 12_130, 99_000);
        assert!(start_left(&r).is_some(), "up at 99 s");
        let asked = tick_until(&mut r, &mut env, t0, 99_000, 100_300);
        assert!(asked.contains(&100_000), "a wake at the end, 10 + 90 s: {asked:?}");
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Start gone: 90 s").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_left_with_the_start_showing_logs_nothing_more_of_it() {
        let dir = logs_dir("start-game-left");
        let ocr = FakeOcr(Some(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert!(start_left(&r).is_some());
        // The game ends with no other after it, well inside the 90 s. A late pass, after the polls
        // due at 12 s, first moves the client's polls off the cap's 100 s.
        let mut at = 12_130;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        let log = read_log(&dir, "augur.log");
        assert!(log.contains("Game over"), "{log}");
        let asked = tick_until(&mut r, &mut env, t0, at, 110_000);
        assert_eq!(start_left(&r), None);
        assert!(!asked.contains(&100_000), "no wake for the cap of a game that is over: {asked:?}");
        let log = read_log(&dir, "augur.log");
        assert!(!log.contains("Start gone"), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_mayhem_game_counts_once_from_its_loading_screen() {
        let dir = logs_dir("games-counted");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        assert_eq!(r.games(), 0);
        env.lock = Some(lock());
        env.session("InProgress", 2400, 77);
        tick_until(&mut r, &mut env, t0, 0, 2_000);
        assert_eq!(r.games(), 1, "the session's InProgress, before the game answers");
        // The session lost for three reads during the loading screen, then back with the same id:
        // the watcher starts the game again, but it's one game.
        let session = env.lcu.remove(SESSION).unwrap();
        tick_until(&mut r, &mut env, t0, 2_000, 9_000);
        env.lcu.insert(SESSION.into(), session);
        tick_until(&mut r, &mut env, t0, 9_000, 11_000);
        assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
        assert_eq!(r.games(), 1, "game 77 again");
        let mut at = 11_000;
        for (phase, id, games) in [("EndOfGame", 77, 1), ("Lobby", 0, 1), ("InProgress", 78, 2)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
            assert_eq!(r.games(), games, "{phase} {id}");
        }
        // A game in another queue isn't a Mayhem game.
        for (phase, queue, id) in [("EndOfGame", 2400, 78), ("Lobby", 2400, 0), ("InProgress", 450, 79)] {
            env.session(phase, queue, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        assert_eq!(r.games(), 2, "an ARAM game");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_counted_before_its_id_came_counts_once_when_it_starts_again_with_it() {
        let dir = logs_dir("games-id-later");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        // The loading screen's first reads have no game id yet; then it comes.
        env.session("InProgress", 2400, 0);
        tick_until(&mut r, &mut env, t0, 0, 2_000);
        assert_eq!(r.games(), 1);
        env.session("InProgress", 2400, 77);
        tick_until(&mut r, &mut env, t0, 2_000, 4_000);
        // The session lost for three reads, then back with that id: the watcher starts the game
        // again, but it's one game.
        let session = env.lcu.remove(SESSION).unwrap();
        tick_until(&mut r, &mut env, t0, 4_000, 11_000);
        env.lcu.insert(SESSION.into(), session);
        tick_until(&mut r, &mut env, t0, 11_000, 13_000);
        assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
        assert_eq!(r.games(), 1, "game 77, counted before its id came");
        // The next game counts.
        let mut at = 13_000;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        assert_eq!(r.games(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pick of card 2 from `at`, in a game already started: the cards come, the click, they close.
    /// Returns when the cards have closed.
    fn pick_card_2(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, at: u64) -> u64 {
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(r, env, t0, at, at + 1_000);
        assert!(r.tracker.cards_up());
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        tick_until(r, env, t0, at + 1_000, at + 1_200);
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        ocr.0.borrow_mut().clear();
        tick_until(r, env, t0, at + 1_200, at + 2_400);
        assert_eq!(r.tracker.known(), vec![3]);
        at + 2_400
    }

    /// The Live Client field-name files in `dir`, oldest first.
    fn field_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.starts_with("live-fields-") && n.ends_with(".txt"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_first_answer_after_a_game_s_first_pick_saves_its_field_names_once() {
        let dir = logs_dir("live-fields");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        // The cards came and went with answers before the pick: none saved yet.
        assert!(field_files(&dir).is_empty(), "{:?}", field_files(&dir));
        // The next answer after the pick (one `POLL_EVERY` on) is saved, and only that one.
        tick_until(&mut r, &mut env, t0, picked, picked + 2_000);
        let files = field_files(&dir);
        assert_eq!(files.len(), 1, "{files:?}");
        tick_until(&mut r, &mut env, t0, picked + 2_000, picked + 10_000);
        assert_eq!(field_files(&dir), files);
        let text = std::fs::read_to_string(dir.join(&files[0])).unwrap();
        assert!(text.starts_with("# Live Client field names, no values: 15\n"), "{text}");
        assert!(
            text.contains("\nactivePlayer.level\n") && text.contains("\nallPlayers[].items[]\n"),
            "{text}"
        );
        for value in ["Me#1", "Annie", "KIWI"] {
            assert!(!text.contains(value), "{value} in\n{text}");
        }
        let log = read_log(&dir, "augur.log");
        let line =
            format!("Live Client fields: 15 names saved to {}; with \"augment\" in the name: none", files[0]);
        assert_eq!(log.matches("Live Client fields:").count(), 1, "{log}");
        assert!(log.contains(&line), "{line:?} in\n{log}");
        // The client and the game lost a moment (a reconnect): the game starts again with its id, and a
        // pick in it saves no more.
        let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
        tick_until(&mut r, &mut env, t0, picked + 10_000, picked + 24_000);
        assert!(r.watcher.game().is_none(), "the game ended");
        env.live = live;
        env.lcu.insert(SESSION.into(), session);
        tick_until(&mut r, &mut env, t0, picked + 24_000, picked + 26_000);
        assert_eq!(read_log(&dir, "augur.log").matches("Mayhem game started").count(), 2, "started again");
        let done = pick_card_2(&mut r, &mut env, &ocr, t0, picked + 26_000);
        tick_until(&mut r, &mut env, t0, done, done + 10_000);
        assert_eq!(field_files(&dir), files, "the same game saves once");
        // The next game has no pick: no file for it.
        let mut at = done + 10_000;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        tick_until(&mut r, &mut env, t0, at, at + 10_000);
        env.session("EndOfGame", 2400, 78);
        tick_until(&mut r, &mut env, t0, at + 10_000, at + 12_000);
        assert_eq!(field_files(&dir), files, "a game without a pick saves none");
        // The game after that has a pick: its own file.
        let mut at = at + 12_000;
        for (phase, id) in [("Lobby", 0), ("InProgress", 79)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        let done = pick_card_2(&mut r, &mut env, &ocr, t0, at);
        tick_until(&mut r, &mut env, t0, done, done + 10_000);
        let later = field_files(&dir);
        assert_eq!(later.len(), 2, "{later:?}");
        assert_eq!(later[0], files[0]);
        assert_eq!(read_log(&dir, "augur.log").matches("Live Client fields:").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_pick_saves_no_field_names_and_the_known_one_after_it_does() {
        let dir = logs_dir("live-fields-unknown");
        let two = vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5)];
        let ocr = Script(std::cell::RefCell::new(two));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build_with(3, false, &[]);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // A click on the card whose name was never read, then the cards go: an unknown pick, and
        // answers after it.
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        ocr.0.borrow_mut().clear();
        assert_eq!(r.tracker.picks(), &[Pick::Unknown]);
        tick_until(&mut r, &mut env, t0, at, at + 6_000);
        assert!(field_files(&dir).is_empty(), "{:?}", field_files(&dir));
        // The same cards are back (that close wasn't a pick: the next look sees them), and a click
        // picks one.
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at + 6_000, at + 8_000);
        let done = pick_card_2(&mut r, &mut env, &ocr, t0, at + 8_000);
        assert!(read_log(&dir, "augur.log").contains("that close wasn't a pick"));
        tick_until(&mut r, &mut env, t0, done, done + 2_000);
        assert_eq!(field_files(&dir).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn field_names_that_can_t_be_written_are_said_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = logs_dir("live-fields-unwritable");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        // The game's logs are open by the pick; the folder then takes no new file.
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        let mode = |m| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(m)).unwrap();
        mode(0o555);
        if std::fs::write(dir.join("probe"), "").is_ok() {
            // Root writes anyway: nothing to check.
            mode(0o755);
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        tick_until(&mut r, &mut env, t0, picked, picked + 10_000);
        mode(0o755);
        let log = read_log(&dir, "augur.log");
        assert_eq!(log.matches("Live Client fields: couldn't save them: ").count(), 1, "{log}");
        assert!(field_files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_why_shows_once_a_game_under_the_cards_with_its_name_and_not_where_two_lines_are() {
        let dir = logs_dir("why-once");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, true), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // Mystic Punch unlocks Punch loop, and nothing is under the cards: its name, then its why.
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
        let log = read_log(&dir, "game-");
        let at = |line: &str| log.find(line).unwrap_or_else(|| panic!("{line:?} in\n{log}"));
        let (cards, why, under) = (
            at("Cards: S Mystic Punch, ✦ unlocks Punch loop | B Sneakerhead | few games Symphony of War"),
            at("Why: Punch loop"),
            at("Under the cards: Punch loop / Each spell's punch refunds the loop."),
        );
        assert!(cards < why && why < under, "in that order:\n{log}");
        // Picked: the screen is over, its why set aside in case the same cards come back.
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        assert!(r.why_now.is_none() && r.why_closed.is_some());
        // Level 7: Punch loop's play and its goal fill the two lines, so Blade Waltz's Waltz waits.
        *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
        env.build(7, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let level7 = 2000.max(at + 200);
        // The level comes with the next Live Client answer; then the reader looks.
        tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
        assert!(r.tracker.cards_up());
        let under = r.overlay().under;
        assert_eq!(under.len(), 2, "{under:?}");
        assert!(!under.iter().any(|l| l.contains("next cast")), "{under:?}");
        assert!(!r.whys_shown.contains("waltz"), "not shown, so not counted");
        let log = read_log(&dir, "game-");
        assert_eq!(log.matches("Why: ").count(), 1, "{log}");
        // The next game, after these cards are gone: its own whys.
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        ocr.0.borrow_mut().clear();
        let mut at = level7 + 3_000;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.build(3, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 3_000);
        assert!(r.tracker.cards_up());
        assert_eq!(read_log(&dir, "game-").matches("Why: Punch loop").count(), 1, "the new game's log");
        assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_second_style_s_why_goes_under_the_first_style_s_line() {
        let dir = logs_dir("why-second");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // Punch loop without its goal: one line under the cards once it's started.
        r.swap_styles(why_styles(false, true), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        *ocr.0.borrow_mut() = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
        env.build(7, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let level7 = 2000.max(at + 200);
        // The level comes with the next Live Client answer; then the reader looks.
        tick_until(&mut r, &mut env, t0, level7, level7 + 3_000);
        assert!(r.tracker.cards_up());
        // Punch loop's why has shown; Blade Waltz unlocks Waltz, whose why is the second line.
        assert_eq!(
            r.overlay().under,
            ["Punch loop: Weave autos between spells.", "Each step lands on the next cast."]
        );
        // A look without the cards: the tracker is back, and no why with it.
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        tick_until(&mut r, &mut env, t0, level7 + 3_000, level7 + 3_200);
        let o = r.overlay();
        assert!(o.combo.is_some() && o.under.is_empty() && r.why_now.is_some(), "{o:?}");
        let log = read_log(&dir, "game-");
        for line in [
            "Why: Punch loop",
            "Why: Waltz",
            "Under the cards: Punch loop: Weave autos between spells. / Each step lands on the next cast.",
        ] {
            assert_eq!(log.matches(line).count(), 1, "{line:?} in\n{log}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reroll_can_bring_a_why_and_cards_hidden_and_back_keep_it() {
        let dir = logs_dir("why-reroll");
        let ocr = Script(std::cell::RefCell::new(vec![
            line("Sneakerhead", 0.26),
            line("Symphony of War", 0.5),
            line("Blade Waltz", 0.74),
        ]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, false), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // No card unlocks a style with a why.
        assert!(r.overlay().under.is_empty());
        assert!(r.why_now.is_none());
        // The middle card rerolls into Mystic Punch (the band memo trusts a read for 10 s).
        *ocr.0.borrow_mut() =
            vec![line("Sneakerhead", 0.26), line("Mystic Punch", 0.5), line("Blade Waltz", 0.74)];
        r.tick(&mut env, ms(t0, 11_000));
        let log = read_log(&dir, "game-");
        assert!(log.contains("Reroll, card 2: Symphony of War -> Mystic Punch"), "{log}");
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
        // Said as its own line: the lines under the cards are said with the cards' first look.
        assert!(log.contains("Why: Punch loop") && !log.contains("Under the cards:"), "{log}");
        // A look without the cards takes the marks away, and the why with them.
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 11_200));
        assert!(r.why_now.is_some() && r.overlay().under.is_empty(), "{:?}", r.overlay());
        // The cards go for five looks with no click: hidden, not a pick. They come back: the same
        // screen, the same why, said once.
        let at = close_cards(&mut r, &mut env, t0, 11_200);
        assert!(r.tracker.hidden() && r.tracker.picks().is_empty());
        assert!(r.overlay().under.is_empty());
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
        let log = read_log(&dir, "game-");
        assert!(
            log.contains("Cards hidden with no card clicked") && log.contains("The same cards are back\n"),
            "{log}"
        );
        assert_eq!(log.matches("Why: Punch loop").count(), 1, "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_why_waits_through_a_hide_and_a_pick_made_as_the_cards_went_that_their_return_undoes() {
        let dir = logs_dir("why-went");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, false), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        let punch = ["Punch loop", "Each spell's punch refunds the loop."];
        assert_eq!(r.overlay().under, punch);
        // A popup under the cursor: one look without the cards, then a click on card 2 as they go.
        ocr.0.borrow_mut().clear();
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        r.tick(&mut env, ms(t0, 200));
        env.clicks = vec![(960, 450)];
        let gone = close_cards(&mut r, &mut env, t0, 200);
        assert!(r.tracker.hidden() && r.overlay().under.is_empty());
        assert!(r.why_now.is_none() && r.why_closed.is_some(), "set aside while hidden");
        // The watch ends: that click is the pick, the cards still hidden.
        tick_until(&mut r, &mut env, t0, gone, 21_500);
        assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
        // The same cards back undo it, and their why comes back with them, said once.
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, 21_500, 25_000);
        assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
        assert_eq!(r.overlay().under, punch);
        let game = read_log(&dir, "game-");
        assert!(game.contains("that close wasn't a pick"), "{game}");
        assert_eq!(game.matches("Why: ").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_why_shows_once_a_real_game_through_a_restart_of_the_same_game() {
        let dir = logs_dir("why-again");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, false), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        assert!(r.whys_shown.contains("punch-loop"));
        // The cards go; the client and the game are lost for three reads, then back with the same
        // game: one game still.
        let mut at = hide(&mut r, &mut env, &ocr, t0, 0);
        let (session, live) = (env.lcu.remove(SESSION).unwrap(), env.live.take());
        tick_until(&mut r, &mut env, t0, at, at + 7_000);
        (env.live, at) = (live, at + 7_000);
        env.lcu.insert(SESSION.into(), session);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        let log = read_log(&dir, "augur.log");
        assert_eq!((log.matches("Mayhem game started").count(), r.games()), (2, 1), "{log}");
        // Its cards again: Punch loop's why has shown this game.
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, at + 2_000, at + 4_000);
        assert!(r.tracker.cards_up());
        assert!(r.why_now.is_none(), "{:?}", r.why_now);
        assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 1);
        // A new game: its own whys.
        let mut at = hide(&mut r, &mut env, &ocr, t0, at + 4_000);
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        unhide(&mut env, &ocr);
        tick_until(&mut r, &mut env, t0, at, at + 3_000);
        assert!(r.tracker.cards_up());
        assert_eq!(read_log(&dir, "augur.log").matches("Why: Punch loop").count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_screen_drops_the_last_screen_s_why_so_its_return_never_brings_it() {
        let dir = logs_dir("why-new-screen");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // Punch loop without its goal: one line under the cards once it's started.
        r.swap_styles(why_styles(false, false), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // Mystic Punch picked, its why set aside with its screen.
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        assert!(r.why_now.is_none() && r.why_closed.is_some());
        // Level 7's screen, with no why of its own, hidden and back.
        let level7 = vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)];
        *ocr.0.borrow_mut() = level7.clone();
        env.build(7, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        let from = 2000.max(at + 200);
        tick_until(&mut r, &mut env, t0, from, from + 3_000);
        assert!(r.tracker.cards_up());
        let at = hide(&mut r, &mut env, &ocr, t0, from + 3_000);
        assert!(r.tracker.hidden());
        *ocr.0.borrow_mut() = level7;
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        assert!(read_log(&dir, "game-").contains("The same cards are back\n"));
        // Back with only its own line: Punch loop's why stayed with the first screen.
        assert_eq!(r.overlay().under, ["Punch loop: Weave autos between spells."]);
        assert!(r.why_now.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_style_s_card_read_late_brings_its_why_on_that_screen() {
        let dir = logs_dir("why-read-late");
        // Mystic Punch, whose style has a why, unread at first.
        let ocr =
            Script(std::cell::RefCell::new(vec![line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, false), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        assert!(r.why_now.is_none() && r.overlay().under.is_empty());
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        tick_until(&mut r, &mut env, t0, 0, 12_000);
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches("Card 1 read: Mystic Punch").count(), 1, "{game}");
        assert_eq!(r.overlay().under, ["Punch loop", "Each spell's punch refunds the loop."]);
        assert_eq!(game.matches("Why: Punch loop").count(), 1, "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_why_stays_with_its_screen_through_a_reroll_and_a_click_that_wasn_t_a_pick() {
        let dir = logs_dir("why-stays");
        let ocr = Script(std::cell::RefCell::new(vec![
            line("Mystic Punch", 0.26),
            line("Sneakerhead", 0.5),
            line("Blade Waltz", 0.74),
        ]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        r.swap_styles(why_styles(true, true), "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        // Mystic Punch unlocks Punch loop, left of Blade Waltz's Waltz: Punch loop's why.
        let punch = ["Punch loop", "Each spell's punch refunds the loop."];
        assert_eq!(r.overlay().under, punch);
        // A reroll keeps it, though Waltz's why hasn't shown.
        *ocr.0.borrow_mut() =
            vec![line("Mystic Punch", 0.26), line("Symphony of War", 0.5), line("Blade Waltz", 0.74)];
        r.tick(&mut env, ms(t0, 11_000));
        assert!(read_log(&dir, "game-").contains("Reroll, card 2: Sneakerhead -> Symphony of War"));
        assert_eq!(r.overlay().under, punch);
        // A click on Mystic Punch, the cards close, and the same cards come back: that wasn't a
        // pick, and the screen has its why back, not Waltz's.
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 11_200));
        let at = close_cards(&mut r, &mut env, t0, 11_200);
        assert_eq!(r.tracker.picks(), &[Pick::Known(1)]);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        assert!(r.tracker.cards_up() && r.tracker.picks().is_empty());
        assert_eq!(r.overlay().under, punch);
        let log = read_log(&dir, "game-");
        assert!(log.contains("that close wasn't a pick"), "{log}");
        assert_eq!(log.matches("Why: ").count(), 1, "{log}");
        assert_eq!(log.matches("Under the cards: Punch loop / Each spell").count(), 2, "{log}");
        // The game ends with that why up; the next one, with no cards yet, starts with none.
        let at = at + 2_000;
        env.session("EndOfGame", 2400, 77);
        tick_until(&mut r, &mut env, t0, at, at + 2_000);
        assert!(r.why_now.is_some());
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        ocr.0.borrow_mut().clear();
        let mut at = at + 2_000;
        for (phase, id) in [("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        assert!(r.why_now.is_none() && r.why_closed.is_none() && r.whys_shown.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_game_has_its_own_start() {
        let dir = logs_dir("start-new-game");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        // An item given free, said once in each game; the next game's answers don't name it.
        env.build_facts(3, false, &[(9001, 1, r#","price":0,"displayName":"Mayhem charm""#)]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert!(start_left(&r).is_some());
        env.build_facts(3, false, &[(9001, 1, r#","price":0"#)]);
        // The game ends and another starts, in under the 90 s: the session read at 16 s starts it, and
        // its first answer comes then.
        let mut at = 10_000;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            tick_until(&mut r, &mut env, t0, at, at + 2_000);
            at += 2_000;
        }
        // Its first cards, the right one clicked, then they close.
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 1_000);
        assert!(r.tracker.cards_up());
        env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
        tick_until(&mut r, &mut env, t0, at + 1_000, at + 1_200);
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        ocr.0.borrow_mut().clear();
        tick_until(&mut r, &mut env, t0, at + 1_200, at + 2_400);
        assert_eq!(r.tracker.known(), vec![3]);
        assert_eq!(start_left(&r), None, "the new game's start waits for its own 10 s");
        tick_until(&mut r, &mut env, t0, at + 2_400, 25_999);
        assert_eq!(start_left(&r), None);
        tick_until(&mut r, &mut env, t0, 25_999, 26_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]));
        let log = read_log(&dir, "augur.log");
        assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
        assert_eq!(log.matches("Start baseline:").count(), 2, "{log}");
        assert_eq!(log.matches("Start: Doran's Ring, Dagger ×2").count(), 2, "{log}");
        let free = [
            r#"Item 9001 ("Mayhem charm") is free, so it isn't a buy"#,
            "Item 9001 is free, so it isn't a buy",
        ];
        assert_eq!(free.map(|line| log.matches(line).count()), [1, 1], "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_start_wins_over_the_dead_tracker_the_cards_over_the_start_and_no_starters_show_none() {
        let dir = logs_dir("start-cards");
        let ocr = Script(std::cell::RefCell::new(vec![]));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        start_game(&mut r, &mut env, t0, 0.0, &[]);
        tick_until(&mut r, &mut env, t0, 0, 10_000);
        assert!(start_left(&r).is_some());
        // Dead while it shows: the Start tracker keeps the dead tracker's place.
        env.build(3, true);
        tick_until(&mut r, &mut env, t0, 10_000, 12_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "over the dead one");
        assert!(read_log(&dir, "game-").contains("Dead: Core build; buy Malignance"));
        env.build(3, false);
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, 12_000, 14_000);
        let o = r.overlay();
        assert_eq!((o.cards.len(), o.combo), (3, None), "the cards win");
        // They close: the Start tracker is back while its 90 s last.
        close_cards(&mut r, &mut env, t0, 14_000);
        assert_eq!(start_left(&r), left(&[("Doran's Ring", 1), ("Dagger", 2)]), "back");
        let _ = std::fs::remove_dir_all(&dir);
        // Without starting items in the list, the same game shows nothing after the pick.
        let dir = logs_dir("start-none");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        r.swap_styles(styles(), "built in", &[]);
        let picked = pick_symphony(&mut r, &mut env, &ocr, t0, 3, &[]);
        tick_until(&mut r, &mut env, t0, picked, 20_000);
        assert_eq!(r.overlay(), Overlay::default());
        let game = read_log(&dir, "game-");
        assert!(game.contains("Start baseline: holding nothing"), "{game}");
        assert!(
            !game.contains("Start:") && !game.contains("Start gone") && !game.contains("Start not"),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_the_list_names_none_of_leaves_the_usual_tracker_and_says_nothing() {
        let dir = logs_dir("start-unnamed");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let mut list = start_styles();
        list.items.retain(|id, _| ![1056, 1042].contains(id));
        r.swap_styles(list, "built in", &[]);
        // Mystic Punch, the left card, starts the Punch loop.
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.window = Some(Window { rect: CLIENT, foreground: true });
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(CLIENT.x + 500, CLIENT.y + 450)];
        r.tick(&mut env, ms(t0, 200));
        let picked = close_cards(&mut r, &mut env, t0, 200);
        ocr.0.borrow_mut().clear();
        assert_eq!(r.tracker.known(), vec![1]);
        // It's due at 10 s, but there's nothing to list: the usual tracker stays.
        let punch_loop = |r: &Runner| r.overlay().combo.map(|c| (c.title, c.expanded));
        tick_until(&mut r, &mut env, t0, picked, 20_000);
        assert_eq!(punch_loop(&r), Some(("Punch loop".to_string(), false)), "while it shows");
        tick_until(&mut r, &mut env, t0, 20_000, 98_000);
        assert_eq!(punch_loop(&r), Some(("Punch loop".to_string(), false)), "after its 90 s");
        let game = read_log(&dir, "game-");
        assert!(!game.contains("Start:") && !game.contains("Start gone"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_new_game_within_the_fifteen_seconds_starts_compact() {
        let dir = logs_dir("overlay-respawn-new-game");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        env.build(3, false);
        r.tick(&mut env, ms(t0, 500));
        assert!(r.expanded());
        // The game ends and another starts, all inside the 15 s.
        let mut at = 600;
        for (phase, id) in [("EndOfGame", 77), ("Lobby", 0), ("InProgress", 78)] {
            env.session(phase, 2400, id);
            let until = at + 3_000;
            while at < until {
                r.tick(&mut env, ms(t0, at));
                at += 100;
            }
        }
        assert!(at < 500 + 15_000, "still inside the 15 s");
        let log = read_log(&dir, "augur.log");
        assert_eq!(log.matches("Mayhem game started").count(), 2, "{log}");
        assert!(!r.expanded(), "a new game starts compact");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_overlay_shows_the_core_build_while_dead_with_no_style_started() {
        let dir = logs_dir("overlay-core");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.tick(&mut env, t0);
        let o = r.overlay();
        let combo = o.combo.expect("the tracker while dead");
        assert_eq!((combo.title.as_str(), combo.track, o.cards.len()), ("Core build", None, 0));
        assert_eq!(combo.items, vec![Item { id: 3118, name: "Malignance".into() }]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Dead with no style started, holding Malignance as `copies` in one slot, with Rabadon's
    /// Deathcap after it in the core build: the overlay (the tracker in it, and what the loop
    /// compares before it publishes), and the "Live stats:" and "Dead:" lines.
    fn dead_holding_malignance(copies: u32) -> (Overlay, Vec<String>) {
        let dir = logs_dir(&format!("stack-{copies}"));
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        let mut list = styles();
        list.champions.get_mut(&1).unwrap().core_items.push(3089);
        list.items.insert(3089, "Rabadon's Deathcap".into());
        overlay_game(&mut r, &mut env, false, true);
        r.swap_styles(list, "built in", &[]);
        env.build_with(3, true, &[(3118, copies)]);
        r.tick(&mut env, t0);
        let overlay = r.overlay();
        let game = read_log(&dir, "game-");
        let lines = game
            .lines()
            .filter_map(|l| l.find("Live stats:").or_else(|| l.find("Dead:")).map(|at| l[at..].to_string()))
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        (overlay, lines)
    }

    #[test]
    fn a_stacked_item_counts_as_owned_once_in_the_tracker_and_the_logs() {
        let one = dead_holding_malignance(1);
        let combo = one.0.combo.as_ref().expect("the tracker while dead");
        assert_eq!(
            combo.items,
            vec![Item { id: 3089, name: "Rabadon's Deathcap".into() }],
            "Malignance owned"
        );
        assert_eq!(
            one.1,
            vec!["Live stats: abilityHaste, critChance", "Dead: Core build; buy Rabadon's Deathcap"]
        );
        // The same overlay, so a stack alone publishes nothing new.
        assert_eq!(dead_holding_malignance(2), one, "two copies in one slot read as one owned item");
    }

    /// Weapon of Destiny picked from the left card at level 3, then dead holding `held` (each id with
    /// its copies, one slot). Annie's Weapon of Destiny item is Rabadon's Deathcap, Zhonya's
    /// Hourglass follows Malignance in her core build, and the list has each item's gold: the
    /// overlay, and the "Live stats:" and "Dead:" lines, as `dead_holding_malignance` gives them.
    fn dead_after_weapon_of_destiny(name: &str, held: &[(i64, u32)]) -> (Overlay, Vec<String>) {
        let dir = logs_dir(name);
        let ocr = Script(std::cell::RefCell::new(vec![
            line("Weapon of Destiny", 0.26),
            line("Sneakerhead", 0.5),
            line("Symphony of War", 0.74),
        ]));
        let t0 = Instant::now();
        let mut pack = pack();
        let wod = Augment { id: 3081, name: "Weapon of Destiny".into(), rarity: Rarity::Gold, tags: vec![] };
        pack.augments.push(wod);
        let mut list = styles();
        let annie = list.champions.get_mut(&1).unwrap();
        (annie.wod, annie.core_items) = (vec![3089], vec![3118, 3157]);
        list.items.extend([
            (3089, "Rabadon's Deathcap".to_string()),
            (3157, "Zhonya's Hourglass".to_string()),
            (1058, "Needlessly Large Rod".to_string()),
        ]);
        list.item_gold.extend([(3089, 3500), (3118, 2700), (3157, 3250), (1058, 1200)]);
        let mut r = Runner::new(&ocr, pack, &dir, t0);
        r.swap_styles(list, "built in", &[]);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.build(3, false);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(500, 450)];
        r.tick(&mut env, ms(t0, 200));
        let at = close_cards(&mut r, &mut env, t0, 200);
        env.build_with(3, true, held);
        r.tick(&mut env, ms(t0, at + 2000));
        let copies = held.iter().map(|(_, n)| *n as usize).sum();
        assert_eq!(r.build.as_ref().map(|(b, _)| b.items.len()), Some(copies), "each copy held");
        let overlay = r.overlay();
        let game = read_log(&dir, "game-");
        assert!(game.contains("Picked Weapon of Destiny"), "{game}");
        let lines = game
            .lines()
            .filter_map(|l| l.find("Live stats:").or_else(|| l.find("Dead:")).map(|at| l[at..].to_string()))
            .collect();
        let _ = std::fs::remove_dir_all(&dir);
        (overlay, lines)
    }

    #[test]
    fn two_components_in_one_slot_dont_make_a_finished_item_for_weapon_of_destiny() {
        // Two Needlessly Large Rods cost 2,400 gold together, but neither is a finished item.
        let one = dead_after_weapon_of_destiny("wod-rod-1", &[(1058, 1)]);
        let combo = one.0.combo.as_ref().expect("the tracker while dead");
        let ids: Vec<i64> = combo.items.iter().map(|i| i.id).collect();
        assert_eq!((combo.destiny, ids), (true, vec![3089, 3118, 3157]), "the Weapon of Destiny item first");
        // The same overlay and lines, so a stack alone publishes nothing new.
        assert_eq!(dead_after_weapon_of_destiny("wod-rod-2", &[(1058, 2)]), one, "two in one slot");
    }

    #[test]
    fn the_dead_line_names_the_weapon_of_destiny_item() {
        let (_, lines) = dead_after_weapon_of_destiny("wod-dead", &[]);
        let dead = "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance, Zhonya's Hourglass";
        assert_eq!(lines, vec!["Live stats: abilityHaste, critChance", dead]);
        // A finished item held: Weapon of Destiny has done its work, and nothing is marked.
        let (_, lines) = dead_after_weapon_of_destiny("wod-dead-done", &[(3118, 1)]);
        assert_eq!(lines[1], "Dead: Core build; buy Zhonya's Hourglass");
    }

    /// A path row of `items`, each (id, name, owned), with `lift`.
    fn path_row(items: &[(i64, &str, bool)], lift: Option<i16>) -> PathRow {
        let items =
            items.iter().map(|&(id, name, owned)| RowItem { item: Item { id, name: name.into() }, owned });
        PathRow { items: items.collect(), lift }
    }

    #[test]
    fn the_dead_line_names_both_rows_with_their_lifts() {
        let unnamed = |id: i64| format!("item {id}");
        let tail = [
            (3085, "Runaan's Hurricane", false),
            (3031, "Infinity Edge", false),
            (3033, "Mortal Reminder", false),
        ];
        let row = |first: (i64, &'static str, bool), lift| {
            path_row(&[first].into_iter().chain(tail).collect::<Vec<_>>(), Some(lift))
        };
        let jinx = Dead {
            title: "Core build".into(),
            items: vec![3032, 3085, 3031, 3033],
            rows: vec![row((3032, "Yun Tal Wildarrows", false), 34), row((6676, "The Collector", false), 25)],
        };
        assert_eq!(
            dead_line(&jinx, None, unnamed),
            "Dead: Core build; buy Yun Tal Wildarrows, Runaan's Hurricane, Infinity Edge, Mortal Reminder \
             (+3.4%); or The Collector, Runaan's Hurricane, Infinity Edge, Mortal Reminder (+2.5%)"
        );
        // One row: no "; or". A lift below zero has a true minus.
        let one = Dead { rows: vec![row((3032, "Yun Tal Wildarrows", false), -14)], ..jinx.clone() };
        assert_eq!(
            dead_line(&one, None, unnamed),
            "Dead: Core build; buy Yun Tal Wildarrows, Runaan's Hurricane, Infinity Edge, Mortal Reminder \
             (\u{2212}1.4%)"
        );
    }

    #[test]
    fn the_dead_line_leaves_out_what_you_own_and_a_style_row_has_no_lift() {
        let unnamed = |id: i64| format!("item {id}");
        let owned = Dead {
            title: "Core build".into(),
            items: vec![],
            rows: vec![
                path_row(&[(3118, "Malignance", true), (3089, "Rabadon's Deathcap", true)], Some(34)),
                path_row(&[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", true)], Some(0)),
            ],
        };
        assert_eq!(
            dead_line(&owned, None, unnamed),
            "Dead: Core build; buy all owned (+3.4%); or Luden's Companion (0.0%)"
        );
        let style = Dead {
            title: "Punch loop · haste 85 / 135".into(),
            items: vec![3118],
            rows: vec![
                path_row(&[(3118, "Malignance", false)], None),
                path_row(
                    &[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", false)],
                    Some(25),
                ),
            ],
        };
        assert_eq!(
            dead_line(&style, None, unnamed),
            "Dead: Punch loop · haste 85 / 135; buy Malignance; or Luden's Companion, Rabadon's Deathcap \
             (+2.5%)"
        );
    }

    #[test]
    fn the_dead_line_marks_weapon_of_destiny_s_item_on_the_first_row_only() {
        let unnamed = |id: i64| format!("item {id}");
        let dead = Dead {
            title: "Core build".into(),
            items: vec![3089, 3118],
            rows: vec![
                path_row(&[(3089, "Rabadon's Deathcap", false), (3118, "Malignance", false)], Some(34)),
                path_row(
                    &[(6655, "Luden's Companion", false), (3089, "Rabadon's Deathcap", false)],
                    Some(25),
                ),
            ],
        };
        assert_eq!(
            dead_line(&dead, Some(3089), unnamed),
            "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance (+3.4%); or Luden's Companion, \
             Rabadon's Deathcap (+2.5%)"
        );
    }

    #[test]
    fn without_rows_the_dead_line_is_as_before() {
        let named = |id: i64| match id {
            3089 => "Rabadon's Deathcap".to_string(),
            3118 => "Malignance".to_string(),
            _ => format!("item {id}"),
        };
        let dead = Dead { title: "Core build".into(), items: vec![3089, 3118], rows: vec![] };
        assert_eq!(dead_line(&dead, None, named), "Dead: Core build; buy Rabadon's Deathcap, Malignance");
        assert_eq!(
            dead_line(&dead, Some(3089), named),
            "Dead: Core build; buy Rabadon's Deathcap (Destiny), Malignance"
        );
        let none = Dead { title: "Punch loop".into(), items: vec![], rows: vec![] };
        assert_eq!(dead_line(&none, None, named), "Dead: Punch loop");
    }

    #[test]
    fn dead_with_item_paths_the_game_log_names_both_rows() {
        let dir = logs_dir("dead-paths");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        r.swap_styles(path_styles(), "built in", &[]);
        env.build_with(3, true, &[(3118, 1)]);
        r.tick(&mut env, t0);
        let combo = r.overlay().combo.expect("the tracker while dead");
        assert_eq!(combo.rows.len(), 2, "{combo:?}");
        let game = read_log(&dir, "game-");
        let dead: Vec<&str> = game.lines().filter_map(|l| l.find("Dead:").map(|at| &l[at..])).collect();
        assert_eq!(
            dead,
            vec![
                "Dead: Core build; buy Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+3.4%); or \
                 Luden's Companion, Rabadon's Deathcap, Zhonya's Hourglass, Void Staff (+2.5%)"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_cards_win_over_the_panel_while_dead() {
        let dir = logs_dir("overlay-dead-cards");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, true);
        r.tick(&mut env, t0);
        let o = r.overlay();
        assert_eq!((o.cards.len(), o.combo), (3, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_equal_ticks_publish_the_overlay_once() {
        let dir = logs_dir("overlay-once");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, true, false);
        // The window starts with nothing to show.
        let mut shown = Some(Overlay::default());
        let published = std::cell::RefCell::new(Vec::new());
        let mut publish = |o: &Overlay| published.borrow_mut().push(o.clone());
        for at in [0, 200, 400] {
            r.tick(&mut env, ms(t0, at));
            publish_changed(&mut shown, r.overlay(), &mut publish);
        }
        assert_eq!(published.borrow().len(), 1);
        assert_eq!(published.borrow()[0].cards.len(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_once_per_game_that_a_full_read_found_cards_the_pixel_check_missed() {
        let dir = logs_dir("pixel-missed");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        // Cards up that the pixel check doesn't see.
        env.screen = Some(capture_of(&screen_with_cards(false)).0);
        let mut now = t0;
        while now < ms(t0, 29_000) {
            now = r.tick(&mut env, now);
        }
        assert!(!r.tracker.cards_up());
        while now < ms(t0, 31_000) {
            now = r.tick(&mut env, now);
        }
        assert!(r.tracker.cards_up(), "the full read at 30 s found them");
        // They close; then another screen the pixel check misses.
        ocr.0.borrow_mut().clear();
        while now < ms(t0, 50_000) {
            now = r.tick(&mut env, now);
        }
        assert!(!r.tracker.cards_up());
        *ocr.0.borrow_mut() = three_cards().0.unwrap();
        while now < ms(t0, 85_000) {
            now = r.tick(&mut env, now);
        }
        assert!(r.tracker.cards_up(), "the next full read found them too");
        let said = "Cards read though the pixel check missed them";
        let game = read_log(&dir, "game-");
        assert_eq!(game.matches(said).count(), 1, "{game}");
        // The game ends and another starts, on the same screen: said again, once.
        env.session("EndOfGame", 2400, 77);
        while now < ms(t0, 90_000) {
            now = r.tick(&mut env, now);
        }
        env.session("InProgress", 2400, 78);
        while now < ms(t0, 130_000) {
            now = r.tick(&mut env, now);
        }
        assert!(r.tracker.cards_up(), "the second game's full read found them");
        let games = std::fs::read_dir(&dir)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("game-"))
            .count();
        assert_eq!(games, 2);
        let second = read_log(&dir, "game-");
        assert_eq!(second.matches(said).count(), 1, "{second}");
    }

    #[test]
    fn the_loop_wakes_every_tenth_of_a_second_while_the_overlay_shows_something() {
        let now = Instant::now();
        let later = ms(now, 2000);
        assert_eq!(sleep_for(later, now, false), Duration::from_secs(2), "nothing drawn: when due");
        assert_eq!(sleep_for(later, now, true), OVERLAY_TICK);
        assert_eq!(OVERLAY_TICK, Duration::from_millis(100));
        assert_eq!(sleep_for(ms(now, 80), now, true), Duration::from_millis(80), "due sooner");
        for drawn in [false, true] {
            assert_eq!(sleep_for(now, now, drawn), LOOP_REST, "a pass that's due at once still rests");
        }
    }

    #[test]
    fn only_the_long_waits_park_so_a_games_short_ones_keep_their_timing() {
        for short in [LOOP_REST, Duration::from_millis(80), OVERLAY_TICK] {
            assert!(!parks(short), "{short:?} sleeps");
        }
        for long in [OVERLAY_TICK + Duration::from_millis(1), DEAD_POLL_EVERY, POLL_EVERY, CLIENT_EVERY] {
            assert!(parks(long), "{long:?} parks");
        }
    }

    #[test]
    fn the_overlay_follows_league_s_window_at_every_tick_while_it_shows_something() {
        let dir = logs_dir("overlay-follows");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        overlay_game(&mut r, &mut env, false, true);
        let next = r.tick(&mut env, t0);
        assert!(r.overlay().combo.is_some());
        assert!(next > ms(t0, 200), "no look and no poll due for the next two ticks");
        env.window = Some(Window { rect: CLIENT, foreground: false });
        r.tick(&mut env, ms(t0, 100));
        assert_eq!(r.overlay(), Overlay::default(), "alt-tab");
        let moved = Rect { x: 300, y: 0, ..CLIENT };
        env.window = Some(Window { rect: moved, foreground: true });
        r.tick(&mut env, ms(t0, 200));
        assert_eq!(r.overlay().client, moved);
        assert!(r.overlay().combo.is_some());
        assert_eq!(env.asked.iter().filter(|a| *a == "capture").count(), 1, "one look, at the start");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_s_end_clears_the_overlay() {
        let dir = logs_dir("overlay-game-end");
        let ocr = three_cards();
        for (cards, dead) in [(true, false), (false, true)] {
            let t0 = Instant::now();
            let mut r = Runner::new(&ocr, pack(), &dir, t0);
            let mut env = FakeEnv::default();
            overlay_game(&mut r, &mut env, cards, dead);
            let mut shown = Some(Overlay::default());
            let published = std::cell::RefCell::new(Vec::new());
            let mut publish = |o: &Overlay| published.borrow_mut().push(o.clone());
            r.tick(&mut env, t0);
            publish_changed(&mut shown, r.overlay(), &mut publish);
            // League's window stays open on the end-of-game screen.
            env.session("EndOfGame", 2400, 77);
            r.tick(&mut env, ms(t0, 2000));
            publish_changed(&mut shown, r.overlay(), &mut publish);
            let published = published.into_inner();
            assert_eq!(published.len(), 2, "cards {cards}, dead {dead}");
            assert_eq!((published[0].cards.len(), published[0].combo.is_some()), (3 * cards as usize, dead));
            assert_eq!(published[1], Overlay::default(), "cards {cards}, dead {dead}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_unknown_pick_line_counts_the_clicks_outside_the_cards() {
        let dir = logs_dir("clicks");
        let ocr = Script(std::cell::RefCell::new(three_cards().0.unwrap()));
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        env.clicks = vec![(960, 760), (100, 100)];
        r.tick(&mut env, ms(t0, 500));
        // Hidden with no card clicked, then another screen.
        let at = hide(&mut r, &mut env, &ocr, t0, 500);
        *ocr.0.borrow_mut() = vec![line("Blade Waltz", 0.26), line("Mystic Punch", 0.5)];
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        tick_until(&mut r, &mut env, t0, at, at + 500);
        let game = read_log(&dir, "game-");
        assert!(
            game.contains("Cards closed without a click on a card (2 clicks elsewhere): unknown pick"),
            "{game}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_match_history_check_waits_out_a_client_that_is_restarting() {
        let dir = logs_dir("restart");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, t0);
        env.session("EndOfGame", 2400, 77);
        r.tick(&mut env, ms(t0, 2000));
        // The client goes away for the first try (at 6 s) and is back for the second (at 16 s).
        env.lock = None;
        env.lcu.clear();
        let mut now = ms(t0, 3000);
        while now < ms(t0, 12_000) {
            now = r.tick(&mut env, now);
        }
        env.lock = Some(lock());
        env.lcu.insert(CURRENT_SUMMONER.into(), (200, r#"{"puuid":"p-me"}"#.into()));
        env.lcu.insert(
            "/lol-match-history/v1/games/77".into(),
            (
                200,
                r#"{"participantIdentities":[{"participantId":3,"player":{"puuid":"p-me"}}],
                    "participants":[{"participantId":3,"stats":{"playerAugment1":2}}]}"#
                    .into(),
            ),
        );
        env.session("EndOfGame", 2400, 77);
        while now < ms(t0, 30_000) {
            now = r.tick(&mut env, now);
        }
        let game = read_log(&dir, "game-");
        assert!(game.contains("Pick check, game 77"), "{game}");
        assert!(!game.contains("didn't have game"), "{game}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_game_s_pick_check_looks_for_the_account_that_played_it() {
        let dir = logs_dir("two-accounts");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        // Game 77 on one account, then game 78 on another, signed in to the same client.
        for (g, (id, puuid)) in [(77, "p-one"), (78, "p-two")].into_iter().enumerate() {
            let at = g as u64 * 60_000;
            env.lcu.insert(CURRENT_SUMMONER.into(), (200, format!(r#"{{"puuid":"{puuid}"}}"#)));
            let history = format!(
                r#"{{"participantIdentities":[{{"participantId":3,"player":{{"puuid":"{puuid}"}}}}],
                    "participants":[{{"participantId":3,"stats":{{"playerAugment1":2}}}}]}}"#
            );
            env.lcu.insert(format!("/lol-match-history/v1/games/{id}"), (200, history));
            env.session("InProgress", 2400, id);
            r.tick(&mut env, ms(t0, at));
            env.session("EndOfGame", 2400, id);
            // The first try at the match history, 4 s after the end.
            let mut now = ms(t0, at + 2000);
            while now < ms(t0, at + 8000) {
                now = r.tick(&mut env, now);
            }
            let game = read_log(&dir, "game-");
            assert!(
                game.contains(&format!("Pick check, game {id}: 0 of 0 picks match")),
                "game {id}:\n{game}"
            );
        }
        let reads = env.asked.iter().filter(|a| *a == CURRENT_SUMMONER).count();
        assert_eq!(reads, 2, "the account is read once a game");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clearing_the_logs_keeps_this_games_log_and_leaves_augur_log_one_line() {
        let dir = logs_dir("clear");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        // Earlier runs' and games' files, and one Augur doesn't make.
        for (name, bytes) in [
            ("game-000000000000001.log", 1000),
            ("augur.old.log", 500),
            ("band-000000000000002.png", 300),
            ("notes.txt", 10),
        ] {
            std::fs::write(dir.join(name), vec![b'x'; bytes]).unwrap();
        }
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.session("InProgress", 2400, 0);
        r.tick(&mut env, t0);
        let games = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.starts_with("game-"))
                .collect();
            v.sort();
            v
        };
        let this_game = games().pop().expect("this game's log");
        assert_ne!(this_game, "game-000000000000001.log");
        assert_eq!(r.view().cleared, 0);
        r.clear_logs();
        assert_eq!(games(), std::slice::from_ref(&this_game), "only this game's log is left");
        assert!(dir.join("notes.txt").exists() && !dir.join("augur.old.log").exists());
        assert!(!dir.join("band-000000000000002.png").exists());
        let augur = std::fs::read_to_string(dir.join("augur.log")).unwrap();
        assert_eq!(augur.lines().count(), 1, "{augur}");
        // Three deleted, and augur.log emptied.
        assert!(augur.trim_end().ends_with("Logs cleared: 4 files, 0.0 MB"), "{augur}");
        assert_eq!(r.view().cleared, 1, "the main window sees it");
        // This game's log goes on, and so does augur.log.
        r.say("After the clear");
        assert!(read_log(&dir, &this_game).contains("After the clear"));
        assert_eq!(std::fs::read_to_string(dir.join("augur.log")).unwrap().lines().count(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_once_a_game_that_league_took_too_long_to_answer() {
        let dir = logs_dir("deadline");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        let line = "The game's data took over 0.75 s to answer; Augur keeps trying";
        let said = |dir: &Path| {
            (read_log(dir, "game-").matches(line).count(), read_log(dir, "augur.log").matches(line).count())
        };
        // No game id, so each game's log closes at its end.
        env.session("InProgress", 2400, 0);
        r.tick(&mut env, t0);
        // The Live Client refuses at first: that's no slow answer.
        assert_eq!(said(&dir), (0, 0));
        // Then it runs out its deadline at every poll, and so does the window mode read at 10 s.
        env.timed_out = vec![LIVE_DATA.into(), GAME_SETTINGS.into()];
        for s in 1..=5 {
            r.tick(&mut env, ms(t0, s * 2000));
        }
        assert_eq!(env.asked.iter().filter(|a| *a == GAME_SETTINGS).count(), 2, "{:?}", env.asked);
        assert_eq!(said(&dir), (1, 1), "once a game");
        env.timed_out.clear();
        env.session("EndOfGame", 2400, 0);
        r.tick(&mut env, ms(t0, 12_000));
        // The next game: the client's session read runs out its deadline once.
        env.session("InProgress", 2400, 0);
        r.tick(&mut env, ms(t0, 14_000));
        env.timed_out = vec![SESSION.into()];
        r.tick(&mut env, ms(t0, 16_000));
        env.timed_out.clear();
        r.tick(&mut env, ms(t0, 18_000));
        assert_eq!(r.status(), Status::InGame);
        assert_eq!(said(&dir), (1, 2), "said again in the next game");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_twenty_game_logs() {
        let dir = logs_dir("keep");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        for g in 0..22u64 {
            env.session("InProgress", 2400, 0);
            r.tick(&mut env, ms(t0, g * 10_000));
            env.session("EndOfGame", 2400, 0);
            r.tick(&mut env, ms(t0, g * 10_000 + 2000));
            std::thread::sleep(Duration::from_millis(2));
        }
        let games = std::fs::read_dir(&dir)
            .unwrap()
            .filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().starts_with("game-"))
            .count();
        assert_eq!(games, 20);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_logs_folder_that_cant_be_made_leaves_the_logs_off_and_the_game_followed() {
        let root = logs_dir("logs-off");
        std::fs::create_dir_all(&root).unwrap();
        // A regular file in the logs folder's path: the folder can't be made.
        std::fs::write(root.join("file"), "not a folder").unwrap();
        let dir = root.join("file").join("logs");
        let ocr = three_cards();
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        assert_eq!(r.view().data, "Patch 16.22 · logs off");
        r.swap_styles(styles(), "built in", &[]);
        assert_eq!(r.view().data, "Patch 16.22 · 1 play style · logs off");
        let mut env = FakeEnv::default();
        in_mayhem_game(&mut env);
        env.lcu.insert(GAME_SETTINGS.into(), (200, r#"{"General":{"WindowMode":2}}"#.into()));
        env.screen = Some(capture_of(&screen_with_cards(true)).0);
        r.tick(&mut env, t0);
        assert_eq!(r.status(), Status::ReadingCards);
        assert!(r.game_log.is_none(), "no game log either");
        env.clicks = vec![(960, 450)];
        r.tick(&mut env, ms(t0, 200));
        close_cards(&mut r, &mut env, t0, 200);
        assert_eq!(r.tracker.picks(), &[Pick::Known(2)]);
        assert!(!dir.exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The names of the files in `dir`, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn the_last_run_s_augur_log_is_kept_as_augur_old_log() {
        let dir = logs_dir("last-run");
        std::fs::create_dir_all(&dir).unwrap();
        let (log, old) = (dir.join("augur.log"), dir.join("augur.old.log"));
        // Each line past its date and time.
        let lines = |p: &Path| -> Vec<String> {
            std::fs::read_to_string(p).unwrap().lines().map(|l| l[20..].to_string()).collect()
        };
        std::fs::write(&log, "2026-12-05 21:04:09 the last run stopped here\n").unwrap();
        let ocr = FakeOcr(None);
        let mut r = Runner::new(&ocr, pack(), &dir, Instant::now());
        r.say("this run");
        assert_eq!(lines(&old), ["the last run stopped here"]);
        assert_eq!(lines(&log), ["this run"]);
        // The next start keeps this run's lines in its place.
        drop(r);
        Runner::new(&ocr, pack(), &dir, Instant::now()).say("the next run");
        assert_eq!(lines(&old), ["this run"]);
        assert_eq!(lines(&log), ["the next run"]);
        // A last log that can't be moved aside (a folder in the way) is started over.
        std::fs::remove_file(&old).unwrap();
        std::fs::create_dir(&old).unwrap();
        Runner::new(&ocr, pack(), &dir, Instant::now()).say("a run after that");
        assert_eq!(lines(&log), ["a run after that"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clock_set_back_keeps_the_new_games_logs() {
        let dir = logs_dir("clock-back");
        std::fs::create_dir_all(&dir).unwrap();
        // Twenty game logs from later than now: the clock was set back since.
        let later: Vec<String> = (0..20).map(|i| format!("game-9{i:014}.log")).collect();
        for name in &later {
            std::fs::write(dir.join(name), "later\n").unwrap();
        }
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        // Two games, each with no game id, so its log closes at its end.
        for g in 0..2 {
            env.session("InProgress", 2400, 0);
            r.tick(&mut env, ms(t0, g * 10_000));
            env.session("EndOfGame", 2400, 0);
            r.tick(&mut env, ms(t0, g * 10_000 + 2000));
        }
        let games: Vec<String> = names(&dir).into_iter().filter(|n| n.starts_with("game-")).collect();
        assert_eq!(games.len(), 20, "{games:?}");
        assert_eq!(games[..18], later[2..], "the two oldest went");
        // The two games' logs sort last, in the order they were made, each from its first line.
        for name in &games[18..] {
            let game = std::fs::read_to_string(dir.join(name)).unwrap();
            assert_eq!(game.lines().next().map(|l| &l[20..]), Some("Mayhem game started"), "{name}: {game}");
            assert!(game.contains("Game over"), "{name}: {game}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_game_log_rolls_over_at_the_cap_like_augur_log() {
        let dir = logs_dir("game-cap");
        let ocr = FakeOcr(None);
        let t0 = Instant::now();
        let mut r = Runner::new(&ocr, pack(), &dir, t0).with_log_cap(300);
        let mut env = FakeEnv { lock: Some(lock()), ..FakeEnv::default() };
        env.session("InProgress", 2400, 77);
        r.tick(&mut env, t0);
        for i in 0..40 {
            r.say(&format!("a line in the game, number {i:02}"));
        }
        let games: Vec<String> = names(&dir).into_iter().filter(|n| n.starts_with("game-")).collect();
        assert_eq!(games.len(), 2, "{games:?}");
        assert!(games[1].ends_with(".old.log") && games[1].starts_with(games[0].trim_end_matches(".log")));
        let text = std::fs::read_to_string(dir.join(&games[0])).unwrap();
        assert!(text.len() < 300 + 60, "{} bytes", text.len());
        assert!(text.ends_with(" a line in the game, number 39\n"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
