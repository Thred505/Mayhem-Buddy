//! When the card reader looks: only while a trigger holds, or the cards are up. A look costs a capture and the
//! pixel check; with no cards on screen most looks find none, so they come only when cards can be there: at the
//! game's start, at a pick level, at a death, after a pick, at a level-up while dead, after a look that
//! couldn't be made, and while cards stay hidden past the hide watch. While Augur can't tell whether you're
//! dead, they come as they did before these triggers. The levels that owe a pick are Hexsight's pick levels,
//! with 21 added (adapted from Hexsight (github.com/bard58/hexsight, MIT; see THIRD-PARTY-NOTICES.md)).

use crate::game::{HEARTBEAT, SCAN_CARDS, SCAN_FAST};
use std::time::{Duration, Instant};

/// The levels that owe a pick: the four pick screens' and 21's, a fifth screen most games that reach it get.
pub const OWED_LEVELS: [i64; 5] = [3, 7, 11, 15, 21];
/// The first look after level 3 at the game's start: its cards come 7 s after it at the earliest.
pub const START_WAIT: Duration = Duration::from_secs(5);
/// How long the start looks for its pick, from its first look; then it waits for a death.
pub const START_LOOKS: Duration = Duration::from_secs(120);
/// How long a later pick level looks: cards in base show at once; none means out of base, and the pick waits.
pub const LEVEL_LOOKS: Duration = Duration::from_secs(5);
/// The first look after a death is learned: its cards come 0 to 4 s after, and stay until picked.
pub const DEATH_FIRST: Duration = Duration::from_secs(1);
/// How long a death with nothing owed is looked at, so a wrong count costs one death at most.
pub const DEATH_CHECK: Duration = Duration::from_secs(5);
/// How long each pick looks on: a screen that follows a pick (an event's, a second set) comes at once.
pub const PICK_LOOKS: Duration = Duration::from_secs(4);
/// How long another level-up while dead looks: extras such as an event card.
pub const LEVEL_DEAD_LOOKS: Duration = Duration::from_secs(5);
/// How long the reader looks on once a look that couldn't be made (League behind, Fullscreen, a failed capture)
/// is made at last: a card shown meanwhile is still up, and may be picked at once.
pub const MISSED_LOOKS: Duration = Duration::from_secs(5);
/// How long hidden cards are looked for after the hide watch, each half second while a pick is owed and
/// each heartbeat while none is: the scoreboard or the shop held over them longer than the watch, and they
/// may come back without a click.
pub const HIDDEN_LOOKS: Duration = Duration::from_secs(120);

/// The owed levels reached at `level`.
pub fn owed_levels(level: i64) -> usize {
    OWED_LEVELS.iter().filter(|&&l| level >= l).count()
}

/// What holds a look, in the order a look counts for one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// Level 3 at the game's start, a pick owed.
    Start,
    /// A later owed level reached.
    PickLevel,
    /// Dead with a pick owed.
    DeathOwed,
    /// Within `PICK_LOOKS` of a pick.
    AfterPick,
    /// Another level-up while dead.
    LevelUpDead,
    /// A look that couldn't be made, until one is, then `MISSED_LOOKS`.
    Missed,
    /// Hidden cards past the hide watch, a pick owed: `HIDDEN_LOOKS` from the watch's end.
    Hidden,
    /// The death check: `DEATH_CHECK` from `DEATH_FIRST`, whatever is owed.
    DeathCheck,
    /// Hidden cards past the hide watch, nothing owed: a look each `HEARTBEAT` for `HIDDEN_LOOKS` from the
    /// watch's end, until a pick.
    HiddenSlow,
    /// Augur can't tell whether you're dead (no entry for you in the last answer, or none fresh), nothing owed: a
    /// look each `HEARTBEAT`, as before these triggers. With a pick owed, `DeathOwed` holds instead.
    CantTell,
}

impl Trigger {
    /// In declaration order: `t as usize` is `t`'s place here.
    pub const ALL: [Trigger; 10] = [
        Trigger::Start,
        Trigger::PickLevel,
        Trigger::DeathOwed,
        Trigger::AfterPick,
        Trigger::LevelUpDead,
        Trigger::Missed,
        Trigger::Hidden,
        Trigger::DeathCheck,
        Trigger::HiddenSlow,
        Trigger::CantTell,
    ];

