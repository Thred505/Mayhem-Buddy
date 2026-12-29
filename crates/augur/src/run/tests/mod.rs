use super::*;
use crate::watch::tests::{FakeOcr, capture_of, line, screen_sized, screen_with_cards};
use augur_core::builds::{PathRow, RowItem};
use augur_core::geometry::{Layout, card_frames};
use augur_core::lobby::SpellPair;
use augur_core::overlay::{Grade, Item};
use augur_core::pack::{Augment, Champion, Rarity};
use augur_core::reader::Warm;
use augur_core::styles::{BuildOption, Family, FourthItem, ItemPath, Refreshed, StartSet};
use std::collections::{BTreeMap, HashMap};

mod client;
mod game;
mod gl;
mod idle;
mod labels;
mod overlay;
mod per_game;
mod reader;
mod spells;
mod start;
mod triggers;
mod why;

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
    /// How long each capture takes; none by default.
    pub capture_takes: Duration,
    /// How many times a game's end let go of the captures.
    pub released: usize,
    pub clicks: Vec<(i32, i32)>,
    /// A click put in during a capture (how many captures so far, this one too): a click made
    /// while a look is under way.
    pub click_on_capture: Option<(usize, (i32, i32))>,
    pub listening: bool,
    /// The mouse hook is refused.
    pub refuse_hook: bool,
    /// Every request and capture, in order.
    pub asked: Vec<String>,
    /// Paths whose requests, on either API, run out the game loop's deadline.
    pub timed_out: Vec<String>,
    /// Paths whose requests, on either API, can't connect within their share of the deadline.
    pub unconnected: Vec<String>,
    /// Path to (status, body) for a PATCH on the League Client API.
    pub patch: HashMap<String, (u16, String)>,
    /// The game's clock, in seconds, in each answer `level` and `build` write: 0 by default, which
    /// they write as `JUST_STARTED`.
    pub clock: f64,
    /// Mouse events the hook saw, and the most any one reached it after it happened, in ms:
    /// `hook_stats` returns them and starts again.
    pub hook_events: u64,
    pub hook_late: u32,
    /// The mouse moves a pixel at each `hook_hears` ask (a player moving it over the cards).
    pub mouse_moving: bool,
    /// The mouse hook counts no mouse event, as one Windows has dropped.
    pub hook_deaf: bool,
    /// How many times the hook was started (`listen_clicks(true)` while not listening).
    pub hook_starts: u32,
    /// The Windows env's view: whether a hook runs (the last start wasn't refused), the cursor, the
    /// hook's own event count, and both at the last ask.
    hooked: bool,
    cursor: (i32, i32),
    mouse_events: u64,
    heard: crate::run::Hearing,
    /// What `resources` returns.
    pub resources: Option<Resources>,
    /// What `memory` returns.
    pub memory: Option<Memory>,
    /// What `resources` returns first, one a call, before it falls back on `resources`: each of a
    /// game end's reads its own number.
    pub resources_after: std::collections::VecDeque<Resources>,
    /// What `trim_heaps` returns, and how many times it was called.
    pub trim: Option<Duration>,
    pub trims: usize,
    /// Where `resources` and `trim_heaps` note each call, in order with an `Engine`'s.
    pub steps: Option<Steps>,
    /// A game clock that runs, for the answers `level` and `build` write: set by `running`.
    pub game: Option<Running>,
    /// This PC's time of the pass in progress, which a running clock reads: `tick_at` sets it.
    pub now: Option<Instant>,
    /// What `holders` returns, how many times it was called, and the span each call was given.
    pub holders: Option<crate::holders::Holders>,
    pub holders_asked: usize,
    pub spans: Vec<Option<crate::holders::Span>>,
    /// What `outside_dlls` returns.
    pub outside: Option<(Vec<String>, Duration)>,
    /// What `counts` returns: the windows' work so far, as the test moves it.
    pub counts: Option<crate::counts::Counts>,
    /// What `allocation` returns, for any base, and how many times it was asked.
    pub arena: Option<crate::walk::AllocRead>,
    pub arena_reads: u32,
    /// What `overlay_shown` returns, how many times it was asked, and how long each ask takes.
    pub overlay_shown: Option<bool>,
    pub overlay_reads: u32,
    pub overlay_takes: Duration,
}

