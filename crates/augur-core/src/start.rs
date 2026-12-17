//! The starting items: when they show, on the game's own clock, and what ends them. The caller
//! reads the game and keeps the time, so this runs on Linux.

use crate::builds;
use crate::notes::{Scene, base_item};
use crate::riot::GameStart;
use crate::styles::{ChampionData, MAX_STARTS, StartSet, StylePack};
use std::time::{Duration, Instant};

/// The starting items show this far into the game, on the game's own clock: the loading screen
/// doesn't count.
pub const START_AT: Duration = Duration::from_secs(10);

/// A game whose clock is this far past its start when they would be due never shows them: Augur
/// came in mid-game, or the game came back from a reconnect, and what you hold by then is no start.
pub const START_LATE: Duration = Duration::from_secs(60);

/// The starting items show for this long at most.
pub const START_CAP: Duration = Duration::from_secs(90);

/// Items whose count goes up without a buy, by base id: item 13 (the game gives it), Poro-Snax,
/// Stealth Ward, Farsight Alteration and Oracle Lens. The starting items never count them, unless
/// they list them.
pub const NOT_A_BUY: [i64; 5] = [13, 2052, 3340, 3363, 3364];

/// The potions, by base id: Health Potion, Refillable Potion and Corrupting Potion. The starting
/// items never list them, and one bought is neither on the list nor off it. Elixirs and wards
/// aren't potions.
pub const POTIONS: [i64; 3] = [2003, 2031, 2033];

/// Why the starting items ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartGone {
    /// You hold a starting set whole.
    AllBought,
    /// You bought this item, and the starting items don't list it (a base id).
    OffList(i64),
    /// `START_CAP` passed.
    Cap,
    /// Every starting item is a potion: there's nothing to show.
    OnlyPotions,
    /// The game was this far into it, `START_LATE` or later, when they would be due, and its clock
    /// hadn't been seen running before: Augur came in late.
    Late(Duration),
    /// The same, after its clock had been seen running: the game came back from a reconnect.
    Resumed(Duration),
}

/// What the starting items saw of the game's clock, for the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClockSeen {
    /// The first answer whose clock ran from the one before: this PC's time of it, and the game's.
    pub running_from: Option<(Instant, Duration)>,
    /// GameStart's time, from the last answer that listed it.
    pub game_start: Option<Duration>,
    /// Whether any answer had an events list.
    pub events: bool,
    /// The game's clock in the answer that made them due, or said why they never show.
    pub crossed: Option<Duration>,
    /// That answer found no starting items for the champion: nothing to show.
    pub no_starters: bool,
}

/// How the starting items ended, once a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartEnd {
    /// They showed, then went.
    Gone(StartGone),
    /// They never showed: a buy before they were due or could be drawn, a start of only potions,
    /// or a game Augur came into late or that came back late.
    NotShown(StartGone),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StartPhase {
    /// Not due yet: no answer has said `START_AT` past the game's start on a clock seen running.
    #[default]
    Waiting,
    /// Due since the answer at `at`, `clock` into the game: they show at the first pass with no
    /// cards drawn.
    Due { at: Instant, clock: Duration },
    /// Showing since `since`.
    Shown { at: Instant, clock: Duration, since: Instant },
    /// Ended, or never to show this game.
    Over,
}

/// When the starting items show: once an answer says `START_AT` past the game's start, on a clock
/// seen running, at the first pass with no cards drawn; until you hold either set whole, buy an
/// item neither lists, or `START_CAP`, whichever comes first. The game's start is its `GameStart`
/// event; in a game whose answers list no events, 0 on its clock. A clock runs when it moved at
/// least half as far as this PC's since the answer before: a loading screen's, frozen or creeping,
/// never does. The items held count from the game's first answer, so a starter held then isn't
/// listed; an item off the list held then isn't a buy. Potions (`POTIONS`) are left out: never
/// listed, never a buy, and a start of only potions never shows. A game already `START_LATE` past
/// its start then never shows them. Ids are compared by base. One per game: the caller starts a new
/// one with each game.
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
    /// The last answer with the game's clock: this PC's time of it, and the game's.
    last: Option<(Instant, Duration)>,
    /// An answer short of due came with the clock running: the game had run before the one that
    /// made them due.
    ran: bool,
    seen: ClockSeen,
}

/// How many times `id` is in `ids`.
fn copies(ids: &[i64], id: i64) -> usize {
    ids.iter().filter(|i| **i == id).count()
}

/// `starts` without potions, which are never listed and never a buy, in base ids; a set of only
/// potions is no set.
fn sets_of(starts: &[Vec<i64>]) -> Vec<Vec<i64>> {
    starts
        .iter()
        .map(|s| s.iter().map(|id| base_item(*id)).filter(|id| !POTIONS.contains(id)).collect::<Vec<i64>>())
        .filter(|s| !s.is_empty())
        .collect()
}

impl StartWindow {
    /// One answer from the game: the item ids you hold, once per copy, the sets the Start judges
    /// (`starts`, from `start::scene_sets`): your champion's, or Weapon of Destiny's part, and the
    /// game's clock (`gameTime`).
    /// How they ended, when this answer ends them: either set held whole ends them, and so does a buy
    /// that neither set lists.
    pub fn answer(
        &mut self,
        items: &[i64],
        starts: &[Vec<i64>],
        clock: Option<Duration>,
        game_start: GameStart,
        now: Instant,
    ) -> Option<StartEnd> {
        self.answer_with(items, starts, |_| true, clock, game_start, now)
    }

    /// `answer`, with `ends`: whether a buy that no set lists ends the Start (by base id).
    pub fn answer_with(
        &mut self,
        items: &[i64],
        starts: &[Vec<i64>],
        ends: impl Fn(i64) -> bool,
        clock: Option<Duration>,
        game_start: GameStart,
        now: Instant,
    ) -> Option<StartEnd> {
        let listed = starts.iter().any(|s| !s.is_empty());
        let sets = sets_of(starts);
        let lists = |id: &i64| sets.iter().any(|s| s.contains(id));
        // Poro-Snax and the trinkets come and go without a buy, unless a set lists them.
        let now_held: Vec<i64> = items
            .iter()
            .map(|id| base_item(*id))
            .filter(|id| !POTIONS.contains(id))
            .filter(|id| !NOT_A_BUY.contains(id) || lists(id))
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
        if self.phase == StartPhase::Waiting {
            // Due only once an answer says `START_AT` past the game's start, on a clock seen running,
            // or why they never show. A clock of 0, or none, isn't a reading: the game hasn't started
            // counting, or it didn't answer.
            let start = self.start_of(game_start);
            let clock = clock.filter(|c| !c.is_zero())?;
            let runs = self.last.replace((now, clock)).is_some_and(|(then, before)| {
                let wall = now.saturating_duration_since(then);
                !wall.is_zero() && clock.saturating_sub(before) >= wall / 2
            });
            if runs && self.seen.running_from.is_none() {
                self.seen.running_from = Some((now, clock));
            }
            let start = start.filter(|_| runs)?;
            if clock < start.saturating_add(START_AT) {
                self.ran = true;
                return None;
            }
            self.seen.crossed = Some(clock);
            if !listed {
                // Nothing to show for this champion, and nothing to say.
                self.seen.no_starters = true;
                self.phase = StartPhase::Over;
                return None;
            }
            if clock.saturating_sub(start) >= START_LATE {
                self.phase = StartPhase::Over;
                let gone = if self.ran { StartGone::Resumed(clock) } else { StartGone::Late(clock) };
                return Some(StartEnd::NotShown(gone));
            }
            self.phase = StartPhase::Due { at: now, clock };
        }
        self.end_by(&sets, &ends)
    }