    /// Its name in the game's end line.
    pub fn name(self) -> &'static str {
        match self {
            Trigger::Start => "level 3",
            Trigger::PickLevel => "pick level",
            Trigger::DeathOwed => "death with a pick owed",
            Trigger::AfterPick => "after a pick",
            Trigger::LevelUpDead => "level-up while dead",
            Trigger::Missed => "after a missed look",
            Trigger::Hidden => "hidden cards",
            Trigger::DeathCheck => "death check",
            Trigger::HiddenSlow => "hidden cards with no pick owed",
            Trigger::CantTell => "can't tell",
        }
    }
}

/// Why a look is made: the cards, or a trigger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanFor {
    /// The cards are up, hidden in the watch, or a click waits while they're hidden.
    Cards,
    By(Trigger),
}

impl ScanFor {
    /// The pause before the next look.
    pub fn pause(self) -> Duration {
        match self {
            ScanFor::Cards => SCAN_CARDS,
            ScanFor::By(Trigger::CantTell | Trigger::HiddenSlow) => HEARTBEAT,
            ScanFor::By(_) => SCAN_FAST,
        }
    }
}

/// One game's triggers: each one's cause, kept until the game's end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Triggers {
    /// The level-3 answer, its first look, and its end (`START_LOOKS` after that, or its pick): once a game.
    start: Option<(Instant, Instant, Instant)>,
    /// The last owed level reached after the start.
    level: Option<Instant>,
    /// The last death learned.
    death: Option<Instant>,
    /// The last pick.
    pick: Option<Instant>,
    /// The last other level-up while dead.
    level_dead: Option<Instant>,
    /// A look was due and couldn't be made, and none has been since.
    missed: bool,
    /// The first look made after a missed one.
    back: Option<Instant>,
    /// The end of the hide watch of the cards hidden now.
    hidden: Option<Instant>,
    /// A pick was recorded since those cards went: with nothing owed, they get no more looks of their own.
    hidden_picked: bool,
}

impl Triggers {
    /// An answer brought `level`, with `owed_before` owed levels before it, `dead` as it says. The first look it
    /// asks for: now, or after `wait` for the start; `None` when it opens nothing.
    pub fn level(
        &mut self,
        level: i64,
        owed_before: usize,
        dead: bool,
        wait: Duration,
        now: Instant,
    ) -> Option<Instant> {
        let owed = owed_levels(level);
        if owed > owed_before {
            if owed == 1 && self.start.is_none() {
                self.start = Some((now, now + wait, now + wait + START_LOOKS));
                return Some(now + wait);
            }
            self.level = Some(now);
            return Some(now);
        }
        if dead {
            self.level_dead = Some(now);
            return Some(now);
        }
        None
    }

    /// A death is learned at `now`.
    pub fn died(&mut self, now: Instant) {
        self.death = Some(now);
    }

    /// A pick is recorded at `now`: the start's looks end with it, and the hidden cards' with nothing owed.
    pub fn picked(&mut self, now: Instant) {
        (self.pick, self.hidden_picked) = (Some(now), true);
        if let Some((_, _, until)) = self.start.as_mut() {
            *until = (*until).min(now);
        }
    }

    /// A look was due and couldn't be made: League behind, in Fullscreen, or the capture failed.
    pub fn look_missed(&mut self) {
        self.missed = true;
    }

    /// A look was made at `now`: after a missed one, `MISSED_LOOKS` more.
    pub fn looked(&mut self, now: Instant) {
        if std::mem::take(&mut self.missed) {
            self.back = Some(now);
        }
    }

    /// The cards went from view; the hide watch ends at `watch_end`.
    pub fn hidden(&mut self, watch_end: Instant) {
        (self.hidden, self.hidden_picked) = (Some(watch_end), false);
    }

    /// The hidden cards are back, or closed.
    pub fn shown(&mut self) {
        (self.hidden, self.hidden_picked) = (None, false);
    }

    /// Whether `Missed` holds at `now`: a look missed and none made since, or within `MISSED_LOOKS` of the first
    /// look back.
    pub fn missed(&self, now: Instant) -> bool {
        self.missed || self.back.is_some_and(|at| now >= at && now < at + MISSED_LOOKS)
    }

