//! Following the League client: its session, its window mode, the account, and the requests
//! to its two local APIs.

use super::*;

impl<'a> Runner<'a> {
    pub(super) fn poll_client(&mut self, env: &mut dyn Env, now: Instant) {
        if self.lock.is_none() {
            if now < self.next_client {
                return;
            }
            self.next_client = now + CLIENT_EVERY;
            let Some(lock) = env.lockfile() else {
                let changes = self.watcher.no_client();
                self.apply(env, changes, self.dead(now) == Some(true), now);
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
        let answer = self.lcu(env, &lock, SESSION);
        let read = match &answer {
            Ok(r) if r.status == 200 => riot::parse_session(&r.text()),
            // No gameflow session: the client is open and idle.
            Ok(r) if r.status == 404 => Some(Session::default()),
            _ => None,
        };
        let line = if read.is_some() {
            self.lcu_fail.good(now)
        } else {
            // The client may have closed, or restarted on a new port.
            match env.lockfile() {
                Some(l) if l == lock => self.lcu_fail.failed(session_failure(&answer), now),
                Some(l) => {
                    self.say(&format!("League client restarted (port {})", l.port));
                    self.lock = Some(l);
                    self.lcu_fail.reset();
                    None
                }
                None => {
                    self.say("League client closed");
                    self.lcu_fail.reset();
                    self.champ_select_is(false, now);
                    self.lock = None;
                    self.next_client = now + CLIENT_EVERY;
                    let changes = self.watcher.no_client();
                    self.apply(env, changes, self.dead(now) == Some(true), now);
                    return;
                }
            }
        };
        drop(answer);
        if let Some(line) = line {
            self.say(&line);
        }
        if let Some(name) = read.as_ref().and_then(|s| s.unknown_phase.as_ref())
            && self.phases_said.len() < PHASE_NAMES
            && !self.phases_said.contains(name)
        {
            self.say(&format!("League client: a phase Augur doesn't know: {name}"));
            self.phases_said.push(name.clone());
        }
        if let Some(s) = &read {
            self.champ_select_is(s.phase == Phase::ChampSelect && s.queue == Some(riot::MAYHEM_QUEUE), now);
        }
        let changes = self.watcher.session(read);
        self.apply(env, changes, self.dead(now) == Some(true), now);
        // A game counted before the client gave its id takes the id once it comes: started again
        // with it, it's still one game.
        if self.counted.is_none() {
            self.counted = self.watcher.game().and_then(|g| g.id);
        }
        self.recheck_window_mode(env, now);
    }

    /// Whether the client is in a Mayhem champion select, from a gameflow read at `now`. Going in,
    /// the champion is read at once; going out (the game loads, a dodge, the lobby) the spells and the
    /// champion held go.
    fn champ_select_is(&mut self, on: bool, now: Instant) {
        if on == self.champ_select {
            return;
        }
        self.champ_select = on;
        self.next_lobby = now;
        if !on {
            self.after_champ = Some(now + WALK_AFTER);
            (self.spells, self.spells_champion) = (None, None);
            (self.client, self.spells_said, self.panel_said) = (None, None, None);
            self.set = None;
            self.client_said = false;
            (self.bench_said, self.bench_lines) = (None, 0);
            (self.bench, self.bench_reads, self.bench_read_at) = (None, 0, None);
            (self.labels_said, self.labels_lines) = (None, 0);
        }
    }

    /// League's window mode from the client's game settings.
    pub(super) fn window_mode(&mut self, env: &mut dyn Env) -> Option<WindowMode> {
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
    pub(super) fn read_puuid(&mut self, env: &mut dyn Env) -> Option<String> {
        let lock = self.lock.clone()?;
        ok_text(self.lcu(env, &lock, CURRENT_SUMMONER)).and_then(|t| riot::parse_puuid(&t))
    }

    /// GET on the League Client API, timed, saying so when it runs out its deadline.
    pub(super) fn lcu(&mut self, env: &mut dyn Env, lock: &Lockfile, path: &str) -> Result<Response, String> {
        let asked = Instant::now();
        let answer = env.lcu(lock, path);
        self.note_answer(asked.elapsed(), &answer);
        answer
    }

    /// GET on the Live Client Data API, timed, saying so when it runs out its deadline.
    pub(super) fn live(&mut self, env: &mut dyn Env, path: &str) -> Result<Response, String> {
        let asked = Instant::now();
        let answer = env.live(path);
        self.note_answer(asked.elapsed(), &answer);
        answer
    }

    /// Count an answer for the game's end line. Say once a game that a request ran out the game
    /// loop's deadline: League is slow to answer, and the loop waited that long for it. With no game
    /// followed, an answer counts for no game (a finished one said its counts at its end), and a slow
    /// one is said once until the next game starts.
    fn note_answer(&mut self, took: Duration, answer: &Result<Response, String>) {
        if self.watcher.game().is_none() {
            if self.game.api.timed_out(answer) && !std::mem::replace(&mut self.no_game_slow_said, true) {
                let secs = QUICK.as_secs_f64();
                self.say(&format!(
                    "With no game followed, League took over {secs} s to answer; Augur keeps trying"
                ));
            }
            return;
        }
        let timed_out = self.game.api.answer(took, answer);
        if timed_out && !self.game.slow_said {
            self.game.slow_said = true;
            let secs = QUICK.as_secs_f64();
            self.say(&format!("The game's data took over {secs} s to answer; Augur keeps trying"));
        }
    }

    /// Read the game's patch from the client, then say how the data stands against it.
    pub(super) fn note_version(&mut self, env: &mut dyn Env, lock: &Lockfile) {
        if let Some(json) = ok_text(self.lcu(env, lock, GAME_VERSION))
            && riot::game_version(&json).is_some()
        {
            self.game_version = Some(json);
        }
        self.say_version();
    }

    /// Say when the data is behind the game's patch: once for each data patch and game patch, and once
    /// when newer data is up to it.
    pub(super) fn say_version(&mut self) {
        let Some(json) = &self.game_version else { return };
        // `data_is_behind` reads the answer as the JSON string it is; the line has its words.
        let behind = riot::data_is_behind(json, &self.pack.patch);
        let Some(game) = riot::game_version(json) else { return };
        let patch = self.pack.patch.clone();
        if behind {
            let pair = (patch, game);
            if self.version_said.as_ref() != Some(&pair) {
                self.say(&format!("Data from {}; the game is on {}", pair.0, pair.1));
                self.version_said = Some(pair);
            }
        } else if self.version_said.take().is_some() {
            self.say(&format!("Data from {patch} is up to the game's patch ({game}) now"));
        }
    }
}
