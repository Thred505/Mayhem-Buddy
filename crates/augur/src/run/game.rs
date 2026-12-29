//! A game's start and end, its field names, and the pick check against the match history after it.

use super::*;
use crate::resources::Kept;

/// What the game loop keeps for one game: made fresh at each game's start (`Game::new`), the same game
/// started again keeping only its picks and how they count. A game's end resets a few of these itself
/// (`game_ended`); the rest wait for the next start, as nothing after an end reads them for a game.
pub(super) struct Game {
    pub(super) tracker: Tracker,
    pub(super) watch: Watch,
    /// The layout and slots of the last band read, for a look the memo answers.
    pub(super) last_slots: Option<(Layout, Vec<Option<i64>>)>,
    /// The last look's pixel check found no cards: their marks go, though the pick waits.
    pub(super) cards_gone: bool,
    /// `None` while the reader is off.
    pub(super) next_scan: Option<Instant>,
    /// When the reader looks this game: each trigger's cause.
    pub(super) triggers: Triggers,
    /// This game read a level below 3: a real start, whose level-3 cards come 7 s later at the earliest.
    pub(super) low_start: bool,
    /// The last Live answer had no entry for you: Augur can't tell if you're dead.
    pub(super) you_missing: bool,
    /// Said once per game that the reader looked while Augur couldn't tell if you're dead.
    pub(super) cant_tell_said: bool,
    /// The owed levels at the game's last level.
    pub(super) due: usize,
    /// How each pick the tracker holds this game counts, in order (see `count_picks`).
    pub(super) counts: Vec<Counts>,
    pub(super) capture_failed: bool,
    /// Since when the captures have been failing.
    pub(super) failing_since: Option<Instant>,
    /// Said once per game that the mouse hook was refused.
    pub(super) hook_refused: bool,
    /// The mouse hook was started again on this card screen: once a screen.
    pub(super) hook_restarted: bool,
    /// How many times the mouse hook was started again this game, for the game-end "Mouse hook"
    /// line.
    pub(super) hook_restarts: u32,
    /// Said once per game that a request ran out the game loop's deadline.
    pub(super) slow_said: bool,
    /// Said once per game that a full read found cards the pixel check missed.
    pub(super) pixel_missed: bool,
    /// This game's saved title bands, and when an unread look was last said.
    pub(super) bands_saved: u32,
    pub(super) unread_said: Option<Instant>,
    /// Since when each card slot has been unread while the cards around it read, whether its line
    /// was said for this pick's screen, and this game's such lines.
    pub(super) slot_unread: [Option<Instant>; 4],
    pub(super) slot_said: [bool; 4],
    pub(super) slot_lines: u32,
    /// The lines of the last look that read the cards, for what an unread card's column held.
    pub(super) read_lines: Vec<Line>,
    /// This game's looks: how many, their time, and what made them.
    pub(super) reader: ReaderLog,
    /// This game's requests to League's two local APIs, for the line its end says.
    pub(super) api: ApiLog,
    /// When the cards were last hidden, the hides this game, all their time and the longest.
    pub(super) hidden_at: Option<Instant>,
    pub(super) hides: u32,
    pub(super) hidden_for: Duration,
    pub(super) longest_hide: Duration,
    /// Clicks taken from the hook while the cards were hidden, for the look they bring.
    pub(super) clicks_waiting: Vec<(i32, i32)>,
    /// When the reader last looked.
    pub(super) looked_at: Option<Instant>,
    /// Outside-click lines said for this screen, and the clicks past them.
    pub(super) outside_said: usize,
    pub(super) outside_more: usize,
    /// Your build from the last Live Client answer, and when it came.
    pub(super) build: Option<(Build, Instant)>,
    /// When you last respawned in this game, as the Live Client said it; `None` while dead and
    /// before a first death.
    pub(super) respawned: Option<Instant>,
    /// When this game's starting items show, and what you've held since its first answer.
    pub(super) start: StartWindow,
    /// The items said this game not to be a buy for the starting items, by base id.
    pub(super) not_buys_said: Vec<i64>,
    /// This game's names for the items you've held, as the game sends them, by base id: for an item
    /// the list doesn't name.
    pub(super) game_names: BTreeMap<i64, String>,
    /// The why line above the cards that are up, from the screen's first look, a reroll or a card
    /// read late, or back with the same cards.
    pub(super) why_now: Option<Why>,
    /// The why of the cards that closed or hid last, back if the same cards come back.
    pub(super) why_closed: Option<Why>,
    /// The cards up that led to the why when it showed (none for the active style's): a reroll that
    /// takes the last of them away takes the why, however the cards read since.
    pub(super) why_cards: Vec<i64>,
    /// When a look last ran OCR this game.
    pub(super) last_ocr: Option<Instant>,
    /// Said this game: which stats the game sends, and the starting items; said for this death:
    /// what to buy.
    pub(super) stats_said: bool,
    pub(super) stats_none_said: bool,
    pub(super) start_said: bool,
    /// The `Start now:` line was said, or the `Start:` line already showed Weapon of Destiny's part.
    pub(super) start_now_said: bool,
    /// The first of this game's answers with a clock (when, and the game's clock then), and whether
    /// its `Clock:` line was said: once a game.
    pub(super) first_clock: Option<(Instant, Duration)>,
    pub(super) clock_said: bool,
    pub(super) dead_said: bool,
}