/// A game clock that runs with this PC's: `clock` s into the game at `from`, and what the answers'
/// events say of the game's start.
#[derive(Clone, Copy, Debug)]
pub struct Running {
    pub from: Instant,
    pub clock: f64,
    pub start: GameStart,
}

impl Running {
    /// `body`, an answer `level` or `build` wrote, with this clock at `now` for its `gameTime`, and
    /// an events list with GameStart first in it.
    fn write(&self, body: &str, now: Instant) -> String {
        let clock = self.clock.max(JUST_STARTED) + now.saturating_duration_since(self.from).as_secs_f64();
        let key = r#""gameTime":"#;
        assert!(!body.contains(r#""events""#), "an answer with its own events: {body}");
        let at =
            body.find(key).map(|i| i + key.len()).expect("a running clock needs an answer with a gameTime");
        let end = at + body[at..].find([',', '}']).unwrap_or(body.len() - at);
        let events = match self.start {
            GameStart::Listed(t) => format!(
                r#""events":{{"Events":[{{"EventID":0,"EventName":"GameStart","EventTime":{:?}}}]}},"#,
                t.as_secs_f64()
            ),
            GameStart::NotListed => r#""events":{"Events":[]},"#.to_string(),
            GameStart::NoEvents => String::new(),
        };
        format!("{{{events}{}{clock:?}{}", &body[1..at], &body[end..])
    }
}

impl FakeEnv {
    /// The local API's error for a request to `path` on `port` that ran out its deadline, or that
    /// couldn't connect within its share of it.
    fn failed(&self, port: u16, path: &str) -> Option<String> {
        use augur_core::localapi::{connect_share, no_connect_within, timed_out_after};
        let words = if self.timed_out.iter().any(|p| p == path) {
            timed_out_after(QUICK)
        } else if self.unconnected.iter().any(|p| p == path) {
            no_connect_within(connect_share(QUICK))
        } else {
            return None;
        };
        Some(format!("127.0.0.1:{port}{path}: {words}"))
    }
}

impl Env for FakeEnv {
    fn lockfile(&mut self) -> Option<Lockfile> {
        self.lock.clone()
    }
    fn lcu(&mut self, lock: &Lockfile, path: &str) -> Result<Response, String> {
        self.asked.push(path.to_string());
        if let Some(e) = self.failed(lock.port, path) {
            return Err(e);
        }
        match self.lcu.get(path) {
            Some((status, body)) => Ok(Response { status: *status, body: body.clone().into_bytes() }),
            None => Err(format!("{path}: connection refused")),
        }
    }
    fn live(&mut self, path: &str) -> Result<Response, String> {
        self.asked.push(path.to_string());
        if let Some(e) = self.failed(augur_core::localapi::LIVE_PORT, path) {
            return Err(e);
        }
        match &self.live {
            Some((status, body)) => {
                let body = match (self.game, self.now) {
                    (Some(game), Some(now)) => game.write(body, now),
                    (Some(_), None) => {
                        panic!("a running game clock needs this pass's time: tick with tick_at")
                    }
                    (None, _) => body.clone(),
                };
                Ok(Response { status: *status, body: body.into_bytes() })
            }
            None => Err("connection refused".into()),
        }
    }
    fn lcu_patch(&mut self, lock: &Lockfile, path: &str, json: &str) -> Result<Response, String> {
        self.asked.push(format!("PATCH {path} {json}"));
        if let Some(e) = self.failed(lock.port, path) {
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
    fn capture(&mut self, _r: Rect, into: &mut Vec<u8>) -> bool {
        self.asked.push("capture".into());
        if let Some((n, at)) = self.click_on_capture
            && self.asked.iter().filter(|a| *a == "capture").count() == n
        {
            self.clicks.push(at);
        }
        if !self.capture_takes.is_zero() {
            std::thread::sleep(self.capture_takes);
        }
        let Some(screen) = &self.screen else { return false };
        into.clear();
        into.extend_from_slice(screen);
        true
    }
    fn release_capture(&mut self) {
        self.released += 1;
    }
    fn listen_clicks(&mut self, on: bool) -> bool {
        // A start the way the Windows env makes one: only when it wasn't listening.
        if on && !self.listening {
            self.hook_starts += 1;
        }
        self.heard = crate::run::Hearing::default();
        // A stopped hook's clicks go with it, as the Windows env's do.
        if !on {
            self.clicks.clear();
        }
        self.listening = on;
        self.hooked = on && !self.refuse_hook;
        self.hooked
    }
    fn hook_hears(&mut self) -> bool {
        // No hook, nothing to hear: as the Windows env with none.
        if !self.hooked {
            return true;
        }
        // As the Windows env asks: the cursor, then the hook's count, against the last ask's.
        if self.mouse_moving {
            self.cursor.0 += 1;
            if !self.hook_deaf {
                self.mouse_events += 1;
            }
        }
        self.heard.ask(Some((self.cursor, self.mouse_events)))
    }
    fn clicks(&mut self) -> Vec<(i32, i32)> {
        std::mem::take(&mut self.clicks)
    }
    fn hook_stats(&mut self) -> (u64, u32) {
        (std::mem::take(&mut self.hook_events), std::mem::take(&mut self.hook_late))
    }
    fn resources(&mut self) -> Option<Resources> {
        note(&self.steps, "resources");
        self.resources_after.pop_front().or(self.resources)
    }
    fn memory(&mut self) -> Option<Memory> {
        self.memory.clone()
    }
    fn trim_heaps(&mut self) -> Result<Duration, String> {
        note(&self.steps, "trim");
        self.trims += 1;
        self.trim.ok_or_else(|| "refused".into())
    }
    fn holders(&mut self, span: Option<crate::holders::Span>) -> Option<crate::holders::Holders> {
        self.holders_asked += 1;
        self.spans.push(span);
        self.holders.clone()
    }
    fn outside_dlls(&mut self) -> Option<(Vec<String>, Duration)> {
        self.outside.clone()
    }
    fn counts(&mut self) -> Option<crate::counts::Counts> {
        self.counts
    }
    fn allocation(&mut self, _base: usize) -> Option<crate::walk::AllocRead> {
        self.arena_reads += 1;
        self.arena
    }
    fn overlay_shown(&mut self) -> Option<bool> {
        self.overlay_reads += 1;
        std::thread::sleep(self.overlay_takes);
        self.overlay_shown
    }
}

impl FakeEnv {
    /// The game's clock runs from `clock` s at `from`, with this PC's, and its GameStart is listed
    /// at 0.
    pub fn running(&mut self, from: Instant, clock: f64) {
        self.game = Some(Running { from, clock, start: GameStart::Listed(Duration::ZERO) });
    }
    pub fn session(&mut self, phase: &str, queue: i64, game_id: i64) {
        let body =
            format!(r#"{{"phase":"{phase}","gameData":{{"gameId":{game_id},"queue":{{"id":{queue}}}}}}}"#);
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

    /// The champion-select session with `champion` in your cell and `bench` on the bench, in the
    /// shape Augur reads (`benchEnabled`, `benchChampions`).
    pub fn benched(&mut self, champion: i64, bench: &[i64]) {
        let entries: Vec<String> =
            bench.iter().map(|id| format!(r#"{{"championId":{id},"isPriority":false}}"#)).collect();
        let body = format!(
            r#"{{"localPlayerCellId":2,"benchEnabled":true,"benchChampions":[{}],
                "myTeam":[{{"cellId":1,"championId":99}},{{"cellId":2,"championId":{champion}}}]}}"#,
            entries.join(",")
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

/// `styles()` with Archmage (2087) in Punch loop's core and Annie's target gone: a loop the list
/// has no maths for on her. Use it with `archmage_pack()`, or Archmage is fitted out of the core.
pub fn no_target_styles() -> StylePack {
    let mut styles = styles();
    styles.styles[0].core.push(2087);
    styles.styles[0].targets.clear();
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

/// `start_styles` with two starting sets for Annie: her starters (+0.4) and a better-winning Long
/// Sword and Guardian's Blade (+2.8).
pub fn two_start_styles() -> StylePack {
    let mut styles = start_styles();
    styles.champions.get_mut(&1).unwrap().starts = vec![
        StartSet { items: vec![1056, 1042, 1042, 2003], lift: 4 },
        StartSet { items: vec![1036, 3177], lift: 28 },
    ];
    styles.items.extend([(1036, "Long Sword".to_string()), (3177, "Guardian's Blade".to_string())]);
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
        version: 0,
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
        champion_rates: Default::default(),
    }
}

/// `pack()` with Archmage (2087) too, last as its id sorts.
pub fn archmage_pack() -> DataPack {
    let mut p = pack();
    p.augments.push(Augment { id: 2087, name: "Archmage".into(), rarity: Rarity::Gold, tags: vec![] });
    p
}

/// `pack()` with Kayle (10) and Zed (238) too, for the bench.
pub fn bench_pack() -> DataPack {
    let mut p = pack();
    p.champions.push(Champion { id: 10, name: "Kayle".into(), alias: "Kayle".into() });
    p.champions.push(Champion { id: 238, name: "Zed".into(), alias: "Zed".into() });
    // Sorted by id, as a loaded pack is: names are found by binary search.
    p.champions.sort_by_key(|c| c.id);
    // Annie's own win rate is 50.03 %, Kayle's 56.35 %; Zed has too few games for one.
    p.champion_rates = BTreeMap::from([(1, 5003), (10, 5635)]);
    p
}

/// A test's logs folder, `augur-test-run-{name}-{pid}` (`testkit::fresh_dir`): not made, gone
/// when the guard drops.
pub fn logs_dir(name: &str) -> crate::testkit::TempDir {
    crate::testkit::fresh_dir(&format!("run-{name}"))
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

/// This game's lines in augur.log: from its last "Mayhem game started" line on. Empty before a
/// game has started.
pub fn this_game(dir: &Path) -> String {
    let augur = read_log(dir, "augur.log");
    let Some(at) = augur.rfind(" Mayhem game started\n") else { return String::new() };
    let start = augur[..at].rfind('\n').map_or(0, |n| n + 1);
    augur[start..].to_string()
}

fn lock() -> Lockfile {
    Lockfile { port: 52314, password: "pw".into() }
}

/// The calls a game's end makes, in order, for the tests that check its steps: a `FakeEnv` and an
/// `Engine` given the same one note theirs in it.
pub type Steps = std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>;

fn note(steps: &Option<Steps>, step: &'static str) {
    if let Some(steps) = steps {
        steps.borrow_mut().push(step);
    }
}

/// `FakeOcr` with an engine made at a game's start (`ready`, answered from `script`, then with
/// `then`) and let go at its end (`release`). Without one made, it reads nothing.
pub struct Engine {
    pub ocr: FakeOcr,
    pub readies: std::cell::Cell<usize>,
    pub releases: std::cell::Cell<usize>,
    pub made: std::cell::Cell<bool>,
    /// Reads asked for while none was made: the game loop must make it first.
    pub reads_without: std::cell::Cell<usize>,
    pub script: std::cell::RefCell<std::collections::VecDeque<Ready>>,
    pub then: Ready,
    /// Where each call is noted, as "ready" and "release".
    pub steps: Option<Steps>,
    /// How long making an engine takes (slept in `ready` when it makes one); none by default.
    pub warm_for: std::cell::Cell<std::time::Duration>,
    /// An engine `release` can't let go (as with no language tag): it is asked, says no, and stays.
    pub holds_on: std::cell::Cell<bool>,
}

impl Engine {
    pub fn new(ocr: FakeOcr, script: &[Ready], then: Ready) -> Engine {
        let script = std::cell::RefCell::new(script.iter().copied().collect());
        let (readies, releases, reads_without) =
            (std::cell::Cell::new(0), std::cell::Cell::new(0), std::cell::Cell::new(0));
        let made = std::cell::Cell::new(false);
        Engine {
            ocr,
            readies,
            releases,
            made,
            reads_without,
            script,
            then,
            steps: None,
            warm_for: std::cell::Cell::new(Duration::ZERO),
            holds_on: std::cell::Cell::new(false),
        }
    }
}

impl Ocr for Engine {
    fn recognize(&self, bgra: &[u8], w: u32, h: u32) -> Option<Vec<augur_core::matcher::Line>> {
        if self.made.get() {
            return self.ocr.recognize(bgra, w, h);
        }
        self.reads_without.set(self.reads_without.get() + 1);
        None
    }
    fn max_side(&self) -> u32 {
        self.ocr.max_side()
    }
    fn ready(&self) -> Ready {
        note(&self.steps, "ready");
        self.readies.set(self.readies.get() + 1);
        if self.made.get() {
            return Ready::Already;
        }
        let ready = self.script.borrow_mut().pop_front().unwrap_or(self.then);
        self.made.set(matches!(ready, Ready::Made { .. }));
        if matches!(ready, Ready::Made { .. }) {
            std::thread::sleep(self.warm_for.get());
        }
        ready
    }
    fn release(&self) -> bool {
        note(&self.steps, "release");
        self.releases.set(self.releases.get() + 1);
        if self.holds_on.get() {
            return false;
        }
        self.made.replace(false)
    }
}

fn three_cards() -> FakeOcr {
    FakeOcr(Some(vec![line("Mystic Punch", 0.26), line("Sneakerhead", 0.5), line("Symphony of War", 0.74)]))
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
    area: Rect { x: 500, y: 100, w: 1280, h: 720 },
    work: Rect { x: 0, y: 0, w: 1920, h: 1040 },
    scale: 1.0,
    minimized: false,
    foreground: true,
};

/// A 1024x576 client (the client's smallest size) at 100 % on a 1920x1080 monitor, centred, with
/// no frame of Windows' own: its client area is the window.
pub const CLIENT_576: ClientWindow = ClientWindow {
    rect: Rect { x: 448, y: 232, w: 1024, h: 576 },
    area: Rect { x: 448, y: 232, w: 1024, h: 576 },
    work: Rect { x: 0, y: 0, w: 1920, h: 1040 },
    scale: 1.0,
    minimized: false,
    foreground: true,
};

fn in_mayhem_game(env: &mut FakeEnv) {
    env.lock = Some(lock());
    env.session("InProgress", 2400, 77);
    env.level(3);
    env.window = Some(Window { rect: Rect { x: 0, y: 0, w: 1920, h: 1080 }, foreground: true });
}

/// Take the cards away and keep looking at the cards-up pace for a second, until they count as
/// closed. Returns the time of the last look.
fn close_cards(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from_ms: u64) -> u64 {
    env.screen = Some(screen_of(env, false));
    let mut at = from_ms;
    for _ in 0..5 {
        at += 200;
        tick_at(r, env, ms(t0, at));
    }
    at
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
    let client = env.window.map_or(CLIENT, |w| w.rect);
    *ocr.0.borrow_mut() = read_on(client, three_cards().0.unwrap());
    env.screen = Some(screen_of(env, true));
}

/// League's screen at the game window's size (1080p without one), with the cards or not.
fn screen_of(env: &FakeEnv, cards: bool) -> Vec<u8> {
    let (w, h) = env.window.and_then(|w| w.rect.pixel_size()).unwrap_or((1920, 1080));
    capture_of(&screen_sized(w, h, cards)).0
}

/// League in front at `client`, with the cards on its screen or not.
fn at_client(env: &mut FakeEnv, client: Rect, cards: bool) {
    env.window = Some(Window { rect: client, foreground: true });
    env.screen = Some(screen_of(env, cards));
}

/// `lines`, placed for a 1080p capture, read on `client`: each title where its card sits there.
fn read_on(client: Rect, lines: Vec<augur_core::matcher::Line>) -> Vec<augur_core::matcher::Line> {
    let spread = 1536.0 * (client.h as f32 / 1080.0) / capture_rect(client).w as f32;
    lines.into_iter().map(|l| augur_core::matcher::Line { x: 0.5 + (l.x - 0.5) * spread, ..l }).collect()
}

/// A click on card `slot` of three, on League at `client`.
fn click_card(env: &mut FakeEnv, client: Rect, slot: usize) {
    let a = click_areas(client, Layout::Three)[slot];
    env.clicks = vec![(a.x + a.w / 2, a.y + a.h / 2)];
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

/// League's client area away from the screen's corner, so client-area and screen pixels differ.
const CLIENT: Rect = Rect { x: 100, y: 50, w: 1920, h: 1080 };

/// A 4:3 client, there too: the pick block can't clear the cards on it, so the plan and the why
/// go in the lines above them.
const LINES_CLIENT: Rect = Rect { x: 100, y: 50, w: 1440, h: 1080 };

/// In a Mayhem game at level 3 with the play styles, League in front at `CLIENT`, and the cards
/// on screen (or not).
fn overlay_game(r: &mut Runner, env: &mut FakeEnv, cards: bool, dead: bool) {
    overlay_game_at(r, env, CLIENT, cards, dead);
}

/// The same with League at `client`.
fn overlay_game_at(r: &mut Runner, env: &mut FakeEnv, client: Rect, cards: bool, dead: bool) {
    r.swap_styles(styles(), "built in", &[]);
    in_mayhem_game(env);
    env.build(3, dead);
    at_client(env, client, cards);
}

/// In a game at level 3 with a build from it and the styles swapped in: League at `client` with
/// three cards up, Mystic Punch picked (Punch loop starts), and level 7's cards read, Sneakerhead
/// and Blade Waltz. The time of the last pass, in ms after `t0`.
fn to_level7(r: &mut Runner, env: &mut FakeEnv, ocr: &Script, t0: Instant, client: Rect) -> u64 {
    *ocr.0.borrow_mut() = read_on(client, three_cards().0.unwrap());
    at_client(env, client, true);
    tick_at(r, env, t0);
    click_card(env, client, 0);
    tick_at(r, env, ms(t0, 200));
    let at = close_cards(r, env, t0, 200);
    assert_eq!(r.game.tracker.known(), [1], "Mystic Punch picked");
    *ocr.0.borrow_mut() = read_on(client, vec![line("Sneakerhead", 0.26), line("Blade Waltz", 0.5)]);
    env.build(7, false);
    env.screen = Some(screen_of(env, true));
    let level7 = 2000.max(at + 200);
    tick_until(r, env, t0, level7, level7 + 1_000);
    assert!(r.game.tracker.cards_up() && r.overlay().cards.len() == 2, "{:?}", r.overlay());
    level7 + 1_000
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
    tick_at(r, env, t0);
    env.clicks = vec![(CLIENT.x + 1300, CLIENT.y + 450)];
    tick_at(r, env, ms(t0, 200));
    let at = close_cards(r, env, t0, 200);
    ocr.0.borrow_mut().clear();
    at
}

/// Tick at the times the loop asks for, from `from` to `until` ms after `t0`, the last tick at
/// `until`. The times it asked for, in ms after `t0`.
fn tick_until(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, until: u64) -> Vec<u64> {
    let (mut at, mut asked) = (from, Vec::new());
    while at < until {
        let next = tick_at(r, env, ms(t0, at)).saturating_duration_since(t0).as_millis() as u64;
        asked.push(next);
        at = next.clamp(at + 1, until);
    }
    tick_at(r, env, ms(t0, until));
    asked
}

/// Tick every 50 ms from `from` until a look is made, at most until `cap` ms after `t0`. The time of the pass that
/// made it. A rule that never looks fails here, with the times, rather than hanging.
fn tick_until_look(r: &mut Runner, env: &mut FakeEnv, t0: Instant, from: u64, cap: u64) -> u64 {
    tick_while(r, env, t0, from, cap, "look", |_, env, before| looks(env) == before)
}

/// Tick every 50 ms from `from` while `waiting` says so, at most until `cap` ms; `what` names what it waits for.
fn tick_while(
    r: &mut Runner,
    env: &mut FakeEnv,
    t0: Instant,
    from: u64,
    cap: u64,
    what: &str,
    waiting: impl Fn(&Runner, &FakeEnv, usize) -> bool,
) -> u64 {
    let (before, mut at) = (looks(env), from);
    while waiting(r, env, before) {
        assert!(at < cap, "no {what} from {from} ms to {cap} ms after the start");
        at += 50;
        tick_at(r, env, ms(t0, at));
    }
    at
}

#[test]
#[should_panic(expected = "no look from 0 ms to 2000 ms")]
fn a_wait_for_a_look_stops_at_its_cap() {
    let dir = logs_dir("wait-cap");
    let ocr = Script(std::cell::RefCell::new(Vec::new()));
    let t0 = Instant::now();
    let mut r = Runner::new(&ocr, pack(), &dir, t0);
    let mut env = FakeEnv::default(); // no game: never a look
    tick_until_look(&mut r, &mut env, t0, 0, 2_000);
}

/// One pass at `now`, which a running game clock reads.
fn tick_at(r: &mut Runner, env: &mut FakeEnv, now: Instant) -> Instant {
    env.now = Some(now);
    r.tick(env, now)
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

/// The names of the files in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    names
}
