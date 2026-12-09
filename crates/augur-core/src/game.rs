//! The game watcher's rules: what League is doing, when a Mayhem game starts and ends, your
//! champion and level, how often the card reader looks, and when the starting items show. The
//! requests and the clock belong to the caller, so this runs on Linux. The phase grouping, the pick
//! levels and the scan pauses are Hexsight's, tuned in real games (adapted from Hexsight
//! (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md)).

use crate::notes::base_item;
use crate::pack::DataPack;
use crate::riot::{Live, MAYHEM_MODE, MAYHEM_QUEUE, Phase, Session, champion_of};
use std::time::{Duration, Instant};

/// The levels of the pick screens. A screen at another level is still seen: see `Pace`.
pub const PICK_LEVELS: [i64; 4] = [3, 7, 11, 15];
/// Failed session reads in a row before the phase counts as lost. One slow reply doesn't end a game.
const SESSION_MISSES: u32 = 3;
/// Live Client reads in a row without an answer before a game the session no longer vouches for
/// counts as over: the same grace as the session's.
const LIVE_MISSES: u32 = SESSION_MISSES;
/// The same before the game's first answer, while the client is closed ("Close client during
/// game"): the loading screen can take minutes. Counted from the game's start: about five minutes
/// from it at the game loop's 2 s pace.
const LOADING_MISSES: u32 = 150;
/// How often the card reader looks while the cards are up: a reroll shows within a fifth of a
/// second. A look at an unchanged title band costs a capture and a hash, no OCR.
pub const SCAN_CARDS: Duration = Duration::from_millis(200);
/// How often the card reader looks while a pick is owed (from the moment its level is reached
/// until it is recorded), while you're dead, and for `FAST_WINDOW` after a pick level or a pick.
/// The game holds a pick until your shop opens (at spawn, while dead, or in the fountain), so the
/// wait can be long, and a screen nobody expected comes while the shop is open too; a look without
/// cards costs a capture and the pixel check, no OCR.
pub const SCAN_FAST: Duration = Duration::from_millis(500);
/// How long the card reader stays fast after a pick level is reached or a pick is recorded: a
/// screen that follows a pick comes while the shop is still open.
pub const FAST_WINDOW: Duration = Duration::from_secs(5);
/// How often the card reader looks the rest of the game: a pick screen can come when nobody
/// expected it (a Headliner's extra screen, for one).
pub const HEARTBEAT: Duration = Duration::from_millis(1500);
/// The pace alive after the four normal picks: a fifth screen is rare.
pub const HEARTBEAT_FINISHED: Duration = Duration::from_secs(5);

/// What the tray will say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    WaitingForLeague,
    LeagueOpen,
    InLobby,
    InGame,
    ReadingCards,
    SetBorderless,
}

impl Status {
    pub fn text(self) -> &'static str {
        match self {
            Status::WaitingForLeague => "Waiting for League",
            Status::LeagueOpen => "League open",
            Status::InLobby => "In lobby",
            Status::InGame => "In game",
            Status::ReadingCards => "Reading cards",
            Status::SetBorderless => "Set League to Borderless",
        }
    }
}

/// The Mayhem game being played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Game {
    /// From the client's session, once it has one.
    pub id: Option<i64>,
    pub champion: Option<i64>,
    /// 0 until the game answers.
    pub level: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Started,
    Ended { id: Option<i64> },
    Champion(i64),
    Level(i64),
}

#[derive(Debug, Default)]
pub struct Watcher {
    client: bool,
    phase: Phase,
    misses: u32,
    queue: Option<i64>,
    game_id: Option<i64>,
    /// The game's mode from the Live Client, for a session that names no queue.
    mode: Option<String>,
    game: Option<Game>,
    /// The session no longer vouches for the game (failed reads, no session, or no client): the
    /// Live Client keeps it going while it answers.
    held: bool,
    /// This game's Live Client reads in a row without an answer, and whether it has answered.
    live_misses: u32,
    live_seen: bool,
}

impl Watcher {
    pub fn game(&self) -> Option<&Game> {
        self.game.as_ref()
    }

    /// Ask the Live Client: a game is running, and it is Mayhem or its queue isn't known yet.
    pub fn wants_live(&self) -> bool {
        self.phase == Phase::InGame && self.queue.is_none_or(|q| q == MAYHEM_QUEUE)
    }

    pub fn status(&self) -> Status {
        if self.game.is_some() {
            return Status::InGame;
        }
        if !self.client {
            return Status::WaitingForLeague;
        }
        match self.phase {
            Phase::Lobby | Phase::ChampSelect => Status::InLobby,
            _ => Status::LeagueOpen,
        }
    }

    /// The League client isn't running. A game the Live Client still answers for goes on, and a
    /// client that comes back gets its full grace of session reads.
    pub fn no_client(&mut self) -> Vec<Change> {
        self.client = false;
        if self.game.is_some() && self.live_holds() {
            (self.held, self.misses) = (true, 0);
            return vec![];
        }
        let ended = self.end();
        *self = Watcher::default();
        ended
    }

    /// One read of the client's gameflow session; `None` when the request failed.
    pub fn session(&mut self, read: Option<Session>) -> Vec<Change> {
        self.client = true;
        // No session during a game counts as a failed read: only a phase ends a game at once.
        let Some(s) = read.filter(|s| s.phase != Phase::None || self.game.is_none()) else {
            self.misses = self.misses.saturating_add(1);
            if self.misses < SESSION_MISSES {
                return vec![];
            }
            if self.game.is_some() && self.live_holds() {
                self.held = true;
                return vec![];
            }
            return self.lose_phase();
        };
        (self.misses, self.held) = (0, false);
        let in_game = s.phase == Phase::InGame;
        // In game, a read without a queue or id keeps the last one.
        self.queue = s.queue.or(if in_game { self.queue } else { None });
        self.game_id = s.game_id.or(if in_game { self.game_id } else { None });
        if !in_game {
            self.mode = None;
        }
        self.phase = s.phase;
        if let Some(g) = self.game.as_mut()
            && g.id.is_none()
        {
            g.id = self.game_id;
        }
        self.update()
    }