impl Game {
    /// A game before its first pass: what a new loop holds, and what each game's start resets to.
    pub(super) fn new() -> Game {
        Game {
            tracker: Tracker::default(),
            watch: Watch::default(),
            last_slots: None,
            cards_gone: false,
            next_scan: None,
            triggers: Triggers::default(),
            low_start: false,
            you_missing: false,
            cant_tell_said: false,
            due: 0,
            counts: Vec::new(),
            capture_failed: false,
            failing_since: None,
            hook_refused: false,
            hook_restarted: false,
            hook_restarts: 0,
            slow_said: false,
            pixel_missed: false,
            bands_saved: 0,
            unread_said: None,
            slot_unread: [None; 4],
            slot_said: [false; 4],
            slot_lines: 0,
            read_lines: Vec::new(),
            reader: ReaderLog::default(),
            api: ApiLog::new(QUICK),
            hidden_at: None,
            hides: 0,
            hidden_for: Duration::ZERO,
            longest_hide: Duration::ZERO,
            clicks_waiting: Vec::new(),
            looked_at: None,
            outside_said: 0,
            outside_more: 0,
            build: None,
            respawned: None,
            start: StartWindow::default(),
            not_buys_said: Vec::new(),
            game_names: BTreeMap::new(),
            why_now: None,
            why_closed: None,
            why_cards: vec![],
            last_ocr: None,
            stats_said: false,
            stats_none_said: false,
            start_said: false,
            start_now_said: false,
            first_clock: None,
            clock_said: false,
            dead_said: false,
        }
    }
}

impl<'a> Runner<'a> {
    pub(super) fn game_started(&mut self, env: &mut dyn Env, now: Instant) {
        let id = self.watcher.game().and_then(|g| g.id);
        // The same game started again (the client and the game lost a moment) isn't a new game, and
        // has its field names already.
        let again = id.is_some() && id == self.counted;
        // It goes on from its picks: the match history check its lost end left waiting comes at its real end.
        let carried = self.carried.take().filter(|(carried, ..)| again && Some(*carried) == id);
        if let Some(h) = self.history.take()
            && carried.is_none()
        {
            self.say(&format!("A new game started before the match history had game {}", h.game_id));
        }
        self.logs_for_game();
        self.say("Mayhem game started");
        self.say_outside(env);
        if let Some((_, tracker, _)) = &carried
            && !tracker.picks().is_empty()
        {
            let line = format!(
                "The same game started again; its picks so far carry on: {}",
                self.pick_names(tracker.picks())
            );
            self.say(&line);
        }
        // An engine a lost session's end kept: the same game started again reads with it, so
        // nothing is made or warmed; another game lets it go first (before its memory is read)
        // and makes its own.
        let kept = match (std::mem::take(&mut self.engine_kept), again) {
            (false, _) => Kept::No,
            (true, true) => Kept::Reused,
            (true, false) => {
                self.ocr.release();
                Kept::LetGoFirst
            }
        };
        // What memory the game starts from: champion select's share shows against the last end.
        let before = env.resources();
        // And what memory is made of then: the one walk taken at the same point of every game.
        // The same game started again may be mid-game: it isn't a start to measure from.
        let at = if again { ReadAt::StartAgain(self.games) } else { ReadAt::GameStart(self.games + 1) };
        let walk = before.and_then(|_| env.memory()).map(|mut m| {
            self.see_memory(&mut m, at);
            m
        });
        if let Some(held) = before {
            self.say(&crate::resources::start_line(&held, self.last_end.as_ref(), walk.as_ref()));
        }
        // What the GL driver's memory did since the last line: champion select's, mostly.
        let n = if again { self.games } else { self.games + 1 };
        self.say_gl(env, now, &format!("before game {n}{}", if again { " again" } else { "" }));
        // This game's OCR engine, made now, in the loading screen, so its first cards are read
        // warm: none is held between games (`game_ended`), except one a lost session's end kept for
        // the same game (above).
        let ready = self.ocr.ready();
        self.engine_held = matches!(ready, Ready::Made { .. } | Ready::Already);
        let after = if matches!(ready, Ready::Made { .. }) { env.resources() } else { None };
        if let Some(line) = crate::resources::ready_line(ready, kept, before.as_ref(), after.as_ref()) {
            self.say(&line);
        }
        // A game again within the second after an end: that end's walk would land in it.
        self.after_end = None;
        if self.reading_off {
            self.say(CARD_READER_OFF);
        }
        if !again {
            self.games += 1;
        }
        self.fields_saved &= again;
        // A style's why shows once a real game: the same game started again keeps the ones shown.
        if !again {
            self.whys_shown = BTreeSet::new();
        }
        self.counted = id;
        // Everything this game keeps starts as a new loop has it; the same game started again goes on
        // from its picks.
        let (tracker, counts) =
            carried.map_or_else(Default::default, |(_, tracker, counts)| (tracker, counts));
        self.game = Game { tracker, counts, ..Game::new() };
        self.game_began = Some(now);
        self.no_game_slow_said = false;
        // The hook's counts so far belong to no game.
        let _ = env.hook_stats();
        // A new game's Live Client hasn't answered yet, and each API's lines count again; the same game
        // started again keeps them (its Live answered, its champion line is said).
        if !again {
            self.live_fail.reset();
            self.live_fail.new_game();
            self.lcu_fail.new_game();
            self.champion_said = false;
        }
        // Read for each game: the client can switch accounts between games.
        self.puuid = self.read_puuid(env);
        self.fullscreen = self.window_mode(env) == Some(WindowMode::Fullscreen);
        // A client found before its API answered has a version by now.
        if let Some(lock) = self.lock.clone() {
            self.note_version(env, &lock);
        }
        self.next_settings = now + SETTINGS_EVERY;
        if self.fullscreen {
            self.say(&format!("League is in Fullscreen. {SET_BORDERLESS}"));
        }
    }

