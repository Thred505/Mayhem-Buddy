//! The starting items: when they show, on the game's own clock, and what ends them. The caller
//! reads the game and keeps the time, so this runs on Linux.

use crate::notes::base_item;
use crate::riot::GameStart;
use std::time::{Duration, Instant};

/// The starting items show this far into the game, on the game's own clock: the loading screen
/// doesn't count.
pub const START_AT: Duration = Duration::from_secs(10);

/// A game whose first answer comes this far into it never shows them: Augur came in mid-game, and
/// what you hold by then is no start.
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
    /// You hold every starting item.
    AllBought,
    /// You bought this item, and the starting items don't list it (a base id).
    OffList(i64),
    /// `START_CAP` passed.
    Cap,
    /// Every starting item is a potion: there's nothing to show.
    OnlyPotions,
    /// The game's first answer came this far into it, `START_LATE` or later.
    Late(Duration),
}

/// How the starting items ended, once a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartEnd {
    /// They showed, then went.
    Gone(StartGone),
    /// They never showed: a buy before they were due or could be drawn, a start of only potions,
    /// or a game Augur came into late.
    NotShown(StartGone),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum StartPhase {
    /// No answer with the game's clock yet.
    #[default]
    Unarmed,
    /// They show at `at` (`clock` into the game), or at the first pass after it with no cards
    /// drawn.
    Due { at: Instant, clock: Duration },
    /// Showing since `since`.
    Shown { at: Instant, clock: Duration, since: Instant },
    /// Ended, or never to show this game.
    Over,
}