    /// One read of the Live Client; `None` when it didn't answer.
    pub fn live(&mut self, read: Option<&Live>, pack: &DataPack) -> Vec<Change> {
        let Some(live) = read else {
            self.live_misses = self.live_misses.saturating_add(1);
            if !self.held || self.live_holds() {
                return vec![];
            }
            // The game went quiet too: it is over.
            return if self.client { self.lose_phase() } else { self.no_client() };
        };
        self.mode = live.mode.clone();
        let mut out = self.update();
        (self.live_misses, self.live_seen) = (0, true);
        if let Some(g) = self.game.as_mut() {
            if g.champion.is_none()
                && let Some(c) = champion_of(pack, live)
            {
                g.champion = Some(c);
                out.push(Change::Champion(c));
            }
            if live.level > 0 && live.level != g.level {
                g.level = live.level;
                out.push(Change::Level(live.level));
            }
        }
        out
    }

    /// The client's queue decides; without one, the game's mode.
    fn mayhem(&self) -> bool {
        match self.queue {
            Some(q) => q == MAYHEM_QUEUE,
            None => self.mode.as_deref() == Some(MAYHEM_MODE),
        }
    }

    /// The Live Client still answers for the game: it answered within the last few reads. Before
    /// its first answer, a closed client waits out the loading screen; an open one has its session.
    fn live_holds(&self) -> bool {
        match (self.live_seen, self.client) {
            (true, _) => self.live_misses < LIVE_MISSES,
            (false, false) => self.live_misses < LOADING_MISSES,
            (false, true) => false,
        }
    }

    /// The session is lost: no phase, so no game.
    fn lose_phase(&mut self) -> Vec<Change> {
        self.phase = Phase::None;
        (self.queue, self.game_id, self.mode, self.held) = (None, None, None, false);
        self.update()
    }

    fn update(&mut self) -> Vec<Change> {
        let on = self.phase == Phase::InGame && self.mayhem();
        match (on, self.game.is_some()) {
            (true, false) => {
                self.game = Some(Game { id: self.game_id, ..Game::default() });
                (self.live_misses, self.live_seen) = (0, false);
                vec![Change::Started]
            }
            (false, true) => self.end(),
            _ => vec![],
        }
    }

    fn end(&mut self) -> Vec<Change> {
        self.game.take().map(|g| vec![Change::Ended { id: g.id }]).unwrap_or_default()
    }
}

/// Pick screens due by `level`.
pub fn picks_due(level: i64) -> usize {
    PICK_LEVELS.iter().filter(|&&l| level >= l).count()
}

/// What sets the card reader's pace: `Pace::of` decides it; the timing log names them in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// A pick is owed and you're alive, the first pick's at spawn included: `SCAN_FAST`.
    Owed,
    /// You're dead, as the Live Client says, a pick owed or not: your shop is open. A revive (an
    /// ally's, or an augment's) ends it as a respawn does: the next answer says alive. `SCAN_FAST`.
    Dead,
    /// Nothing owed, within `FAST_WINDOW` of a pick level or a pick: `SCAN_FAST`.
    Window,
    /// Alive with nothing owed: `HEARTBEAT`.
    Alive,
    /// Alive after the four normal picks: `HEARTBEAT_FINISHED`.
    Finished,
    /// The cards are up: `SCAN_CARDS`.
    Cards,
}

impl Pace {
    /// The pace at `level` with `recorded` picks so far; `window` while within `FAST_WINDOW` of a
    /// pick level or a pick. The cards up win, then dead, then a pick owed, then the window. `None`
    /// while the level isn't known.
    pub fn of(level: i64, recorded: usize, cards_up: bool, dead: bool, window: bool) -> Option<Pace> {
        if level <= 0 {
            return None;
        }
        Some(if cards_up {
            Pace::Cards
        } else if dead {
            Pace::Dead
        } else if picks_due(level) > recorded {
            Pace::Owed
        } else if window {
            Pace::Window
        } else if recorded >= PICK_LEVELS.len() {
            Pace::Finished
        } else {
            Pace::Alive
        })
    }

    /// The pause before the card reader's next look.
    pub fn pause(self) -> Duration {
        match self {
            Pace::Owed | Pace::Dead | Pace::Window => SCAN_FAST,
            Pace::Alive => HEARTBEAT,
            Pace::Finished => HEARTBEAT_FINISHED,
            Pace::Cards => SCAN_CARDS,
        }
    }
}

/// No pick screen seen for this long after the first pick before the starting items show.
pub const START_QUIET: Duration = Duration::from_secs(5);
/// The starting items show for this long at most.
pub const START_CAP: Duration = Duration::from_secs(90);
/// An unread look (the shop can read as one) holds the quiet gap open only this long after the pick.
pub const START_UNREAD_WINDOW: Duration = Duration::from_secs(20);
/// Items whose count goes up without a buy, by base id: Poro-Snax, Stealth Ward, Farsight
/// Alteration and Oracle Lens. The starting items never count them, unless they list them.
pub const NOT_A_BUY: [i64; 4] = [2052, 3340, 3363, 3364];
/// The potions, by base id: Health Potion, Refillable Potion and Corrupting Potion. The starting
/// items never list them, and one bought is neither on the list nor off it. Elixirs and wards
/// aren't potions.
pub const POTIONS: [i64; 3] = [2003, 2031, 2033];

/// What one card-reader look saw, for the starting items' quiet gap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// The cards read, or the pick tracker still has cards up: a pick screen.
    Cards,
    /// Cards seen but not read. Within `START_UNREAD_WINDOW` of the pick that's taken for a pick
    /// screen; after it, for the shop, which can look the same, so it counts as quiet.
    Unread,
    /// No pick screen.
    Quiet,
}

/// Why the starting items ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartGone {
    /// You hold every starting item.
    AllBought,
    /// You bought this item, and the starting items don't list it (a base id).
    OffList(i64),
    /// `START_CAP` passed.
    Cap,
    /// Every starting item is a potion: there's nothing to show.
    OnlyPotions,
}

/// How the starting items ended, once a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartEnd {
    /// They showed, then went.
    Gone(StartGone),
    /// A buy ended them before they showed (after the pick that armed them, or before a pick that
    /// would have), or every starting item is a potion.
    NotShown(StartGone),
}

/// What last held the quiet gap open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holder {
    Pick,
    Cards,
    Unread,
}