    /// Save the field names (never the values) of the Live Client answer `text` to a file in the logs
    /// folder when one has "augment" in it (something the game didn't send before), and say what it
    /// has. Once a game, even when the file isn't saved or can't be written.
    pub(super) fn save_fields(&mut self, text: &str) {
        let Some(fields) = live_fields::fields(text) else { return };
        self.fields_saved = true;
        if fields.augment_names().is_empty() {
            self.say(&fields.line(None));
            return;
        }
        // The folder may have been deleted while Augur ran.
        let _ = std::fs::create_dir_all(&self.logs);
        let name = format!("live-fields-{}.txt", stamp_after(&self.logs, "live-fields-"));
        let line = match std::fs::write(self.logs.join(&name), fields.text()) {
            Ok(()) => {
                let _ = keep_newest(&self.logs, "live-fields-", ".txt", LIVE_FIELDS_KEPT);
                fields.line(Some(&name))
            }
            Err(e) => format!("Live Client fields: couldn't save them: {e}"),
        };
        self.say(&line);
    }

    pub(super) fn game_ended(&mut self, env: &mut dyn Env, id: Option<i64>, now: Instant) {
        self.listening = false;
        env.listen_clicks(false);
        // Cards still hidden at the end were that pick: unknown, or the card clicked as they went.
        if let Some(at) = self.game.hidden_at.take() {
            self.hide_ended(now.saturating_duration_since(at));
        }
        let events = self.game.tracker.finish();
        // No `count_picks` here: the same game started again counts what it carries at its next look.
        self.report(events);
        self.say_outside_more(); // the cards in view at the end
        let picks = self.game.tracker.picks().to_vec();
        let line = format!("Game over. Picks recorded: {}", self.pick_names(&picks));
        self.say(&line);
        self.game.reader.unknown(now);
        for line in self.game.reader.lines() {
            self.say(&line);
        }
        let line = self.game.api.line();
        self.say(&line);
        let hidden = match self.game.hides {
            0 => "Cards hidden: never".to_string(),
            n => format!(
                "Cards hidden: {n} time{}, {} s in all, the longest {} s",
                if n == 1 { "" } else { "s" },
                self.game.hidden_for.as_secs_f64().round(),
                self.game.longest_hide.as_secs_f64().round()
            ),
        };
        let mut hook = match env.hook_stats() {
            (0, _) => "Mouse hook: no mouse events this game".to_string(),
            (events, late) => format!(
                "Mouse hook: {events} mouse events, the slowest reached Augur {late} ms after it happened"
            ),
        };
        if self.game.hook_restarts > 0 {
            let n = self.game.hook_restarts;
            hook.push_str(&format!("; started again {n} time{}", if n == 1 { "" } else { "s" }));
        }
        self.say(&hidden);
        self.say(&hook);
        // The frame and what the captures kept wait for the next game's first look.
        self.frame = Vec::new();
        env.release_capture();
        self.cleared_bands();
        // The session was lost while the client ran, not ended by its phase: the same game may
        // start again in a moment (`again`), so the engine it held is kept for it.
        let keep = id.is_some() && self.engine_held && self.watcher.session_lost();
        self.engine_kept = keep;
        // Said after the frame and the capture's objects are let go (above), so games compare like
        // for like. A game without a line keeps the last one's numbers.
        if let Some(held) = env.resources() {
            self.say(&held.line(self.resources_said.as_ref()));
            self.resources_said = Some(held);
            let (trim, last) = self.trim_steps(env, held, keep);
            self.say(&trim.line());
            self.last_end = Some(last);
            if let Some(mut memory) = env.memory() {
                self.see_memory(&mut memory, ReadAt::GameEnd(self.games));
                let last_ocr = self.game.last_ocr.map(|at| now.saturating_duration_since(at));
                self.say(&memory.line(last_ocr));
            }
        } else if !keep {
            // Nothing to measure: the engine goes all the same (unless it is kept), until the next
            // game's start.
            self.ocr.release();
        }
        // Said with or without the lines above: the driver's memory is read apart from them.
        self.say_gl(env, now, &format!("game {}", self.games));
        // The same game may start again (`again`): it goes on from its picks.
        let (tracker, counts) =
            (std::mem::take(&mut self.game.tracker), std::mem::take(&mut self.game.counts));
        self.carried = id.map(|id| (id, tracker.for_restart(), counts));
        (self.game.next_scan, self.game.triggers, self.fullscreen, self.game.failing_since) =
            (None, Triggers::default(), false, None);
        self.game_window = None;
        self.after_end = Some(now + WALK_AFTER);
        // The game's clock, if the starting items never said it. Nothing after a game's end reads
        // them; a window left showing would wake the loop at its cap and log its end.
        self.say_clock(None);
        self.game.start = StartWindow::default();
        match id {
            Some(game_id) => {
                self.history = Some(HistoryCheck { game_id, picks, tries: 0, at: now + HISTORY_TRIES[0] })
            }
            None => self.say("The client gave no game id, so there is no match history check"),
        }
    }

