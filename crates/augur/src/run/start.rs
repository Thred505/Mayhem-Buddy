//! The build, the starting items, and the line said while dead.

use super::*;
use augur_core::builds::{PathRow, RowItem};

impl<'a> Runner<'a> {
    /// A fresh build from the game, with the game's clock and what it says of your items: once a
    /// game, say which stats it sends and what it holds; feed the starting items; once a death, say
    /// what the play style suggests buying.
    pub(super) fn got_build(
        &mut self,
        build: Build,
        clock: Option<Duration>,
        game_start: GameStart,
        facts: &BTreeMap<i64, ItemFacts>,
        now: Instant,
    ) {
        if !self.game.stats_said {
            if build.stats.is_empty() {
                // Keep waiting: this line is how the first game shows the field name.
                if !self.game.stats_none_said {
                    self.game.stats_none_said = true;
                    self.say("Live stats: none yet");
                }
            } else {
                self.game.stats_said = true;
                let names: Vec<&str> = build.stats.keys().map(String::as_str).collect();
                self.say(&format!("Live stats: {}", names.join(", ")));
            }
        }
        // The starting items count what you hold from the game's first answer that knows your
        // champion on: an answer without your entry has neither your items nor your starters.
        for (id, name) in facts.iter().filter_map(|(id, f)| Some((base_item(*id), f.name.clone()?))) {
            self.game.game_names.entry(id).or_insert(name);
        }
        if self.watcher.game().is_some_and(|g| g.champion.is_some()) {
            let first = self.game.start.baseline().is_none();
            let (starts, destiny) = self.starts();
            let (items, not_buys) = self.buys_counted(&build.items, &starts, facts);
            let ends = Self::ends_start(self.styles.as_ref(), destiny);
            let end = self.game.start.answer_with(&items, &starts, ends, clock, game_start, now);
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
        let was_dead = self.game.build.as_ref().is_some_and(|(b, _)| b.dead);
        // A death learned: the card reader's looks for it start a second on, whatever floor a slower look left. Not
        // while captures fail at the heartbeat's pace: a failing capture keeps it across a death.
        if build.dead && !was_dead {
            self.game.triggers.died(now);
            // While captures fail, the death's first try may come up to 1.5 s after it is learned.
            if !self.failing_slow(now) {
                self.game.next_scan = self.game.next_scan.map(|at| self.floor(at, now));
            }
        }
        if build.dead {
            self.game.respawned = None;
        } else if was_dead {
            self.game.respawned = Some(now);
        }
        let dead = build.dead;
        self.game.build = Some((build, now));
        if !dead {
            self.game.dead_said = false;
            return;
        }
        if self.game.dead_said {
            return;
        }
        if let Some(Some((d, destiny, leans, off_path))) =
            self.with_scene(|s| s.dead().map(|d| (d, s.destiny(), s.leans(), s.off_path())))
        {
            self.game.dead_said = true;
            let line = dead_line(&d, destiny, &leans, off_path, |id| self.item_name(id));
            self.say(&line);
        }
    }

    /// The items `held` the starting items count, and the others by base id with why: an item the
    /// game gives free (its price is 0) isn't a buy, nor one without a price that the list doesn't
    /// name. An item in the sets the Start judges, a potion and the `NOT_A_BUY` items are never left out
    /// here.
    fn buys_counted(
        &self,
        held: &[i64],
        starts: &[Vec<i64>],
        facts: &BTreeMap<i64, ItemFacts>,
    ) -> (Vec<i64>, Vec<(i64, &'static str)>) {
        let (mut kept, mut not_buys) = (Vec::new(), Vec::new());
        for &id in held {
            let base = base_item(id);
            let known = starts.iter().flatten().any(|s| base_item(*s) == base)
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
            if self.game.start.open() && !self.game.not_buys_said.contains(&base) {
                self.game.not_buys_said.push(base);
                let name = self.game.game_names.get(&base).map(|n| format!(" (\"{n}\")")).unwrap_or_default();
                self.say(&format!("Item {base}{name} {why}, so it isn't a buy"));
            }
        }
    }

    /// The sets the Start judges buys against (`start::scene_sets`): Weapon of Destiny's parts, a set
    /// each, or your champion's starting sets. The scene is as the last answer left it (`got_build` stores the new
    /// build after this), so owned items are one answer behind; no start buys a finished item, so
    /// Weapon of Destiny's check can't differ in the Start's window.
    fn starts(&self) -> (Vec<Vec<i64>>, bool) {
        let (sets, destiny) = self.with_scene(augur_core::start::scene_sets).unwrap_or_default();
        (sets.into_iter().map(|s| s.items).collect(), destiny)
    }

    /// Whether a buy that no set lists ends the Start: always on the usual start; on Weapon of
    /// Destiny's, only an item the list prices (`item_gold`: finished items and parts of 800 gold or
    /// more), as the up to 600 gold left after the part buys small items first.
    fn ends_start(styles: Option<&StylePack>, destiny: bool) -> impl Fn(i64) -> bool + '_ {
        move |id| !destiny || styles.is_some_and(|s| s.item_gold.contains_key(&id))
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
    /// items first show; and their end at the cap. Past `ITEMS` starting items, the list ends ", and N
    /// more as you buy".
    pub(super) fn say_start(&mut self, now: Instant) {
        if let Some(end) = self.game.start.capped(now) {
            self.say_end(end);
        }
        // Between answers the sets change only with a Weapon of Destiny pick (one landing; one undone, or a
        // list swap, waits for the next answer). Without one known, skip the judge and the `Start now:`
        // check.
        let picked = (self.game.tracker.picks().iter())
            .any(|p| matches!(p, Pick::Known(id) if *id == augur_core::styles::WEAPON_OF_DESTINY));
        // Judge what you hold against them now, so a buy off Destiny's part ends the Start on that pass.
        if picked && self.game.start.open() {
            let (starts, destiny) = self.starts();
            let ends = Self::ends_start(self.styles.as_ref(), destiny);
            if let Some(end) = self.game.start.judge(&starts, ends) {
                self.say_end(end);
            }
        }
        // Weapon of Destiny changes the Start, and its pick lands at the close, four looks after the
        // first without cards: the first show waits for it. Every other pick shows the Start as before.
        let held_off =
            self.cards_drawn() || self.game.tracker.choosing() == Some(augur_core::styles::WEAPON_OF_DESTINY);
        self.game.start.show(now, held_off);
        if !self.game.start.showing(now) || (self.game.start_said && (self.game.start_now_said || !picked)) {
            return;
        }
        let held = self.game.start.held();
        let Some(Some((start, more))) = self.with_scene(|s| combo::start_with_more(s, &held)) else {
            return;
        };
        let items = start_items(&start, more);
        if !self.game.start_said {
            self.game.start_said = true;
            self.game.start_now_said = start.destiny;
            let at = game_clock(self.game.start.shown_into().unwrap_or_default());
            self.say(&format!("Start: {items} (at {at} of the game)"));
            self.say_clock(None);
        } else if start.destiny {
            // A Weapon of Destiny pick that landed after the `Start:` line: what it shows now, once.
            self.game.start_now_said = true;
            self.say(&format!("Start now: {items}"));
        }
    }

    /// "Clock: first answer 0.03 at 14.2 s; running from 0.52 at 31.0 s; GameStart 0.03; due at
    /// game 10.52": what the game's clock did, measured, once a game. The times are the game's,
    /// and this PC's since the game started. `gone` is why the starting items never showed, when
    /// that's what says it.
    pub(super) fn say_clock(&mut self, gone: Option<StartGone>) {
        if std::mem::replace(&mut self.game.clock_said, true) {
            return;
        }
        let began = self.game_began;
        let after = |at: Instant| began.map_or(0.0, |g| at.saturating_duration_since(g).as_secs_f64());
        let seen = self.game.start.seen();
        let first = match self.game.first_clock {
            Some((at, clock)) => format!("first answer {:.2} at {:.1} s", clock.as_secs_f64(), after(at)),
            None => "first answer none".to_string(),
        };
        let running = match seen.running_from {
            Some((at, clock)) => format!("running from {:.2} at {:.1} s", clock.as_secs_f64(), after(at)),
            None => "never running".to_string(),
        };
        let start = match (seen.game_start, seen.events) {
            (Some(at), _) => format!("GameStart {:.2}", at.as_secs_f64()),
            (None, true) => "GameStart not listed".to_string(),
            (None, false) => "no events".to_string(),
        };
        let end = match (gone, seen.crossed.map(|c| c.as_secs_f64())) {
            (_, None) => "not due".to_string(),
            (Some(StartGone::Late(_)), Some(clock)) => format!("came in at game {clock:.2}"),
            (Some(StartGone::Resumed(_)), Some(clock)) => format!("came back at game {clock:.2}"),
            (Some(StartGone::OnlyPotions), Some(clock)) => format!("only potions at game {clock:.2}"),
            (_, Some(clock)) if seen.no_starters => format!("no starting items at game {clock:.2}"),
            (_, Some(clock)) => format!("due at game {clock:.2}"),
        };
        self.say(&format!("Clock: {first}; {running}; {start}; {end}"));
    }

    /// How the starting items ended: why they went, after their `Start:` line; or, when they never
    /// showed, what ended them first: a buy, or a start of only potions.
    fn say_end(&mut self, end: StartEnd) {
        let line = match end {
            StartEnd::Gone(_) if !self.game.start_said => return,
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
            StartEnd::NotShown(StartGone::Resumed(clock)) => {
                format!("Start not shown: the game came back at {} of the game", game_clock(clock))
            }
            // The cap only ends a window that showed; a start of only potions and a late Augur never
            // show one.
            StartEnd::NotShown(StartGone::Cap)
            | StartEnd::Gone(StartGone::OnlyPotions | StartGone::Late(_) | StartGone::Resumed(_)) => return,
        };
        self.say(&line);
        if let StartEnd::NotShown(gone) = end {
            self.say_clock(Some(gone));
        }
    }

    /// The list's name for the item `id` (a base id), else the game's, else "item 3089".
    fn item_name(&self, id: i64) -> String {
        let listed = self.styles.as_ref().and_then(|s| s.items.get(&id));
        listed.or(self.game.game_names.get(&id)).cloned().unwrap_or_else(|| format!("item {id}"))
    }
}

/// "Dagger ×2" for more than one copy, the name alone for one.
fn with_count(name: String, n: usize) -> String {
    if n > 1 { format!("{name} ×{n}") } else { name }
}

/// A time into the game as its clock shows it: "0:10", "2:31".
fn game_clock(into: Duration) -> String {
    let s = into.as_secs();
    format!("{}:{:02}", s / 60, s % 60)
}

/// Path rows as the logs write them: each row's items, all of them to buy (`all owned` for a row with
/// none, which never shows: the log keeps the words to flag one if it does), with a measured row's ±
/// ("(+3.4%)", or "(+0.4%, popular)" for the Start's popular row), the second row after "; or". `item`
/// names each item, given its row.
fn rows_text(rows: &[PathRow], item: impl Fn(usize, &RowItem) -> String) -> String {
    let rows: Vec<String> = (rows.iter().enumerate())
        .map(|(k, row)| {
            let left: Vec<String> = row.items.iter().map(|i| item(k, i)).collect();
            let items = if left.is_empty() { "all owned".to_string() } else { left.join(", ") };
            match (row.lift, row.popular) {
                (Some(lift), true) => format!("{items} ({}%, popular)", lift_number(lift)),
                (Some(lift), false) => format!("{items} ({}%)", lift_number(lift)),
                (None, _) => items,
            }
        })
        .collect();
    rows.join("; or ")
}

/// The Start tracker's items (Weapon of Destiny's part marked), a repeated one with how many are left:
/// "Doran's Ring, Dagger ×2"; or, with two sets, its rows (`rows_text`); with two Destiny parts, each
/// marked, the second after "; or" (either one is the start). With `more` held back past `ITEMS`, it
/// ends ", and N more as you buy".
fn start_items(start: &Combo, more: usize) -> String {
    if !start.rows.is_empty() {
        return rows_text(&start.rows, |_, i| i.item.name.clone());
    }
    if start.destiny && start.items.len() > 1 {
        let parts: Vec<String> = start.items.iter().map(|i| format!("{} (Destiny)", i.name)).collect();
        return parts.join("; or ");
    }
    let mark =
        |k: usize, name: String| if k == 0 && start.destiny { format!("{name} (Destiny)") } else { name };
    let names: Vec<String> = start
        .items
        .iter()
        .enumerate()
        .map(|(k, i)| mark(k, with_count(i.name.clone(), start.count(k).into())))
        .collect();
    let more = if more > 0 { format!(", and {more} more as you buy") } else { String::new() };
    names.join(", ") + &more
}

/// The `Dead:` line: the title, then what to buy. Without rows, `dead.items`, named by `name`. With
/// rows, each row's items (`rows_text`: `all owned` for a row with none) and a measured row's ±, the
/// second row after "; or". Weapon of Destiny's item (`destiny`) is marked where the tracker labels
/// it: in the items, or on the first row. After the title, how your picks lean (`Scene::leans`) when
/// any does: the counts, and the build that moved row 1; then how many finished items you own when
/// none is on a path (`Scene::off_path`).
pub(super) fn dead_line(
    dead: &Dead,
    destiny: Option<i64>,
    leans: &Leans,
    off_path: usize,
    name: impl Fn(i64) -> String,
) -> String {
    let mark = |id, label: String| if destiny == Some(id) { format!("{label} (Destiny)") } else { label };
    let family = augur_core::builds::family_name;
    let mut title = if leans.counts.is_empty() {
        dead.title.clone()
    } else {
        let counts: Vec<String> = leans.counts.iter().map(|(f, n)| format!("{} {n}", family(*f))).collect();
        let led = leans.led.map(|f| format!("; row 1 {}", family(f))).unwrap_or_default();
        format!("{} (picks lean {}{led})", dead.title, counts.join(", "))
    };
    match off_path {
        0 => {}
        1 => title.push_str(" (1 item on no path)"),
        n => title.push_str(&format!(" ({n} items on no path)")),
    }
    if dead.rows.is_empty() {
        let items: Vec<String> = dead.items.iter().map(|&id| mark(id, name(id))).collect();
        let buy = if items.is_empty() { String::new() } else { format!("; buy {}", items.join(", ")) };
        return format!("Dead: {title}{buy}");
    }
    let item = |k: usize, i: &RowItem| {
        if k == 0 { mark(i.item.id, i.item.name.clone()) } else { i.item.name.clone() }
    };
    format!("Dead: {title}; buy {}", rows_text(&dead.rows, item))
}