/// The quiet gap after the pick that armed the starting items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gap {
    /// That pick: the unread window counts from it.
    picked: Instant,
    /// When the gap was last held open, and by what.
    last: Instant,
    by: Holder,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StartPhase {
    /// No pick yet this game.
    #[default]
    Unarmed,
    /// A buy ended them before any pick, or every starting item is a potion: the first pick says
    /// why, if it would have armed them.
    Spent(StartGone),
    /// Waiting out the quiet gap.
    Waiting(Gap),
    /// Showing since this time.
    Shown(Instant, Gap),
    /// Ended, or never to show this game.
    Over,
}

/// When the starting items show, on this PC's clock: from the first quiet card-reader look at least
/// `START_QUIET` after the game's first pick (or after a later look that held the gap open), until
/// you hold every starting item, buy an item they don't list, or `START_CAP`, whichever comes
/// first. The items held count from the game's first answer, so a starter held then isn't listed;
/// an item off the list held then isn't a buy. Potions (`POTIONS`) are left out: never listed, never
/// a buy, and a start of only potions never shows. Ids are compared by base. One per game: the
/// caller starts a new one with each game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartWindow {
    /// The base ids held at the game's first answer, once per copy; `None` before it.
    baseline: Option<Vec<i64>>,
    /// The most copies of each id held at once, the baseline's included; one built into an item
    /// stays.
    held: Vec<i64>,
    /// The most copies of each id held beyond the baseline's: the buys, for the off-list test.
    bought: Vec<i64>,
    phase: StartPhase,
}

/// How many times `id` is in `ids`.
fn copies(ids: &[i64], id: i64) -> usize {
    ids.iter().filter(|i| **i == id).count()
}

impl StartWindow {
    /// One answer from the game: the item ids you hold, once per copy, and your champion's starting
    /// items. How they ended, when this answer ends them.
    pub fn answer(&mut self, items: &[i64], starters: &[i64], now: Instant) -> Option<StartEnd> {
        let listed = !starters.is_empty();
        // Potions are left out on both sides: never listed, and never a buy.
        let starters: Vec<i64> =
            starters.iter().map(|id| base_item(*id)).filter(|id| !POTIONS.contains(id)).collect();
        // Poro-Snax and the trinkets come and go without a buy, unless the start lists them.
        let now_held: Vec<i64> = items
            .iter()
            .map(|id| base_item(*id))
            .filter(|id| !POTIONS.contains(id))
            .filter(|id| !NOT_A_BUY.contains(id) || starters.contains(id))
            .collect();
        let baseline = self.baseline.get_or_insert_with(|| now_held.clone());
        // The most copies ever held, and beyond the baseline's: neither goes down.
        for id in &now_held {
            let n = copies(&now_held, *id);
            if copies(&self.held, *id) < n {
                self.held.push(*id);
            }
            if copies(&self.bought, *id) < n.saturating_sub(copies(baseline, *id)) {
                self.bought.push(*id);
            }
        }
        if let Some(cap) = self.capped(now) {
            return Some(cap);
        }
        if starters.is_empty() {
            // Nothing to show for this champion, and no wake. A start of only potions says so at
            // the first pick, as a buy before it does.
            self.phase = match self.phase {
                StartPhase::Unarmed | StartPhase::Spent(_) if listed => {
                    StartPhase::Spent(StartGone::OnlyPotions)
                }
                _ => StartPhase::Over,
            };
            return None;
        }
        let why = if starters.iter().all(|id| copies(&self.held, *id) >= copies(&starters, *id)) {
            StartGone::AllBought
        } else {
            StartGone::OffList(*self.bought.iter().find(|id| !starters.contains(id))?)
        };
        let (phase, end) = match self.phase {
            StartPhase::Unarmed => (StartPhase::Spent(why), None),
            StartPhase::Waiting(_) => (StartPhase::Over, Some(StartEnd::NotShown(why))),
            StartPhase::Shown(..) => (StartPhase::Over, Some(StartEnd::Gone(why))),
            phase => (phase, None),
        };
        self.phase = phase;
        end
    }

    /// A pick recorded at `level`. The game's first arms the starting items when it's the first pick
    /// level's, so an Augur started later in the game never shows them; a later one, before they
    /// show, holds the gap open. How they ended, when a buy (or a start of only potions) ended them
    /// before this first pick.
    pub fn picked(&mut self, level: i64, now: Instant) -> Option<StartEnd> {
        let first_level = level < PICK_LEVELS[1];
        let (phase, end) = match self.phase {
            StartPhase::Unarmed if first_level => {
                (StartPhase::Waiting(Gap { picked: now, last: now, by: Holder::Pick }), None)
            }
            StartPhase::Spent(why) if first_level => (StartPhase::Over, Some(StartEnd::NotShown(why))),
            StartPhase::Unarmed | StartPhase::Spent(_) => (StartPhase::Over, None),
            StartPhase::Waiting(gap) => {
                (StartPhase::Waiting(Gap { last: now, by: Holder::Pick, ..gap }), None)
            }
            phase => (phase, None),
        };
        self.phase = phase;
        end
    }

    /// One card-reader look, before they show: a pick screen holds the gap open, and the first
    /// quiet look at least `START_QUIET` after it was last held shows them.
    pub fn look(&mut self, look: Look, now: Instant) {
        let StartPhase::Waiting(gap) = self.phase else { return };
        let unread_holds = now.saturating_duration_since(gap.picked) < START_UNREAD_WINDOW;
        self.phase = match look {
            Look::Cards => StartPhase::Waiting(Gap { last: now, by: Holder::Cards, ..gap }),
            Look::Unread if unread_holds => StartPhase::Waiting(Gap { last: now, by: Holder::Unread, ..gap }),
            Look::Unread | Look::Quiet if now.saturating_duration_since(gap.last) >= START_QUIET => {
                StartPhase::Shown(now, gap)
            }
            Look::Unread | Look::Quiet => return,
        };
    }

    /// They show at `now`.
    pub fn showing(&self, now: Instant) -> bool {
        matches!(self.phase, StartPhase::Shown(at, _) if now < at + START_CAP)
    }

    /// When they go at the latest, while they show.
    pub fn ends(&self) -> Option<Instant> {
        match self.phase {
            StartPhase::Shown(at, _) => Some(at + START_CAP),
            _ => None,
        }
    }

