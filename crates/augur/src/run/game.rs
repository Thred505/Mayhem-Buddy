//! A game's start and end, its field names, and the pick check against the match history after it.

use super::*;
use crate::resources::Kept;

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
        let walk = before.and_then(|_| env.memory());
        if let Some(held) = before {
            self.say(&crate::resources::start_line(&held, self.last_end.as_ref(), walk.as_ref()));
        }
        // This game's OCR engine, made now, in the loading screen, so its first cards are read
        // warm: none is held between games (`game_ended`), except one a lost session's end kept for
        // the same game (above).
        let ready = self.ocr.ready();
        self.engine_held = matches!(ready, Ready::Made { .. } | Ready::Already);
        let after = if matches!(ready, Ready::Made { .. }) { env.resources() } else { None };
        if let Some(line) = crate::resources::ready_line(ready, kept, before.as_ref(), after.as_ref()) {
            self.say(&line);
        }
        self.last_ocr = None;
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
        (self.why_now, self.why_closed) = (None, None);
        self.counted = id;
        (self.build, self.respawned) = (None, None);
        (self.start, self.start_said, self.start_now_said) = (StartWindow::default(), false, false);
        (self.game_began, self.first_clock, self.clock_said) = (Some(now), None, false);
        (self.not_buys_said, self.game_names) = (Vec::new(), BTreeMap::new());
        (self.stats_said, self.stats_none_said, self.dead_said) = (false, false, false);
        (self.tracker, self.counts) =
            carried.map_or_else(Default::default, |(_, tracker, counts)| (tracker, counts));
        (self.hidden_at, self.hides, self.hidden_for, self.longest_hide) =
            (None, 0, Duration::ZERO, Duration::ZERO);
        (self.clicks_waiting, self.looked_at, self.outside_said, self.outside_more) =
            (Vec::new(), None, 0, 0);
        // The hook's counts so far belong to no game.
        let _ = env.hook_stats();
        self.watch = Watch::default();
        (self.hook_refused, self.pixel_missed, self.slow_said, self.failing_since, self.capture_failed) =
            (false, false, false, None, false);
        (self.bands_saved, self.unread_said) = (0, None);
        (self.hook_restarted, self.hook_restarts) = (false, 0);
        (self.slot_unread, self.slot_said, self.slot_lines) = ([None; 4], [false; 4], 0);
        self.read_lines = Vec::new();
        (self.last_slots, self.cards_gone, self.next_scan) = (None, false, None);
        (self.fast_until, self.due) = (None, 0);
        self.reader = ReaderLog::default();
        self.api = ApiLog::new(QUICK);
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
        if let Some(at) = self.hidden_at.take() {
            self.hide_ended(now.saturating_duration_since(at));
        }
        let events = self.tracker.finish();
        // No `count_picks` here: the same game started again counts what it carries at its next look.
        self.report(events);
        self.say_outside_more(); // the cards in view at the end
        let picks = self.tracker.picks().to_vec();
        let line = format!("Game over. Picks recorded: {}", self.pick_names(&picks));
        self.say(&line);
        self.reader.at(None, now);
        for line in self.reader.lines() {
            self.say(&line);
        }
        let line = self.api.line();
        self.say(&line);
        let hidden = match self.hides {
            0 => "Cards hidden: never".to_string(),
            n => format!(
                "Cards hidden: {n} time{}, {} s in all, the longest {} s",
                if n == 1 { "" } else { "s" },
                self.hidden_for.as_secs_f64().round(),
                self.longest_hide.as_secs_f64().round()
            ),
        };
        let mut hook = match env.hook_stats() {
            (0, _) => "Mouse hook: no mouse events this game".to_string(),
            (events, late) => format!(
                "Mouse hook: {events} mouse events, the slowest reached Augur {late} ms after it happened"
            ),
        };
        if self.hook_restarts > 0 {
            let n = self.hook_restarts;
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
            if let Some(memory) = env.memory() {
                let last_ocr = self.last_ocr.map(|at| now.saturating_duration_since(at));
                self.say(&memory.line(last_ocr));
            }
        } else if !keep {
            // Nothing to measure: the engine goes all the same (unless it is kept), until the next
            // game's start.
            self.ocr.release();
        }
        // The same game may start again (`again`): it goes on from its picks.
        let (tracker, counts) = (std::mem::take(&mut self.tracker), std::mem::take(&mut self.counts));
        self.carried = id.map(|id| (id, tracker.for_restart(), counts));
        (self.next_scan, self.fast_until, self.fullscreen, self.failing_since) = (None, None, false, None);
        self.game_window = None;
        self.after_end = Some(now + WALK_AFTER);
        // The game's clock, if the starting items never said it. Nothing after a game's end reads
        // them; a window left showing would wake the loop at its cap and log its end.
        self.say_clock(None);
        self.start = StartWindow::default();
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