    /// The trigger that holds a look at `now` with `owed` picks owed, `dead` as the last answer said; `None` when
    /// Augur can't tell (no entry for you in it, or it isn't fresh): no death can be learned then.
    pub fn holds(&self, now: Instant, owed: usize, dead: Option<bool>) -> Option<Trigger> {
        let within = |from: Option<Instant>, d: Duration| from.is_some_and(|at| now >= at && now < at + d);
        let first = self.death.map(|at| at + DEATH_FIRST);
        Trigger::ALL.into_iter().find(|t| match t {
            Trigger::Start => {
                owed > 0 && self.start.is_some_and(|(_, first, until)| now >= first && now < until)
            }
            Trigger::PickLevel => within(self.level, LEVEL_LOOKS),
            Trigger::DeathOwed => {
                owed > 0
                    && match dead {
                        Some(dead) => dead && first.is_some_and(|at| now >= at),
                        None => true,
                    }
            }
            Trigger::AfterPick => within(self.pick, PICK_LOOKS),
            Trigger::LevelUpDead => within(self.level_dead, LEVEL_DEAD_LOOKS),
            Trigger::Missed => self.missed(now),
            Trigger::Hidden => owed > 0 && within(self.hidden, HIDDEN_LOOKS),
            Trigger::DeathCheck => within(first, DEATH_CHECK),
            Trigger::HiddenSlow => !self.hidden_picked && within(self.hidden, HIDDEN_LOOKS),
            Trigger::CantTell => dead.is_none(),
        })
    }

    /// When a trigger opens after `now` without an answer or a pick: the start's first look, a death's.
    pub fn next_open(&self, now: Instant) -> Option<Instant> {
        [self.start.map(|(_, first, _)| first), self.death.map(|at| at + DEATH_FIRST)]
            .into_iter()
            .flatten()
            .filter(|at| *at > now)
            .min()
    }

    /// How long ago `t`'s cause was: the answer, the death, the pick, or the first look back.
    pub fn since(&self, t: Trigger, now: Instant) -> Duration {
        let cause = match t {
            Trigger::Start => self.start.map(|(at, ..)| at),
            Trigger::PickLevel => self.level,
            Trigger::DeathOwed | Trigger::DeathCheck => self.death,
            Trigger::AfterPick => self.pick,
            Trigger::LevelUpDead => self.level_dead,
            Trigger::Missed => self.back,
            Trigger::Hidden | Trigger::HiddenSlow => self.hidden,
            Trigger::CantTell => None,
        };
        cause.map_or(Duration::ZERO, |at| now.saturating_duration_since(at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    #[test]
    fn the_owed_levels_are_the_four_pick_levels_and_21() {
        let owed: Vec<usize> = [1, 2, 3, 6, 7, 10, 11, 14, 15, 20, 21, 25].map(owed_levels).to_vec();
        assert_eq!(owed, [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5]);
    }

    #[test]
    fn level_3_at_the_start_waits_5_s_then_holds_while_owed_for_at_most_2_min() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        assert_eq!(l.level(3, 0, false, START_WAIT, t0), Some(at(t0, 5_000)));
        assert_eq!(l.holds(at(t0, 4_999), 1, Some(false)), None, "the wait");
        assert_eq!(l.holds(at(t0, 5_000), 1, Some(false)), Some(Trigger::Start));
        assert_eq!(l.holds(at(t0, 124_999), 1, Some(false)), Some(Trigger::Start));
        assert_eq!(l.holds(at(t0, 125_000), 1, Some(false)), None, "2 min from its first look, then a death");
        assert_eq!(l.holds(at(t0, 60_000), 0, Some(false)), None, "nothing owed");
        assert_eq!(l.next_open(t0), Some(at(t0, 5_000)), "the wake");
        l.picked(at(t0, 9_000));
        assert_eq!(l.holds(at(t0, 9_500), 1, Some(false)), Some(Trigger::AfterPick), "the pick's 4 s");
        assert_eq!(l.holds(at(t0, 13_000), 1, Some(false)), None, "its pick ends it, owed or not");
    }

    #[test]
    fn level_3_opens_once_a_game_and_a_first_level_of_7_or_more_is_a_pick_level() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.level(3, 0, false, START_WAIT, t0);
        assert_eq!(l.level(4, 1, false, START_WAIT, at(t0, 1_000)), None, "not a rise");
        assert_eq!(
            l.level(3, 0, false, START_WAIT, at(t0, 2_000)),
            Some(at(t0, 2_000)),
            "no second start: a look now"
        );
        let mut late = Triggers::default();
        assert_eq!(late.level(9, 0, false, START_WAIT, t0), Some(t0), "a first read at 9: a look now");
        assert_eq!(late.holds(at(t0, 4_999), 2, Some(false)), Some(Trigger::PickLevel));
        assert_eq!(late.holds(at(t0, 5_000), 2, Some(false)), None, "5 s, then a death");
    }

    #[test]
    fn a_later_pick_level_holds_5_s_dead_or_alive() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.level(3, 0, false, START_WAIT, t0);
        assert_eq!(l.level(7, 1, false, START_WAIT, at(t0, 300_000)), Some(at(t0, 300_000)));
        assert_eq!(l.holds(at(t0, 304_999), 1, Some(false)), Some(Trigger::PickLevel));
        assert_eq!(l.holds(at(t0, 305_000), 1, Some(false)), None);
        assert_eq!(l.level(21, 4, true, START_WAIT, at(t0, 900_000)), Some(at(t0, 900_000)), "21 too");
    }