/// When the starting items show: `START_AT` into the game on the game's clock, at the first pass
/// with no cards drawn, until you hold every starting item, buy an item they don't list, or
/// `START_CAP`, whichever comes first. The items held count from the game's first answer, so a
/// starter held then isn't listed; an item off the list held then isn't a buy. Potions (`POTIONS`)
/// are left out: never listed, never a buy, and a start of only potions never shows. A game whose
/// first answer comes `START_LATE` into it never shows them. Ids are compared by base. One per
/// game: the caller starts a new one with each game.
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
    /// One answer from the game: the item ids you hold, once per copy, your champion's starting
    /// items, and the game's clock (`gameTime`). How they ended, when this answer ends them.
    pub fn answer(
        &mut self,
        items: &[i64],
        starters: &[i64],
        clock: Option<Duration>,
        _game_start: GameStart,
        now: Instant,
    ) -> Option<StartEnd> {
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
        if self.phase == StartPhase::Unarmed {
            // The first answer with the game's clock arms them, or says why they never show. A clock
            // of 0 isn't one yet: the game hasn't started counting.
            let clock = clock.filter(|c| !c.is_zero())?;
            if !listed {
                // Nothing to show for this champion, and nothing to say.
                self.phase = StartPhase::Over;
                return None;
            }
            if clock >= START_LATE {
                self.phase = StartPhase::Over;
                return Some(StartEnd::NotShown(StartGone::Late(clock)));
            }
            self.phase =
                StartPhase::Due { at: now + START_AT.saturating_sub(clock), clock: clock.max(START_AT) };
        }
        if starters.is_empty() {
            // A start of only potions: said once, when they would have been armed.
            let end = matches!(self.phase, StartPhase::Due { .. })
                .then_some(StartEnd::NotShown(StartGone::OnlyPotions));
            self.phase = StartPhase::Over;
            return end;
        }
        let why = if starters.iter().all(|id| copies(&self.held, *id) >= copies(&starters, *id)) {
            StartGone::AllBought
        } else {
            StartGone::OffList(*self.bought.iter().find(|id| !starters.contains(id))?)
        };
        let (phase, end) = match self.phase {
            StartPhase::Due { .. } => (StartPhase::Over, Some(StartEnd::NotShown(why))),
            StartPhase::Shown { .. } => (StartPhase::Over, Some(StartEnd::Gone(why))),
            phase => (phase, None),
        };
        self.phase = phase;
        end
    }

    /// A pass at `now`, with cards drawn or not: they show once they're due and no cards are drawn.
    /// Whether they showed at this pass.
    pub fn show(&mut self, now: Instant, cards_drawn: bool) -> bool {
        let StartPhase::Due { at, clock } = self.phase else { return false };
        if now < at || cards_drawn {
            return false;
        }
        self.phase = StartPhase::Shown { at, clock, since: now };
        true
    }

    /// They show at `now`.
    pub fn showing(&self, now: Instant) -> bool {
        self.ends().is_some_and(|end| now < end)
    }

    /// When they're due, until they show: the caller wakes then.
    pub fn due(&self) -> Option<Instant> {
        match self.phase {
            StartPhase::Due { at, .. } => Some(at),
            _ => None,
        }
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
            StartPhase::Shown { at, clock, since } => Some(clock + since.saturating_duration_since(at)),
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

    fn secs(s: u64) -> Option<Duration> {
        Some(Duration::from_secs(s))
    }

    /// The clock of a game's first answer once it has just started: a moment past 0, since a clock
    /// of 0 (the loading screen's) arms nothing.
    const STARTED: Option<Duration> = Some(Duration::from_nanos(1));

    /// The game's first answer at `t`, just started on its clock and holding nothing; shown 10 s later.
    fn shown(t: Instant) -> StartWindow {
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &START, STARTED, LISTED, t), None);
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
        assert_eq!(w.answer(&[], &START, None, LISTED, t), None);
        assert_eq!((w.due(), w.open()), (None, false));
        assert!(!w.show(at(t, 20_000), false));
        // The first with it, 4 s into the game: due 6 s later on this PC's clock.
        assert_eq!(w.answer(&[], &START, secs(4), LISTED, at(t, 1_000)), None);
        assert_eq!(w.due(), Some(at(t, 7_000)));
        // A later answer's clock doesn't move it.
        assert_eq!(w.answer(&[], &START, secs(9), LISTED, at(t, 3_000)), None);
        assert_eq!(w.due(), Some(at(t, 7_000)));
        assert!(!w.show(at(t, 6_999), false) && !w.showing(at(t, 6_999)));
        assert!(w.show(at(t, 7_000), false));
        assert!(!w.show(at(t, 7_500), false), "once");
        assert_eq!((w.due(), w.ends()), (None, Some(at(t, 97_000))));
        assert_eq!(w.shown_into(), secs(10));
        assert!(w.open());
    }

    #[test]
    fn a_clock_of_0_is_the_loading_screen_s_and_arms_nothing() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &START, Some(Duration::ZERO), LISTED, t), None);
        assert_eq!((w.due(), w.open()), (None, false));
        // The clock running, 3 s in, 2 s later: due 7 s after it.
        assert_eq!(w.answer(&[], &START, secs(3), LISTED, at(t, 2_000)), None);
        assert_eq!(w.due(), Some(at(t, 9_000)));
        assert!(w.show(at(t, 9_000), false));
        assert_eq!(w.shown_into(), secs(10));
    }

    #[test]
    fn cards_drawn_at_ten_seconds_hold_the_start_until_a_pass_without_them() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        // The first answer 0.2 s into the game: due 9.8 s later.
        w.answer(&[], &START, Some(Duration::from_millis(200)), LISTED, t);
        for ms in [9_800, 12_000, 25_000] {
            assert!(!w.show(at(t, ms), true), "the first cards up at {ms} ms");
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
        let late = StartEnd::NotShown(StartGone::Late(Duration::from_millis(151_500)));
        assert_eq!(w.answer(&[1042], &START, Some(Duration::from_millis(151_500)), LISTED, t), Some(late));
        assert!(!w.show(at(t, 1_000), false) && w.due().is_none() && !w.open());
        assert_eq!(w.answer(&[1042, 1001], &START, secs(153), LISTED, at(t, 2_000)), None, "said once");
        // At 60 s exactly: late.
        let mut w = StartWindow::default();
        assert_eq!(
            w.answer(&[], &START, secs(60), LISTED, t),
            Some(StartEnd::NotShown(StartGone::Late(START_LATE)))
        );
        // Just under it: due at once, as far into the game as it is.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &START, Some(Duration::from_millis(59_900)), LISTED, t), None);
        assert_eq!(w.due(), Some(t));
        assert!(w.show(t, false));
        assert_eq!(w.shown_into(), Some(Duration::from_millis(59_900)));
        // A champion without starting items: nothing to say, late or not.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[], secs(300), LISTED, t), None);
    }

    #[test]
    fn a_two_item_start_bought_one_item_at_a_time_goes_with_the_last() {
        let t = Instant::now();
        let mut w = shown(t);
        assert_eq!(w.answer(&[1042], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![1042]);
        // Two Daggers: the id twice.
        assert_eq!(w.answer(&[1042, 1042], &START, secs(14), LISTED, at(t, 14_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        assert!(w.showing(at(t, 14_000)), "Aether Wisp is still to buy");
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[1042, 1042, 3113], &START, secs(16), LISTED, at(t, 16_000)), all);
        assert!(!w.showing(at(t, 16_000)) && !w.open());
        assert_eq!(w.answer(&[1042, 1042, 3113], &START, secs(18), LISTED, at(t, 18_000)), None, "said once");
    }

    #[test]
    fn a_whole_start_bought_before_or_after_it_shows_ends_it_at_that_answer() {
        let t = Instant::now();
        let all = StartGone::AllBought;
        let mut w = shown(t);
        assert_eq!(
            w.answer(&[3113, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)),
            Some(StartEnd::Gone(all))
        );
        assert!(!w.showing(at(t, 12_000)) && w.ends().is_none());
        // Before it's due: it never shows, and that answer says so.
        let mut w = StartWindow::default();
        w.answer(&[], &START, STARTED, LISTED, t);
        assert_eq!(
            w.answer(&[3113, 1042, 1042], &START, secs(4), LISTED, at(t, 4_000)),
            Some(StartEnd::NotShown(all))
        );
        assert!(!w.show(at(t, 10_000), false) && w.due().is_none());
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)), None, "said once");
        // A starter bought before it's due only leaves the list.
        let mut w = StartWindow::default();
        w.answer(&[], &START, STARTED, LISTED, t);
        w.answer(&[3113], &START, secs(4), LISTED, at(t, 4_000));
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.held(), vec![3113]);
    }

    #[test]
    fn an_off_list_buy_ends_it_and_copies_beyond_the_list_are_neither() {
        let t = Instant::now();
        let mut w = shown(t);
        // A mode copy of Aether Wisp is Aether Wisp.
        assert_eq!(w.answer(&[223113], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![3113]);
        let mut w = shown(t);
        // A third Dagger is more than the start lists, and not off the list.
        assert_eq!(w.answer(&[1042, 1042, 1042], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert!(w.showing(at(t, 12_000)));
        let mut w = shown(t);
        let boots = StartGone::OffList(1001);
        assert_eq!(
            w.answer(&[1042, 1001], &START, secs(12), LISTED, at(t, 12_000)),
            Some(StartEnd::Gone(boots))
        );
        assert!(!w.showing(at(t, 12_000)));
        // Off the list before it's due: it never shows, and that answer says so.
        let mut w = StartWindow::default();
        w.answer(&[], &START, STARTED, LISTED, t);
        assert_eq!(w.answer(&[1001], &START, secs(4), LISTED, at(t, 4_000)), Some(StartEnd::NotShown(boots)));
        assert!(!w.show(at(t, 10_000), false));
    }

    #[test]
    fn item_13_poro_snax_and_the_trinkets_are_never_a_buy() {
        let t = Instant::now();
        assert_eq!(NOT_A_BUY, [13, 2052, 3340, 3363, 3364]);
        for id in NOT_A_BUY {
            let mut w = shown(t);
            assert_eq!(w.answer(&[id], &START, secs(12), LISTED, at(t, 12_000)), None, "{id}");
            assert_eq!(
                w.answer(&[id, id, 220000 + id], &START, secs(14), LISTED, at(t, 14_000)),
                None,
                "{id}, more of it"
            );
            assert!(w.showing(at(t, 14_000)) && w.held().is_empty(), "{id}");
        }
        // Item 13 given before the start is due, as in the games that never showed it.
        let mut w = StartWindow::default();
        w.answer(&[], &START, STARTED, LISTED, t);
        assert_eq!(w.answer(&[13], &START, secs(4), LISTED, at(t, 4_000)), None);
        assert!(w.show(at(t, 10_000), false));
        // A trinket swapped for another, and one held from the start.
        let mut w = StartWindow::default();
        w.answer(&[3340], &START, STARTED, LISTED, t);
        assert!(w.show(at(t, 10_000), false));
        assert_eq!(w.answer(&[3364], &START, secs(12), LISTED, at(t, 12_000)), None);
        assert!(w.showing(at(t, 12_000)) && w.baseline() == Some(&[][..]));
        // One the start lists counts like any starter.
        let mut w = shown(t);
        assert_eq!(w.answer(&[3340], &[3113, 3340], secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.held(), vec![3340]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[3340, 3113], &[3113, 3340], secs(14), LISTED, at(t, 14_000)), all);
    }

    #[test]
    fn a_dagger_built_into_an_item_after_it_is_bought_stays_held() {
        let t = Instant::now();
        let mut w = shown(t);
        w.answer(&[1042, 1042], &START, secs(12), LISTED, at(t, 12_000));
        w.answer(&[1042], &START, secs(14), LISTED, at(t, 14_000));
        w.answer(&[], &START, secs(16), LISTED, at(t, 16_000));
        assert_eq!(w.held(), vec![1042, 1042], "built into an item, not sold");
        // Bought again after one is built into an item: still the most held at once, so not counted.
        w.answer(&[1042, 1042], &START, secs(18), LISTED, at(t, 18_000));
        assert_eq!(w.held(), vec![1042, 1042]);
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[3113], &START, secs(20), LISTED, at(t, 20_000)), all);
    }

    #[test]
    fn a_potion_is_never_a_starter_and_never_a_buy() {
        let t = Instant::now();
        assert_eq!(POTIONS, [2003, 2031, 2033]);
        // Anivia's start: Blasting Wand, Refillable Potion and Tear of the Goddess.
        let start = [1026, 2031, 3070];
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[2003], &start, STARTED, LISTED, t), None);
        assert_eq!(w.baseline(), Some(&[][..]), "a potion held at the first answer isn't held");
        assert!(w.show(at(t, 10_000), false));
        // Any potion bought, a mode copy too, ends nothing and isn't held.
        for id in POTIONS {
            assert_eq!(w.answer(&[id, 220000 + id], &start, secs(12), LISTED, at(t, 12_000)), None, "{id}");
        }
        assert!(w.showing(at(t, 12_000)) && w.held().is_empty());
        // The two that aren't potions: all bought, the potion never needed.
        let all = Some(StartEnd::Gone(StartGone::AllBought));
        assert_eq!(w.answer(&[1026, 3070], &start, secs(14), LISTED, at(t, 14_000)), all);
        // Two Daggers with a potion listed: the Daggers alone end it.
        let mut w = shown(t);
        let start = [1042, 1042, 2003];
        assert_eq!(w.answer(&[1042, 2003], &start, secs(12), LISTED, at(t, 12_000)), None);
        assert_eq!(w.answer(&[1042, 1042], &start, secs(14), LISTED, at(t, 14_000)), all);
    }

    #[test]
    fn a_start_of_only_potions_never_shows_and_the_first_answer_with_a_clock_says_so() {
        let t = Instant::now();
        let only = Some(StartEnd::NotShown(StartGone::OnlyPotions));
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[2003, 2003], None, LISTED, t), None);
        assert_eq!(w.answer(&[], &[2003, 2003], secs(1), LISTED, at(t, 1_000)), only);
        assert!(!w.show(at(t, 10_000), false) && !w.showing(at(t, 10_000)));
        assert_eq!(w.answer(&[2003], &[2003, 2003], secs(12), LISTED, at(t, 12_000)), None, "said once");
        // No starting items at all: nothing to say.
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[], secs(1), LISTED, t), None);
        assert!(!w.open());
        // Augur came in late: that, not the potions.
        let mut w = StartWindow::default();
        assert_eq!(
            w.answer(&[], &[2031], secs(90), LISTED, t),
            Some(StartEnd::NotShown(StartGone::Late(Duration::from_secs(90))))
        );
    }

    #[test]
    fn what_the_first_answer_holds_is_held_and_never_off_the_list() {
        let t = Instant::now();
        // A Dagger bought before the game's first answer is held, so it isn't listed.
        let mut w = StartWindow::default();
        assert_eq!(w.baseline(), None);
        w.answer(&[1042], &START, secs(2), LISTED, t);
        assert_eq!((w.baseline(), w.held()), (Some(&[1042][..]), vec![1042]));
        assert!(w.show(at(t, 8_000), false), "Aether Wisp and a Dagger are left");
        assert_eq!(w.answer(&[1042, 1042], &START, secs(12), LISTED, at(t, 10_000)), None);
        assert_eq!(w.held(), vec![1042, 1042]);
        // An item off the list held at the first answer isn't a buy.
        let mut w = StartWindow::default();
        w.answer(&[3089], &START, secs(2), LISTED, t);
        assert!(w.show(at(t, 8_000), false));
        assert_eq!(w.answer(&[3089], &START, secs(12), LISTED, at(t, 10_000)), None);
        assert!(w.showing(at(t, 10_000)));
        // A whole start held at the first answer never shows, and that answer says so.
        let mut w = StartWindow::default();
        let all = Some(StartEnd::NotShown(StartGone::AllBought));
        assert_eq!(w.answer(&[3113, 1042, 1042], &START, secs(2), LISTED, t), all);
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
        assert_eq!(w.answer(&[], &START, secs(100), LISTED, end), cap);
        assert_eq!(w.answer(&[1056, 2003, 2003], &START, secs(102), LISTED, end), None);
    }

    #[test]
    fn a_champion_without_starting_items_never_shows_them_and_says_nothing() {
        let t = Instant::now();
        let mut w = StartWindow::default();
        assert_eq!(w.answer(&[], &[], STARTED, LISTED, t), None);
        assert_eq!(w.answer(&[1056, 1001], &[], secs(1), LISTED, at(t, 500)), None);
        assert!(!w.show(at(t, 10_000), false) && !w.showing(at(t, 10_000)) && w.ends().is_none());
    }
}