    /// Give back what can be, from `held` (read before): the OCR engine, let go until the next
    /// game's start, then the heaps' caches, which then hold what the engine freed. The steps and
    /// what each left (`Trim`), and the last read. `keep`: the engine stays, and the trim says it was
    /// kept.
    pub(super) fn trim_steps(
        &mut self,
        env: &mut dyn Env,
        held: Resources,
        keep: bool,
    ) -> (crate::resources::Trim, Resources) {
        let started = Instant::now();
        let mut last = held;
        let mut read = |env: &mut dyn Env| {
            let now = env.resources();
            if let Some(now) = now {
                last = now;
            }
            now.map(|r| r.private)
        };
        let released = !keep && self.ocr.release();
        if !keep {
            self.engine_kept = false;
        }
        let after_ocr = if released { read(env) } else { None };
        let heaps = env.trim_heaps();
        let after_heaps = if heaps.is_ok() { read(env) } else { None };
        let took = started.elapsed();
        (
            crate::resources::Trim {
                before: held.private,
                released,
                kept: keep,
                after_ocr,
                heaps,
                after_heaps,
                took,
            },
            last,
        )
    }

    pub(super) fn check_history(&mut self, env: &mut dyn Env, now: Instant) {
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
    }

    /// The pick check's lines: how many match, one per recorded pick, and the history's picks left
    /// over. A pick after the last one the history has, when the history is full or more than
    /// `HISTORY_SLOTS` were recorded, says the history keeps no more.
    pub(super) fn report_check(&mut self, game_id: i64, picks: &[Pick], history: &[i64]) {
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
            // An event's holder slot is named; any other id the pack doesn't know prints as it is.
            let holder = |id: i64| {
                augur_core::game::EVENT_HOLDERS.iter().find(|(h, _)| *h == id).map(|(_, label)| *label)
            };
            let names: Vec<String> = checked
                .extras
                .iter()
                .map(|&id| holder(id).map_or_else(|| self.name(id), |label| format!("{label} ({id})")))
                .collect();
            self.say(&format!("  Also in the history, not recorded: {}", names.join(", ")));
        }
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