    #[test]
    fn a_death_with_a_pick_owed_holds_from_1_s_while_dead_and_owed() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.died(t0);
        assert_eq!(l.next_open(t0), Some(at(t0, 1_000)));
        assert_eq!(l.holds(at(t0, 999), 1, Some(true)), None, "the first second");
        assert_eq!(l.holds(at(t0, 1_000), 1, Some(true)), Some(Trigger::DeathOwed));
        assert_eq!(l.holds(at(t0, 40_000), 1, Some(true)), Some(Trigger::DeathOwed), "the whole death");
        assert_eq!(l.holds(at(t0, 40_000), 1, Some(false)), None, "alive again");
        assert_eq!(l.holds(at(t0, 40_000), 0, Some(true)), None, "picked");
    }

    #[test]
    fn a_death_with_nothing_owed_gets_5_s_from_1_s_whatever_the_count() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.died(t0);
        assert_eq!(l.holds(at(t0, 999), 0, Some(true)), None);
        assert_eq!(l.holds(at(t0, 1_000), 0, Some(true)), Some(Trigger::DeathCheck));
        assert_eq!(l.holds(at(t0, 5_999), 0, Some(false)), Some(Trigger::DeathCheck), "a revive inside it");
        assert_eq!(l.holds(at(t0, 6_000), 0, Some(true)), None);
    }

    #[test]
    fn each_pick_holds_4_s_from_it_restarting() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.picked(t0);
        assert_eq!(l.holds(at(t0, 3_999), 0, Some(false)), Some(Trigger::AfterPick));
        l.picked(at(t0, 3_000));
        assert_eq!(l.holds(at(t0, 6_999), 0, Some(false)), Some(Trigger::AfterPick));
        assert_eq!(l.holds(at(t0, 7_000), 0, Some(false)), None);
    }

    #[test]
    fn another_level_up_holds_5_s_only_while_dead() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.level(3, 0, false, START_WAIT, t0);
        assert_eq!(l.level(5, 1, false, START_WAIT, at(t0, 200_000)), None, "alive: nothing");
        assert_eq!(l.level(6, 1, true, START_WAIT, at(t0, 300_000)), Some(at(t0, 300_000)));
        assert_eq!(l.holds(at(t0, 304_999), 0, Some(true)), Some(Trigger::LevelUpDead));
        assert_eq!(l.holds(at(t0, 305_000), 0, Some(true)), None);
    }

    #[test]
    fn a_missed_look_holds_until_one_is_made_then_5_s_whatever_the_count() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.looked(t0);
        assert_eq!(l.holds(at(t0, 1), 0, Some(false)), None, "a look with none missed opens nothing");
        assert!(!l.missed(at(t0, 1)));
        l.look_missed();
        assert_eq!(l.holds(at(t0, 60_000), 0, Some(false)), Some(Trigger::Missed), "until a look is made");
        assert!(l.missed(at(t0, 60_000)));
        l.looked(at(t0, 60_000));
        assert_eq!(l.holds(at(t0, 64_999), 0, Some(false)), Some(Trigger::Missed));
        assert!(l.missed(at(t0, 64_999)), "the 5 s after the look back");
        assert_eq!(l.holds(at(t0, 65_000), 0, Some(false)), None);
        assert!(!l.missed(at(t0, 65_000)));
        assert_eq!(l.since(Trigger::Missed, at(t0, 61_000)), Duration::from_secs(1));
    }

    #[test]
    fn nothing_else_looks_and_nothing_else_wakes() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.level(3, 0, false, START_WAIT, t0);
        l.picked(at(t0, 10_000));
        assert_eq!(l.holds(at(t0, 20_000), 0, Some(false)), None, "alive, nothing owed");
        assert_eq!(
            l.holds(at(t0, 20_000), 1, Some(false)),
            None,
            "owed again alive: the start ended at its pick"
        );
        assert_eq!(l.next_open(at(t0, 20_000)), None);
    }

    #[test]
    fn a_look_counts_for_the_first_trigger_that_holds_and_each_knows_its_cause() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.died(t0);
        l.picked(at(t0, 1_500));
        assert_eq!(l.holds(at(t0, 2_000), 1, Some(true)), Some(Trigger::DeathOwed), "before the pick's");
        assert_eq!(l.holds(at(t0, 2_000), 0, Some(true)), Some(Trigger::AfterPick), "before the death check");
        l.look_missed();
        assert_eq!(
            l.holds(at(t0, 5_600), 0, Some(true)),
            Some(Trigger::Missed),
            "past the pick's, before the death check"
        );
        assert_eq!(l.since(Trigger::DeathCheck, at(t0, 2_000)), Duration::from_millis(2_000));
        assert_eq!(l.since(Trigger::AfterPick, at(t0, 2_000)), Duration::from_millis(500));
    }

    #[test]
    fn while_it_can_t_tell_a_pick_owed_holds_at_once_and_otherwise_the_heartbeat_does() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        assert_eq!(l.holds(t0, 1, None), Some(Trigger::DeathOwed), "no death learned: today's owed pace");
        assert_eq!(l.holds(t0, 0, None), Some(Trigger::CantTell), "nothing owed: today's alive pace");
        assert_eq!(l.holds(t0, 1, Some(false)), None, "it can tell: alive, nothing holds");
        assert_eq!(l.holds(t0, 1, Some(true)), None, "dead: from the death learned");
        l.died(t0);
        assert_eq!(
            l.holds(at(t0, 1_000), 0, None),
            Some(Trigger::DeathCheck),
            "every other trigger counts first"
        );
    }

    #[test]
    fn hidden_cards_past_the_watch_hold_2_min_while_a_pick_is_owed() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.hidden(at(t0, 20_000));
        assert_eq!(l.holds(at(t0, 19_999), 1, Some(false)), None, "in the watch the cards hold, not this");
        assert_eq!(l.holds(at(t0, 20_000), 1, Some(false)), Some(Trigger::Hidden));
        assert_eq!(l.holds(at(t0, 139_999), 1, Some(false)), Some(Trigger::Hidden));
        assert_eq!(l.holds(at(t0, 140_000), 1, Some(false)), None, "2 min after the watch");
        assert_eq!(l.holds(at(t0, 60_000), 0, Some(false)), Some(Trigger::HiddenSlow), "nothing owed");
        assert_eq!(l.since(Trigger::Hidden, at(t0, 21_000)), Duration::from_secs(1), "from the watch's end");
        l.died(at(t0, 30_000));
        assert_eq!(
            l.holds(at(t0, 31_000), 0, Some(true)),
            Some(Trigger::DeathCheck),
            "nothing owed: the death check"
        );
        assert_eq!(
            l.holds(at(t0, 31_000), 1, Some(true)),
            Some(Trigger::DeathOwed),
            "a death owed counts first"
        );
        assert_eq!(l.holds(at(t0, 31_000), 1, Some(false)), Some(Trigger::Hidden), "before the death check");
        let mut d = Triggers::default();
        d.hidden(at(t0, 20_000));
        d.died(at(t0, 30_000));
        d.look_missed();
        d.looked(at(t0, 30_000));
        assert_eq!(
            d.holds(at(t0, 36_000), 1, Some(false)),
            Some(Trigger::Hidden),
            "after the missed look's 5 s"
        );
        assert_eq!(
            d.holds(at(t0, 31_000), 1, Some(false)),
            Some(Trigger::Missed),
            "the missed look counts first"
        );
        l.shown();
        assert_eq!(l.holds(at(t0, 60_000), 1, Some(false)), None, "back, or closed");
    }

    #[test]
    fn hidden_cards_past_the_watch_with_nothing_owed_get_a_look_each_heartbeat_for_2_min() {
        let (t0, mut l) = (Instant::now(), Triggers::default());
        l.hidden(at(t0, 20_000));
        assert_eq!(l.holds(at(t0, 19_999), 0, Some(false)), None, "in the watch the cards hold, not this");
        assert_eq!(l.holds(at(t0, 20_000), 0, Some(false)), Some(Trigger::HiddenSlow));
        assert_eq!(l.holds(at(t0, 139_999), 0, Some(false)), Some(Trigger::HiddenSlow));
        assert_eq!(l.holds(at(t0, 140_000), 0, Some(false)), None, "2 min after the watch");
        assert_eq!(
            l.since(Trigger::HiddenSlow, at(t0, 21_000)),
            Duration::from_secs(1),
            "from the watch's end"
        );
        assert_eq!(l.holds(at(t0, 30_000), 1, Some(false)), Some(Trigger::Hidden), "a pick owed");
        l.died(at(t0, 30_000));
        assert_eq!(l.holds(at(t0, 31_000), 0, Some(true)), Some(Trigger::DeathCheck), "its half second kept");
        assert_eq!(l.holds(at(t0, 37_000), 0, Some(true)), Some(Trigger::HiddenSlow), "past the check");
        assert_eq!(l.holds(at(t0, 40_000), 0, None), Some(Trigger::HiddenSlow), "before can't tell");
        // A pick ends them: a card clicked as the cards went, recorded at the watch's end.
        l.picked(at(t0, 50_000));
        assert_eq!(l.holds(at(t0, 50_000), 0, Some(false)), Some(Trigger::AfterPick));
        assert_eq!(l.holds(at(t0, 55_000), 0, Some(false)), None, "picked");
        assert_eq!(l.holds(at(t0, 55_000), 1, Some(false)), Some(Trigger::Hidden), "another pick owed");
        // A new hide starts them again; the cards back end them.
        l.hidden(at(t0, 80_000));
        assert_eq!(l.holds(at(t0, 80_000), 0, Some(false)), Some(Trigger::HiddenSlow), "a new hide");
        l.shown();
        assert_eq!(l.holds(at(t0, 81_000), 0, Some(false)), None, "back, or closed");
    }

    #[test]
    fn the_cards_look_each_fifth_of_a_second_a_trigger_each_half_can_t_tell_and_hidden_slow_at_the_heartbeat_in_order()
     {
        assert_eq!(ScanFor::Cards.pause(), Duration::from_millis(200));
        assert_eq!(ScanFor::By(Trigger::CantTell).pause(), Duration::from_millis(1_500));
        assert_eq!(ScanFor::By(Trigger::HiddenSlow).pause(), Duration::from_millis(1_500));
        let mut fast = Trigger::ALL.iter().filter(|t| !matches!(t, Trigger::CantTell | Trigger::HiddenSlow));
        assert!(fast.all(|t| ScanFor::By(*t).pause() == Duration::from_millis(500)));
        assert!(Trigger::ALL.iter().enumerate().all(|(k, t)| *t as usize == k), "an index for the end line");
        assert_eq!(
            Trigger::ALL.map(Trigger::name),
            [
                "level 3",
                "pick level",
                "death with a pick owed",
                "after a pick",
                "level-up while dead",
                "after a missed look",
                "hidden cards",
                "death check",
                "hidden cards with no pick owed",
                "can't tell",
            ],
            "the end line's names, as logcheck reads them"
        );
    }
}
