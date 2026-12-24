//! The game watcher's rules: what League is doing, when a Mayhem game starts and ends, your
//! champion and level, and how often the card reader looks. The requests and the clock belong to
//! the caller, so this runs on Linux. The phase grouping, the pick levels and the scan pauses are
//! Hexsight's, tuned in real games (adapted from Hexsight (github.com/bard58/hexsight, MIT; see
//! THIRD-PARTY-NOTICES.md)).

use crate::pack::DataPack;
use crate::riot::{Live, MAYHEM_MODE, MAYHEM_QUEUE, Phase, Session, champion_of};
use std::time::Duration;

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

    /// Read at an `Ended`: the game ended because the client's session was lost while the client
    /// ran (failed reads or no session), not because its phase moved on or the client closed, so
    /// the same game may start again. (Also true with no game at all and the client idle.)
    pub fn session_lost(&self) -> bool {
        self.client && self.game.is_none() && self.phase == Phase::None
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
    /// The pace at `level` with `picks` of the four pick levels' so far; `window` while within
    /// `FAST_WINDOW` of a pick level or a pick. The cards up win, then dead, then a pick owed, then
    /// the window. `None` while the level isn't known.
    pub fn of(level: i64, picks: usize, cards_up: bool, dead: bool, window: bool) -> Option<Pace> {
        if level <= 0 {
            return None;
        }
        Some(if cards_up {
            Pace::Cards
        } else if dead {
            Pace::Dead
        } else if picks_due(level) > picks {
            Pace::Owed
        } else if window {
            Pace::Window
        } else if picks >= PICK_LEVELS.len() {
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

/// The Pentakill event's cards, GoH_PentakillAug_Q, W, E and R: HEAVY, POWER, THRASH and DOOM. One
/// comes on a screen of its own, beside the four pick levels', so it never counts as theirs, and the
/// match history lists it out of place. 3176 is the event's HUD holder, never a card.
pub const EVENT_CARDS: [i64; 4] = [3170, 3171, 3172, 3173];
/// Ids the match history lists that are never a card, with the name the pick check gives them: an
/// event's holder slot, blank-named in the game's data, so not in the pack. 3176 is
/// GoH_PentakillAug_Generic.
pub const EVENT_HOLDERS: [(i64, &str); 1] = [(3176, "the Pentakill event")];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::sample_pack;

    fn session(phase: Phase, queue: Option<i64>, game_id: Option<i64>) -> Option<Session> {
        Some(Session { phase, queue, game_id, unknown_phase: None })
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
    fn a_lost_session_says_so_and_a_phase_or_a_closed_client_doesn_t() {
        let pack = sample_pack();
        // The session and the Live Client both lost, the client up (as in
        // `a_game_ends_once_its_session_and_the_live_client_are_both_lost`): the same game may
        // start again.
        let mut w = in_game_77(&pack);
        assert!(!w.session_lost(), "a game is up");
        for _ in 0..SESSION_MISSES {
            w.session(None);
        }
        for _ in 0..LIVE_MISSES {
            w.live(None, &pack);
        }
        assert!(w.game().is_none(), "the game ended");
        assert!(w.session_lost());
        // Its phase moved on: over.
        let mut w = in_game_77(&pack);
        w.session(session(Phase::PostGame, Some(2400), Some(77)));
        assert!(w.game().is_none() && !w.session_lost());
        // The client closed and the game went quiet (as in
        // `the_client_closing_after_the_game_quiet_ends_it`): the usual end with "Close client
        // during game" on, so not a lost session.
        let mut w = in_game_77(&pack);
        for _ in 0..LIVE_MISSES {
            w.live(None, &pack);
        }
        assert_eq!(w.no_client(), vec![Change::Ended { id: Some(77) }]);
        assert!(!w.session_lost());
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
        // (level, picks, cards up, dead, window): the pace.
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
        for ((level, picks, cards_up, dead, window), pace) in rows {
            let row = (level, picks, cards_up, dead, window);
            assert_eq!(Pace::of(level, picks, cards_up, dead, window), pace, "{row:?}");
        }
        let pauses = [Owed, Dead, Window, Alive, Finished, Cards].map(Pace::pause);
        let want = [SCAN_FAST, SCAN_FAST, SCAN_FAST, HEARTBEAT, HEARTBEAT_FINISHED, SCAN_CARDS];
        assert_eq!(pauses, want);
        assert!(SCAN_CARDS < SCAN_FAST && SCAN_FAST < HEARTBEAT && HEARTBEAT < HEARTBEAT_FINISHED);
    }
}
