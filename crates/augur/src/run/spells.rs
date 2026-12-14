//! Champion select: the spells panel, its clicks, and what it logs.

use super::*;
use augur_core::pack::percent;

impl<'a> Runner<'a> {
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
        let read = self
            .lcu(env, &lock, riot::CHAMP_SELECT)
            .ok()
            .filter(|r| r.status == 200)
            .map(|r| riot::ChampSelect::parse(&r.text()));
        // The pairs shown were for the champion last read: after a swap since, they aren't yours.
        if let Some(session) = &read
            && session.champion().is_some_and(|id| Some(id) != self.spells_champion)
        {
            self.say("Spell click ignored: your champion changed");
            return;
        }
        let held = read.and_then(|session| session.spells());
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

    /// In a Mayhem champion select: read the champion you hold every `LOBBY_EVERY`, and the client
    /// window on every pass while there are spells for it, so the panel follows a moved client.
    /// Only an answer changes the spells: a read that fails, runs out its deadline or gets another
    /// status keeps them, so a slow client doesn't make the panel blink.
    /// Each answer's bench goes to augur.log when it changes (`got_bench`).
    pub(super) fn poll_lobby(&mut self, env: &mut dyn Env, now: Instant) {
        if !self.champ_select {
            return;
        }
        if now >= self.next_lobby {
            self.next_lobby = now + LOBBY_EVERY;
            let read = self.lock.clone().map(|lock| self.lcu(env, &lock, riot::CHAMP_SELECT));
            match read {
                // Your champion, or none yet (the client sends 0).
                Some(Ok(r)) if r.status == 200 => {
                    // One parse a read: the bench, your champion and your spells all read it.
                    let session = riot::ChampSelect::parse(&r.text());
                    self.got_bench(session.bench());
                    self.spells_champion = session.champion();
                    let mut spells = self
                        .spells_champion
                        .zip(self.styles.as_ref())
                        .and_then(|(id, styles)| (self.spells_for)(&self.pack, styles, id));
                    if let Some(spells) = spells.as_mut() {
                        spells.current = session.spells();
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
        self.say_client();
        self.say_lobby();
    }

    /// The bench in a champion-select answer: said in augur.log when it isn't the one said last,
    /// at most `BENCH_LINES` times a champion select, then once that no more are said.
    fn got_bench(&mut self, bench: riot::Bench) {
        if self.bench_said.as_ref() == Some(&bench) || self.bench_lines > BENCH_LINES {
            return;
        }
        self.bench_lines += 1;
        let line = if self.bench_lines > BENCH_LINES {
            "Bench: changing too often; no more bench lines this champion select".to_string()
        } else {
            bench_line(&self.pack, &bench)
        };
        self.say(&line);
        self.bench_said = Some(bench);
    }

    /// Say the client window once per champion select: where it is, its monitor's work area and
    /// scale, then its client area. A minimized client's rect is where Windows parks it: not worth
    /// saying.
    fn say_client(&mut self) {
        if self.client_said {
            return;
        }
        let Some(c) = self.client.filter(|c| !c.minimized) else { return };
        self.client_said = true;
        let (r, w, a) = (c.rect, c.work, c.area);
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
        self.say(&format!("Client area {}x{} at {},{}", a.w, a.h, a.x, a.y));
    }

    /// Say a champion's spells once per champion select ("Spells: Annie — Flash + Mark 52.1% /
    /// ...", or "few games" for a pair without a win rate), and where the spells window goes
    /// whenever that changes, or why it's hidden. Behind another window it keeps its place, only hidden.
    fn say_lobby(&mut self) {
        let Some(lobby) = self.lobby() else { return };
        // The pair you hold changes without a new line: only the champion's pairs are said.
        let said = LobbySpells { current: None, ..lobby.spells.clone() };
        if self.spells_said.as_ref() != Some(&said) {
            let pairs: Vec<String> = lobby
                .spells
                .pairs
                .iter()
                .map(|p| format!("{} + {} {}", p.names[0], p.names[1], rate_text(p.win_rate)))
                .collect();
            self.say(&format!("Spells: {} — {}", lobby.spells.champion, pairs.join(" / ")));
            self.spells_said = Some(said);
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
}

/// A pair's win rate as the panel writes it: a rate of 0 is a pair with too few games for a number.
pub(super) fn rate_text(win_rate: f32) -> String {
    if win_rate > 0.0 { percent(win_rate) } else { "few games".into() }
}

/// "Bench: Kayle (10), Zed (238), ? (4242)" in the client's order, a champion the pack doesn't
/// know as "?"; "Bench: empty", "Bench: off", or "Bench: couldn't read it (…)". Only champion ids
/// and the pack's own names: nothing of the session's players.
pub(super) fn bench_line(pack: &DataPack, bench: &riot::Bench) -> String {
    match bench {
        riot::Bench::Off => "Bench: off".into(),
        riot::Bench::Champions(ids) if ids.is_empty() => "Bench: empty".into(),
        riot::Bench::Champions(ids) => {
            let name = |id: i64| match pack.champions.binary_search_by_key(&id, |c| c.id) {
                Ok(i) => pack.champions[i].name.as_str(),
                Err(_) => "?",
            };
            let named: Vec<String> = ids.iter().map(|&id| format!("{} ({id})", name(id))).collect();
            format!("Bench: {}", named.join(", "))
        }
        riot::Bench::Unread(why) => format!("Bench: couldn't read it ({why})"),
    }
}