    /// How `sets` end the window, when what's held ends them: the tail of an answer, and `judge`. `ends`:
    /// whether a buy that no set lists ends the Start (by base id).
    fn end_by(&mut self, sets: &[Vec<i64>], ends: &dyn Fn(i64) -> bool) -> Option<StartEnd> {
        let lists = |id: &i64| sets.iter().any(|s| s.contains(id));
        if sets.is_empty() {
            // A start of only potions: said once, when they would have been armed.
            let end = matches!(self.phase, StartPhase::Due { .. })
                .then_some(StartEnd::NotShown(StartGone::OnlyPotions));
            self.phase = StartPhase::Over;
            return end;
        }
        let held_whole = |s: &Vec<i64>| s.iter().all(|id| copies(&self.held, *id) >= copies(s, *id));
        let why = if sets.iter().any(held_whole) {
            StartGone::AllBought
        } else {
            StartGone::OffList(*self.bought.iter().find(|id| !lists(id) && ends(**id))?)
        };
        let (phase, end) = match self.phase {
            StartPhase::Due { .. } => (StartPhase::Over, Some(StartEnd::NotShown(why))),
            StartPhase::Shown { .. } => (StartPhase::Over, Some(StartEnd::Gone(why))),
            phase => (phase, None),
        };
        self.phase = phase;
        end
    }

    /// Judges what you've held against `starts` between answers: the sets can change without one (a
    /// Weapon of Destiny pick lands on a pass of its own). How they ended, when that ends them; `None`
    /// unless they're due or showing, and `None` with no set to judge (no scene between answers). `ends`:
    /// whether a buy that no set lists ends the Start.
    pub fn judge(&mut self, starts: &[Vec<i64>], ends: impl Fn(i64) -> bool) -> Option<StartEnd> {
        let sets = sets_of(starts);
        // No scene between answers (the game gone): nothing to judge against, and not "only potions".
        if !self.open() || sets.is_empty() {
            return None;
        }
        self.end_by(&sets, &ends)
    }

    /// A pass at `now`, with cards drawn or not: they show once they're due and no cards are drawn.
    /// Whether they showed at this pass.
    pub fn show(&mut self, now: Instant, cards_drawn: bool) -> bool {
        let StartPhase::Due { at, clock } = self.phase else { return false };
        if cards_drawn {
            return false;
        }
        self.phase = StartPhase::Shown { at, clock, since: now };
        true
    }

    /// They show at `now`.
    pub fn showing(&self, now: Instant) -> bool {
        self.ends().is_some_and(|end| now < end)
    }

    /// When they go at the latest, while they show.
    pub fn ends(&self) -> Option<Instant> {
        match self.phase {
            StartPhase::Shown { since, .. } => Some(since + START_CAP),
            _ => None,
        }
    }

    /// How far into the game they showed, on the game's clock; `None` until they show.
    pub fn shown_into(&self) -> Option<Duration> {
        match self.phase {
            StartPhase::Shown { at, clock, since } => {
                Some(clock.saturating_add(since.saturating_duration_since(at)))
            }
            _ => None,
        }
    }

    /// Whether they're due or showing: armed, and an answer can still end them.
    pub fn open(&self) -> bool {
        matches!(self.phase, StartPhase::Due { .. } | StartPhase::Shown { .. })
    }

    /// `Gone(Cap)` once `START_CAP` has passed since they showed, once.
    pub fn capped(&mut self, now: Instant) -> Option<StartEnd> {
        let end = self.ends()?;
        (now >= end).then(|| {
            self.phase = StartPhase::Over;
            StartEnd::Gone(StartGone::Cap)
        })
    }

    /// What they saw of the game's clock.
    pub fn seen(&self) -> ClockSeen {
        self.seen
    }