    /// `Gone(Cap)` once `START_CAP` has passed since they showed, once.
    pub fn capped(&mut self, now: Instant) -> Option<StartEnd> {
        let end = self.ends()?;
        (now >= end).then(|| {
            self.phase = StartPhase::Over;
            StartEnd::Gone(StartGone::Cap)
        })
    }

    /// The base ids held at the game's first answer, once per copy, without the `NOT_A_BUY` items
    /// and the potions; `None` before it.
    pub fn baseline(&self) -> Option<&[i64]> {
        self.baseline.as_deref()
    }

    /// The base ids held since the game's first answer, once per copy: the most copies of each
    /// held at once, without the `NOT_A_BUY` items and the potions. What `combo::start` leaves off
    /// the list.
    pub fn held(&self) -> Vec<i64> {
        self.held.clone()
    }

    /// What last held the gap open, counted from the pick that armed them: "the pick", "a pick at
    /// +8.0 s", "cards at +3.0 s" or "unread at +12.0 s". `None` before that pick.
    pub fn gap_held_by(&self) -> Option<String> {
        let (StartPhase::Waiting(gap) | StartPhase::Shown(_, gap)) = self.phase else { return None };
        let at = format!("at +{:.1} s", gap.last.saturating_duration_since(gap.picked).as_secs_f64());
        Some(match gap.by {
            Holder::Pick if gap.last == gap.picked => "the pick".to_string(),
            Holder::Pick => format!("a pick {at}"),
            Holder::Cards => format!("cards {at}"),
            Holder::Unread => format!("unread {at}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;

    fn session(phase: Phase, queue: Option<i64>, game_id: Option<i64>) -> Option<Session> {
        Some(Session { phase, queue, game_id })
    }

    fn live(level: i64, mode: &str) -> Live {
        Live {
            mode: Some(mode.into()),
            level,
            champion_raw: "game_character_displayname_MonkeyKing".into(),
            champion_name: "Wukong".into(),
            ..Live::default()
        }
    }

    #[test]
    fn follows_a_mayhem_game_from_lobby_to_end() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        assert_eq!(w.status(), Status::WaitingForLeague);
        assert_eq!(w.session(session(Phase::None, None, None)), vec![]);
        assert_eq!(w.status(), Status::LeagueOpen);
        w.session(session(Phase::ChampSelect, Some(2400), None));
        assert_eq!(w.status(), Status::InLobby);
        assert!(!w.wants_live());
        assert_eq!(w.session(session(Phase::InGame, Some(2400), Some(77))), vec![Change::Started]);
        assert_eq!(w.status(), Status::InGame);
        assert!(w.wants_live());
        assert_eq!(w.game().unwrap().id, Some(77));
        assert_eq!(w.live(Some(&live(3, "KIWI")), &pack), vec![Change::Champion(62), Change::Level(3)]);
        assert_eq!(w.live(Some(&live(3, "KIWI")), &pack), vec![]);
        assert_eq!(w.live(None, &pack), vec![]);
        assert_eq!(w.game().unwrap().level, 3);
        assert_eq!(
            w.session(session(Phase::PostGame, Some(2400), Some(77))),
            vec![Change::Ended { id: Some(77) }]
        );
        assert_eq!(w.status(), Status::LeagueOpen);
        assert!(w.game().is_none());
    }

    #[test]
    fn another_queue_is_not_watched() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        assert_eq!(w.session(session(Phase::InGame, Some(450), Some(5))), vec![]);
        assert!(!w.wants_live());
        assert_eq!(w.live(Some(&live(3, "ARAM")), &pack), vec![]);
        assert_eq!(w.status(), Status::LeagueOpen);
    }

    #[test]
    fn a_game_without_a_queue_is_mayhem_when_the_game_says_kiwi() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        assert_eq!(w.session(session(Phase::InGame, None, None)), vec![]);
        assert!(w.wants_live(), "the queue isn't known: ask the game");
        assert_eq!(
            w.live(Some(&live(1, "KIWI")), &pack),
            vec![Change::Started, Change::Champion(62), Change::Level(1)]
        );
        // The session's id arrives late.
        w.session(session(Phase::InGame, None, Some(90)));
        assert_eq!(w.game().unwrap().id, Some(90));
    }

    #[test]
    fn one_failed_read_does_not_end_a_game_but_three_do() {
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(77)));
        assert_eq!(w.session(None), vec![]);
        assert_eq!(w.session(None), vec![]);
        assert_eq!(w.game().unwrap().id, Some(77));
        assert_eq!(w.session(None), vec![Change::Ended { id: Some(77) }]);
    }

    #[test]
    fn the_client_closing_after_the_game_quiet_ends_it() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(77)));
        // The game answered once and has gone quiet.
        w.live(Some(&live(3, "KIWI")), &pack);
        for _ in 0..LIVE_MISSES {
            w.live(None, &pack);
        }
        assert_eq!(w.no_client(), vec![Change::Ended { id: Some(77) }]);
        assert_eq!(w.status(), Status::WaitingForLeague);
        assert_eq!(w.no_client(), vec![]);
    }

    /// In game 77 at level 3, the game answering.
    fn in_game_77(pack: &DataPack) -> Watcher {
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(77)));
        w.live(Some(&live(3, "KIWI")), pack);
        w
    }

    #[test]
    fn failed_reads_and_no_session_keep_a_game_the_live_client_answers() {
        let pack = sample_pack();
        let mut w = in_game_77(&pack);
        for _ in 0..5 {
            assert_eq!(w.session(None), vec![]);
            assert_eq!(w.live(Some(&live(3, "KIWI")), &pack), vec![]);
        }
        // A 404 (no session) is no answer either.
        for _ in 0..5 {
            assert_eq!(w.session(Some(Session::default())), vec![]);
            assert_eq!(w.live(Some(&live(3, "KIWI")), &pack), vec![]);
        }
        assert_eq!(w.status(), Status::InGame);
        assert!(w.wants_live());
        // The session comes back: the same game goes on.
        assert_eq!(w.session(session(Phase::InGame, Some(2400), Some(77))), vec![]);
        assert_eq!(w.game().unwrap().level, 3);
    }

    #[test]
    fn a_game_ends_once_its_session_and_the_live_client_are_both_lost() {
        let pack = sample_pack();
        let mut w = in_game_77(&pack);
        for _ in 0..SESSION_MISSES {
            assert_eq!(w.session(None), vec![]);
        }
        for _ in 1..LIVE_MISSES {
            assert_eq!(w.live(None, &pack), vec![]);
        }
        assert_eq!(w.live(None, &pack), vec![Change::Ended { id: Some(77) }]);
        assert_eq!(w.status(), Status::LeagueOpen);
        // The other way round: the game went quiet first, then the session is lost.
        let mut w = in_game_77(&pack);
        for _ in 0..LIVE_MISSES {
            assert_eq!(w.live(None, &pack), vec![]);
        }
        assert_eq!(w.session(None), vec![]);
        assert_eq!(w.session(None), vec![]);
        assert_eq!(w.session(None), vec![Change::Ended { id: Some(77) }]);
    }

    #[test]
    fn the_session_ending_the_game_still_ends_it_at_once() {
        let pack = sample_pack();
        let mut w = in_game_77(&pack);
        w.session(None);
        assert_eq!(
            w.session(session(Phase::PostGame, Some(2400), Some(77))),
            vec![Change::Ended { id: Some(77) }]
        );
        let mut w = in_game_77(&pack);
        assert_eq!(w.session(session(Phase::Lobby, Some(2400), None)), vec![Change::Ended { id: Some(77) }]);
    }

    #[test]
    fn a_closed_client_leaves_the_game_to_the_live_client() {
        let pack = sample_pack();
        let mut w = in_game_77(&pack);
        assert_eq!(w.no_client(), vec![]);
        assert_eq!(w.status(), Status::InGame);
        assert!(w.wants_live());
        assert_eq!(w.live(Some(&live(7, "KIWI")), &pack), vec![Change::Level(7)]);
        assert_eq!(w.no_client(), vec![], "the client is looked for again");
        for _ in 1..LIVE_MISSES {
            assert_eq!(w.live(None, &pack), vec![]);
        }
        assert_eq!(w.live(None, &pack), vec![Change::Ended { id: Some(77) }]);
        assert_eq!(w.status(), Status::WaitingForLeague);
        assert!(!w.wants_live());
        // The client comes back after the game.
        assert_eq!(w.session(session(Phase::PostGame, Some(2400), Some(77))), vec![]);
        assert_eq!(w.status(), Status::LeagueOpen);
    }

    #[test]
    fn a_client_back_from_closing_gets_the_full_session_grace() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(77)));
        w.live(None, &pack);
        w.session(None);
        w.session(None);
        // Closed at the loading screen, then back while it loads, with no session yet.
        assert_eq!(w.no_client(), vec![]);
        assert_eq!(w.session(Some(Session::default())), vec![]);
        assert_eq!(w.session(Some(Session::default())), vec![]);
        assert_eq!(w.session(Some(Session::default())), vec![Change::Ended { id: Some(77) }]);
    }

    #[test]
    fn a_client_closed_at_the_loading_screen_waits_for_the_game() {
        let pack = sample_pack();
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(77)));
        w.live(None, &pack);
        assert_eq!(w.no_client(), vec![]);
        for _ in 2..LOADING_MISSES {
            assert_eq!(w.live(None, &pack), vec![]);
        }
        assert_eq!(w.live(Some(&live(1, "KIWI")), &pack), vec![Change::Champion(62), Change::Level(1)]);
        // A game that never loads ends after the wait.
        let mut w = Watcher::default();
        w.session(session(Phase::InGame, Some(2400), Some(78)));
        assert_eq!(w.no_client(), vec![]);
        for _ in 1..LOADING_MISSES {
            assert_eq!(w.live(None, &pack), vec![]);
        }
        assert_eq!(w.live(None, &pack), vec![Change::Ended { id: Some(78) }]);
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
    fn ten_thousand_random_reads_start_and_end_games_in_turn() {
        let pack = sample_pack();
        let mut rng = Seeded(0x9a3e_5eed_0c11_e47d);
        let phases =
            [Phase::None, Phase::Lobby, Phase::ChampSelect, Phase::InGame, Phase::InGame, Phase::PostGame];
        let queues = [None, Some(MAYHEM_QUEUE), Some(450)];
        let modes = ["KIWI", "ARAM"];
        let mut w = Watcher::default();
        // What League does keeps up for a while: the kind of read, the session and the game's answer.
        let (mut kind, mut read, mut answer) = (0, None, None);
        let (mut on, mut started, mut ended) = (false, 0, 0);
        let (mut held, mut closed, mut other_queue) = (0, 0, 0usize);
        for step in 0..10_000 {
            if rng.below(4) == 0 {
                kind = rng.below(3);
            }
            if rng.below(4) == 0 {
                read = match rng.below(5) {
                    0 => None,
                    1 => Some(Session::default()),
                    _ => {
                        let phase = phases[rng.below(6) as usize];
                        let queue = queues[rng.below(3) as usize];
                        session(phase, queue, [None, Some(77), Some(78)][rng.below(3) as usize])
                    }
                };
            }
            if rng.below(6) == 0 {
                answer = (rng.below(3) > 0).then(|| live(rng.below(19) as i64, modes[rng.below(2) as usize]));
            }
            let changes = match kind {
                0 => w.session(read.clone()),
                1 => w.live(answer.as_ref(), &pack),
                _ => w.no_client(),
            };
            for change in &changes {
                match change {
                    Change::Started => {
                        assert!(!on, "step {step}: a second start");
                        (on, started) = (true, started + 1);
                    }
                    Change::Ended { .. } => {
                        assert!(on, "step {step}: an end without a start");
                        (on, ended) = (false, ended + 1);
                    }
                    Change::Champion(_) | Change::Level(_) => {
                        assert!(on, "step {step}: {change:?} with no game")
                    }
                }
            }
            assert_eq!(w.game().is_some(), on, "step {step}");
            assert_eq!(w.status() == Status::InGame, on, "step {step}");
            if !on && w.queue.is_some_and(|q| q != MAYHEM_QUEUE) {
                assert!(!w.wants_live(), "step {step}: another queue's game is asked for");
                other_queue += 1;
            }
            // In a game the session no longer vouches for, and in one with the client closed.
            (held, closed) = (held + usize::from(on && w.held), closed + usize::from(on && !w.client));
        }
        // 76 games, held by the Live Client for 856 reads and followed with the client closed for 681.
        assert!(started >= 50 && ended + 1 >= started, "{started} games started, {ended} ended");
        assert!(held >= 500 && closed >= 400, "{held} reads held, {closed} with the client closed");
        assert!(other_queue >= 100, "only {other_queue} reads checked another queue");
    }

    #[test]
    fn picks_come_at_three_seven_eleven_and_fifteen() {
        let due: Vec<usize> = [1, 2, 3, 6, 7, 10, 11, 14, 15, 18].map(picks_due).to_vec();
        assert_eq!(due, vec![0, 0, 1, 1, 2, 2, 3, 3, 4, 4]);
    }

    #[test]
    fn the_reader_s_pace_in_the_order_that_decides_it() {
        use Pace::*;
        // (level, recorded, cards up, dead, window): the pace.
        let rows = [
            ((0, 0, true, true, true), None),
            // The cards up win.
            ((3, 0, true, true, true), Some(Cards)),
            ((6, 1, true, false, false), Some(Cards)),
            ((15, 4, true, false, false), Some(Cards)),
            // Then dead, owed or not, after the four picks too.
            ((3, 0, false, true, true), Some(Dead)),
            ((3, 0, false, true, false), Some(Dead)),
            ((6, 1, false, true, false), Some(Dead)),
            ((15, 4, false, true, false), Some(Dead)),
            // Then a pick owed: the first one at spawn, and however long it waits.
            ((3, 0, false, false, false), Some(Owed)),
            ((7, 1, false, false, false), Some(Owed)),
            ((12, 0, false, false, false), Some(Owed)),
            ((7, 1, false, false, true), Some(Owed)),
            // Then the window.
            ((3, 1, false, false, true), Some(Window)),
            ((7, 2, false, false, true), Some(Window)),
            ((15, 4, false, false, true), Some(Window)),
            // Then the heartbeat, and after the four picks the finished pace.
            ((1, 0, false, false, false), Some(Alive)),
            ((3, 1, false, false, false), Some(Alive)),
            ((6, 2, false, false, false), Some(Alive)),
            ((12, 3, false, false, false), Some(Alive)),
            ((15, 4, false, false, false), Some(Finished)),
            ((18, 5, false, false, false), Some(Finished)),
        ];
        for ((level, recorded, cards_up, dead, window), pace) in rows {
            let row = (level, recorded, cards_up, dead, window);
            assert_eq!(Pace::of(level, recorded, cards_up, dead, window), pace, "{row:?}");
        }
        let pauses = [Owed, Dead, Window, Alive, Finished, Cards].map(Pace::pause);
        let want = [SCAN_FAST, SCAN_FAST, SCAN_FAST, HEARTBEAT, HEARTBEAT_FINISHED, SCAN_CARDS];
        assert_eq!(pauses, want);
        assert!(SCAN_CARDS < SCAN_FAST && SCAN_FAST < HEARTBEAT && HEARTBEAT < HEARTBEAT_FINISHED);
    }

    /// Two Daggers and Aether Wisp (a real start); potions are never starters (`POTIONS`).
    const START: [i64; 3] = [1042, 1042, 3113];

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    /// Armed by a pick at `t`, holding nothing at the game's first answer, and shown by a quiet look
    /// 5 s later.
    fn shown(t: Instant) -> StartWindow {
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &START, t), None);
        assert_eq!(w.picked(3, t), None);
        w.look(Look::Quiet, at(t, 5_000));
        assert!(w.showing(at(t, 5_000)));
        w
    }

    #[test]
    fn the_start_shows_at_the_first_quiet_look_five_seconds_after_the_first_pick() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &START, t), None);
        w.look(Look::Quiet, at(t, 500));
        assert!(!w.showing(at(t, 500)) && w.gap_held_by().is_none(), "no pick yet");
        w.picked(3, at(t, 1_000));
        // Quiet looks after the pick, 1.5 s apart.
        for ms in [2_500, 4_000, 5_500] {
            w.look(Look::Quiet, at(t, ms));
            assert!(!w.showing(at(t, ms)), "at {ms} ms");
        }
        w.look(Look::Quiet, at(t, 6_000));
        assert!(w.showing(at(t, 6_000)), "exactly 5 s after the pick");
        assert_eq!(w.ends(), Some(at(t, 96_000)));
        assert_eq!(w.gap_held_by().as_deref(), Some("the pick"));
        let secs = Duration::from_secs;
        assert_eq!((START_QUIET, START_CAP, START_UNREAD_WINDOW), (secs(5), secs(90), secs(20)));
    }

    #[test]
    fn a_pick_screen_after_the_pick_holds_the_gap_whenever_it_comes() {
        let t = Instant::now();
        // The ability-empower screen read as cards 3 s after the pick.
        let mut w = StartWindow::default();
        w.picked(3, t);
        w.look(Look::Cards, at(t, 3_000));
        w.look(Look::Quiet, at(t, 7_500));
        assert!(!w.showing(at(t, 7_500)));
        w.look(Look::Quiet, at(t, 8_000));
        assert!(w.showing(at(t, 8_000)));
        assert_eq!(w.gap_held_by().as_deref(), Some("cards at +3.0 s"));
        // Cards long after the unread window still hold it.
        let mut w = StartWindow::default();
        w.picked(3, t);
        w.look(Look::Cards, at(t, 25_000));
        w.look(Look::Quiet, at(t, 29_500));
        assert!(!w.showing(at(t, 29_500)));
        w.look(Look::Quiet, at(t, 30_000));
        assert_eq!(w.gap_held_by().as_deref(), Some("cards at +25.0 s"));
        // A second pick (the screen read as cards, then closed) holds it too.
        let mut w = StartWindow::default();
        w.picked(3, t);
        w.picked(3, at(t, 2_000));
        w.look(Look::Quiet, at(t, 6_500));
        assert!(!w.showing(at(t, 6_500)));
        w.look(Look::Quiet, at(t, 7_000));
        assert!(w.showing(at(t, 7_000)));
        assert_eq!(w.gap_held_by().as_deref(), Some("a pick at +2.0 s"));
        // Once shown, a look changes nothing.
        w.look(Look::Cards, at(t, 8_000));
        assert!(w.showing(at(t, 8_000)));
        assert_eq!(w.ends(), Some(at(t, 97_000)));
    }

    #[test]
    fn an_unread_look_holds_the_gap_only_within_twenty_seconds_of_the_pick() {
        let t = Instant::now();
        // The shop open from the pick on reads as unread at every look.
        let mut w = StartWindow::default();
        w.picked(3, t);
        let mut first = None;
        for ms in (1_500..40_000).step_by(1_500) {
            w.look(Look::Unread, at(t, ms));
            if w.showing(at(t, ms)) {
                first.get_or_insert(ms);
            }
        }
        assert_eq!(first, Some(25_500), "5 s after the last unread look inside the window, on the heartbeat");
        assert_eq!(w.gap_held_by().as_deref(), Some("unread at +19.5 s"));
        // The window ends at exactly 20 s: a look then counts as quiet.
        let mut w = StartWindow::default();
        w.picked(3, t);
        w.look(Look::Unread, at(t, 16_000));
        w.look(Look::Unread, at(t, 20_000));
        assert!(!w.showing(at(t, 20_000)));
        w.look(Look::Unread, at(t, 21_000));
        assert!(w.showing(at(t, 21_000)), "quiet since 16 s");
        // It runs from the pick that armed the start, not from a later one.
        let mut w = StartWindow::default();
        w.picked(3, t);
        w.picked(3, at(t, 10_000));
        for ms in (11_000..26_000).step_by(1_500) {
            w.look(Look::Unread, at(t, ms));
        }
        assert!(w.showing(at(t, 24_500)), "the last unread look that held it was at 18.5 s");
    }

    #[test]
    fn a_first_pick_at_the_second_pick_level_never_arms_it() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        w.answer(&[], &START, t);
        assert_eq!(w.picked(PICK_LEVELS[1], t), None);
        for ms in [6_000, 20_000, 60_000] {
            w.look(Look::Quiet, at(t, ms));
            assert!(!w.showing(at(t, ms)), "Augur started after the first pick: at {ms} ms");
        }
        let mut w = StartWindow::default();
        w.picked(PICK_LEVELS[1] - 1, t);
        w.look(Look::Quiet, at(t, 6_000));
        assert!(w.showing(at(t, 6_000)), "level 6 is still the first pick's");
        // Never armed: a start held before that pick ends with nothing to say.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, t), None);
        assert_eq!(w.picked(PICK_LEVELS[1], at(t, 1_000)), None);
    }

    #[test]
    fn a_two_item_start_bought_one_item_at_a_time_goes_with_the_last() {
        let t = Instant::now();
        let mut w = shown(t);
        assert_eq!(w.answer(&[1042], &START, at(t, 7_000)), None);
        assert_eq!(w.held(), vec![1042]);
        // Two Daggers: the id twice.
        assert_eq!(w.answer(&[1042, 1042], &START, at(t, 9_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        assert!(w.showing(at(t, 9_000)), "Aether Wisp is still to buy");
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[1042, 1042, 3113], &START, at(t, 11_000)), all);
        assert!(!w.showing(at(t, 11_000)));
        assert_eq!(w.answer(&[1042, 1042, 3113], &START, at(t, 13_000)), None, "said once");
    }

    #[test]
    fn a_whole_start_bought_between_two_answers_ends_it_at_that_answer() {
        let t = Instant::now();
        let mut w = shown(t);
        let all = StartGone::AllBought;
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, at(t, 7_000)), Some(StartEnd::Gone(all)));
        assert!(!w.showing(at(t, 7_000)) && w.ends().is_none());
        // After the pick, before it shows: it never does, and says so.
        let mut w = StartWindow::default();
        w.answer(&[], &START, t);
        w.picked(3, at(t, 1_000));
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, at(t, 2_000)), Some(StartEnd::NotShown(all)));
        w.look(Look::Quiet, at(t, 9_000));
        assert!(!w.showing(at(t, 9_000)));
        // Before the pick: the pick says so.
        let mut w = StartWindow::default();
        w.answer(&[], &START, t);
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, at(t, 2_000)), None);
        assert_eq!(w.picked(3, at(t, 3_000)), Some(StartEnd::NotShown(all)));
        w.look(Look::Quiet, at(t, 9_000));
        assert!(!w.showing(at(t, 9_000)));
        assert_eq!(w.picked(3, at(t, 10_000)), None, "said once");
        // A starter bought before it shows only leaves the list.
        let mut w = StartWindow::default();
        w.answer(&[], &START, t);
        w.answer(&[3113], &START, at(t, 2_000));
        w.picked(3, at(t, 3_000));
        w.look(Look::Quiet, at(t, 9_000));
        assert!(w.showing(at(t, 9_000)));
        assert_eq!(w.held(), vec![3113]);
    }

    #[test]
    fn an_off_list_buy_ends_it_and_copies_beyond_the_list_are_neither() {
        let t = Instant::now();
        let mut w = shown(t);
        // A mode copy of Aether Wisp is Aether Wisp.
        assert_eq!(w.answer(&[223113], &START, at(t, 7_000)), None);
        assert_eq!(w.held(), vec![3113]);
        let mut w = shown(t);
        // A third Dagger is more than the start lists, and not off the list.
        assert_eq!(w.answer(&[1042, 1042, 1042], &START, at(t, 7_000)), None);
        assert!(w.showing(at(t, 7_000)));
        let mut w = shown(t);
        let boots = StartGone::OffList(1001);
        assert_eq!(w.answer(&[1042, 1001], &START, at(t, 7_000)), Some(StartEnd::Gone(boots)));
        assert!(!w.showing(at(t, 7_000)));
        // Off the list before it shows: it never does, and says so at the pick.
        let mut w = StartWindow::default();
        w.answer(&[], &START, t);
        assert_eq!(w.answer(&[1001], &START, at(t, 2_000)), None);
        assert_eq!(w.picked(3, at(t, 3_000)), Some(StartEnd::NotShown(boots)));
        w.look(Look::Quiet, at(t, 9_000));
        assert!(!w.showing(at(t, 9_000)));
    }

    #[test]
    fn poro_snax_and_the_trinkets_are_never_a_buy() {
        let t = Instant::now();
        assert_eq!(NOT_A_BUY, [2052, 3340, 3363, 3364]);
        for id in NOT_A_BUY {
            let mut w = shown(t);
            assert_eq!(w.answer(&[id], &START, at(t, 7_000)), None, "{id}");
            assert_eq!(w.answer(&[id, id, 220000 + id], &START, at(t, 9_000)), None, "{id}, more of it");
            assert!(w.showing(at(t, 9_000)) && w.held().is_empty(), "{id}");
        }
        // A trinket swapped for another, and one held from the start.
        let mut w = StartWindow::default();
        w.answer(&[3340], &START, t);
        w.picked(3, t);
        w.look(Look::Quiet, at(t, 5_000));
        assert_eq!(w.answer(&[3364], &START, at(t, 7_000)), None);
        assert!(w.showing(at(t, 7_000)) && w.baseline() == Some(&[][..]));
        // One the start lists counts like any starter.
        let mut w = shown(t);
        assert_eq!(w.answer(&[3340], &[3113, 3340], at(t, 7_000)), None);
        assert_eq!(w.held(), vec![3340]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[3340, 3113], &[3113, 3340], at(t, 9_000)), all);
    }

    #[test]
    fn a_dagger_built_into_an_item_after_it_is_bought_stays_held() {
        let t = Instant::now();
        let mut w = shown(t);
        w.answer(&[1042, 1042], &START, at(t, 7_000));
        w.answer(&[1042], &START, at(t, 9_000));
        w.answer(&[], &START, at(t, 11_000));
        assert_eq!(w.held(), vec![1042, 1042], "built into an item, not sold");
        // Bought again after one is built into an item: still the most held at once, so not counted.
        w.answer(&[1042, 1042], &START, at(t, 13_000));
        assert_eq!(w.held(), vec![1042, 1042]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[3113], &START, at(t, 15_000)), all);
    }

    #[test]
    fn a_potion_is_never_a_starter_and_never_a_buy() {
        let t = Instant::now();
        assert_eq!(POTIONS, [2003, 2031, 2033]);
        // Anivia's start: Blasting Wand, Refillable Potion and Tear of the Goddess.
        let start = [1026, 2031, 3070];
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[2003], &start, t), None);
        assert_eq!(w.baseline(), Some(&[][..]), "a potion held at the first answer isn't held");
        w.picked(3, t);
        w.look(Look::Quiet, at(t, 5_000));
        assert!(w.showing(at(t, 5_000)));
        // Any potion bought, a mode copy too, ends nothing and isn't held.
        for id in POTIONS {
            assert_eq!(w.answer(&[id, 220000 + id], &start, at(t, 7_000)), None, "{id}");
        }
        assert!(w.showing(at(t, 7_000)) && w.held().is_empty());
        // The two that aren't potions: all bought, the potion never needed.
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[1026, 3070], &start, at(t, 9_000)), all);
        // Two Daggers with a potion listed: the Daggers alone end it.
        let mut w = shown(t);
        let start = [1042, 1042, 2003];
        assert_eq!(w.answer(&[1042, 2003], &start, at(t, 7_000)), None);
        assert_eq!(w.answer(&[1042, 1042], &start, at(t, 9_000)), all);
    }

    #[test]
    fn a_start_of_only_potions_never_shows_and_the_first_pick_says_so() {
        let t = Instant::now();
        let only = StartEnd::NotShown(StartGone::OnlyPotions);
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[2003, 2003], t), None);
        assert_eq!(w.picked(3, at(t, 1_000)), Some(only));
        w.look(Look::Quiet, at(t, 9_000));
        assert!(!w.showing(at(t, 9_000)));
        assert_eq!(w.answer(&[2003], &[2003, 2003], at(t, 10_000)), None);
        assert_eq!(w.picked(3, at(t, 11_000)), None, "said once");
        // No starting items at all: nothing to say.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[], t), None);
        assert_eq!(w.picked(3, at(t, 1_000)), None);
        // A first pick past the first pick level (Augur started late): nothing either.
        let mut w = StartWindow::default();
        w.answer(&[], &[2031], t);
        assert_eq!(w.picked(PICK_LEVELS[1], at(t, 1_000)), None);
    }

    #[test]
    fn what_the_first_answer_holds_is_held_and_never_off_the_list() {
        let t = Instant::now();
        // A Dagger bought before the game's first answer is held, so it isn't listed.
        let mut w = StartWindow::default();
        assert_eq!(w.baseline(), None);
        w.answer(&[1042], &START, t);
        assert_eq!((w.baseline(), w.held()), (Some(&[1042][..]), vec![1042]));
        w.picked(3, t);
        w.look(Look::Quiet, at(t, 5_000));
        assert!(w.showing(at(t, 5_000)), "Aether Wisp and a Dagger are left");
        assert_eq!(w.answer(&[1042, 1042], &START, at(t, 7_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        // An item off the list held at the first answer (Augur started late) isn't a buy.
        let mut w = StartWindow::default();
        w.answer(&[3089], &START, t);
        w.picked(3, t);
        w.look(Look::Quiet, at(t, 5_000));
        assert_eq!(w.answer(&[3089], &START, at(t, 7_000)), None);
        assert!(w.showing(at(t, 7_000)));
        // A whole start held at the first answer never shows, and the pick says so.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, t), None);
        let all = Some(StartEnd::NotShown(StartGone::AllBought));
        assert_eq!(w.picked(3, at(t, 1_000)), all);
        w.look(Look::Quiet, at(t, 7_000));
        assert!(!w.showing(at(t, 7_000)));
    }

    #[test]
    fn the_start_goes_ninety_seconds_after_it_shows() {
        let t = Instant::now();
        let mut w = shown(t);
        let end = at(t, 95_000);
        assert_eq!(w.ends(), Some(end));
        assert!(w.showing(end - Duration::from_millis(1)) && !w.showing(end));
        let cap = Some(StartEnd::Gone(StartGone::Cap));
        assert_eq!(w.capped(end - Duration::from_millis(1)), None);
        assert_eq!(w.capped(end), cap);
        assert_eq!((w.capped(end), w.ends()), (None, None), "once");
        // An answer after the end says so, once.
        let mut w = shown(t);
        assert_eq!(w.answer(&[], &START, end), cap);
        assert_eq!(w.answer(&[1056, 2003, 2003], &START, end), None);
    }

    #[test]
    fn a_champion_without_starting_items_never_shows_them_and_says_nothing() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[], t), None);
        assert_eq!(w.answer(&[1056, 1001], &[], at(t, 500)), None);
        assert_eq!(w.picked(3, at(t, 1_000)), None);
        w.look(Look::Quiet, at(t, 7_000));
        assert!(!w.showing(at(t, 7_000)) && w.ends().is_none());
    }
}
