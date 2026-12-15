//! Champion select: the spells panel, its clicks, the bench's labels, and what they log.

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
    /// Each answer's bench goes to augur.log when it changes (`got_bench`). While the bench can be
    /// labelled the client window is read on every pass, and on a client the bench can be placed on
    /// the session every `BENCH_EVERY`.
    pub(super) fn poll_lobby(&mut self, env: &mut dyn Env, now: Instant) {
        if !self.champ_select {
            return;
        }
        if now >= self.next_lobby {
            self.next_lobby = now + LOBBY_EVERY;
            self.lobby_answered = false;
            let read = self.lock.clone().map(|lock| self.lcu(env, &lock, riot::CHAMP_SELECT));
            match read {
                // Your champion, or none yet (the client sends 0).
                Some(Ok(r)) if r.status == 200 => {
                    // One parse a read: the bench, your champion and your spells all read it.
                    let session = riot::ChampSelect::parse(&r.text());
                    self.got_bench(session.bench(), now);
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
                    self.lobby_answered = true;
                }
                // No champion-select session: no spells, and no bench.
                Some(Ok(r)) if r.status == 404 => {
                    self.spells = None;
                    (self.bench, self.bench_reads) = (None, 0);
                }
                _ => {}
            }
        }
        // The client window while there are spells to dock beside it or a bench to label, so both
        // follow a moved client.
        self.client = if self.spells.is_some() || self.labelling() { env.client_window() } else { None };
        // The faster pace only after an answer: reads that time out or fail wait `LOBBY_EVERY`, so
        // they can't run back to back. And only on a client this pass the bench can be placed on: one
        // that can't (not 16:9, too small, scaled by Windows, minimized, or no window) keeps the
        // usual pace. Decided on every pass, so a client that comes back is read `BENCH_EVERY` after
        // the last answer, not a second.
        if self.lobby_answered
            && self.labelling()
            && self.client.is_some_and(|c| bench::agrees(c.area, c.rect) && bench::fits(c.area))
            && let Some(at) = self.bench_read_at
        {
            self.next_lobby = at + BENCH_EVERY;
        }
        self.say_client();
        self.say_lobby();
        self.say_bench_labels();
    }

    /// The bench in a champion-select answer at `now`: counted while it stays the same, for the
    /// labels; and said in augur.log when it isn't the one said last, at most `BENCH_LINES` times a
    /// champion select, then once that no more are said.
    fn got_bench(&mut self, bench: riot::Bench, now: Instant) {
        let same = self.bench.as_ref() == Some(&bench);
        self.bench_reads = if same { self.bench_reads.saturating_add(1) } else { 1 };
        self.bench_read_at = Some(now);
        if self.bench_said.as_ref() != Some(&bench) && self.bench_lines <= BENCH_LINES {
            self.bench_lines += 1;
            let line = if self.bench_lines > BENCH_LINES {
                "Bench: changing too often; no more bench lines this champion select".to_string()
            } else {
                bench_line(&self.pack, &bench)
            };
            self.say(&line);
            self.bench_said = Some(bench.clone());
        }
        self.bench = Some(bench);
    }

    /// The labels are on, you hold a champion, and the last answer gave a bench they can go on:
    /// the client window is followed, and on a client the bench can be placed on the session is read
    /// faster.
    fn labelling(&self) -> bool {
        self.bench_gate
            && self.reasons.bench_labels_on()
            && self.spells_champion.is_some()
            && bench::champions(self.bench.as_ref()).is_ok()
    }

    /// The bench's labels now, or why there are none.
    pub(super) fn bench_labels(&self) -> Result<Vec<bench::Label>, bench::Hidden> {
        let client = self.client.map(|c| bench::Client {
            area: c.area,
            window: c.rect,
            foreground: c.foreground,
            minimized: c.minimized,
        });
        let moment = bench::Moment {
            measured: self.bench_gate,
            switched_on: self.reasons.bench_labels_on(),
            mayhem: self.champ_select,
            holding: self.spells_champion.is_some(),
            bench: self.bench.as_ref(),
            reads: self.bench_reads,
            read_at: self.bench_read_at,
            client,
            now: self.clock,
        };
        bench::labels(&moment, |id| self.pack.champion_rate(id))
    }

    /// With the labels on, say when they show or hide, and why: "Bench labels: shown", "Bench
    /// labels: hidden (client behind another window)". A swap or a reroll in flight lasts one read
    /// and says nothing. At most `BENCH_LINES` a champion select, then once that no more are said.
    fn say_bench_labels(&mut self) {
        if !self.bench_gate || self.labels_lines > BENCH_LINES {
            return;
        }
        let state = self.bench_labels().map(|_| ());
        if state == Err(bench::Hidden::Changing) || self.labels_said == Some(state) {
            return;
        }
        self.labels_lines += 1;
        let line = match state {
            _ if self.labels_lines > BENCH_LINES => {
                "Bench labels: changing too often; no more label lines this champion select".to_string()
            }
            Ok(()) => "Bench labels: shown".to_string(),
            Err(why) => format!("Bench labels: hidden ({})", why.text()),
        };
        self.say(&line);
        self.labels_said = Some(state);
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