    /// The game's start on its clock, by this answer's events: `GameStart`'s time; 0 while no
    /// answer this game has listed events; `None` when they're listed without it.
    fn start_of(&mut self, game_start: GameStart) -> Option<Duration> {
        match game_start {
            GameStart::Listed(at) => {
                (self.seen.events, self.seen.game_start) = (true, Some(at));
                Some(at)
            }
            GameStart::NotListed => {
                self.seen.events = true;
                None
            }
            GameStart::NoEvents => (!self.seen.events).then_some(Duration::ZERO),
        }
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
}

/// The starting sets the Start shows for a champion: the list's `starts`, the most played first;
/// from a list from before them, its main build's `starters` as one set. As the list has them,
/// potions included.
pub fn sets(data: &ChampionData) -> Vec<StartSet> {
    if !data.starts.is_empty() {
        return data.starts.iter().take(MAX_STARTS).cloned().collect();
    }
    let starters = data.builds.first().map(|b| &b.starters).filter(|s| !s.is_empty());
    starters.map(|s| vec![StartSet { items: s.clone(), lift: 0 }]).unwrap_or_default()
}

/// ARAM's starting gold: what you have to spend at the start (Boots and Hextech Alternator is one
/// real start). Weapon of Destiny's start (`destiny_set`) spends no more.
pub const START_GOLD: u32 = 1_400;

/// Weapon of Destiny's start for its item `destiny` (`Scene::destiny`): the costliest part of it
/// (`styles.parts`) that `START_GOLD` buys (`styles.item_gold`) and the tracker may show
/// (`builds::named`), as one set. Of two at one price, the one that goes into fewer of the list's
/// items (Bramble Vest, not Chain Vest, for Thornmail), then the lower id. `parts` holds only parts
/// of 800 gold or more, so two never fit. `None` when no part does, and the champion's own start
/// stays.
pub fn destiny_set(styles: &StylePack, destiny: i64) -> Option<StartSet> {
    let fits = |(part, into): (&i64, &Vec<i64>)| {
        let gold = *styles.item_gold.get(part)?;
        (into.contains(&destiny) && builds::named(styles, *part) && gold <= START_GOLD).then_some((
            gold,
            std::cmp::Reverse(into.len()),
            std::cmp::Reverse(*part),
        ))
    };
    let (_, _, std::cmp::Reverse(part)) = styles.parts.iter().filter_map(fits).max()?;
    Some(StartSet { items: vec![part], lift: 0 })
}

/// What the Start shows and judges buys against now, and whether it's Weapon of Destiny's: with
/// Weapon of Destiny's items still to buy (`Scene::destiny_items`), each one's part that fits
/// (`destiny_set`) as a set of its own, a part two share once, in place of any other set; holding
/// either is the start done. Without a part that fits, the champion's own (`sets`). Empty without
/// the champion in the list.
pub fn scene_sets(scene: &Scene) -> (Vec<StartSet>, bool) {
    let mut parts: Vec<StartSet> = Vec::new();
    for choice in scene.destiny_items() {
        if let Some(set) = destiny_set(scene.styles, choice.item.id)
            && !parts.contains(&set)
        {
            parts.push(set);
        }
    }
    if !parts.is_empty() {
        return (parts, true);
    }
    let data = scene.champion.and_then(|c| scene.styles.champions.get(&c));
    (data.map(sets).unwrap_or_default(), false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The game's start, listed at 0 on its clock.
    const LISTED: GameStart = GameStart::Listed(Duration::ZERO);

    /// Two Daggers and Aether Wisp (a real start); potions are never starters (`POTIONS`).
    const START: [i64; 3] = [1042, 1042, 3113];

    fn at(t: Instant, ms: u64) -> Instant {
        t + Duration::from_millis(ms)
    }

    fn ms(n: u64) -> Option<Duration> {
        Some(Duration::from_millis(n))
    }

    fn secs(s: u64) -> Option<Duration> {
        Some(Duration::from_secs(s))
    }

    /// Most tests judge one starting set.
    trait OneSet {
        fn one(
            &mut self,
            items: &[i64],
            starters: &[i64],
            clock: Option<Duration>,
            start: GameStart,
            now: Instant,
        ) -> Option<StartEnd>;
    }

    impl OneSet for StartWindow {
        fn one(
            &mut self,
            items: &[i64],
            starters: &[i64],
            clock: Option<Duration>,
            start: GameStart,
            now: Instant,
        ) -> Option<StartEnd> {
            self.answer(items, &[starters.to_vec()], clock, start, now)
        }
    }

    /// Long Sword and Guardian's Blade; Long Sword and Pickaxe.
    fn two() -> Vec<Vec<i64>> {
        vec![vec![1036, 3177], vec![1036, 1037]]
    }

    /// A game from `t` with `starts`, its clock 1 ms ahead of this PC's, holding nothing: shown at 10 s.
    fn shown_with(t: Instant, starts: &[Vec<i64>]) -> StartWindow {
        let mut w = StartWindow::default();
        for wall in (0..=10_000).step_by(2_000) {
            assert_eq!(w.answer(&[], starts, ms(wall + 1), LISTED, at(t, wall)), None);
        }
        assert!(w.show(at(t, 10_000), false));
        w
    }

    /// A game from `t` due at 10 s and holding Doran's Ring from then, under the usual set: not ended.
    fn due_with_ring(t: Instant) -> (StartWindow, Vec<Vec<i64>>) {
        let usual = vec![vec![1056, 1042, 1042]];
        let mut w = StartWindow::default();
        for wall in (0..=10_000).step_by(2_000) {
            let held: &[i64] = if wall == 10_000 { &[1056] } else { &[] };
            assert_eq!(w.answer(held, &usual, ms(wall + 1), LISTED, at(t, wall)), None);
        }
        (w, usual)
    }

    #[test]
    fn between_answers_the_window_judges_new_sets_while_it_is_due_or_showing() {
        let t = Instant::now();
        // Due: the sets change to Weapon of Destiny's part, and the Ring was a buy off it.
        let (mut w, _) = due_with_ring(t);
        assert!(w.open() && w.shown_into().is_none());
        let off = Some(StartEnd::NotShown(StartGone::OffList(1056)));
        assert_eq!(w.judge(&[vec![1058]], |_| true), off);
        assert!(!w.open(), "over");
        assert_eq!(w.judge(&[vec![1058]], |_| true), None, "once");
        // Showing: the same, now gone.
        let (mut w, _) = due_with_ring(t);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.judge(&[vec![1058]], |_| true), Some(StartEnd::Gone(StartGone::OffList(1056))));
        assert_eq!(w.judge(&[vec![1058]], |_| true), None);
        // Holding the new set whole: all bought.
        let (mut w, _) = due_with_ring(t);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.judge(&[vec![1056]], |_| true), Some(StartEnd::Gone(StartGone::AllBought)));
        // Sets that still list the buy end nothing.
        let (mut w, usual) = due_with_ring(t);
        assert_eq!(w.judge(&usual, |_| true), None);
        assert!(w.open());
        // Waiting: nothing, and the phase doesn't move.
        let mut w = StartWindow::default();
        assert_eq!(w.judge(&[], |_| true), None);
        assert_eq!(w, StartWindow::default());
        assert_eq!(w.answer(&[], &[vec![1056]], ms(1), LISTED, at(t, 0)), None, "still waiting, not over");
        // Over: this only documents it, as `end_by` never moves an Over window.
        let (mut over, _) = due_with_ring(t);
        over.judge(&[vec![1058]], |_| true);
        let before = format!("{over:?}");
        assert_eq!(over.judge(&[vec![1056]], |_| true), None);
        assert_eq!(format!("{over:?}"), before);
    }

    /// The test list prices Needlessly Large Rod, Shadowflame and Luden's Companion only.
    fn priced(id: i64) -> bool {
        [1058, 3145, 4645].contains(&id)
    }

    #[test]
    fn a_judge_with_no_sets_between_answers_leaves_a_due_window_open() {
        let t = Instant::now();
        let (mut w, _) = due_with_ring(t);
        assert_eq!(w.judge(&[], |_| true), None);
        assert!(w.open(), "no scene to judge against: not 'only potions'");
        assert_eq!(w.judge(&[vec![2003]], |_| true), None, "a set of only potions is no set either");
        assert!(w.open());
    }

    #[test]
    fn on_weapon_of_destiny_s_start_only_a_priced_buy_off_its_part_ends_it() {
        let t = Instant::now();
        let part = [vec![1058]];
        // Showing, Long Sword bought: unpriced, so the part is still to buy.
        let mut w = shown_with(t, &part);
        assert_eq!(w.answer_with(&[1036], &part, priced, ms(10_501), LISTED, at(t, 10_500)), None);
        assert!(w.showing(at(t, 10_500)));
        // Then a priced item off the part ends it.
        let end = w.answer_with(&[1036, 3145], &part, priced, ms(11_001), LISTED, at(t, 11_000));
        assert_eq!(end, Some(StartEnd::Gone(StartGone::OffList(3145))));
        // Holding the part whole still ends it.
        let mut w = shown_with(t, &part);
        let end = w.answer_with(&[1058], &part, priced, ms(10_501), LISTED, at(t, 10_500));
        assert_eq!(end, Some(StartEnd::Gone(StartGone::AllBought)));
        // Due, between answers: the judge follows the same rule.
        let usual = vec![vec![1056]];
        let mut w = StartWindow::default();
        for wall in (0..=10_000).step_by(2_000) {
            let held: &[i64] = if wall == 10_000 { &[1036] } else { &[] };
            let end = w.answer_with(held, &usual, |id| id == 1056, ms(wall + 1), LISTED, at(t, wall));
            assert_eq!(end, None);
        }
        assert_eq!(w.judge(&part, priced), None);
        assert!(w.open());
        // The usual start: every off-list buy ends it.
        assert_eq!(w.judge(&part, |_| true), Some(StartEnd::NotShown(StartGone::OffList(1036))));
    }

    #[test]
    fn with_two_sets_either_one_held_ends_it_and_only_a_buy_neither_lists_is_off_the_list() {
        let t = Instant::now();
        let sets = two();
        let gone = |why| Some(StartEnd::Gone(why));
        let answer = |w: &mut StartWindow, items: &[i64], wall: u64| {
            w.answer(items, &sets, ms(wall + 1), LISTED, at(t, wall))
        };
        let mut w = shown_with(t, &sets);
        assert_eq!(answer(&mut w, &[1036], 12_000), None, "Long Sword is in both");
        assert_eq!(answer(&mut w, &[1036, 3177], 14_000), gone(StartGone::AllBought), "the first set");
        let mut w = shown_with(t, &sets);
        assert_eq!(
            answer(&mut w, &[1037], 12_000),
            None,
            "Pickaxe: in the second set only, not off the list"
        );
        assert_eq!(answer(&mut w, &[1037, 1036], 14_000), gone(StartGone::AllBought), "the second set");
        let mut w = shown_with(t, &sets);
        assert_eq!(answer(&mut w, &[1037, 3070], 12_000), gone(StartGone::OffList(3070)), "Tear: in neither");
    }

    #[test]
    fn a_set_of_only_potions_is_no_set_beside_a_real_one_and_two_of_them_never_show() {
        let t = Instant::now();
        let sets = vec![vec![2003, 2003], vec![1056]];
        let mut w = shown_with(t, &sets);
        assert_eq!(
            w.answer(&[], &sets, ms(12_001), LISTED, at(t, 12_000)),
            None,
            "nothing held isn't all bought"
        );
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[1056], &sets, ms(14_001), LISTED, at(t, 14_000)), all);
        let only = vec![vec![2003], vec![2031, 2003]];
        let mut w = StartWindow::default();
        let ends: Vec<StartEnd> = (0..=10_000)
            .step_by(2_000)
            .filter_map(|wall| w.answer(&[], &only, ms(wall + 1), LISTED, at(t, wall)))
            .collect();
        assert_eq!(ends, vec![StartEnd::NotShown(StartGone::OnlyPotions)]);
    }

    #[test]
    fn an_item_that_comes_without_a_buy_counts_when_either_set_lists_it() {
        let t = Instant::now();
        let sets = vec![vec![1056], vec![2052, 1036]];
        let mut w = shown_with(t, &sets);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(
            w.answer(&[2052, 1036], &sets, ms(12_001), LISTED, at(t, 12_000)),
            all,
            "Poro-Snax listed by the second"
        );
    }

    /// Answers holding `items`, every 2 s of this PC's clock from `from` ms to `to` (and at `to`),
    /// the game's clock `lead` ms ahead of it and its start listed at 0: what they said.
    fn running(
        w: &mut StartWindow,
        items: &[i64],
        starters: &[i64],
        t: Instant,
        (from, to): (u64, u64),
        lead: u64,
    ) -> Vec<StartEnd> {
        let mut walls: Vec<u64> = (from..=to).step_by(2_000).collect();
        if walls.last() != Some(&to) {
            walls.push(to);
        }
        walls
            .into_iter()
            .filter_map(|wall| w.one(items, starters, ms(wall + lead), LISTED, at(t, wall)))
            .collect()
    }

    /// A game from `t`, its clock running 1 ms ahead of this PC's, holding nothing: shown at 10 s.
    fn shown(t: Instant) -> StartWindow {
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 10_000), 1), vec![]);
        assert!(w.show(at(t, 10_000), false));
        assert!(w.showing(at(t, 10_000)));
        w
    }

    #[test]
    fn the_start_shows_ten_seconds_into_the_game_on_its_clock() {
        let t = Instant::now();
        assert_eq!(
            (START_AT, START_LATE, START_CAP),
            (secs(10).unwrap(), secs(60).unwrap(), secs(90).unwrap())
        );
        let mut w = StartWindow::default();
        // An answer without the game's clock arms nothing.
        assert_eq!(w.one(&[], &START, None, LISTED, t), None);
        assert!(!w.open() && !w.show(at(t, 20_000), false));
        // The first with it, 4 s into the game, then 2 s on each: its clock runs, short of 10 s.
        for (wall, clock) in [(1_000, 4), (3_000, 6), (5_000, 8)] {
            assert_eq!(w.one(&[], &START, secs(clock), LISTED, at(t, wall)), None);
        }
        // This PC's clock is no game clock: nothing shows before an answer says 10 s.
        assert!(!w.open() && !w.show(at(t, 6_999), false) && !w.showing(at(t, 6_999)));
        assert_eq!(w.one(&[], &START, ms(9_999), LISTED, at(t, 6_999)), None);
        assert!(!w.show(at(t, 6_999), false), "9.999 s is short of 10");
        // The answer that says 10 s: due, and it shows at that pass.
        assert_eq!(w.one(&[], &START, secs(10), LISTED, at(t, 7_000)), None);
        assert!(w.open());
        assert!(w.show(at(t, 7_000), false));
        assert!(!w.show(at(t, 7_500), false), "once");
        assert_eq!(w.ends(), Some(at(t, 97_000)));
        assert_eq!(w.shown_into(), secs(10));
        assert_eq!(w.seen().crossed, secs(10));
        // Later answers change nothing.
        assert_eq!(w.one(&[], &START, secs(12), LISTED, at(t, 9_000)), None);
        assert!(w.showing(at(t, 9_000)));
    }

    #[test]
    fn a_clock_of_0_is_the_loading_screen_s_and_arms_nothing() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(w.one(&[], &START, Some(Duration::ZERO), LISTED, t), None);
        assert!(!w.open());
        // The clock running from 3 s, 2 s later: due at the answer that says 10 s.
        assert_eq!(running(&mut w, &[], &START, t, (2_000, 9_000), 1_000), vec![]);
        assert!(w.show(at(t, 9_000), false));
        assert_eq!(w.shown_into(), secs(10));
    }

    #[test]
    fn cards_drawn_at_ten_seconds_hold_the_start_until_a_pass_without_them() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        // The game's clock 0.2 s ahead of this PC's: the answer at 10 s says 10.2 s.
        assert_eq!(running(&mut w, &[], &START, t, (0, 10_000), 200), vec![]);
        for n in [10_000, 12_000, 25_000] {
            assert!(!w.show(at(t, n), true), "the first cards up at {n} ms");
        }
        assert_eq!(w.shown_into(), None);
        assert!(w.show(at(t, 25_200), false));
        assert_eq!(w.shown_into(), Some(Duration::from_millis(25_400)), "on the game's clock");
        // The cap counts from then, not from 10 s.
        assert_eq!(w.ends(), Some(at(t, 115_200)));
        // Once shown, cards change nothing here: the overlay hides it while they're up.
        assert!(!w.show(at(t, 30_000), true));
        assert!(w.showing(at(t, 30_000)));
    }

    #[test]
    fn a_game_augur_comes_into_late_never_shows_the_start_and_says_so_once() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        // Augur's first answer 151.5 s into the game, and the next 2 s on: late, said once.
        assert_eq!(w.one(&[1042], &START, ms(151_500), LISTED, t), None);
        let late = StartEnd::NotShown(StartGone::Late(Duration::from_millis(153_500)));
        assert_eq!(w.one(&[1042], &START, ms(153_500), LISTED, at(t, 2_000)), Some(late));
        assert!(!w.show(at(t, 2_000), false) && !w.open());
        assert_eq!(w.one(&[1042, 1001], &START, secs(156), LISTED, at(t, 4_000)), None, "said once");
        // At 60 s exactly: late.
        let mut w = StartWindow::default();
        w.one(&[], &START, secs(58), LISTED, t);
        let late = Some(StartEnd::NotShown(StartGone::Late(START_LATE)));
        assert_eq!(w.one(&[], &START, secs(60), LISTED, at(t, 2_000)), late);
        // Just under it: due at that answer, as far into the game as it is.
        let mut w = StartWindow::default();
        w.one(&[], &START, ms(57_900), LISTED, t);
        assert_eq!(w.one(&[], &START, ms(59_900), LISTED, at(t, 2_000)), None);
        assert!(w.show(at(t, 2_000), false));
        assert_eq!(w.shown_into(), ms(59_900));
        // Judged from the game's start: 61 s on a clock whose game started at 2 s is 59 s in.
        let mut w = StartWindow::default();
        let at_2 = GameStart::Listed(Duration::from_secs(2));
        w.one(&[], &START, secs(59), at_2, t);
        assert_eq!(w.one(&[], &START, secs(61), at_2, at(t, 2_000)), None);
        assert!(w.show(at(t, 2_000), false));
        // A champion without starting items: nothing to say, late or not.
        let mut w = StartWindow::default();
        w.one(&[], &[], secs(300), LISTED, t);
        assert_eq!(w.one(&[], &[], secs(302), LISTED, at(t, 2_000)), None);
        assert!(!w.open());
    }

    #[test]
    fn a_two_item_start_bought_one_item_at_a_time_goes_with_the_last() {
        let t = Instant::now();
        let mut w = shown(t);
        assert_eq!(w.one(&[1042], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![1042]);
        // Two Daggers: the id twice.
        assert_eq!(w.one(&[1042, 1042], &START, secs(14), LISTED, at(t, 14_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        assert!(w.showing(at(t, 14_000)), "Aether Wisp is still to buy");
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.one(&[1042, 1042, 3113], &START, secs(16), LISTED, at(t, 16_000)), all);
        assert!(!w.showing(at(t, 16_000)) && !w.open());
        assert_eq!(w.one(&[1042, 1042, 3113], &START, secs(18), LISTED, at(t, 18_000)), None, "said once");
    }

    #[test]
    fn a_whole_start_bought_before_or_after_it_shows_ends_it_at_that_answer() {
        let t = Instant::now();
        let all = StartGone::AllBought;
        let mut w = shown(t);
        assert_eq!(
            w.one(&[3113, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)),
            Some(StartEnd::Gone(all))
        );
        assert!(!w.showing(at(t, 12_000)) && w.ends().is_none());
        // Before it's due: it never shows, and the answer that would have made it due says so.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 2_000), 1), vec![]);
        assert_eq!(w.one(&[3113, 1042, 1042], &START, ms(4_001), LISTED, at(t, 4_000)), None, "not due yet");
        assert_eq!(
            running(&mut w, &[3113, 1042, 1042], &START, t, (6_000, 10_000), 1),
            vec![StartEnd::NotShown(all)]
        );
        assert!(!w.show(at(t, 10_000), false) && !w.open());
        assert_eq!(w.one(&[3113, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)), None, "said once");
        // A starter bought before it's due only leaves the list.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 2_000), 1), vec![]);
        assert_eq!(running(&mut w, &[3113], &START, t, (4_000, 10_000), 1), vec![]);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.held(), vec![3113]);
    }

    #[test]
    fn an_off_list_buy_ends_it_and_copies_beyond_the_list_are_neither() {
        let t = Instant::now();
        let mut w = shown(t);
        // A mode copy of Aether Wisp is Aether Wisp.
        assert_eq!(w.one(&[223113], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![3113]);
        let mut w = shown(t);
        // A third Dagger is more than the start lists, and not off the list.
        assert_eq!(w.one(&[1042, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert!(w.showing(at(t, 12_000)));
        let mut w = shown(t);
        let boots = StartGone::OffList(1001);
        assert_eq!(
            w.one(&[1042, 1001], &START, secs(12), LISTED, at(t, 12_000)),
            Some(StartEnd::Gone(boots))
        );
        assert!(!w.showing(at(t, 12_000)));
        // Off the list before it's due: it never shows, and the answer that would have made it due
        // says so.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 2_000), 1), vec![]);
        assert_eq!(running(&mut w, &[1001], &START, t, (4_000, 10_000), 1), vec![StartEnd::NotShown(boots)]);
        assert!(!w.show(at(t, 10_000), false));
    }

    #[test]
    fn item_13_poro_snax_and_the_trinkets_are_never_a_buy() {
        let t = Instant::now();
        assert_eq!(NOT_A_BUY, [13, 2052, 3340, 3363, 3364]);
        for id in NOT_A_BUY {
            let mut w = shown(t);
            assert_eq!(w.one(&[id], &START, secs(12), LISTED, at(t, 12_000)), None, "{id}");
            assert_eq!(
                w.one(&[id, id, 220000 + id], &START, secs(14), LISTED, at(t, 14_000)),
                None,
                "{id}, more of it"
            );
            assert!(w.showing(at(t, 14_000)) && w.held().is_empty(), "{id}");
        }
        // Item 13 given before the start is due, as in the games that never showed it.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 2_000), 1), vec![]);
        assert_eq!(running(&mut w, &[13], &START, t, (4_000, 10_000), 1), vec![]);
        assert!(w.show(at(t, 10_000), false));
        // A trinket swapped for another, and one held from the start.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[3340], &START, t, (0, 10_000), 1), vec![]);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.one(&[3364], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert!(w.showing(at(t, 12_000)) && w.baseline() == Some(&[][..]));
        // One the start lists counts like any starter.
        let mut w = shown(t);
        assert_eq!(w.one(&[3340], &[3113, 3340], secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![3340]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.one(&[3340, 3113], &[3113, 3340], secs(14), LISTED, at(t, 14_000)), all);
    }

    #[test]
    fn a_dagger_built_into_an_item_after_it_is_bought_stays_held() {
        let t = Instant::now();
        let mut w = shown(t);
        w.one(&[1042, 1042], &START, secs(12), LISTED, at(t, 12_000));
        w.one(&[1042], &START, secs(14), LISTED, at(t, 14_000));
        w.one(&[], &START, secs(16), LISTED, at(t, 16_000));
        assert_eq!(w.held(), vec![1042, 1042], "built into an item, not sold");
        // Bought again after one is built into an item: still the most held at once, so not counted.
        w.one(&[1042, 1042], &START, secs(18), LISTED, at(t, 18_000));
        assert_eq!(w.held(), vec![1042, 1042]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.one(&[3113], &START, secs(20), LISTED, at(t, 20_000)), all);
    }

    #[test]
    fn a_potion_is_never_a_starter_and_never_a_buy() {
        let t = Instant::now();
        assert_eq!(POTIONS, [2003, 2031, 2033]);
        // Anivia's start: Blasting Wand, Refillable Potion and Tear of the Goddess.
        let start = [1026, 2031, 3070];
        let mut w = StartWindow::default();
        assert_eq!(w.one(&[2003], &start, ms(1), LISTED, t), None);
        assert_eq!(w.baseline(), Some(&[][..]), "a potion held at the first answer isn't held");
        assert_eq!(running(&mut w, &[2003], &start, t, (2_000, 10_000), 1), vec![]);
        assert!(w.show(at(t, 10_000), false));
        // Any potion bought, a mode copy too, ends nothing and isn't held.
        for id in POTIONS {
            assert_eq!(w.one(&[id, 220000 + id], &start, secs(12), LISTED, at(t, 12_000)), None, "{id}");
        }
        assert!(w.showing(at(t, 12_000)) && w.held().is_empty());
        // The two that aren't potions: all bought, the potion never needed.
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.one(&[1026, 3070], &start, secs(14), LISTED, at(t, 14_000)), all);
        // Two Daggers with a potion listed: the Daggers alone end it.
        let mut w = shown(t);
        let start = [1042, 1042, 2003];
        assert_eq!(w.one(&[1042, 2003], &start, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.one(&[1042, 1042], &start, secs(14), LISTED, at(t, 14_000)), all);
    }

    #[test]
    fn a_start_of_only_potions_never_shows_and_the_answer_that_would_make_it_due_says_so() {
        let t = Instant::now();
        let only = vec![StartEnd::NotShown(StartGone::OnlyPotions)];
        let mut w = StartWindow::default();
        assert_eq!(w.one(&[], &[2003, 2003], None, LISTED, t), None);
        // Answers short of 10 s on the game's clock say nothing; the one at 10 s says it, once.
        assert_eq!(running(&mut w, &[], &[2003, 2003], t, (1_000, 9_000), 0), vec![]);
        assert_eq!(running(&mut w, &[], &[2003, 2003], t, (10_000, 12_000), 0), only);
        assert!(!w.show(at(t, 12_000), false) && !w.showing(at(t, 12_000)));
        assert_eq!(w.one(&[2003], &[2003, 2003], secs(14), LISTED, at(t, 14_000)), None, "said once");
        // No starting items at all: nothing to say.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &[], t, (0, 12_000), 0), vec![]);
        assert!(!w.open());
        // Augur came in late: that, not the potions.
        let mut w = StartWindow::default();
        w.one(&[], &[2031], secs(90), LISTED, t);
        assert_eq!(
            w.one(&[], &[2031], secs(92), LISTED, at(t, 2_000)),
            Some(StartEnd::NotShown(StartGone::Late(Duration::from_secs(92))))
        );
    }

    #[test]
    fn what_the_first_answer_holds_is_held_and_never_off_the_list() {
        let t = Instant::now();
        // A Dagger bought before the game's first answer is held, so it isn't listed.
        let mut w = StartWindow::default();
        assert_eq!(w.baseline(), None);
        w.one(&[1042], &START, secs(2), LISTED, t);
        assert_eq!((w.baseline(), w.held()), (Some(&[1042][..]), vec![1042]));
        assert_eq!(w.one(&[1042], &START, secs(10), LISTED, at(t, 8_000)), None);
        assert!(w.show(at(t, 8_000), false), "Aether Wisp and a Dagger are left");
        assert_eq!(w.one(&[1042, 1042], &START, secs(12), LISTED, at(t, 10_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        // An item off the list held at the first answer isn't a buy.
        let mut w = StartWindow::default();
        w.one(&[3089], &START, secs(2), LISTED, t);
        w.one(&[3089], &START, secs(10), LISTED, at(t, 8_000));
        assert!(w.show(at(t, 8_000), false));
        assert_eq!(w.one(&[3089], &START, secs(12), LISTED, at(t, 10_000)), None);
        assert!(w.showing(at(t, 10_000)));
        // A whole start held at the first answer never shows, and the answer that would have made
        // it due says so.
        let mut w = StartWindow::default();
        assert_eq!(w.one(&[3113, 1042, 1042], &START, secs(2), LISTED, t), None);
        let all = Some(StartEnd::NotShown(StartGone::AllBought));
        assert_eq!(w.one(&[3113, 1042, 1042], &START, secs(10), LISTED, at(t, 8_000)), all);
        assert!(!w.show(at(t, 8_000), false));
    }

    #[test]
    fn the_start_goes_ninety_seconds_after_it_shows() {
        let t = Instant::now();
        let mut w = shown(t);
        let end = at(t, 100_000);
        assert_eq!(w.ends(), Some(end));
        assert!(w.showing(end - Duration::from_millis(1)) && !w.showing(end));
        let cap = Some(StartEnd::Gone(StartGone::Cap));
        assert_eq!(w.capped(end - Duration::from_millis(1)), None);
        assert_eq!(w.capped(end), cap);
        assert_eq!((w.capped(end), w.ends(), w.open()), (None, None, false), "once");
        // An answer after the end says so, once.
        let mut w = shown(t);
        assert_eq!(w.one(&[], &START, secs(100), LISTED, end), cap);
        assert_eq!(w.one(&[1056, 2003, 2003], &START, secs(102), LISTED, end), None);
    }

    #[test]
    fn a_champion_without_starting_items_never_shows_them_and_says_nothing() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[1056, 1001], &[], t, (0, 12_000), 1), vec![]);
        assert!(!w.show(at(t, 12_000), false) && !w.showing(at(t, 12_000)));
        assert!(w.ends().is_none() && !w.open());
        assert_eq!((w.seen().crossed, w.seen().no_starters), (ms(10_001), true));
        // A champion with them settles without the mark.
        assert!(!shown(t).seen().no_starters);
    }

    #[test]
    fn nothing_shows_before_an_answer_says_ten_seconds_past_the_game_s_start() {
        let t = Instant::now();
        let started = GameStart::Listed(Duration::from_millis(30));
        let mut w = StartWindow::default();
        for (wall, clock) in [(0, 6_030), (2_000, 8_030), (4_000, 10_020)] {
            assert_eq!(w.one(&[], &START, ms(clock), started, at(t, wall)), None);
            assert!(!w.open() && !w.show(at(t, wall), false), "{clock} ms is short of 10.03 s");
        }
        assert_eq!(w.one(&[], &START, ms(10_040), started, at(t, 4_010)), None);
        assert!(w.show(at(t, 4_010), false));
        let seen = w.seen();
        assert_eq!((seen.crossed, seen.game_start, seen.events), (ms(10_040), ms(30), true));
        assert_eq!(seen.running_from, Some((at(t, 2_000), Duration::from_millis(8_030))));
    }

    #[test]
    fn a_frozen_loading_clock_never_runs_and_the_game_s_clock_decides() {
        let t = Instant::now();
        let started = GameStart::Listed(Duration::from_millis(30));
        let mut w = StartWindow::default();
        // The loading screen's answers: 0.03 s for 40 s.
        for wall in (0..=40_000).step_by(2_000) {
            assert_eq!(w.one(&[], &START, ms(30), started, at(t, wall)), None);
        }
        assert!(!w.open() && w.seen().running_from.is_none());
        // Landed at 41.5 s: the clock runs from 2.5 s, and 10 s on the game's clock is due.
        for (wall, clock) in
            [(41_500, 500), (43_500, 2_500), (45_500, 4_500), (47_500, 6_500), (49_500, 8_500)]
        {
            assert_eq!(w.one(&[], &START, ms(clock), started, at(t, wall)), None);
            assert!(!w.open(), "{clock}");
        }
        assert_eq!(w.one(&[], &START, ms(10_500), started, at(t, 51_500)), None);
        assert!(w.show(at(t, 51_500), false));
        assert_eq!(w.seen().running_from, Some((at(t, 43_500), Duration::from_millis(2_500))));
        // A loading clock frozen at 70 s isn't Augur coming in late: it never runs.
        let mut w = StartWindow::default();
        for wall in (0..=20_000).step_by(2_000) {
            assert_eq!(w.one(&[], &START, secs(70), started, at(t, wall)), None);
        }
        for (wall, clock) in [(21_000, 500), (23_000, 2_500), (31_000, 10_500)] {
            assert_eq!(w.one(&[], &START, ms(clock), started, at(t, wall)), None, "{clock}");
        }
        assert!(w.show(at(t, 31_000), false));
    }

    #[test]
    fn a_creeping_clock_never_runs() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        // 0.1 s more of the game every 2 s, well past 10 s on it.
        for k in 0..200 {
            assert_eq!(w.one(&[], &START, ms(30 + 100 * k), LISTED, at(t, 2_000 * k)), None);
        }
        assert!(!w.open() && w.seen().running_from.is_none());
    }

    #[test]
    fn a_game_start_listed_late_is_waited_for() {
        let t = Instant::now();
        let started = GameStart::Listed(Duration::from_millis(30));
        let mut w = StartWindow::default();
        for wall in [0, 2_000, 4_000, 6_000] {
            assert_eq!(w.one(&[], &START, ms(500 + wall), GameStart::NotListed, at(t, wall)), None);
        }
        assert!(!w.open() && w.seen().running_from.is_some() && w.seen().events);
        // Listed from 8 s on: the clock decides from then.
        assert_eq!(w.one(&[], &START, ms(8_500), started, at(t, 8_000)), None);
        assert!(!w.open());
        assert_eq!(w.one(&[], &START, ms(10_500), started, at(t, 10_000)), None);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.seen().game_start, ms(30));
        // Events that never name it: never due, however long the clock runs.
        let mut w = StartWindow::default();
        for wall in (0..=120_000).step_by(2_000) {
            assert_eq!(w.one(&[], &START, ms(500 + wall), GameStart::NotListed, at(t, wall)), None);
        }
        assert!(!w.open() && w.seen().game_start.is_none());
    }

    #[test]
    fn without_events_the_running_clock_decides_until_an_answer_lists_them() {
        let t = Instant::now();
        let none = GameStart::NoEvents;
        let mut w = StartWindow::default();
        for (wall, clock) in [(0, 500), (2_000, 2_500), (4_000, 4_500), (6_000, 6_500), (8_000, 8_500)] {
            assert_eq!(w.one(&[], &START, ms(clock), none, at(t, wall)), None);
        }
        assert!(!w.open());
        assert_eq!(w.one(&[], &START, ms(10_000), none, at(t, 9_500)), None);
        assert!(w.show(at(t, 9_500), false), "10 s on its clock");
        assert!(!w.seen().events);
        // Once an answer lists events, one without them isn't the game's start.
        let mut w = StartWindow::default();
        w.one(&[], &START, ms(500), none, t);
        w.one(&[], &START, ms(2_500), GameStart::NotListed, at(t, 2_000));
        for wall in (4_000..=20_000).step_by(2_000) {
            assert_eq!(w.one(&[], &START, ms(500 + wall), none, at(t, wall)), None);
        }
        assert!(!w.open() && w.seen().events);
    }

    #[test]
    fn a_reconnect_past_a_minute_says_the_game_came_back() {
        let t = Instant::now();
        let came_back = Some(StartEnd::NotShown(StartGone::Resumed(Duration::from_secs(130))));
        // The clock runs to 8.5 s, then stays at 9 s for two minutes while the game reconnects.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 8_000), 500), vec![]);
        for wall in (9_000..=129_000).step_by(2_000) {
            assert_eq!(w.one(&[], &START, secs(9), LISTED, at(t, wall)), None);
        }
        assert!(!w.show(at(t, 129_000), false));
        assert_eq!(w.one(&[], &START, secs(130), LISTED, at(t, 131_000)), came_back);
        assert!(!w.open() && !w.show(at(t, 131_000), false));
        assert_eq!(w.seen().crossed, secs(130));
        // The game says nothing for two minutes, or a clock of 0.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 8_000), 500), vec![]);
        for wall in (9_000..=129_000).step_by(2_000) {
            let clock = if wall % 4_000 == 1_000 { None } else { Some(Duration::ZERO) };
            assert_eq!(w.one(&[], &START, clock, LISTED, at(t, wall)), None);
        }
        assert_eq!(w.one(&[], &START, secs(130), LISTED, at(t, 131_000)), came_back);
        // Back within the minute: due at the first answer after it, as in any game.
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 8_000), 500), vec![]);
        assert_eq!(w.one(&[], &START, secs(40), LISTED, at(t, 40_000)), None);
        assert!(w.show(at(t, 40_000), false));
    }

    #[test]
    fn a_late_answer_only_delays_it_and_cards_held_past_a_minute_never_make_it_late() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(running(&mut w, &[], &START, t, (0, 8_000), 0), vec![]);
        // An answer that came late: 2.2 s more of the game in 4.5 s of this PC's. Not running, so not
        // due yet; the next is.
        assert_eq!(w.one(&[], &START, ms(10_200), LISTED, at(t, 12_500)), None);
        assert!(!w.open());
        assert_eq!(w.one(&[], &START, ms(12_200), LISTED, at(t, 14_500)), None);
        assert!(w.open());
        assert_eq!(w.seen().crossed, ms(12_200));
        // Cards up until 80 s, while the game's clock passes a minute: nothing judges it again.
        for wall in (16_500..=78_500).step_by(2_000) {
            assert_eq!(w.one(&[], &START, ms(wall - 2_300), LISTED, at(t, wall)), None);
            assert!(!w.show(at(t, wall), true));
        }
        assert!(w.show(at(t, 80_000), false));
    }

    #[test]
    fn answers_without_a_clock_or_at_0_are_left_out() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        w.one(&[], &START, secs(2), LISTED, at(t, 2_000));
        w.one(&[], &START, Some(Duration::ZERO), LISTED, at(t, 4_000));
        w.one(&[], &START, None, LISTED, at(t, 6_000));
        assert!(!w.open() && w.seen().running_from.is_none(), "one reading is no running clock");
        assert_eq!(w.one(&[], &START, secs(10), LISTED, at(t, 10_000)), None);
        assert!(w.open(), "2 s to 10 s in 8 s: running");
        w.one(&[], &START, Some(Duration::ZERO), LISTED, at(t, 10_500));
        w.one(&[], &START, None, LISTED, at(t, 11_000));
        assert!(w.show(at(t, 11_000), false));
        // Left out, not kept as the reading before: 2 s at 2 s, then 3 s at 4.5 s doesn't run,
        // though from the 0 at 4 s it would.
        for clock in [Some(Duration::ZERO), None] {
            let mut w = StartWindow::default();
            w.one(&[], &START, secs(2), LISTED, at(t, 2_000));
            w.one(&[], &START, clock, LISTED, at(t, 4_000));
            w.one(&[], &START, secs(3), LISTED, at(t, 4_500));
            assert_eq!(w.seen().running_from, None, "{clock:?}");
        }
    }

    #[test]
    fn a_game_clock_near_its_end_never_overflows() {
        let t = Instant::now();
        let start = GameStart::Listed(Duration::MAX - Duration::from_secs(20));
        let mut w = StartWindow::default();
        w.one(&[], &START, Some(Duration::MAX - Duration::from_secs(7)), start, t);
        assert_eq!(
            w.one(&[], &START, Some(Duration::MAX - Duration::from_secs(5)), start, at(t, 2_000)),
            None
        );
        // Cards up for half an hour before it shows.
        assert!(w.show(at(t, 1_800_000), false));
        assert_eq!(w.shown_into(), Some(Duration::MAX));
    }

    #[test]
    fn the_start_reads_the_list_s_sets_and_from_a_list_before_them_the_main_build_s_starters() {
        use crate::styles::{BuildOption, ChampionData, Cooldowns, Damage, Family, StartSet};
        let build = |starters: Vec<i64>| BuildOption {
            family: Family::Ap,
            items: vec![3118],
            next: vec![],
            sets: vec![],
            cards: vec![],
            starters,
        };
        let mut data = ChampionData {
            roles: vec![],
            damage: Damage::Ap,
            core_items: vec![],
            cooldowns: Cooldowns::default(),
            builds: vec![build(vec![1056, 2003])],
            wod: vec![],
            destiny: vec![],
            paths: vec![],
            fourth: vec![],
            starts: vec![],
        };
        assert_eq!(sets(&data), vec![StartSet { items: vec![1056, 2003], lift: 0 }], "a list from before");
        data.starts = vec![
            StartSet { items: vec![1036, 1037], lift: 9 },
            StartSet { items: vec![1036, 3177], lift: 28 },
        ];
        assert_eq!(sets(&data), data.starts, "the list's sets, the most played first");
        data.starts.clear();
        data.builds = vec![build(vec![])];
        assert!(sets(&data).is_empty(), "no starters, no sets");
        data.builds.clear();
        assert!(sets(&data).is_empty());
    }

    /// A list with Shadowflame (4645) and its parts: Needlessly Large Rod 1,200, Hextech Alternator
    /// 1,100, Verdant Barrier 1,600 (past starting gold) and a costlier unnamed Blasting Wand 1,300;
    /// Rabadon's (3089) with only the unnamed one.
    fn destiny_list() -> StylePack {
        let mut styles = crate::styles::sample_styles(1);
        styles.items.extend([
            (4645, "Shadowflame".to_string()),
            (1058, "Needlessly Large Rod".to_string()),
            (3145, "Hextech Alternator".to_string()),
            (4632, "Verdant Barrier".to_string()),
        ]);
        styles.item_gold.extend([(4645, 3200), (1058, 1200), (3145, 1100), (4632, 1600), (1026, 1300)]);
        styles.parts.extend([
            (1058, vec![4645]),
            (3145, vec![4645]),
            (4632, vec![4645]),
            (1026, vec![3089, 4645]),
        ]);
        styles
    }

    #[test]
    fn weapon_of_destiny_starts_with_the_costliest_part_starting_gold_buys_that_the_list_names() {
        let styles = destiny_list();
        assert_eq!(
            destiny_set(&styles, 4645),
            Some(StartSet { items: vec![1058], lift: 0 }),
            "Verdant Barrier is past 1,400 and the costlier Blasting Wand is unnamed"
        );
        assert_eq!(destiny_set(&styles, 3089), None, "Rabadon's only part is unnamed");
        let mut tie = styles.clone();
        tie.item_gold.insert(3145, 1200);
        assert_eq!(destiny_set(&tie, 4645).unwrap().items, vec![1058], "one price: the lower id");
        let mut poor = styles.clone();
        poor.item_gold.retain(|id, _| *id == 4645);
        assert_eq!(destiny_set(&poor, 4645), None, "no part priced");
        assert_eq!(destiny_set(&styles, 3118), None, "no part");
    }

    #[test]
    fn of_two_parts_at_one_price_the_destiny_start_is_the_one_that_goes_into_fewer_items() {
        // As Thornmail's Bramble Vest (Thornmail alone) against its Chain Vest (many armour items):
        // the part that goes into fewer items is the one that leads to Weapon of Destiny's item.
        let mut tie = destiny_list();
        tie.item_gold.insert(3145, 1200);
        tie.parts.insert(1058, vec![4645, 3089]);
        assert_eq!(
            destiny_set(&tie, 4645).unwrap().items,
            vec![3145],
            "the Alternator goes into Shadowflame alone"
        );
        tie.parts.insert(3145, vec![4645, 3089]);
        assert_eq!(destiny_set(&tie, 4645).unwrap().items, vec![1058], "into as many: the lower id");
        // The price comes first: Needlessly Large Rod (1,200, into two) beats Hextech Alternator
        // (1,100, into one).
        let mut dearer = destiny_list();
        dearer.parts.insert(1058, vec![4645, 3089]);
        assert_eq!(destiny_set(&dearer, 4645).unwrap().items, vec![1058], "the dearer part");
    }
}
